//! Resource builder: append clothing to an existing addon pack, create a new
//! pack, or add texture variations to an existing item.
//!
//! Preview (dry run) and execution share one planning function
//! ([`plan_internal`]): the plan shown to the user is recomputed right before
//! execution and must be identical, otherwise nothing is written.
//!
//! 1. [`scan_sources`] lists the clothing items of source folders (read only).
//! 2. [`plan_request`] computes new numbers by simulating the YMT changes,
//!    distributes items over collections (a full collection overflows into a
//!    new one), lists every file copy, every created/modified file and the
//!    ID mapping (old → new).
//! 3. [`execute_merge`] backs up modified files, copies (never overwrites),
//!    writes new and modified files atomically, and rolls back on error.
//! 4. [`undo_merge`] reverts a merge, also an interrupted one.
//!
//! Source files are never modified.

use crate::error::{CoreError, Result};
use crate::fsutil;
use crate::jobs::JobCtx;
use crate::shopmeta::{self, ShopItem};
use gta_formats::naming::{self, AssetRole, ClothingName, Gender, SlotKind};
use gta_formats::ymt::{PedVariationInfo, MAX_INDEX};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

// ---------------------------------------------------------------- types

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TargetCollection {
    pub gender: Gender,
    pub ped: String,
    pub collection: String,
    pub ymt_path: String,
    /// blake3 of the YMT ("" for a collection this plan creates)
    pub ymt_hash: String,
    pub component_dir: String,
    pub prop_dir: String,
    /// (component id, drawables, textures) before the merge
    pub components: Vec<(u8, usize, usize)>,
    /// (anchor id, props) before the merge
    pub anchors: Vec<(u32, usize)>,
    /// Collection is created by this plan.
    #[serde(default)]
    pub is_new: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PlannedFile {
    pub source_hash: String,
    pub from: String,
    pub to: String,
    pub role: String,
    #[serde(default)]
    pub size: u64,
}

/// What a plan does with an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ItemMode {
    /// Append as a new drawable / prop.
    New,
    /// Append texture variations to the existing drawable / prop `new_drawable`.
    AddTextures,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlannedItem {
    /// [`SourceEntry::key`] (empty when only textures are added).
    #[serde(default)]
    pub key: String,
    pub gender: Gender,
    pub kind: SlotKind,
    pub slot_code: String,
    pub slot_index: u8,
    pub source_name: String,
    #[serde(default)]
    pub source_collection: String,
    pub source_drawable: u16,
    #[serde(default)]
    pub target_collection: String,
    pub new_drawable: usize,
    /// Number of new texture variations.
    pub textures: usize,
    /// Race id per new texture (components only; `CPVTextureData.texId`).
    pub tex_ids: Vec<u8>,
    pub mode: ItemMode,
    /// Index of the first new texture (0 for new items).
    pub first_texture: usize,
    /// (source letter, new letter)
    #[serde(default)]
    pub texture_map: Vec<(char, char)>,
    pub prop_mask: u8,
    pub owns_cloth: bool,
    pub files: Vec<PlannedFile>,
}

/// A file the plan creates or modifies (besides copied clothing files).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PlannedWrite {
    pub path: String,
    /// "create" or "modify"
    pub action: String,
    /// "ymt", "shopMeta" or "manifest"
    pub kind: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanSummary {
    pub models: usize,
    pub textures: usize,
    pub files_copied: usize,
    pub files_created: usize,
    pub files_modified: usize,
    pub new_collections: Vec<String>,
    pub new_resource: bool,
    /// Bytes added to the target (copies + new files + growth of modified files).
    pub added_bytes: u64,
    pub duplicates: usize,
}

/// Options for appending a pack. All have safe defaults.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PackOptions {
    /// Drawables per component (and props per anchor) per collection before a
    /// new collection is started. Format limit: 255.
    pub max_per_collection: usize,
    /// Add shop meta entries for every new texture variation.
    pub shop_meta: bool,
    /// Skip items whose model is byte-identical to one already in the target.
    pub skip_duplicates: bool,
}

impl Default for PackOptions {
    fn default() -> Self {
        Self {
            max_per_collection: MAX_INDEX,
            shop_meta: true,
            skip_duplicates: true,
        }
    }
}

/// One selected source item (see [`SourceEntry::key`]).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Selection {
    pub key: String,
    /// Texture letters to take; empty = all.
    #[serde(default)]
    pub letters: Vec<char>,
    /// Put the item into this collection instead of the automatic choice.
    #[serde(default)]
    pub collection: Option<String>,
}

/// The input a plan was made from; used to re-check the plan before execution.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum MergeRequest {
    /// Append clothing items of source folders to the target resource.
    #[serde(rename_all = "camelCase")]
    Pack {
        sources: Vec<String>,
        /// `None` = everything.
        #[serde(default)]
        selection: Option<Vec<Selection>>,
        #[serde(default)]
        options: PackOptions,
        /// Create the target resource (it must not exist or be empty).
        #[serde(default)]
        new_resource: bool,
        /// Male or female for models that do not tell, by model path.
        #[serde(default)]
        genders: BTreeMap<String, Gender>,
    },
    /// Append texture files (.ytd) to one existing drawable / prop.
    #[serde(rename_all = "camelCase")]
    Textures {
        gender: Gender,
        kind: SlotKind,
        slot_index: u8,
        drawable: usize,
        files: Vec<String>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MergePlan {
    pub request: MergeRequest,
    pub source: String,
    pub target: String,
    pub targets: Vec<TargetCollection>,
    pub items: Vec<PlannedItem>,
    #[serde(default)]
    pub writes: Vec<PlannedWrite>,
    #[serde(default)]
    pub summary: PlanSummary,
    pub warnings: Vec<String>,
    /// Blocking problems. A plan with errors cannot be executed.
    pub errors: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MergeResult {
    pub backup_dir: String,
    pub files_written: usize,
    pub ymts_updated: Vec<String>,
    pub items: usize,
}

/// One row of the ID mapping (collection-local indices).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IdMappingRow {
    pub gender: Gender,
    pub kind: SlotKind,
    pub slot: String,
    pub source_collection: String,
    pub source_drawable: u16,
    pub source_texture: char,
    pub target_resource: String,
    pub target_collection: String,
    pub target_drawable: usize,
    pub target_texture: char,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ModifiedFile {
    path: String,
    backup: String,
    before: String,
    after: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BackupManifest {
    created_at: String,
    target: String,
    /// Files this merge creates. Written *before* copying starts, so an
    /// interrupted merge can still be undone.
    created_files: Vec<String>,
    /// blake3 of each created file after writing (same order; empty = not written yet).
    #[serde(default)]
    created_hashes: Vec<String>,
    #[serde(default)]
    modified: Vec<ModifiedFile>,
    /// Directories created by this merge (removed on undo when empty).
    #[serde(default)]
    created_dirs: Vec<String>,
    #[serde(default)]
    undone_at: Option<String>,
    // legacy (v0.1) fields
    #[serde(default)]
    ymts: Vec<(String, String)>,
    #[serde(default)]
    ymt_hashes_before: Vec<String>,
    #[serde(default)]
    ymt_hashes_after: Vec<String>,
}

impl BackupManifest {
    /// Map v0.1 manifests onto `modified`.
    fn normalize(&mut self) {
        for (i, (p, b)) in std::mem::take(&mut self.ymts).into_iter().enumerate() {
            self.modified.push(ModifiedFile {
                path: p,
                backup: b,
                before: self.ymt_hashes_before.get(i).cloned().unwrap_or_default(),
                after: self.ymt_hashes_after.get(i).cloned().unwrap_or_default(),
            });
        }
    }
}

fn blake3_file(p: &Path) -> Option<String> {
    std::fs::read(p)
        .ok()
        .map(|b| blake3::hash(&b).to_hex().to_string())
}

fn hash(b: &[u8]) -> String {
    blake3::hash(b).to_hex().to_string()
}

// ---------------------------------------------------------------- targets

pub(crate) fn parse_ymt_name(file_name: &str) -> Option<(Gender, String, String)> {
    let stem = file_name.to_ascii_lowercase();
    let stem = stem.strip_suffix(".ymt")?;
    for g in [Gender::Male, Gender::Female] {
        if let Some(c) = stem
            .strip_prefix(g.freemode_ped())
            .and_then(|r| r.strip_prefix('_'))
        {
            if !c.is_empty() && !c.starts_with("p_") {
                return Some((g, g.freemode_ped().to_string(), c.to_string()));
            }
        }
    }
    None
}

pub(crate) fn walk_files(root: &Path) -> Vec<PathBuf> {
    walkdir::WalkDir::new(root)
        .follow_links(false)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file())
        .map(|e| e.into_path())
        .filter(|p| !crate::fsutil::is_apple_double(p))
        .collect()
}

fn most_common_dir<'a>(paths: impl Iterator<Item = &'a PathBuf>) -> Option<PathBuf> {
    let mut counts: HashMap<PathBuf, usize> = HashMap::new();
    for p in paths {
        if let Some(d) = p.parent() {
            *counts.entry(d.to_path_buf()).or_default() += 1;
        }
    }
    counts
        .into_iter()
        .max_by(|a, b| a.1.cmp(&b.1).then(b.0.cmp(&a.0)))
        .map(|(d, _)| d)
}

struct Target {
    info: TargetCollection,
    ymt: PedVariationInfo,
    shop: Vec<ShopItem>,
    touched: bool,
}

fn load_targets(target: &Path, files: &[PathBuf], errors: &mut Vec<String>) -> Vec<Target> {
    let mut out = Vec::new();
    for p in files {
        let Some(name) = p.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let Some((gender, ped, coll)) = parse_ymt_name(name) else {
            continue;
        };
        let bytes = match std::fs::read(p) {
            Ok(b) => b,
            Err(e) => {
                errors.push(format!("{}: {e}", p.display()));
                continue;
            }
        };
        let ymt = match PedVariationInfo::parse(&bytes) {
            Ok(y) => y,
            Err(e) => {
                errors.push(format!("{name}: YMT kann nicht bearbeitet werden ({e})."));
                continue;
            }
        };
        let comp_prefix = format!("{ped}_{coll}^");
        let prop_prefix = format!("{ped}_p_{coll}^");
        let starts = |p: &PathBuf, pre: &str| {
            p.file_name()
                .and_then(|n| n.to_str())
                .map(|n| n.to_ascii_lowercase().starts_with(pre))
                .unwrap_or(false)
        };
        let ymt_dir = p.parent().unwrap_or(target).to_path_buf();
        let component_dir = most_common_dir(files.iter().filter(|f| starts(f, &comp_prefix)))
            .unwrap_or_else(|| ymt_dir.join(format!("{ped}_{coll}")));
        let prop_dir = most_common_dir(files.iter().filter(|f| starts(f, &prop_prefix)))
            .unwrap_or_else(|| {
                component_dir
                    .parent()
                    .unwrap_or(&ymt_dir)
                    .join(format!("{ped}_p_{coll}"))
            });
        let s = ymt.summary();
        out.push(Target {
            info: TargetCollection {
                gender,
                ped,
                collection: coll,
                ymt_path: p.display().to_string(),
                ymt_hash: hash(&bytes),
                component_dir: component_dir.display().to_string(),
                prop_dir: prop_dir.display().to_string(),
                components: s.components,
                anchors: s.anchors,
                is_new: false,
            },
            ymt,
            shop: Vec::new(),
            touched: false,
        });
    }
    out.sort_by(|a, b| a.info.collection.cmp(&b.info.collection));
    out
}

fn new_target(resource: &Path, gender: Gender, collection: &str) -> Result<Target> {
    let ped = gender.freemode_ped();
    let stream = resource.join("stream");
    let ymt =
        PedVariationInfo::new_empty(collection).map_err(|e| CoreError::Invalid(e.to_string()))?;
    Ok(Target {
        info: TargetCollection {
            gender,
            ped: ped.to_string(),
            collection: collection.to_string(),
            ymt_path: stream
                .join(format!("{ped}_{collection}.ymt"))
                .display()
                .to_string(),
            ymt_hash: String::new(),
            component_dir: stream
                .join(format!("{ped}_{collection}"))
                .display()
                .to_string(),
            prop_dir: stream
                .join(format!("{ped}_p_{collection}"))
                .display()
                .to_string(),
            components: Vec::new(),
            anchors: Vec::new(),
            is_new: true,
        },
        ymt,
        shop: Vec::new(),
        touched: false,
    })
}

/// Collection names must be usable as file name parts and DLC names.
pub fn sanitize_collection(s: &str) -> String {
    let mut out: String = s
        .to_ascii_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect::<String>()
        .split('_')
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join("_");
    if out.is_empty() || out.starts_with(|c: char| c.is_ascii_digit()) {
        out.insert_str(0, "pack_");
    }
    out
}

fn base_collection(gender: Gender, resource_name: &str) -> String {
    let g = if gender == Gender::Male {
        "mp_m_"
    } else {
        "mp_f_"
    };
    format!("{g}{}", sanitize_collection(resource_name))
}

/// Drawable metadata from the source pack's YMT(s): (gender, collection, component, index) -> (propMask, ownsCloth).
fn source_meta(files: &[PathBuf]) -> HashMap<(Gender, String, u8, usize), (u8, bool)> {
    let mut map = HashMap::new();
    for p in files {
        let Some(name) = p.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let Some((gender, _, coll)) = parse_ymt_name(name) else {
            continue;
        };
        let Ok(bytes) = std::fs::read(p) else {
            continue;
        };
        if let Ok(y) = PedVariationInfo::parse(&bytes) {
            for (cid, n, _) in y.summary().components {
                for i in 0..n {
                    if let Some(d) = y.drawable(cid, i) {
                        map.insert(
                            (gender, coll.clone(), cid, i),
                            (d.prop_mask(), d.owns_cloth()),
                        );
                    }
                }
            }
        }
    }
    map
}

fn most_common_mask(y: &PedVariationInfo, cid: u8) -> u8 {
    let mut counts: BTreeMap<u8, usize> = BTreeMap::new();
    for i in 0..y.drawable_count(cid) {
        if let Some(d) = y.drawable(cid, i) {
            *counts.entry(d.prop_mask()).or_default() += 1;
        }
    }
    counts
        .into_iter()
        .max_by_key(|(_, n)| *n)
        .map(|(m, _)| m)
        .unwrap_or(1)
}

/// Mask for an item without a source YMT. Bit 4 makes the game load `_r` instead of `_u`;
/// a wrong value leaves the item invisible, so it must follow the model file.
fn guess_mask(y: &PedVariationInfo, e: &SourceEntry) -> u8 {
    const RACE_MODEL: u8 = 16;
    let race = e
        .names
        .iter()
        .any(|(_, n)| matches!(n.role, AssetRole::Drawable { variant: Some('r') }));
    let mask = most_common_mask(y, e.slot_index) & !RACE_MODEL;
    if race {
        mask | RACE_MODEL
    } else {
        mask
    }
}

// ---------------------------------------------------------------- source scan

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceTexture {
    pub letter: char,
    pub race: Option<String>,
    pub file: String,
    pub size: u64,
}

/// One clothing item found in a source folder.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceEntry {
    /// Stable identifier: `gender|collection|kind|slot|drawable`.
    pub key: String,
    pub gender: Gender,
    /// Nothing tells whether the item is male or female; the user has to.
    pub needs_gender: bool,
    pub kind: SlotKind,
    pub slot_code: String,
    pub slot_index: u8,
    pub collection: String,
    pub drawable: u16,
    pub model: String,
    pub model_size: u64,
    pub physics: Vec<String>,
    pub textures: Vec<SourceTexture>,
    /// Target file whose content is identical to this model.
    pub duplicate_of: Option<String>,
    /// Why the item cannot be imported (missing model/textures, ...).
    pub problem: Option<String>,
    #[serde(skip)]
    names: Vec<(PathBuf, ClothingName)>,
    #[serde(skip)]
    meta: Option<(u8, bool)>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceScan {
    pub items: Vec<SourceEntry>,
    pub warnings: Vec<String>,
}

/// List the clothing items of `sources` (folders or single files). With `target`, models
/// identical to one already in the target are marked as duplicates (size, then content hash).
/// `genders` answers what [`crate::recognize`] could not find out, by model path.
pub fn scan_sources(
    sources: &[PathBuf],
    target: Option<&Path>,
    genders: &BTreeMap<String, Gender>,
) -> Result<SourceScan> {
    for source in sources {
        if !source.exists() {
            return Err(CoreError::Invalid(format!(
                "Quelle nicht gefunden: {}",
                source.display()
            )));
        }
    }
    let (found, warnings) = crate::recognize::recognize(sources, genders);
    let mut keys: HashMap<String, usize> = HashMap::new();
    let mut items = Vec::new();
    for f in found {
        let n = f.files[0].1.clone();
        let coll = n.collection.clone().unwrap_or_default().to_ascii_lowercase();
        let mut key = format!(
            "{}|{coll}|{}|{}|{:03}",
            f.gender.map(Gender::as_str).unwrap_or("?"),
            if n.slot.kind == SlotKind::Component { "c" } else { "p" },
            n.slot.code(),
            n.drawable
        );
        let same = keys.entry(key.clone()).or_default();
        *same += 1;
        if *same > 1 {
            key.push_str(&format!("#{same}"));
        }
        let mut e = SourceEntry {
            key,
            needs_gender: f.gender.is_none(),
            gender: f.gender.unwrap_or(Gender::Male),
            kind: n.slot.kind,
            slot_code: n.slot.code().to_string(),
            slot_index: n.slot.index,
            collection: coll,
            drawable: n.drawable,
            model: String::new(),
            model_size: 0,
            physics: Vec::new(),
            textures: Vec::new(),
            duplicate_of: None,
            problem: f.problem,
            names: f.files,
            meta: f.meta,
        };
        for (p, n) in &e.names {
            let size = std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);
            let file = p.display().to_string();
            match &n.role {
                AssetRole::Drawable { .. } => (e.model, e.model_size) = (file, size),
                AssetRole::Physics { .. } => e.physics.push(file),
                AssetRole::Texture { letter, race } => e.textures.push(SourceTexture {
                    letter: *letter,
                    race: race.clone(),
                    file,
                    size,
                }),
            }
        }
        e.textures.sort_by_key(|t| t.letter);
        if e.problem.is_none() {
            if e.model.is_empty() {
                e.problem = Some("kein Modell (.ydd)".into());
            } else if e.textures.is_empty() {
                e.problem = Some("keine Texturen (.ytd)".into());
            } else if e.textures.len() > naming::MAX_TEXTURES_PER_DRAWABLE {
                e.problem = Some(format!("{} Texturen (maximal 26)", e.textures.len()));
            } else if e.needs_gender {
                e.problem = Some("Mann oder Frau?".into());
            }
        }
        items.push(e);
    }
    items.sort_by(|a, b| a.key.cmp(&b.key));
    if let Some(t) = target.filter(|t| t.is_dir()) {
        mark_duplicates(&mut items, t);
    }
    Ok(SourceScan { items, warnings })
}

/// Clothing packs in or around `path`: a resource, a folder inside it, or a folder of several.
pub fn find_packs(path: &Path) -> Vec<String> {
    let mut packs: Vec<PathBuf> = walk_files(path)
        .iter()
        .filter(|p| p.file_name().and_then(|n| n.to_str()).and_then(parse_ymt_name).is_some())
        .map(|p| {
            p.ancestors()
                .skip(1)
                .find(|d| manifest_path(d).is_some())
                .unwrap_or(path)
                .to_path_buf()
        })
        .collect();
    packs.sort();
    packs.dedup();
    packs.iter().map(|p| p.display().to_string()).collect()
}

fn mark_duplicates(items: &mut [SourceEntry], target: &Path) {
    let mut by_size: HashMap<u64, Vec<PathBuf>> = HashMap::new();
    for p in walk_files(target) {
        if p.extension()
            .map(|e| e.eq_ignore_ascii_case("ydd"))
            .unwrap_or(false)
        {
            if let Ok(m) = std::fs::metadata(&p) {
                by_size.entry(m.len()).or_default().push(p);
            }
        }
    }
    let mut cache: HashMap<PathBuf, String> = HashMap::new();
    for e in items.iter_mut().filter(|e| !e.model.is_empty()) {
        let Some(cands) = by_size.get(&e.model_size) else {
            continue;
        };
        let Some(h) = blake3_file(Path::new(&e.model)) else {
            continue;
        };
        for c in cands {
            let ch = cache
                .entry(c.clone())
                .or_insert_with(|| blake3_file(c).unwrap_or_default());
            if *ch == h {
                e.duplicate_of = c.file_name().map(|n| n.to_string_lossy().to_string());
                break;
            }
        }
    }
}

// ---------------------------------------------------------------- planning

/// Content of every created/modified file, same order as `MergePlan::writes`.
struct Materialized {
    data: Vec<Vec<u8>>,
}

fn find_shop_meta(
    resource: &Path,
    files: &[PathBuf],
    collection: &str,
) -> Option<(PathBuf, String)> {
    for p in files {
        if !p
            .extension()
            .map(|e| e.eq_ignore_ascii_case("meta"))
            .unwrap_or(false)
        {
            continue;
        }
        if !p.starts_with(resource) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(p) else {
            continue;
        };
        if shopmeta::dlc_name(&text)
            .map(|d| d.eq_ignore_ascii_case(collection))
            .unwrap_or(false)
        {
            return Some((p.clone(), text));
        }
    }
    None
}

fn manifest_path(resource: &Path) -> Option<PathBuf> {
    ["fxmanifest.lua", "__resource.lua"]
        .iter()
        .map(|n| resource.join(n))
        .find(|p| p.is_file())
}

fn new_manifest(shop_files: &[String]) -> String {
    let mut s = String::from(
        "-- Generated by STAR Clothing Manager\nfx_version 'cerulean'\ngame 'gta5'\n\nfiles {\n",
    );
    for f in shop_files {
        s.push_str(&format!("  '{f}',\n"));
    }
    s.push_str("}\n\n");
    for f in shop_files {
        s.push_str(&format!("data_file 'SHOP_PED_APPAREL_META_FILE' '{f}'\n"));
    }
    s
}

fn append_manifest(text: &str, shop_files: &[String]) -> String {
    let mut s = text.to_string();
    if !s.ends_with('\n') {
        s.push('\n');
    }
    for f in shop_files {
        s.push_str(&format!(
            "\n-- Added by STAR Clothing Manager\nfiles {{ '{f}' }}\ndata_file 'SHOP_PED_APPAREL_META_FILE' '{f}'\n"
        ));
    }
    s
}

struct PlanCtx {
    target: PathBuf,
    target_files: Vec<PathBuf>,
    targets: Vec<Target>,
    existing_names: HashSet<String>,
    planned_names: HashSet<String>,
    warnings: Vec<String>,
    errors: Vec<String>,
    items: Vec<PlannedItem>,
    new_resource: bool,
}

impl PlanCtx {
    fn reserve(&mut self, path: &Path) -> bool {
        let key = path
            .file_name()
            .map(|n| n.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        let ok =
            !self.existing_names.contains(&key) && !path.exists() && self.planned_names.insert(key);
        if !ok {
            self.errors.push(format!(
                "{} existiert im Ziel bereits",
                path.file_name().unwrap_or_default().to_string_lossy()
            ));
        }
        ok
    }

    /// Index of a target collection that can take one more item.
    fn allocate(
        &mut self,
        gender: Gender,
        kind: SlotKind,
        slot: u8,
        max: usize,
        wanted: Option<&str>,
    ) -> Result<usize> {
        let fits = |t: &Target| match kind {
            SlotKind::Component => t.ymt.drawable_count(slot) < max,
            SlotKind::Prop => t.ymt.prop_count(slot) < max && t.ymt.prop_metas.len() < MAX_INDEX,
        };
        if let Some(w) = wanted {
            return match self
                .targets
                .iter()
                .position(|t| t.info.gender == gender && t.info.collection.eq_ignore_ascii_case(w))
            {
                Some(i) if fits(&self.targets[i]) => Ok(i),
                Some(_) => Err(CoreError::Invalid(format!(
                    "Sammlung {w} ist für diesen Slot voll"
                ))),
                None => Err(CoreError::Invalid(format!(
                    "Sammlung {w} gibt es im Ziel nicht"
                ))),
            };
        }
        if let Some(i) = self
            .targets
            .iter()
            .position(|t| t.info.gender == gender && fits(t))
        {
            return Ok(i);
        }
        // overflow: new collection in the same resource
        let base = self
            .targets
            .iter()
            .find(|t| t.info.gender == gender)
            .map(|t| t.info.collection.clone())
            .unwrap_or_else(|| {
                base_collection(
                    gender,
                    &self
                        .target
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy(),
                )
            });
        let taken = |n: &str| {
            self.targets
                .iter()
                .any(|t| t.info.collection.eq_ignore_ascii_case(n))
        };
        let name = if !taken(&base) {
            base
        } else {
            let stem = base
                .trim_end_matches(|c: char| c.is_ascii_digit())
                .trim_end_matches('_')
                .to_string();
            let mut n = 2;
            loop {
                let cand = format!("{base}_{n}");
                let cand2 = format!("{stem}_{n}");
                let pick = if base.ends_with(|c: char| c.is_ascii_digit()) {
                    cand
                } else {
                    cand2
                };
                if !taken(&pick) {
                    break pick;
                }
                n += 1;
            }
        };
        let t = new_target(&self.target, gender, &name)?;
        if Path::new(&t.info.ymt_path).exists() {
            return Err(CoreError::AlreadyExists(t.info.ymt_path.clone()));
        }
        self.targets.push(t);
        Ok(self.targets.len() - 1)
    }
}

fn rename(
    ped: &str,
    coll: &str,
    gender: Gender,
    slot: naming::Slot,
    drawable: usize,
    n: &ClothingName,
    role: AssetRole,
) -> String {
    ClothingName {
        ped: Some(ped.to_string()),
        gender: Some(gender),
        collection: Some(coll.to_string()),
        has_prefix: true,
        slot,
        drawable: drawable as u16,
        role,
        suffix: n.suffix.clone(),
        ext: n.ext,
        canonical: true,
    }
    .canonical_file_name()
}

fn plan_pack(
    sources: &[PathBuf],
    target: &Path,
    selection: Option<&[Selection]>,
    options: &PackOptions,
    new_resource: bool,
    genders: &BTreeMap<String, Gender>,
) -> Result<PlanCtx> {
    for s in sources {
        let (sa, ta) = (
            std::path::absolute(s).unwrap_or(s.clone()),
            std::path::absolute(target).unwrap_or(target.into()),
        );
        if sa.starts_with(&ta) || ta.starts_with(&sa) {
            return Err(CoreError::Invalid(
                "Quelle und Ziel dürfen nicht ineinander liegen".into(),
            ));
        }
    }
    let mut errors = Vec::new();
    let target_files = if target.is_dir() {
        walk_files(target)
    } else {
        Vec::new()
    };
    if new_resource {
        if !target_files.is_empty() {
            return Err(CoreError::Invalid(format!(
                "Der Ordner {} existiert bereits und ist nicht leer",
                target.display()
            )));
        }
    } else if !target.is_dir() {
        return Err(CoreError::Invalid(format!(
            "Zielordner nicht gefunden: {}",
            target.display()
        )));
    }
    let targets = if new_resource {
        Vec::new()
    } else {
        load_targets(target, &target_files, &mut errors)
    };
    if !new_resource && targets.is_empty() && errors.is_empty() {
        errors.push(
            "Im Ziel wurde keine Addon-YMT (mp_m/mp_f_freemode_01_<name>.ymt) gefunden.".into(),
        );
    }
    let existing_names = target_files
        .iter()
        .filter_map(|p| {
            p.file_name()
                .map(|n| n.to_string_lossy().to_ascii_lowercase())
        })
        .collect();
    let mut cx = PlanCtx {
        target: target.to_path_buf(),
        target_files,
        targets,
        existing_names,
        planned_names: HashSet::new(),
        warnings: Vec::new(),
        errors,
        items: Vec::new(),
        new_resource,
    };
    if !cx.errors.is_empty() {
        return Ok(cx);
    }
    let scan = scan_sources(sources, (!new_resource).then_some(target), genders)?;
    cx.warnings.extend(scan.warnings);
    let all_files: Vec<PathBuf> = sources.iter().flat_map(|s| walk_files(s)).collect();
    let meta = source_meta(&all_files);
    let sel: Option<HashMap<&str, &Selection>> =
        selection.map(|s| s.iter().map(|x| (x.key.as_str(), x)).collect());
    if let Some(sel) = &sel {
        for k in sel.keys() {
            if !scan.items.iter().any(|e| e.key == *k) {
                cx.errors.push(format!(
                    "Ausgewähltes Teil {k} ist in der Quelle nicht mehr vorhanden"
                ));
            }
        }
    }
    if scan.items.is_empty() {
        cx.errors
            .push("Im Quellordner wurden keine Kleidungsdateien (.ydd/.ytd) erkannt.".into());
    }

    for e in &scan.items {
        let chosen = match &sel {
            Some(s) => match s.get(e.key.as_str()) {
                Some(x) => Some(*x),
                None => continue,
            },
            None => None,
        };
        let slot = naming::Slot {
            kind: e.kind,
            index: e.slot_index,
        };
        let label = format!(
            "{} {} {}_{:03}",
            e.gender.as_str(),
            e.collection,
            slot.code(),
            e.drawable
        );
        if let Some(p) = &e.problem {
            if chosen.is_some() {
                cx.errors.push(format!("{label}: {p}"));
            } else {
                cx.warnings.push(format!("{label}: {p} – übersprungen"));
            }
            continue;
        }
        if let (Some(d), true, None) = (&e.duplicate_of, options.skip_duplicates, chosen) {
            cx.warnings
                .push(format!("{label}: identisch mit {d} – übersprungen"));
            continue;
        }
        // texture letters to take
        let mut letters: Vec<char> = e.textures.iter().map(|t| t.letter).collect();
        if let Some(c) = chosen.filter(|c| !c.letters.is_empty()) {
            for l in &c.letters {
                if !letters.contains(l) {
                    cx.errors.push(format!("{label}: Textur {l} gibt es nicht"));
                }
            }
            letters.retain(|l| c.letters.contains(l));
        }
        if letters.is_empty() {
            cx.errors.push(format!("{label}: keine Textur ausgewählt"));
            continue;
        }
        let tex_ids: Vec<u8> = letters
            .iter()
            .map(|l| {
                naming::race_id(
                    e.textures
                        .iter()
                        .find(|t| t.letter == *l)
                        .and_then(|t| t.race.as_deref()),
                )
            })
            .collect();
        let ti = match cx.allocate(
            e.gender,
            e.kind,
            e.slot_index,
            options.max_per_collection.clamp(1, MAX_INDEX),
            chosen.and_then(|c| c.collection.as_deref()),
        ) {
            Ok(i) => i,
            Err(err) => {
                cx.errors.push(format!("{label}: {err}"));
                continue;
            }
        };
        let has_physics = !e.physics.is_empty();
        let (prop_mask, owns_cloth) = match e.kind {
            SlotKind::Component => {
                let src = meta
                    .get(&(
                        e.gender,
                        e.collection.clone(),
                        e.slot_index,
                        e.drawable as usize,
                    ))
                    .copied()
                    .or(e.meta);
                let t = &cx.targets[ti];
                let mask = src
                    .map(|s| s.0)
                    .unwrap_or_else(|| guess_mask(&t.ymt, e));
                (mask, src.map(|s| s.1).unwrap_or(false) || has_physics)
            }
            SlotKind::Prop => (0, false),
        };
        let t = &mut cx.targets[ti];
        let added = match e.kind {
            SlotKind::Component => {
                t.ymt
                    .add_drawable(e.slot_index, &tex_ids, prop_mask, owns_cloth)
            }
            SlotKind::Prop => t.ymt.add_prop(e.slot_index, letters.len()),
        };
        let new_index = match added {
            Ok(i) => i,
            Err(err) => {
                cx.errors.push(format!("{label}: {err}"));
                continue;
            }
        };
        t.touched = true;
        t.shop.extend(shopmeta::items_for(
            e.kind,
            e.slot_index,
            new_index,
            0,
            letters.len(),
        ));
        let (ped, coll) = (t.info.ped.clone(), t.info.collection.clone());
        let dir = PathBuf::from(if e.kind == SlotKind::Component {
            &t.info.component_dir
        } else {
            &t.info.prop_dir
        });
        let mut files = Vec::new();
        let mut texture_map = Vec::new();
        let mut src_name = String::new();
        for (p, n) in &e.names {
            let size = std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);
            let (to, role) = match &n.role {
                AssetRole::Drawable { variant } => {
                    src_name = n.canonical_file_name();
                    let v = if e.kind == SlotKind::Component {
                        variant.or(Some('u'))
                    } else {
                        None
                    };
                    (
                        rename(
                            &ped,
                            &coll,
                            e.gender,
                            slot,
                            new_index,
                            n,
                            AssetRole::Drawable { variant: v },
                        ),
                        "drawable",
                    )
                }
                AssetRole::Physics { variant } => (
                    rename(
                        &ped,
                        &coll,
                        e.gender,
                        slot,
                        new_index,
                        n,
                        AssetRole::Physics {
                            variant: variant.or(Some('u')),
                        },
                    ),
                    "physics",
                ),
                AssetRole::Texture { letter, race } => {
                    let Some(pos) = letters.iter().position(|l| l == letter) else {
                        continue;
                    };
                    if let Err(err) = crate::texstudio::check_texture_file(p, slot) {
                        cx.errors.push(format!("{label}: {err}"));
                        continue;
                    }
                    let nl = (b'a' + pos as u8) as char;
                    texture_map.push((*letter, nl));
                    let race = if e.kind == SlotKind::Component {
                        race.clone().or(Some("uni".into()))
                    } else {
                        None
                    };
                    (
                        rename(
                            &ped,
                            &coll,
                            e.gender,
                            slot,
                            new_index,
                            n,
                            AssetRole::Texture { letter: nl, race },
                        ),
                        "texture",
                    )
                }
            };
            let to = dir.join(to);
            cx.reserve(&to);
            files.push(PlannedFile {
                source_hash: crate::txn::hash_file(p).map_err(|e| CoreError::io(p, e))?,
                from: p.display().to_string(),
                to: to.display().to_string(),
                role: role.into(),
                size,
            });
        }
        files.sort_by(|a, b| a.to.cmp(&b.to));
        texture_map.sort();
        if texture_map.iter().any(|(a, b)| a != b) {
            cx.warnings.push(format!(
                "{label}: Texturbuchstaben werden lückenlos ab 'a' neu vergeben"
            ));
        }
        cx.items.push(PlannedItem {
            key: e.key.clone(),
            gender: e.gender,
            kind: e.kind,
            slot_code: slot.code().to_string(),
            slot_index: e.slot_index,
            source_name: src_name,
            source_collection: e.collection.clone(),
            source_drawable: e.drawable,
            target_collection: coll,
            new_drawable: new_index,
            textures: letters.len(),
            tex_ids,
            mode: ItemMode::New,
            first_texture: 0,
            texture_map,
            prop_mask,
            owns_cloth,
            files,
        });
    }
    if !options.shop_meta && cx.targets.iter().any(|t| t.touched && !t.info.is_new) {
        cx.warnings.push("Shop-Meta-Einträge werden nicht ergänzt (Einstellung). Für die Anzeige im Spiel ist das nicht nötig.".into());
    }
    Ok(cx)
}

fn plan_textures(
    target: &Path,
    gender: Gender,
    kind: SlotKind,
    slot_index: u8,
    drawable: usize,
    files: &[PathBuf],
) -> Result<PlanCtx> {
    if !target.is_dir() {
        return Err(CoreError::Invalid(format!(
            "Zielordner nicht gefunden: {}",
            target.display()
        )));
    }
    let slot = naming::Slot {
        kind,
        index: slot_index,
    };
    if (kind == SlotKind::Component && slot_index as usize >= naming::COMPONENT_CODES.len())
        || (kind == SlotKind::Prop && slot_index as usize >= naming::PROP_CODES.len())
    {
        return Err(CoreError::Invalid(format!("Unbekannter Slot {slot_index}")));
    }
    let label = format!("{} {}_{:03}", gender.as_str(), slot.code(), drawable);
    let mut errors = Vec::new();
    let target_files = walk_files(target);
    let targets = load_targets(target, &target_files, &mut errors);
    let existing_names = target_files
        .iter()
        .filter_map(|p| {
            p.file_name()
                .map(|n| n.to_string_lossy().to_ascii_lowercase())
        })
        .collect();
    let mut cx = PlanCtx {
        target: target.to_path_buf(),
        target_files,
        targets,
        existing_names,
        planned_names: HashSet::new(),
        warnings: Vec::new(),
        errors,
        items: Vec::new(),
        new_resource: false,
    };
    let mut sources: Vec<PathBuf> = Vec::new();
    for p in files {
        if !p
            .extension()
            .map(|e| e.eq_ignore_ascii_case("ytd"))
            .unwrap_or(false)
        {
            cx.errors.push(format!("{}: keine .ytd-Datei", p.display()));
            continue;
        }
        if let Err(e) = crate::texstudio::check_texture_file(p, slot) {
            cx.errors.push(e.to_string());
            continue;
        }
        if p.starts_with(target) {
            cx.errors
                .push(format!("{}: liegt bereits im Ziel-Pack", p.display()));
            continue;
        }
        sources.push(p.clone());
    }
    if files.is_empty() {
        cx.errors.push("Keine Texturdateien ausgewählt.".into());
    }
    if cx
        .targets
        .iter()
        .filter(|t| t.info.gender == gender)
        .count()
        > 1
    {
        cx.errors.push(format!("{label}: mehrere Kollektionen. Bitte die konkrete YMT in der Variantenverwaltung auswählen."));
        return Ok(cx);
    }
    let Some(ti) = cx.targets.iter().position(|t| t.info.gender == gender) else {
        cx.errors.push(format!(
            "{label}: Ziel hat keine YMT für {}",
            gender.as_str()
        ));
        return Ok(cx);
    };
    let t = &cx.targets[ti];
    let existing = match kind {
        SlotKind::Component => t
            .ymt
            .drawable(slot_index, drawable)
            .map(|d| d.textures.len()),
        SlotKind::Prop => t.ymt.prop_texture_count(slot_index, drawable),
    };
    let Some(first) = existing else {
        cx.errors.push(format!(
            "{label}: existiert in der YMT von {} nicht",
            t.info.collection
        ));
        return Ok(cx);
    };
    let coll = t.info.collection.to_ascii_lowercase();
    let on_disk: Vec<PathBuf> = cx
        .target_files
        .iter()
        .filter(|p| {
            let Some(n) = p
                .file_name()
                .and_then(|n| n.to_str())
                .and_then(|n| naming::parse_file_name(n, None).ok())
            else {
                return false;
            };
            n.gender == Some(gender)
                && n.collection
                    .as_deref()
                    .map(|c| c.eq_ignore_ascii_case(&coll))
                    == Some(true)
                && n.slot == slot
                && n.drawable as usize == drawable
                && matches!(n.role, AssetRole::Texture { .. })
        })
        .cloned()
        .collect();
    let mut existing_letters: Vec<_> = on_disk
        .iter()
        .filter_map(|p| {
            match naming::parse_file_name(p.file_name()?.to_str()?, None)
                .ok()?
                .role
            {
                AssetRole::Texture { letter, .. } => Some(letter),
                _ => None,
            }
        })
        .collect();
    existing_letters.sort_unstable();
    if on_disk.len() != first
        || existing_letters
            .iter()
            .enumerate()
            .any(|(i, &l)| l as usize != 'a' as usize + i)
    {
        cx.errors.push(format!(
            "{label}: YMT kennt {first} Texturen, auf der Platte liegen {} Dateien",
            on_disk.len()
        ));
    }
    let dir = on_disk
        .first()
        .and_then(|p| p.parent())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| {
            PathBuf::from(if kind == SlotKind::Component {
                &t.info.component_dir
            } else {
                &t.info.prop_dir
            })
        });
    let race_id = match kind {
        SlotKind::Component => t
            .ymt
            .drawable(slot_index, drawable)
            .and_then(|d| d.textures.last())
            .map(|x| x[0])
            .unwrap_or(0),
        SlotKind::Prop => 0,
    };
    let race = (kind == SlotKind::Component).then(|| {
        naming::TEXTURE_RACES
            .get(race_id as usize)
            .unwrap_or(&"uni")
            .to_string()
    });
    let n = sources.len();
    if first + n > naming::MAX_TEXTURES_PER_DRAWABLE {
        cx.errors.push(format!(
            "{label}: {first} + {n} Texturen – maximal 26 (a–z) möglich"
        ));
        return Ok(cx);
    }
    if n == 0 {
        return Ok(cx);
    }
    let (ped, tcoll) = (t.info.ped.clone(), t.info.collection.clone());
    let mut planned = Vec::new();
    for (k, src) in sources.iter().enumerate() {
        let letter = (b'a' + (first + k) as u8) as char;
        let name = ClothingName {
            ped: Some(ped.clone()),
            gender: Some(gender),
            collection: Some(tcoll.clone()),
            has_prefix: true,
            slot,
            drawable: drawable as u16,
            role: AssetRole::Texture {
                letter,
                race: race.clone(),
            },
            suffix: None,
            ext: naming::AssetExt::Ytd,
            canonical: true,
        }
        .canonical_file_name();
        let to = dir.join(&name);
        cx.reserve(&to);
        let size = std::fs::metadata(src).map(|m| m.len()).unwrap_or(0);
        planned.push(PlannedFile {
            source_hash: crate::txn::hash_file(src).map_err(|e| CoreError::io(src, e))?,
            from: src.display().to_string(),
            to: to.display().to_string(),
            role: "texture".into(),
            size,
        });
    }
    let tex_ids = vec![race_id; n];
    let t = &mut cx.targets[ti];
    let r = match kind {
        SlotKind::Component => t.ymt.add_textures(slot_index, drawable, &tex_ids),
        SlotKind::Prop => t.ymt.add_prop_textures(slot_index, drawable, n),
    };
    if let Err(e) = r {
        cx.errors.push(format!("{label}: {e}"));
        return Ok(cx);
    }
    t.touched = true;
    t.shop
        .extend(shopmeta::items_for(kind, slot_index, drawable, first, n));
    cx.items.push(PlannedItem {
        key: String::new(),
        gender,
        kind,
        slot_code: slot.code().to_string(),
        slot_index,
        source_name: label.clone(),
        source_collection: String::new(),
        source_drawable: drawable as u16,
        target_collection: tcoll,
        new_drawable: drawable,
        textures: n,
        tex_ids,
        mode: ItemMode::AddTextures,
        first_texture: first,
        texture_map: (0..n)
            .map(|k| ((b'a' + k as u8) as char, (b'a' + (first + k) as u8) as char))
            .collect(),
        prop_mask: 0,
        owns_cloth: false,
        files: planned,
    });
    Ok(cx)
}

/// Turn the simulated state into a plan + the bytes of every file to create/modify.
fn finish(
    mut cx: PlanCtx,
    request: MergeRequest,
    source: String,
    shop_meta: bool,
) -> Result<(MergePlan, Materialized)> {
    let mut writes = Vec::new();
    let mut data = Vec::new();
    let mut new_shop_files = Vec::new();
    let mut new_collections = Vec::new();
    if cx.errors.is_empty() && !cx.items.is_empty() {
        let targets = std::mem::take(&mut cx.targets);
        for t in targets.iter().filter(|t| t.touched) {
            let bytes = t
                .ymt
                .to_bytes()
                .map_err(|e| CoreError::Invalid(e.to_string()))?;
            // Self-check: the written YMT must parse again.
            PedVariationInfo::parse(&bytes).map_err(|e| {
                CoreError::Invalid(format!("Selbsttest der YMT fehlgeschlagen: {e}"))
            })?;
            let ymt_path = PathBuf::from(&t.info.ymt_path);
            if t.info.is_new {
                if !cx.reserve(&ymt_path) {
                    continue;
                }
                new_collections.push(t.info.collection.clone());
            }
            writes.push(PlannedWrite {
                path: t.info.ymt_path.clone(),
                action: if t.info.is_new { "create" } else { "modify" }.into(),
                kind: "ymt".into(),
            });
            data.push(bytes);

            // shop meta
            if t.info.is_new {
                let name = shopmeta::file_name(t.info.gender, &t.info.collection);
                let path = cx.target.join(&name);
                cx.reserve(&path);
                writes.push(PlannedWrite {
                    path: path.display().to_string(),
                    action: "create".into(),
                    kind: "shopMeta".into(),
                });
                data.push(
                    shopmeta::generate(t.info.gender, &t.info.collection, &t.shop).into_bytes(),
                );
                new_shop_files.push(name);
            } else if shop_meta {
                match find_shop_meta(&cx.target, &cx.target_files, &t.info.collection) {
                    Some((p, text)) => match shopmeta::append(&text, t.info.gender, &t.info.collection, &t.shop) {
                        Ok(new) => {
                            writes.push(PlannedWrite { path: p.display().to_string(), action: "modify".into(), kind: "shopMeta".into() });
                            data.push(new.into_bytes());
                        }
                        Err(e) => cx.warnings.push(format!("{}: Shop-Meta nicht ergänzt ({e})", p.display())),
                    },
                    None => cx.warnings.push(format!(
                        "Keine Shop-Meta für {} gefunden – Einträge nicht ergänzt. Die Teile sind trotzdem über ihre Nummer nutzbar.",
                        t.info.collection
                    )),
                }
            }
        }
        cx.targets = targets;
        // fxmanifest
        if !new_shop_files.is_empty() {
            if cx.new_resource {
                let p = cx.target.join("fxmanifest.lua");
                writes.push(PlannedWrite {
                    path: p.display().to_string(),
                    action: "create".into(),
                    kind: "manifest".into(),
                });
                data.push(new_manifest(&new_shop_files).into_bytes());
            } else {
                match manifest_path(&cx.target) {
                    Some(p) => {
                        let text = std::fs::read_to_string(&p).map_err(|e| CoreError::io(&p, e))?;
                        writes.push(PlannedWrite { path: p.display().to_string(), action: "modify".into(), kind: "manifest".into() });
                        data.push(append_manifest(&text, &new_shop_files).into_bytes());
                    }
                    None => cx.errors.push("Kein fxmanifest.lua / __resource.lua im Ziel – neue Sammlungen können nicht eingetragen werden.".into()),
                }
            }
            if !cx.new_resource {
                cx.warnings.push(format!(
                    "Neue Sammlung(en) {}: Das Pack hat für diese Teile keine passende Sammlung mit freiem Platz. Bestehende Nummern bleiben unverändert; die neuen Teile beginnen in der neuen Sammlung bei 000.",
                    new_collections.join(", ")
                ));
            }
        }
    }
    let mut summary = PlanSummary {
        models: cx.items.iter().filter(|i| i.mode == ItemMode::New).count(),
        textures: cx.items.iter().map(|i| i.textures).sum(),
        files_copied: cx.items.iter().map(|i| i.files.len()).sum(),
        files_created: writes.iter().filter(|w| w.action == "create").count(),
        files_modified: writes.iter().filter(|w| w.action == "modify").count(),
        new_collections,
        new_resource: cx.new_resource,
        ..Default::default()
    };
    summary.added_bytes = cx
        .items
        .iter()
        .flat_map(|i| i.files.iter().map(|f| f.size))
        .sum::<u64>()
        + writes
            .iter()
            .zip(&data)
            .map(|(w, d)| {
                let old = if w.action == "modify" {
                    std::fs::metadata(&w.path).map(|m| m.len()).unwrap_or(0)
                } else {
                    0
                };
                (d.len() as u64).saturating_sub(old)
            })
            .sum::<u64>();
    summary.duplicates = cx
        .warnings
        .iter()
        .filter(|w| w.contains("identisch mit"))
        .count();
    if summary.new_resource && cx.items.is_empty() && cx.errors.is_empty() {
        cx.errors.push("Nichts ausgewählt.".into());
    }
    let plan = MergePlan {
        request,
        source,
        target: cx.target.display().to_string(),
        targets: cx.targets.iter().map(|t| t.info.clone()).collect(),
        items: cx.items,
        writes,
        summary,
        warnings: cx.warnings,
        errors: cx.errors,
    };
    Ok((plan, Materialized { data }))
}

fn plan_internal(req: &MergeRequest, target: &Path) -> Result<(MergePlan, Materialized)> {
    match req {
        MergeRequest::Pack {
            sources,
            selection,
            options,
            new_resource,
            genders,
        } => {
            if sources.is_empty() {
                return Err(CoreError::Invalid("Kein Quellordner gewählt".into()));
            }
            let src: Vec<PathBuf> = sources.iter().map(PathBuf::from).collect();
            for s in &src {
                if !s.is_dir() {
                    return Err(CoreError::Invalid(format!(
                        "Quellordner nicht gefunden: {}",
                        s.display()
                    )));
                }
            }
            let cx = plan_pack(&src, target, selection.as_deref(), options, *new_resource, genders)?;
            finish(cx, req.clone(), sources.join("; "), options.shop_meta)
        }
        MergeRequest::Textures {
            gender,
            kind,
            slot_index,
            drawable,
            files,
        } => {
            let f: Vec<PathBuf> = files.iter().map(PathBuf::from).collect();
            let cx = plan_textures(target, *gender, *kind, *slot_index, *drawable, &f)?;
            let source = f
                .first()
                .and_then(|p| p.parent())
                .map(|p| p.display().to_string())
                .unwrap_or_default();
            finish(cx, req.clone(), source, true)
        }
    }
}

/// Re-create a plan from its request (dry run).
pub fn plan_request(req: &MergeRequest, target: &Path) -> Result<MergePlan> {
    plan_internal(req, target).map(|(p, _)| p)
}

/// Plan: append every clothing item of `source` to `target` (defaults).
pub fn plan_merge(source: &Path, target: &Path) -> Result<MergePlan> {
    plan_request(
        &MergeRequest::Pack {
            sources: vec![source.display().to_string()],
            selection: None,
            options: PackOptions::default(),
            new_resource: false,
            genders: BTreeMap::new(),
        },
        target,
    )
}

/// Plan: append texture files (.ytd) as new variations of an existing drawable / prop.
pub fn plan_add_textures(
    target: &Path,
    gender: Gender,
    kind: SlotKind,
    slot_index: u8,
    drawable: usize,
    files: &[PathBuf],
) -> Result<MergePlan> {
    plan_request(
        &MergeRequest::Textures {
            gender,
            kind,
            slot_index,
            drawable,
            files: files.iter().map(|p| p.display().to_string()).collect(),
        },
        target,
    )
}

/// Collections (YMTs) of a target pack, for choosing an item to extend.
pub fn pack_info(target: &Path) -> Result<(Vec<TargetCollection>, Vec<String>)> {
    if !target.is_dir() {
        return Err(CoreError::Invalid(format!(
            "Zielordner nicht gefunden: {}",
            target.display()
        )));
    }
    let mut errors = Vec::new();
    let files = walk_files(target);
    let t = load_targets(target, &files, &mut errors);
    Ok((t.into_iter().map(|t| t.info).collect(), errors))
}

/// ID mapping of a plan (collection-local indices).
pub fn id_mapping(plan: &MergePlan) -> Vec<IdMappingRow> {
    let resource = Path::new(&plan.target)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    plan.items
        .iter()
        .flat_map(|it| {
            let resource = resource.clone();
            it.texture_map.iter().map(move |(from, to)| IdMappingRow {
                gender: it.gender,
                kind: it.kind,
                slot: it.slot_code.clone(),
                source_collection: it.source_collection.clone(),
                source_drawable: it.source_drawable,
                source_texture: *from,
                target_resource: resource.clone(),
                target_collection: it.target_collection.clone(),
                target_drawable: it.new_drawable,
                target_texture: *to,
            })
        })
        .collect()
}

pub fn id_mapping_csv(rows: &[IdMappingRow]) -> String {
    let mut s = String::from("gender;kind;slot;source_collection;source_drawable;source_texture;target_resource;target_collection;target_drawable;target_texture\n");
    for r in rows {
        s.push_str(&format!(
            "{};{};{};{};{};{};{};{};{};{}\n",
            r.gender.as_str(),
            if r.kind == SlotKind::Component {
                "component"
            } else {
                "prop"
            },
            r.slot,
            r.source_collection,
            r.source_drawable,
            r.source_texture,
            r.target_resource,
            r.target_collection,
            r.target_drawable,
            r.target_texture
        ));
    }
    s
}

/// Write the ID mapping of a plan as JSON or CSV (by extension).
pub fn export_mapping(plan: &MergePlan, path: &Path) -> Result<usize> {
    let rows = id_mapping(plan);
    let csv = path
        .extension()
        .map(|e| e.eq_ignore_ascii_case("csv"))
        .unwrap_or(false);
    let data = if csv {
        id_mapping_csv(&rows).into_bytes()
    } else {
        serde_json::to_vec_pretty(&rows)?
    };
    fsutil::write_atomic(path, &data)?;
    Ok(rows.len())
}

// ---------------------------------------------------------------- execution

fn copy_new(from: &Path, to: &Path, expected: &str) -> Result<()> {
    if to.exists() {
        return Err(CoreError::AlreadyExists(to.display().to_string()));
    }
    let dir = to
        .parent()
        .ok_or_else(|| CoreError::Invalid("no parent".into()))?;
    std::fs::create_dir_all(dir).map_err(|e| CoreError::io(dir, e))?;
    let tmp = fsutil::staging_dir(to).unwrap_or(dir).join(format!(".{}.merge.tmp", uuid::Uuid::new_v4().simple()));
    std::fs::copy(from, &tmp).map_err(|e| CoreError::io(from, e))?;
    if crate::txn::hash_file(&tmp).ok().as_deref() != Some(expected) {
        let _ = std::fs::remove_file(&tmp);
        return Err(CoreError::Invalid(format!(
            "Kopie weicht von Vorschau ab: {}",
            from.display()
        )));
    }
    if to.exists() {
        let _ = std::fs::remove_file(&tmp);
        return Err(CoreError::AlreadyExists(to.display().to_string()));
    }
    std::fs::rename(&tmp, to).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        CoreError::io(to, e)
    })
}

fn create_new(to: &Path, data: &[u8]) -> Result<()> {
    if to.exists() {
        return Err(CoreError::AlreadyExists(to.display().to_string()));
    }
    fsutil::write_atomic(to, data)
}

/// Directories that do not exist yet among the parents of `paths` (up to `root`'s parent).
fn missing_dirs(root: &Path, paths: impl Iterator<Item = PathBuf>) -> Vec<String> {
    let mut set = std::collections::BTreeSet::new();
    let stop = root.parent().map(Path::to_path_buf);
    for p in paths {
        let mut d = p.parent().map(Path::to_path_buf);
        while let Some(dir) = d {
            if Some(&dir) == stop.as_ref() || dir.exists() {
                break;
            }
            set.insert(dir.display().to_string());
            d = dir.parent().map(Path::to_path_buf);
        }
    }
    set.into_iter().collect()
}

fn remove_empty_dirs(dirs: &[String]) {
    // deepest first
    let mut v: Vec<&String> = dirs.iter().collect();
    v.sort_by_key(|d| std::cmp::Reverse(d.len()));
    for d in v {
        let _ = std::fs::remove_dir(d);
    }
}

/// Execute a plan created by [`plan_request`]. `backup_root` receives a folder
/// with the original files, the ID mapping and an undo manifest.
pub fn execute_merge(plan: &MergePlan, backup_root: &Path, ctx: &JobCtx) -> Result<MergeResult> {
    if !plan.errors.is_empty() {
        return Err(CoreError::Invalid(
            "Der Plan enthält Fehler und kann nicht ausgeführt werden".into(),
        ));
    }
    if plan.items.is_empty() {
        return Err(CoreError::Invalid("Nichts zu übernehmen".into()));
    }
    // Same planning logic as the preview; the result must be identical.
    let (fresh, mat) = plan_internal(&plan.request, Path::new(&plan.target))?;
    let same = fresh.errors.is_empty()
        && serde_json::to_value(&fresh.targets).ok() == serde_json::to_value(&plan.targets).ok()
        && serde_json::to_value(&fresh.items).ok() == serde_json::to_value(&plan.items).ok()
        && fresh.writes == plan.writes;
    if !same {
        return Err(CoreError::Invalid(
            "Ziel oder Quelle hat sich seit der Vorschau geändert. Bitte Vorschau neu erstellen."
                .into(),
        ));
    }
    let target = Path::new(&plan.target);

    // Backup folder + manifest before touching anything
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S").to_string();
    let tname = target
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let bdir = fsutil::unique_dir(
        backup_root,
        &format!("{stamp}_{}", fsutil::sanitize_file_name(&tname)),
    );
    std::fs::create_dir_all(&bdir).map_err(|e| CoreError::io(&bdir, e))?;
    let copies: Vec<&PlannedFile> = plan.items.iter().flat_map(|i| i.files.iter()).collect();
    let creates: Vec<(usize, &PlannedWrite)> = plan
        .writes
        .iter()
        .enumerate()
        .filter(|(_, w)| w.action == "create")
        .collect();
    let mut modifies: Vec<(usize, &PlannedWrite)> = plan
        .writes
        .iter()
        .enumerate()
        .filter(|(_, w)| w.action == "modify")
        .collect();
    modifies.sort_by_key(|(_, w)| crate::txn::rank(&w.path));
    let all_new = copies
        .iter()
        .map(|f| PathBuf::from(&f.to))
        .chain(creates.iter().map(|(_, w)| PathBuf::from(&w.path)));
    let mut manifest = BackupManifest {
        created_at: chrono::Utc::now().to_rfc3339(),
        target: plan.target.clone(),
        created_files: copies
            .iter()
            .map(|f| f.to.clone())
            .chain(creates.iter().map(|(_, w)| w.path.clone()))
            .collect(),
        created_hashes: copies
            .iter()
            .map(|f| f.source_hash.clone())
            .chain(creates.iter().map(|(i, _)| hash(&mat.data[*i])))
            .collect(),
        modified: Vec::new(),
        created_dirs: missing_dirs(target, all_new),
        undone_at: None,
        ymts: Vec::new(),
        ymt_hashes_before: Vec::new(),
        ymt_hashes_after: Vec::new(),
    };
    for (n, (i, w)) in modifies.iter().enumerate() {
        let p = Path::new(&w.path);
        let orig = std::fs::read(p).map_err(|e| CoreError::io(p, e))?;
        let bname = format!(
            "{n}_{}",
            p.file_name().unwrap_or_default().to_string_lossy()
        );
        fsutil::write_atomic(&bdir.join(&bname), &orig)?;
        manifest.modified.push(ModifiedFile {
            path: w.path.clone(),
            backup: bname,
            before: hash(&orig),
            after: hash(&mat.data[*i]),
        });
    }
    let mpath = bdir.join("merge.json");
    fsutil::write_json_atomic(&mpath, &manifest)?;
    let rows = id_mapping(plan);
    fsutil::write_json_atomic(&bdir.join("id-mapping.json"), &rows)?;
    fsutil::write_atomic(
        &bdir.join("id-mapping.csv"),
        id_mapping_csv(&rows).as_bytes(),
    )?;

    let rollback = |created: &[String], updated: usize| {
        // Keep the journal and all backups if another process changed a file
        // or an original could not be restored.
        for m in manifest.modified.iter().take(updated).rev() {
            let path = Path::new(&m.path);
            let Ok(data) = std::fs::read(bdir.join(&m.backup)) else {
                return;
            };
            if hash(&data) != m.before
                || blake3_file(path).as_ref() != Some(&m.after)
                || fsutil::write_atomic(path, &data).is_err()
            {
                return;
            }
        }
        for (i, f) in created.iter().enumerate().rev() {
            if blake3_file(Path::new(f)).as_ref() != manifest.created_hashes.get(i)
                || std::fs::remove_file(f).is_err()
            {
                return;
            }
        }
        remove_empty_dirs(&manifest.created_dirs);
        let _ = std::fs::remove_dir_all(&bdir);
    };

    // 1. copy clothing files, 2. create new files
    let total = (copies.len() + plan.writes.len()) as u64;
    let mut done = 0u64;
    let mut created: Vec<String> = Vec::new();
    for f in &copies {
        if let Err(e) = ctx
            .check()
            .and_then(|_| copy_new(Path::new(&f.from), Path::new(&f.to), &f.source_hash))
        {
            rollback(&created, 0);
            return Err(e);
        }
        created.push(f.to.clone());
        done += 1;
        ctx.progress("copy", done, total);
    }
    for (i, w) in &creates {
        if let Err(e) = ctx
            .check()
            .and_then(|_| create_new(Path::new(&w.path), &mat.data[*i]))
        {
            rollback(&created, 0);
            return Err(e);
        }
        created.push(w.path.clone());
        done += 1;
        ctx.progress("write", done, total);
    }
    // 3. modify existing files last (atomic each)
    for (updated, (i, w)) in modifies.iter().enumerate() {
        let path = Path::new(&w.path);
        let write = ctx.check().and_then(|_| {
            if blake3_file(path).as_ref() != Some(&manifest.modified[updated].before) {
                return Err(CoreError::Invalid(format!(
                    "Datei während der Übernahme verändert: {}",
                    w.path
                )));
            }
            fsutil::write_atomic(path, &mat.data[*i])
        });
        if let Err(e) = write {
            rollback(&created, updated);
            return Err(e);
        }
        done += 1;
        ctx.progress("write", done, total);
    }
    tracing::info!(target = %plan.target, files = created.len(), "merge completed");
    Ok(MergeResult {
        backup_dir: bdir.display().to_string(),
        files_written: created.len(),
        ymts_updated: plan
            .writes
            .iter()
            .filter(|w| w.kind == "ymt")
            .map(|w| w.path.clone())
            .collect(),
        items: plan.items.len(),
    })
}

/// Result of [`undo_merge`].
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UndoResult {
    pub removed: usize,
    /// Created files that were changed afterwards and therefore kept.
    pub kept_modified: Vec<String>,
}

/// Revert a merge using its backup folder. Also works for a merge that was
/// interrupted (crash, power loss) after it started copying.
pub fn undo_merge(backup_dir: &Path) -> Result<UndoResult> {
    let mpath = backup_dir.join("merge.json");
    let mut manifest: BackupManifest = fsutil::read_json(&mpath)?;
    manifest.normalize();
    if manifest.undone_at.is_some() {
        return Err(CoreError::Invalid(
            "Diese Zusammenführung wurde bereits rückgängig gemacht.".into(),
        ));
    }
    // Refuse if a modified file was changed after this merge (e.g. by a newer
    // merge): restoring it would silently drop those later changes. A file
    // still in its original state (merge interrupted before writing it) is fine.
    for m in &manifest.modified {
        let now = blake3_file(Path::new(&m.path)).unwrap_or_default();
        if now != m.after && now != m.before {
            return Err(CoreError::Invalid(format!(
                "{} wurde nach dieser Zusammenführung verändert. Bitte zuerst die neueren Zusammenführungen rückgängig machen.",
                Path::new(&m.path).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
            )));
        }
    }
    for m in &manifest.modified {
        let b = backup_dir.join(&m.backup);
        if blake3_file(&b).as_ref() != Some(&m.before) {
            return Err(CoreError::Invalid(format!(
                "Ungültige Sicherung: {}",
                b.display()
            )));
        }
    }
    let mut removed = 0;
    let mut kept_modified = Vec::new();
    for (i, f) in manifest.created_files.iter().enumerate().rev() {
        let p = Path::new(f);
        if !p.exists() {
            continue;
        }
        // Only delete what this merge wrote. Without a recorded hash (copy was
        // interrupted) the file can only stem from this merge, because merges never overwrite.
        if let Some(h) = manifest.created_hashes.get(i).filter(|h| !h.is_empty()) {
            if blake3_file(p).as_ref() != Some(h) {
                kept_modified.push(f.clone());
                continue;
            }
        }
        if std::fs::remove_file(p).is_ok() {
            removed += 1;
        }
    }
    for m in &manifest.modified {
        let data = std::fs::read(backup_dir.join(&m.backup))
            .map_err(|e| CoreError::io(backup_dir.join(&m.backup), e))?;
        fsutil::write_atomic(Path::new(&m.path), &data)?;
    }
    remove_empty_dirs(&manifest.created_dirs);
    manifest.undone_at = Some(chrono::Utc::now().to_rfc3339());
    fsutil::write_json_atomic(&mpath, &manifest)?;
    Ok(UndoResult {
        removed,
        kept_modified,
    })
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MergeHistoryEntry {
    pub backup_dir: String,
    pub created_at: String,
    pub target: String,
    pub files: usize,
    pub has_mapping: bool,
}

pub fn merge_history(backup_root: &Path) -> Vec<MergeHistoryEntry> {
    let mut v: Vec<MergeHistoryEntry> = std::fs::read_dir(backup_root)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter_map(|e| {
            let m: BackupManifest = fsutil::read_json(&e.path().join("merge.json")).ok()?;
            if m.undone_at.is_some() {
                return None;
            }
            Some(MergeHistoryEntry {
                backup_dir: e.path().display().to_string(),
                created_at: m.created_at,
                target: m.target,
                files: m.created_files.len(),
                has_mapping: e.path().join("id-mapping.json").exists(),
            })
        })
        .collect();
    v.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    v
}
