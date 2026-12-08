//! Merge clothing from a source pack into an existing addon pack.
//!
//! 1. [`plan_merge`] reads both packs (nothing is written) and computes the new
//!    drawable / prop numbers by simulating the YMT changes. The plan lists
//!    every file copy (old → new name), warnings and blocking problems.
//! 2. [`execute_merge`] re-checks that the target did not change since the
//!    plan was made, backs up the target YMTs, copies the files under their
//!    new names (never overwriting) and writes the updated YMTs atomically.
//!    On any error everything done so far is rolled back.
//! 3. [`undo_merge`] removes the copied files and restores the YMTs from the backup.
//!
//! The source pack is never modified.

use crate::error::{CoreError, Result};
use crate::fsutil;
use crate::jobs::JobCtx;
use gta_formats::naming::{self, AssetRole, ClothingName, Gender, SlotKind};
use gta_formats::ymt::{self, PedVariationInfo};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TargetCollection {
    pub gender: Gender,
    pub ped: String,
    pub collection: String,
    pub ymt_path: String,
    pub ymt_hash: String,
    pub component_dir: String,
    pub prop_dir: String,
    /// (component id, drawables, textures) before the merge
    pub components: Vec<(u8, usize, usize)>,
    /// (anchor id, props) before the merge
    pub anchors: Vec<(u32, usize)>,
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

/// The input a plan was made from; used to re-check the plan before execution.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum MergeRequest {
    /// Append every clothing item of a source folder.
    #[serde(rename_all = "camelCase")]
    Pack { source: String },
    /// Append texture files (.ytd) to one existing drawable / prop.
    #[serde(rename_all = "camelCase")]
    Textures { gender: Gender, kind: SlotKind, slot_index: u8, drawable: usize, files: Vec<String> },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlannedFile {
    pub from: String,
    pub to: String,
    pub role: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlannedItem {
    pub gender: Gender,
    pub kind: SlotKind,
    pub slot_code: String,
    pub slot_index: u8,
    pub source_name: String,
    pub source_drawable: u16,
    pub new_drawable: usize,
    /// Number of new texture variations.
    pub textures: usize,
    /// Race id per new texture (components only; `CPVTextureData.texId`).
    pub tex_ids: Vec<u8>,
    pub mode: ItemMode,
    /// Index of the first new texture (0 for new items).
    pub first_texture: usize,
    pub prop_mask: u8,
    pub owns_cloth: bool,
    pub files: Vec<PlannedFile>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MergePlan {
    pub request: MergeRequest,
    pub source: String,
    pub target: String,
    pub targets: Vec<TargetCollection>,
    pub items: Vec<PlannedItem>,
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

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BackupManifest {
    created_at: String,
    target: String,
    /// (original path, backup file name)
    ymts: Vec<(String, String)>,
    /// Files this merge creates. Written *before* copying starts, so an
    /// interrupted merge can still be undone.
    created_files: Vec<String>,
    /// blake3 of each created file after copying (same order; empty = not copied yet).
    #[serde(default)]
    created_hashes: Vec<String>,
    /// blake3 of each YMT before / right after the merge (same order as `ymts`).
    #[serde(default)]
    ymt_hashes_before: Vec<String>,
    #[serde(default)]
    ymt_hashes_after: Vec<String>,
    /// Set when the merge was undone.
    #[serde(default)]
    undone_at: Option<String>,
}

fn blake3_file(p: &Path) -> Option<String> {
    std::fs::read(p).ok().map(|b| blake3::hash(&b).to_hex().to_string())
}

fn parse_ymt_name(file_name: &str) -> Option<(Gender, String, String)> {
    let stem = file_name.to_ascii_lowercase();
    let stem = stem.strip_suffix(".ymt")?;
    for g in [Gender::Male, Gender::Female] {
        if let Some(c) = stem.strip_prefix(g.freemode_ped()).and_then(|r| r.strip_prefix('_')) {
            if !c.is_empty() && !c.starts_with("p_") {
                return Some((g, g.freemode_ped().to_string(), c.to_string()));
            }
        }
    }
    None
}

fn walk_files(root: &Path) -> Vec<PathBuf> {
    walkdir::WalkDir::new(root)
        .follow_links(false)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file())
        .map(|e| e.into_path())
        .collect()
}

fn most_common_dir<'a>(paths: impl Iterator<Item = &'a PathBuf>) -> Option<PathBuf> {
    let mut counts: HashMap<PathBuf, usize> = HashMap::new();
    for p in paths {
        if let Some(d) = p.parent() {
            *counts.entry(d.to_path_buf()).or_default() += 1;
        }
    }
    counts.into_iter().max_by_key(|(_, n)| *n).map(|(d, _)| d)
}

struct Target {
    info: TargetCollection,
    ymt: PedVariationInfo,
}

fn load_targets(target: &Path, files: &[PathBuf], errors: &mut Vec<String>) -> Vec<Target> {
    let mut out = Vec::new();
    for p in files {
        let Some(name) = p.file_name().and_then(|n| n.to_str()) else { continue };
        let Some((gender, ped, coll)) = parse_ymt_name(name) else { continue };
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
                errors.push(format!(
                    "{name}: YMT kann nicht bearbeitet werden ({e}). Unterstützt werden binäre YMTs (RSC7)."
                ));
                continue;
            }
        };
        let comp_prefix = format!("{ped}_{coll}^");
        let prop_prefix = format!("{ped}_p_{coll}^");
        let starts = |p: &PathBuf, pre: &str| {
            p.file_name().and_then(|n| n.to_str()).map(|n| n.to_ascii_lowercase().starts_with(pre)).unwrap_or(false)
        };
        let ymt_dir = p.parent().unwrap_or(target).to_path_buf();
        let component_dir = most_common_dir(files.iter().filter(|f| starts(f, &comp_prefix))).unwrap_or_else(|| ymt_dir.clone());
        let prop_dir = most_common_dir(files.iter().filter(|f| starts(f, &prop_prefix))).unwrap_or_else(|| {
            let sibling = component_dir.parent().map(|d| d.join(format!("{ped}_p_{coll}")));
            match sibling {
                Some(s) if s.is_dir() => s,
                _ => component_dir.clone(),
            }
        });
        out.push(Target {
            info: TargetCollection {
                gender,
                ped,
                collection: coll,
                ymt_path: p.display().to_string(),
                ymt_hash: blake3::hash(&bytes).to_hex().to_string(),
                component_dir: component_dir.display().to_string(),
                prop_dir: prop_dir.display().to_string(),
                components: ymt.summary().components,
                anchors: ymt.summary().anchors,
            },
            ymt,
        });
    }
    out
}

/// Drawable metadata from the source pack's YMT(s): (gender, component, index) -> (propMask, ownsCloth).
fn source_meta(files: &[PathBuf]) -> HashMap<(Gender, u8, usize), (u8, bool)> {
    let mut map = HashMap::new();
    for p in files {
        let Some(name) = p.file_name().and_then(|n| n.to_str()) else { continue };
        let Some((gender, _, _)) = parse_ymt_name(name) else { continue };
        let Ok(bytes) = std::fs::read(p) else { continue };
        if let Ok(y) = PedVariationInfo::parse(&bytes) {
            for (cid, n, _) in y.summary().components {
                for i in 0..n {
                    if let Some(d) = y.drawable(cid, i) {
                        map.insert((gender, cid, i), (d.prop_mask(), d.owns_cloth()));
                    }
                }
            }
        } else if let Some(list) = std::str::from_utf8(&bytes).ok().and_then(ymt::parse_xml_drawables) {
            for d in list {
                map.insert((gender, d.component, d.index), (d.prop_mask, d.owns_cloth));
            }
        }
    }
    map
}

#[derive(Default)]
struct SourceItem {
    drawables: Vec<(PathBuf, ClothingName)>,
    physics: Vec<(PathBuf, ClothingName)>,
    textures: Vec<(PathBuf, ClothingName)>,
}

fn most_common_mask(y: &PedVariationInfo, cid: u8) -> u8 {
    let mut counts: BTreeMap<u8, usize> = BTreeMap::new();
    for i in 0..y.drawable_count(cid) {
        if let Some(d) = y.drawable(cid, i) {
            *counts.entry(d.prop_mask()).or_default() += 1;
        }
    }
    counts.into_iter().max_by_key(|(_, n)| *n).map(|(m, _)| m).unwrap_or(1)
}

/// Compute a merge plan. Reads files only.
pub fn plan_merge(source: &Path, target: &Path) -> Result<MergePlan> {
    if !source.is_dir() {
        return Err(CoreError::Invalid(format!("Quellordner nicht gefunden: {}", source.display())));
    }
    if !target.is_dir() {
        return Err(CoreError::Invalid(format!("Zielordner nicht gefunden: {}", target.display())));
    }
    let (sa, ta) = (std::path::absolute(source).unwrap_or(source.into()), std::path::absolute(target).unwrap_or(target.into()));
    if sa.starts_with(&ta) || ta.starts_with(&sa) {
        return Err(CoreError::Invalid("Quelle und Ziel dürfen nicht ineinander liegen".into()));
    }
    let mut warnings = Vec::new();
    let mut errors = Vec::new();
    let target_files = walk_files(target);
    let mut targets = load_targets(target, &target_files, &mut errors);
    if targets.is_empty() && errors.is_empty() {
        errors.push("Im Ziel wurde keine Addon-YMT (mp_m/mp_f_freemode_01_<name>.ymt) gefunden.".into());
    }

    // Group source files by (gender, kind, slot, drawable)
    let source_files = walk_files(source);
    let meta = source_meta(&source_files);
    let mut groups: BTreeMap<(Gender, SlotKind, u8, u16), SourceItem> = BTreeMap::new();
    for p in &source_files {
        let Some(name) = p.file_name().and_then(|n| n.to_str()) else { continue };
        let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        if !["ydd", "ytd", "yld"].contains(&ext.as_str()) {
            continue;
        }
        let rel = p.strip_prefix(source).unwrap_or(p).to_string_lossy().replace('\\', "/");
        let ctx = naming::ped_context_from_path(rel.rsplit_once('/').map(|(d, _)| d).unwrap_or("").split('/'));
        let n = match naming::parse_file_name(name, ctx.as_deref()) {
            Ok(n) => n,
            Err(e) => {
                warnings.push(format!("{name}: übersprungen ({e})"));
                continue;
            }
        };
        let Some(g) = n.gender else {
            warnings.push(format!("{name}: übersprungen (Geschlecht nicht erkennbar)"));
            continue;
        };
        let entry = groups.entry((g, n.slot.kind, n.slot.index, n.drawable)).or_default();
        match n.role {
            AssetRole::Drawable { .. } => entry.drawables.push((p.clone(), n)),
            AssetRole::Physics { .. } => entry.physics.push((p.clone(), n)),
            AssetRole::Texture { .. } => entry.textures.push((p.clone(), n)),
        }
    }
    if groups.is_empty() {
        errors.push("Im Quellordner wurden keine Kleidungsdateien (.ydd/.ytd) erkannt.".into());
    }

    let existing: std::collections::HashSet<String> =
        target_files.iter().filter_map(|p| p.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase())).collect();
    let mut planned_names: std::collections::HashSet<String> = Default::default();
    let mut items = Vec::new();

    for ((gender, kind, slot_index, drawable), g) in groups {
        let slot = naming::Slot { kind, index: slot_index };
        let label = format!("{} {}_{:03}", gender.as_str(), slot.code(), drawable);
        if g.drawables.is_empty() {
            warnings.push(format!("{label}: kein Modell (.ydd) – übersprungen"));
            continue;
        }
        if g.drawables.len() > 1 {
            errors.push(format!("{label}: mehrere Modelle mit gleicher Nummer in der Quelle"));
            continue;
        }
        if g.textures.is_empty() {
            warnings.push(format!("{label}: keine Texturen (.ytd) – übersprungen"));
            continue;
        }
        let Some(t) = targets.iter_mut().find(|t| t.info.gender == gender) else {
            errors.push(format!("{label}: Ziel hat keine YMT für {}", gender.as_str()));
            continue;
        };
        // Texture letters → continuous a, b, c … (race suffix kept)
        let mut letters: Vec<char> = g.textures.iter().filter_map(|(_, n)| n.texture_letter()).collect();
        letters.sort_unstable();
        letters.dedup();
        if letters.len() > naming::MAX_TEXTURES_PER_DRAWABLE {
            errors.push(format!("{label}: {} Texturen (maximal 26)", letters.len()));
            continue;
        }
        // Race id per letter (from the first file with that letter).
        let tex_ids: Vec<u8> = letters
            .iter()
            .map(|l| {
                let race = g.textures.iter().find(|(_, n)| n.texture_letter() == Some(*l)).and_then(|(_, n)| match &n.role {
                    AssetRole::Texture { race, .. } => race.clone(),
                    _ => None,
                });
                naming::race_id(race.as_deref())
            })
            .collect();
        let comp_id = slot_index;
        let (prop_mask, owns_cloth) = match kind {
            SlotKind::Component => {
                let src = meta.get(&(gender, comp_id, drawable as usize)).copied();
                let mask = src.map(|s| s.0).unwrap_or_else(|| most_common_mask(&t.ymt, comp_id));
                let cloth = src.map(|s| s.1).unwrap_or(false) || !g.physics.is_empty();
                (mask, cloth)
            }
            SlotKind::Prop => (0, false),
        };
        let new_index = match kind {
            SlotKind::Component => t.ymt.add_drawable(comp_id, &tex_ids, prop_mask, owns_cloth),
            SlotKind::Prop => t.ymt.add_prop(slot_index, letters.len()),
        };
        let new_index = match new_index {
            Ok(i) => i,
            Err(e) => {
                errors.push(format!("{label}: {e}"));
                continue;
            }
        };
        let (dir, ped, coll) = match kind {
            SlotKind::Component => (&t.info.component_dir, &t.info.ped, &t.info.collection),
            SlotKind::Prop => (&t.info.prop_dir, &t.info.ped, &t.info.collection),
        };
        let rename = |n: &ClothingName, role: AssetRole| -> String {
            ClothingName {
                ped: Some(ped.clone()),
                gender: Some(gender),
                collection: Some(coll.clone()),
                has_prefix: true,
                slot,
                drawable: new_index as u16,
                role,
                suffix: n.suffix.clone(),
                ext: n.ext,
                canonical: true,
            }
            .canonical_file_name()
        };
        let mut files = Vec::new();
        let mut add = |from: &Path, to_name: String, role: &str, files: &mut Vec<PlannedFile>, errors: &mut Vec<String>| {
            let key = to_name.to_ascii_lowercase();
            if existing.contains(&key) || !planned_names.insert(key) {
                errors.push(format!("{to_name} existiert im Ziel bereits"));
            }
            files.push(PlannedFile {
                from: from.display().to_string(),
                to: Path::new(dir).join(&to_name).display().to_string(),
                role: role.into(),
            });
        };
        let (dp, dn) = &g.drawables[0];
        let variant = match dn.role {
            AssetRole::Drawable { variant } => variant,
            _ => None,
        };
        add(dp, rename(dn, AssetRole::Drawable { variant: variant.or(Some('u')).filter(|_| kind == SlotKind::Component) }), "drawable", &mut files, &mut errors);
        for (pp, pn) in &g.physics {
            let v = match pn.role {
                AssetRole::Physics { variant } => variant,
                _ => None,
            };
            add(pp, rename(pn, AssetRole::Physics { variant: v.or(Some('u')) }), "physics", &mut files, &mut errors);
        }
        let mut textures = g.textures.clone();
        textures.sort_by(|a, b| a.1.texture_letter().cmp(&b.1.texture_letter()).then(a.0.cmp(&b.0)));
        for (tp, tn) in &textures {
            let (old_letter, race) = match &tn.role {
                AssetRole::Texture { letter, race } => (*letter, race.clone()),
                _ => continue,
            };
            let new_letter = (b'a' + letters.iter().position(|l| *l == old_letter).unwrap_or(0) as u8) as char;
            let race = if kind == SlotKind::Component { race.or(Some("uni".into())) } else { None };
            add(tp, rename(tn, AssetRole::Texture { letter: new_letter, race }), "texture", &mut files, &mut errors);
        }
        if letters.first() != Some(&'a') || letters.iter().enumerate().any(|(i, l)| *l != (b'a' + i as u8) as char) {
            warnings.push(format!("{label}: Texturbuchstaben {:?} werden lückenlos ab 'a' neu vergeben", letters));
        }
        items.push(PlannedItem {
            gender,
            kind,
            slot_code: slot.code().to_string(),
            slot_index,
            source_name: dn.canonical_file_name(),
            source_drawable: drawable,
            new_drawable: new_index,
            textures: letters.len(),
            tex_ids,
            mode: ItemMode::New,
            first_texture: 0,
            prop_mask,
            owns_cloth,
            files,
        });
    }
    if !items.is_empty() {
        warnings.push(
            "Shop-Meta und pedalternatevariations werden nicht verändert. Für FiveM ist das nicht nötig; die neuen Teile sind über ihre Nummer nutzbar."
                .into(),
        );
    }
    Ok(MergePlan {
        request: MergeRequest::Pack { source: source.display().to_string() },
        source: source.display().to_string(),
        target: target.display().to_string(),
        targets: targets.into_iter().map(|t| t.info).collect(),
        items,
        warnings,
        errors,
    })
}

/// Re-create a plan from its request.
pub fn plan_request(req: &MergeRequest, target: &Path) -> Result<MergePlan> {
    match req {
        MergeRequest::Pack { source } => plan_merge(Path::new(source), target),
        MergeRequest::Textures { gender, kind, slot_index, drawable, files } => {
            let files: Vec<PathBuf> = files.iter().map(PathBuf::from).collect();
            plan_add_textures(target, *gender, *kind, *slot_index, *drawable, &files)
        }
    }
}

/// Collections (YMTs) of a target pack, for choosing an item to extend.
pub fn pack_info(target: &Path) -> Result<(Vec<TargetCollection>, Vec<String>)> {
    if !target.is_dir() {
        return Err(CoreError::Invalid(format!("Zielordner nicht gefunden: {}", target.display())));
    }
    let mut errors = Vec::new();
    let files = walk_files(target);
    let t = load_targets(target, &files, &mut errors);
    Ok((t.into_iter().map(|t| t.info).collect(), errors))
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
    if !target.is_dir() {
        return Err(CoreError::Invalid(format!("Zielordner nicht gefunden: {}", target.display())));
    }
    let slot = naming::Slot { kind, index: slot_index };
    if (kind == SlotKind::Component && slot_index as usize >= naming::COMPONENT_CODES.len())
        || (kind == SlotKind::Prop && slot_index as usize >= naming::PROP_CODES.len())
    {
        return Err(CoreError::Invalid(format!("Unbekannter Slot {slot_index}")));
    }
    let label = format!("{} {}_{:03}", gender.as_str(), slot.code(), drawable);
    let request = MergeRequest::Textures {
        gender,
        kind,
        slot_index,
        drawable,
        files: files.iter().map(|p| p.display().to_string()).collect(),
    };
    let mut warnings = Vec::new();
    let mut errors = Vec::new();
    let target_files = walk_files(target);
    let mut targets = load_targets(target, &target_files, &mut errors);
    let mut items = Vec::new();

    // Validate the new texture files.
    let mut sources: Vec<PathBuf> = Vec::new();
    for p in files {
        let ok_ext = p.extension().map(|e| e.eq_ignore_ascii_case("ytd")).unwrap_or(false);
        if !ok_ext {
            errors.push(format!("{}: keine .ytd-Datei", p.display()));
            continue;
        }
        match std::fs::read(p) {
            Ok(b) => {
                if let Err(e) = gta_formats::ytd::parse(&b) {
                    errors.push(format!("{}: keine gültige Texturdatei ({e})", p.display()));
                    continue;
                }
            }
            Err(e) => {
                errors.push(format!("{}: {e}", p.display()));
                continue;
            }
        }
        if p.starts_with(target) {
            errors.push(format!("{}: liegt bereits im Ziel-Pack", p.display()));
            continue;
        }
        sources.push(p.clone());
    }
    if files.is_empty() {
        errors.push("Keine Texturdateien ausgewählt.".into());
    }

    let t = targets.iter_mut().find(|t| t.info.gender == gender);
    match t {
        None => errors.push(format!("{label}: Ziel hat keine YMT für {}", gender.as_str())),
        Some(t) => {
            let existing = match kind {
                SlotKind::Component => t.ymt.drawable(slot_index, drawable).map(|d| d.textures.len()),
                SlotKind::Prop => t.ymt.prop_texture_count(slot_index, drawable),
            };
            match existing {
                None => errors.push(format!("{label}: existiert in der YMT von {} nicht", t.info.collection)),
                Some(first) => {
                    // Existing texture files of this item on disk.
                    let coll = t.info.collection.to_ascii_lowercase();
                    let on_disk: Vec<(PathBuf, ClothingName)> = target_files
                        .iter()
                        .filter_map(|p| {
                            let n = naming::parse_file_name(p.file_name()?.to_str()?, None).ok()?;
                            let same = n.gender == Some(gender)
                                && n.collection.as_deref().map(|c| c.eq_ignore_ascii_case(&coll)) == Some(true)
                                && n.slot == slot
                                && n.drawable as usize == drawable
                                && matches!(n.role, AssetRole::Texture { .. });
                            same.then(|| (p.clone(), n))
                        })
                        .collect();
                    if on_disk.len() != first {
                        warnings.push(format!(
                            "{label}: YMT kennt {first} Texturen, auf der Platte liegen {} Dateien",
                            on_disk.len()
                        ));
                    }
                    let dir = on_disk.first().and_then(|(p, _)| p.parent()).map(|d| d.display().to_string()).unwrap_or_else(|| {
                        if kind == SlotKind::Component { t.info.component_dir.clone() } else { t.info.prop_dir.clone() }
                    });
                    let race_id = match kind {
                        SlotKind::Component => t.ymt.drawable(slot_index, drawable).and_then(|d| d.textures.last()).map(|x| x[0]).unwrap_or(0),
                        SlotKind::Prop => 0,
                    };
                    let race = (kind == SlotKind::Component)
                        .then(|| naming::TEXTURE_RACES.get(race_id as usize).unwrap_or(&"uni").to_string());
                    let n = sources.len();
                    if first + n > naming::MAX_TEXTURES_PER_DRAWABLE {
                        errors.push(format!("{label}: {first} + {n} Texturen – maximal 26 (a–z) möglich"));
                    } else if n > 0 {
                        let existing_names: std::collections::HashSet<String> = target_files
                            .iter()
                            .filter_map(|p| p.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()))
                            .collect();
                        let mut planned = Vec::new();
                        for (k, src) in sources.iter().enumerate() {
                            let letter = (b'a' + (first + k) as u8) as char;
                            let name = ClothingName {
                                ped: Some(t.info.ped.clone()),
                                gender: Some(gender),
                                collection: Some(t.info.collection.clone()),
                                has_prefix: true,
                                slot,
                                drawable: drawable as u16,
                                role: AssetRole::Texture { letter, race: race.clone() },
                                suffix: None,
                                ext: naming::AssetExt::Ytd,
                                canonical: true,
                            }
                            .canonical_file_name();
                            if existing_names.contains(&name.to_ascii_lowercase()) {
                                errors.push(format!("{name} existiert im Ziel bereits"));
                            }
                            planned.push(PlannedFile {
                                from: src.display().to_string(),
                                to: Path::new(&dir).join(&name).display().to_string(),
                                role: "texture".into(),
                            });
                        }
                        items.push(PlannedItem {
                            gender,
                            kind,
                            slot_code: slot.code().to_string(),
                            slot_index,
                            source_name: label.clone(),
                            source_drawable: drawable as u16,
                            new_drawable: drawable,
                            textures: n,
                            tex_ids: vec![race_id; n],
                            mode: ItemMode::AddTextures,
                            first_texture: first,
                            prop_mask: 0,
                            owns_cloth: false,
                            files: planned,
                        });
                    }
                }
            }
        }
    }
    let source = files.first().and_then(|p| p.parent()).map(|p| p.display().to_string()).unwrap_or_default();
    Ok(MergePlan {
        request,
        source,
        target: target.display().to_string(),
        targets: targets.into_iter().map(|t| t.info).collect(),
        items,
        warnings,
        errors,
    })
}

fn copy_new(from: &Path, to: &Path) -> Result<()> {
    if to.exists() {
        return Err(CoreError::AlreadyExists(to.display().to_string()));
    }
    let dir = to.parent().ok_or_else(|| CoreError::Invalid("no parent".into()))?;
    std::fs::create_dir_all(dir).map_err(|e| CoreError::io(dir, e))?;
    let tmp = dir.join(format!(".{}.merge.tmp", uuid::Uuid::new_v4().simple()));
    std::fs::copy(from, &tmp).map_err(|e| CoreError::io(from, e))?;
    if to.exists() {
        let _ = std::fs::remove_file(&tmp);
        return Err(CoreError::AlreadyExists(to.display().to_string()));
    }
    std::fs::rename(&tmp, to).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        CoreError::io(to, e)
    })
}

/// Execute a plan created by [`plan_merge`]. `backup_root` receives a folder
/// with the original YMTs and an undo manifest.
pub fn execute_merge(plan: &MergePlan, backup_root: &Path, ctx: &JobCtx) -> Result<MergeResult> {
    if !plan.errors.is_empty() {
        return Err(CoreError::Invalid("Der Plan enthält Fehler und kann nicht ausgeführt werden".into()));
    }
    if plan.items.is_empty() {
        return Err(CoreError::Invalid("Nichts zu übernehmen".into()));
    }
    // Re-plan: the target must still be in the planned state.
    let fresh = plan_request(&plan.request, Path::new(&plan.target))?;
    // The preview must be exactly what would be done now.
    let same = fresh.errors.is_empty()
        && serde_json::to_value(&fresh.targets).ok() == serde_json::to_value(&plan.targets).ok()
        && serde_json::to_value(&fresh.items).ok() == serde_json::to_value(&plan.items).ok();
    if !same {
        return Err(CoreError::Invalid("Ziel oder Quelle hat sich seit der Vorschau geändert. Bitte Vorschau neu erstellen.".into()));
    }

    // Updated YMTs (computed before touching anything)
    let mut new_ymts: Vec<(PathBuf, Vec<u8>)> = Vec::new();
    for t in &plan.targets {
        let path = PathBuf::from(&t.ymt_path);
        let bytes = std::fs::read(&path).map_err(|e| CoreError::io(&path, e))?;
        let mut y = PedVariationInfo::parse(&bytes).map_err(|e| CoreError::Invalid(e.to_string()))?;
        let mut touched = false;
        for it in plan.items.iter().filter(|i| i.gender == t.gender) {
            let idx = match (it.mode, it.kind) {
                (ItemMode::New, SlotKind::Component) => y.add_drawable(it.slot_index, &it.tex_ids, it.prop_mask, it.owns_cloth),
                (ItemMode::New, SlotKind::Prop) => y.add_prop(it.slot_index, it.textures),
                (ItemMode::AddTextures, SlotKind::Component) => y.add_textures(it.slot_index, it.new_drawable, &it.tex_ids),
                (ItemMode::AddTextures, SlotKind::Prop) => y.add_prop_textures(it.slot_index, it.new_drawable, it.textures),
            }
            .map_err(|e| CoreError::Invalid(e.to_string()))?;
            let expected = if it.mode == ItemMode::New { it.new_drawable } else { it.first_texture };
            if idx != expected {
                return Err(CoreError::Invalid(format!("Nummer {idx} statt {expected} – Abbruch")));
            }
            touched = true;
        }
        if touched {
            let out = y.to_bytes().map_err(|e| CoreError::Invalid(e.to_string()))?;
            // Self-check: the written file must parse and contain the new entries.
            let check = PedVariationInfo::parse(&out).map_err(|e| CoreError::Invalid(format!("Selbsttest fehlgeschlagen: {e}")))?;
            for it in plan.items.iter().filter(|i| i.gender == t.gender) {
                let want = it.first_texture + it.textures;
                let ok = match it.kind {
                    SlotKind::Component => check
                        .drawable(it.slot_index, it.new_drawable)
                        .map(|d| d.textures.len() == want && d.textures[it.first_texture..].iter().map(|t| t[0]).eq(it.tex_ids.iter().copied()))
                        == Some(true),
                    SlotKind::Prop => check.prop_texture_count(it.slot_index, it.new_drawable) == Some(want),
                };
                if !ok {
                    return Err(CoreError::Invalid("Selbsttest der neuen YMT fehlgeschlagen".into()));
                }
            }
            new_ymts.push((path, out));
        }
    }

    // Backup
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S").to_string();
    let tname = Path::new(&plan.target).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let bdir = fsutil::unique_dir(backup_root, &format!("{stamp}_{}", fsutil::sanitize_file_name(&tname)));
    std::fs::create_dir_all(&bdir).map_err(|e| CoreError::io(&bdir, e))?;
    let mut manifest = BackupManifest {
        created_at: chrono::Utc::now().to_rfc3339(),
        target: plan.target.clone(),
        ymts: Vec::new(),
        created_files: plan.items.iter().flat_map(|i| i.files.iter().map(|f| f.to.clone())).collect(),
        created_hashes: Vec::new(),
        ymt_hashes_before: Vec::new(),
        ymt_hashes_after: new_ymts.iter().map(|(_, d)| blake3::hash(d).to_hex().to_string()).collect(),
        undone_at: None,
    };
    for (i, (p, _)) in new_ymts.iter().enumerate() {
        let bname = format!("{i}_{}", p.file_name().unwrap().to_string_lossy());
        let orig = std::fs::read(p).map_err(|e| CoreError::io(p, e))?;
        fsutil::write_atomic(&bdir.join(&bname), &orig)?;
        manifest.ymts.push((p.display().to_string(), bname));
        manifest.ymt_hashes_before.push(blake3::hash(&orig).to_hex().to_string());
    }
    let mpath = bdir.join("merge.json");
    fsutil::write_json_atomic(&mpath, &manifest)?;

    // Copy files
    let total = plan.items.iter().map(|i| i.files.len()).sum::<usize>() as u64;
    let mut done = 0u64;
    let rollback = |created: &[String], restore_ymts: bool| {
        for f in created.iter().rev() {
            let _ = std::fs::remove_file(f);
        }
        if restore_ymts {
            for (orig, bname) in &manifest.ymts {
                if let Ok(data) = std::fs::read(bdir.join(bname)) {
                    let _ = fsutil::write_atomic(Path::new(orig), &data);
                }
            }
        }
        // Nothing of this merge remains: drop its backup so it does not show up in the history.
        let _ = std::fs::remove_dir_all(&bdir);
    };
    let mut created: Vec<String> = Vec::new();
    for it in &plan.items {
        for f in &it.files {
            if let Err(e) = ctx.check().and_then(|_| copy_new(Path::new(&f.from), Path::new(&f.to))) {
                rollback(&created, false);
                return Err(e);
            }
            created.push(f.to.clone());
            manifest.created_hashes.push(blake3_file(Path::new(&f.to)).unwrap_or_default());
            done += 1;
            ctx.progress("copy", done, total);
        }
    }
    if let Err(e) = fsutil::write_json_atomic(&mpath, &manifest) {
        rollback(&created, false);
        return Err(e);
    }

    // Write YMTs last (atomic each)
    let mut updated = Vec::new();
    for (p, data) in &new_ymts {
        if let Err(e) = fsutil::write_atomic(p, data) {
            rollback(&created, true);
            return Err(e);
        }
        updated.push(p.display().to_string());
    }
    tracing::info!(target = %plan.target, files = created.len(), "merge completed");
    Ok(MergeResult { backup_dir: bdir.display().to_string(), files_written: created.len(), ymts_updated: updated, items: plan.items.len() })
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
    if manifest.undone_at.is_some() {
        return Err(CoreError::Invalid("Diese Zusammenführung wurde bereits rückgängig gemacht.".into()));
    }
    // Refuse if a YMT was changed after this merge (e.g. by a newer merge):
    // restoring it would silently drop those later entries. A YMT still in
    // its original state (merge interrupted before writing it) is fine.
    for (i, (orig, _)) in manifest.ymts.iter().enumerate() {
        let now = blake3_file(Path::new(orig)).unwrap_or_default();
        let ok = manifest.ymt_hashes_after.get(i) == Some(&now) || manifest.ymt_hashes_before.get(i) == Some(&now);
        if !ok {
            return Err(CoreError::Invalid(format!(
                "{} wurde nach dieser Zusammenführung verändert. Bitte zuerst die neueren Zusammenführungen rückgängig machen.",
                Path::new(orig).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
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
        let expected = manifest.created_hashes.get(i).filter(|h| !h.is_empty());
        if let Some(h) = expected {
            if blake3_file(p).as_ref() != Some(h) {
                kept_modified.push(f.clone());
                continue;
            }
        }
        if std::fs::remove_file(p).is_ok() {
            removed += 1;
        }
    }
    for (orig, bname) in &manifest.ymts {
        let data = std::fs::read(backup_dir.join(bname)).map_err(|e| CoreError::io(backup_dir.join(bname), e))?;
        fsutil::write_atomic(Path::new(orig), &data)?;
    }
    manifest.undone_at = Some(chrono::Utc::now().to_rfc3339());
    fsutil::write_json_atomic(&mpath, &manifest)?;
    Ok(UndoResult { removed, kept_modified })
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MergeHistoryEntry {
    pub backup_dir: String,
    pub created_at: String,
    pub target: String,
    pub files: usize,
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
            })
        })
        .collect();
    v.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    v
}
