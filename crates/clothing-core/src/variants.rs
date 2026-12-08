//! Texture variant management of an existing drawable / prop inside a pack:
//! add, replace, duplicate, delete, reorder and copy variants between items.
//!
//! The caller describes the *wanted* list of variants (in order). Planning
//! derives every file operation (rename, copy, delete), the new YMT texture
//! list and the adapted shop meta, and reports every change of an existing
//! texture index (saved outfits refer to these indices). Execution goes
//! through [`crate::txn`] (backup, rollback, undo).

use crate::error::{CoreError, Result};
use crate::jobs::JobCtx;
use crate::merge::parse_ymt_name;
use crate::shopmeta;
use crate::txn::{self, Change, FileOp, TxnResult};
use gta_formats::naming::{self, AssetExt, AssetRole, ClothingName, Gender, Slot, SlotKind};
use gta_formats::ymt::{PedVariationInfo, PROP_TEX_SIZE, TEX_SIZE};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const MAX_VARIANTS: usize = naming::MAX_TEXTURES_PER_DRAWABLE;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct VariantTarget {
    pub ymt_path: String,
    pub kind: SlotKind,
    pub slot_index: u8,
    pub drawable: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct VariantEntry {
    pub letter: char,
    pub index: usize,
    /// Race suffix of the file (components only).
    pub race: Option<String>,
    pub file: Option<String>,
    pub size: u64,
    pub width: u32,
    pub height: u32,
    pub format: String,
    #[serde(default)]
    pub label: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct VariantInfo {
    pub target: VariantTarget,
    pub gender: Gender,
    pub ped: String,
    pub collection: String,
    pub resource_root: String,
    pub slot_code: String,
    pub variants: Vec<VariantEntry>,
    pub free: usize,
    pub shop_meta: Option<String>,
    /// Inconsistencies that block editing (YMT and files disagree, ...).
    pub problems: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum VariantSource {
    /// An existing variant of this drawable (by its current letter).
    Existing { letter: char },
    /// A texture dictionary file (another item's variant or a new texture).
    File { path: String },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct VariantRequest {
    pub target: VariantTarget,
    /// Wanted variants in their new order (position = new texture index).
    pub items: Vec<VariantSource>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct IndexChange {
    pub old: char,
    /// New letter, `None` = removed.
    pub new: Option<char>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct VariantRow {
    pub letter: char,
    /// keep | move | copy | new
    pub action: String,
    /// Old letter (existing variants) or file name (new ones).
    pub from: String,
    pub race: Option<String>,
    pub file_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VariantPlan {
    pub request: VariantRequest,
    pub info: VariantInfo,
    pub rows: Vec<VariantRow>,
    /// Every existing variant whose index changes or that is removed.
    pub index_changes: Vec<IndexChange>,
    pub ops: Vec<FileOp>,
    pub warnings: Vec<String>,
    pub errors: Vec<String>,
}

impl VariantPlan {
    pub fn changes_indices(&self) -> bool {
        !self.index_changes.is_empty()
    }
}

/// Folder of the FiveM resource that contains `p` (nearest ancestor with a
/// manifest), or the YMT's folder.
pub fn resource_root(p: &Path) -> PathBuf {
    for a in p.ancestors().skip(1) {
        if a.join("fxmanifest.lua").is_file() || a.join("__resource.lua").is_file() {
            return a.to_path_buf();
        }
    }
    p.parent().map(Path::to_path_buf).unwrap_or_default()
}

fn walk(root: &Path) -> Vec<PathBuf> {
    walkdir::WalkDir::new(root)
        .follow_links(false)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file())
        .map(|e| e.into_path())
        .collect()
}

fn letter(i: usize) -> char {
    (b'a' + i as u8) as char
}

fn ytd_dims(p: &Path) -> (u32, u32, String) {
    std::fs::read(p)
        .ok()
        .and_then(|b| gta_formats::ytd::parse(&b).ok())
        .and_then(|d| {
            d.textures
                .into_iter()
                .max_by_key(|t| t.width as u32 * t.height as u32)
        })
        .map(|t| (t.width as u32, t.height as u32, format!("{:?}", t.format)))
        .unwrap_or((0, 0, String::new()))
}

struct Loaded {
    info: VariantInfo,
    ymt: PedVariationInfo,
    comp_tex: Vec<[u8; TEX_SIZE]>,
    prop_tex: Vec<[u8; PROP_TEX_SIZE]>,
    files: Vec<PathBuf>,
    shop: Option<(PathBuf, String)>,
}

fn load(t: &VariantTarget) -> Result<Loaded> {
    let ymt_path = Path::new(&t.ymt_path);
    let name = ymt_path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    let (gender, ped, collection) = parse_ymt_name(name).ok_or_else(|| {
        CoreError::Invalid(format!("{name}: kein YMT-Dateiname eines Freemode-Packs"))
    })?;
    let bytes = std::fs::read(ymt_path).map_err(|e| CoreError::io(ymt_path, e))?;
    let ymt = PedVariationInfo::parse(&bytes).map_err(|e| {
        CoreError::Invalid(format!(
            "{name}: YMT kann nicht bearbeitet werden ({e}). Unterstützt werden binäre YMTs."
        ))
    })?;
    let slot = Slot {
        kind: t.kind,
        index: t.slot_index,
    };
    let (comp_tex, prop_tex) = match t.kind {
        SlotKind::Component => (
            ymt.drawable(t.slot_index, t.drawable)
                .map(|d| d.textures.clone())
                .ok_or_else(|| {
                    CoreError::NotFound(format!("{} {:03} in {name}", slot.code(), t.drawable))
                })?,
            Vec::new(),
        ),
        SlotKind::Prop => (
            Vec::new(),
            ymt.prop_textures(t.slot_index, t.drawable)
                .map(|x| x.to_vec())
                .ok_or_else(|| {
                    CoreError::NotFound(format!("{} {:03} in {name}", slot.code(), t.drawable))
                })?,
        ),
    };
    let count = comp_tex.len().max(prop_tex.len());
    let root = resource_root(ymt_path);
    let all = walk(&root);
    let mut by_letter: BTreeMap<char, Vec<(PathBuf, Option<String>)>> = BTreeMap::new();
    for p in &all {
        let Some(n) = p
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(|n| naming::parse_file_name(n, None).ok())
        else {
            continue;
        };
        if n.gender != Some(gender)
            || n.collection
                .as_deref()
                .map(|c| c.eq_ignore_ascii_case(&collection))
                != Some(true)
            || n.slot != slot
            || n.drawable as usize != t.drawable
        {
            continue;
        }
        if let AssetRole::Texture { letter, race } = n.role {
            by_letter
                .entry(letter.to_ascii_lowercase())
                .or_default()
                .push((p.clone(), race));
        }
    }
    let mut problems = Vec::new();
    let mut variants = Vec::new();
    let mut files = Vec::new();
    #[allow(clippy::needless_range_loop)]
    for i in 0..count {
        let l = letter(i);
        let race = match t.kind {
            SlotKind::Component => naming::TEXTURE_RACES
                .get(comp_tex[i][0] as usize)
                .map(|s| s.to_string()),
            SlotKind::Prop => None,
        };
        let (file, size, (w, h, f)) = match by_letter.get(&l).map(|v| v.as_slice()) {
            Some([(p, _)]) => {
                files.push(p.clone());
                (
                    Some(p.display().to_string()),
                    std::fs::metadata(p).map(|m| m.len()).unwrap_or(0),
                    ytd_dims(p),
                )
            }
            Some(many) if many.len() > 1 => {
                problems.push(format!(
                    "Variante {l}: {} Dateien ({}) – bitte zuerst bereinigen",
                    many.len(),
                    many.iter()
                        .map(|(p, _)| p
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .to_string())
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
                (None, 0, (0, 0, String::new()))
            }
            _ => {
                problems.push(format!("Variante {l}: Texturdatei fehlt"));
                (None, 0, (0, 0, String::new()))
            }
        };
        variants.push(VariantEntry {
            letter: l,
            index: i,
            race,
            file,
            size,
            width: w,
            height: h,
            format: f,
            label: None,
        });
    }
    for l in by_letter
        .keys()
        .filter(|l| (**l as usize) >= b'a' as usize + count)
    {
        problems.push(format!(
            "Datei für Variante {l} vorhanden, die YMT kennt aber nur {count} Varianten"
        ));
    }
    let shop = all
        .iter()
        .filter(|p| {
            p.extension()
                .map(|e| e.eq_ignore_ascii_case("meta"))
                .unwrap_or(false)
        })
        .find_map(|p| {
            let text = std::fs::read_to_string(p).ok()?;
            shopmeta::dlc_name(&text)
                .filter(|d| d.eq_ignore_ascii_case(&collection))
                .map(|_| (p.clone(), text))
        });
    let info = VariantInfo {
        target: t.clone(),
        gender,
        ped,
        collection,
        resource_root: root.display().to_string(),
        slot_code: slot.code().to_string(),
        free: MAX_VARIANTS.saturating_sub(count),
        variants,
        shop_meta: shop.as_ref().map(|(p, _)| p.display().to_string()),
        problems,
    };
    Ok(Loaded {
        info,
        ymt,
        comp_tex,
        prop_tex,
        files,
        shop,
    })
}

/// Current variants of a drawable / prop (read only).
pub fn variant_info(t: &VariantTarget) -> Result<VariantInfo> {
    load(t).map(|l| l.info)
}

fn file_name(info: &VariantInfo, l: char, race: Option<&str>) -> String {
    ClothingName {
        ped: Some(info.ped.clone()),
        gender: Some(info.gender),
        collection: Some(info.collection.clone()),
        has_prefix: true,
        slot: Slot {
            kind: info.target.kind,
            index: info.target.slot_index,
        },
        drawable: info.target.drawable as u16,
        role: AssetRole::Texture {
            letter: l,
            race: race.map(str::to_string),
        },
        suffix: None,
        ext: AssetExt::Ytd,
        canonical: true,
    }
    .canonical_file_name()
}

/// Plan a variant change. Nothing is written.
pub fn plan(req: &VariantRequest) -> Result<(VariantPlan, Change)> {
    let l = load(&req.target)?;
    let info = l.info.clone();
    let mut errors = info.problems.clone();
    let mut warnings = Vec::new();
    let mut change = Change::default();
    let mut rows = Vec::new();
    let old_count = info.variants.len();
    let n = req.items.len();
    if n == 0 {
        errors.push(
            "Mindestens eine Variante muss bleiben – ein Kleidungsstück ohne Textur ist ungültig."
                .into(),
        );
    }
    if n > MAX_VARIANTS {
        errors.push(format!(
            "{n} Varianten – maximal {MAX_VARIANTS} (a–z) sind möglich."
        ));
    }
    let is_comp = req.target.kind == SlotKind::Component;
    let default_race = info
        .variants
        .last()
        .and_then(|v| v.race.clone())
        .unwrap_or_else(|| "uni".into());
    let dir = l
        .files
        .first()
        .and_then(|p| p.parent())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from(&info.resource_root).join("stream"));
    let ref_dims = info
        .variants
        .iter()
        .find(|v| v.width > 0)
        .map(|v| (v.width, v.height));

    // which final positions use which old variant; the "primary" use keeps (or moves) the file
    let mut uses: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (k, s) in req.items.iter().enumerate() {
        if let VariantSource::Existing { letter: c } = s {
            let o = (c.to_ascii_lowercase() as u8).wrapping_sub(b'a') as usize;
            if o >= old_count {
                errors.push(format!("Variante {c} gibt es nicht"));
                continue;
            }
            uses.entry(o).or_default().push(k);
        }
    }
    let primary = |o: usize| uses.get(&o).map(|v| if v.contains(&o) { o } else { v[0] });

    let mut comp_tex = Vec::new();
    let mut prop_tex = Vec::new();
    let mut sources: Vec<Option<usize>> = Vec::new();
    if errors.is_empty() {
        for (k, s) in req.items.iter().enumerate() {
            let nl = letter(k);
            match s {
                VariantSource::Existing { letter: c } => {
                    let o = (c.to_ascii_lowercase() as u8 - b'a') as usize;
                    let v = &info.variants[o];
                    let from = PathBuf::from(v.file.as_deref().unwrap_or_default());
                    let to = dir.join(file_name(&info, nl, v.race.as_deref()));
                    let action = if primary(o) == Some(k) {
                        if k == o {
                            "keep"
                        } else {
                            change.mv(&from, &to)?;
                            "move"
                        }
                    } else {
                        change.copy(&from, &to)?;
                        "copy"
                    };
                    let file_name = if action == "keep" {
                        from.file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .to_string()
                    } else {
                        to.file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .to_string()
                    };
                    rows.push(VariantRow {
                        letter: nl,
                        action: action.into(),
                        from: v.letter.to_string(),
                        race: v.race.clone(),
                        file_name,
                    });
                    if is_comp {
                        comp_tex.push(l.comp_tex[o]);
                    } else {
                        prop_tex.push(l.prop_tex[o]);
                    }
                    sources.push((primary(o) == Some(k)).then_some(o));
                }
                VariantSource::File { path } => {
                    let p = PathBuf::from(path);
                    let ok = p
                        .extension()
                        .map(|e| e.eq_ignore_ascii_case("ytd"))
                        .unwrap_or(false)
                        && std::fs::read(&p)
                            .ok()
                            .map(|b| gta_formats::ytd::parse(&b).is_ok())
                            .unwrap_or(false);
                    if !ok {
                        errors.push(format!("{}: keine gültige Texturdatei (.ytd)", p.display()));
                        continue;
                    }
                    let parsed = p
                        .file_name()
                        .and_then(|n| n.to_str())
                        .and_then(|n| naming::parse_file_name(n, None).ok());
                    if let Some(pn) = &parsed {
                        if pn.slot
                            != (Slot {
                                kind: req.target.kind,
                                index: req.target.slot_index,
                            })
                        {
                            warnings.push(format!(
                                "{}: stammt von {} statt {} – die Textur passt möglicherweise nicht zum Modell.",
                                p.file_name().unwrap_or_default().to_string_lossy(),
                                pn.slot.code(),
                                info.slot_code
                            ));
                        }
                    }
                    let race = if is_comp {
                        parsed
                            .as_ref()
                            .and_then(|pn| match &pn.role {
                                AssetRole::Texture { race, .. } => race.clone(),
                                _ => None,
                            })
                            .filter(|r| {
                                naming::TEXTURE_RACES
                                    .iter()
                                    .any(|x| x.eq_ignore_ascii_case(r))
                            })
                            .map(|r| r.to_ascii_lowercase())
                            .or_else(|| Some(default_race.clone()))
                    } else {
                        None
                    };
                    let (w, h, _) = ytd_dims(&p);
                    if let Some((rw, rh)) = ref_dims {
                        if w > 0 && (w, h) != (rw, rh) {
                            warnings.push(format!(
                                "{}: {w}×{h}, die übrigen Varianten haben {rw}×{rh}.",
                                p.file_name().unwrap_or_default().to_string_lossy()
                            ));
                        }
                    }
                    let to = dir.join(file_name(&info, nl, race.as_deref()));
                    change.copy(&p, &to)?;
                    rows.push(VariantRow {
                        letter: nl,
                        action: "new".into(),
                        from: p
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .to_string(),
                        race: race.clone(),
                        file_name: to
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .to_string(),
                    });
                    if is_comp {
                        let mut t = l.comp_tex.last().copied().unwrap_or([0, 255, 0]);
                        t[0] = naming::race_id(race.as_deref());
                        comp_tex.push(t);
                    } else {
                        let mut t = l.prop_tex.last().copied().unwrap_or([0; PROP_TEX_SIZE]);
                        if l.prop_tex.is_empty() {
                            t[11] = 255;
                        }
                        prop_tex.push(t);
                    }
                    sources.push(None);
                }
            }
        }
    }
    let mut index_changes = Vec::new();
    for o in 0..old_count {
        let new = primary(o).map(letter);
        if new != Some(letter(o)) {
            index_changes.push(IndexChange {
                old: letter(o),
                new,
            });
        }
    }
    if errors.is_empty() {
        for o in (0..old_count).filter(|o| !uses.contains_key(o)) {
            if let Some(f) = &info.variants[o].file {
                change.delete(Path::new(f))?;
            }
        }
        let unchanged = index_changes.is_empty() && n == old_count && change.is_empty();
        if unchanged {
            errors.push("Keine Änderungen.".into());
        } else {
            let mut ymt = l.ymt.clone();
            let r = if is_comp {
                ymt.set_drawable_textures(req.target.slot_index, req.target.drawable, comp_tex)
            } else {
                ymt.set_prop_textures(req.target.slot_index, req.target.drawable, prop_tex)
            };
            r.map_err(|e| CoreError::Invalid(e.to_string()))?;
            let bytes = ymt
                .to_bytes()
                .map_err(|e| CoreError::Invalid(e.to_string()))?;
            PedVariationInfo::parse(&bytes).map_err(|e| {
                CoreError::Invalid(format!("Selbsttest der YMT fehlgeschlagen: {e}"))
            })?;
            change.modify(Path::new(&req.target.ymt_path), bytes)?;
            if let Some((p, text)) = &l.shop {
                if let Some(new) = shopmeta::remap_textures(
                    text,
                    info.gender,
                    &info.collection,
                    req.target.kind,
                    req.target.slot_index,
                    req.target.drawable,
                    &sources,
                ) {
                    if &new != text {
                        change.modify(p, new.into_bytes())?;
                    }
                } else {
                    warnings.push("Die Shop-Meta enthält für dieses Teil keine Einträge – sie bleibt unverändert.".into());
                }
            }
            errors.extend(txn::validate(&change.ops));
        }
    }
    if !index_changes.is_empty() {
        warnings.insert(
            0,
            format!(
                "Bestehende Texturindizes ändern sich ({}). Gespeicherte Outfits und Skripte, die diese Indizes verwenden, zeigen danach eine andere oder keine Textur.",
                index_changes
                    .iter()
                    .map(|c| match c.new {
                        Some(n) => format!("{} → {n}", c.old),
                        None => format!("{} entfernt", c.old),
                    })
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        );
    }
    let plan = VariantPlan {
        request: req.clone(),
        info,
        rows,
        index_changes,
        ops: change.ops.clone(),
        warnings,
        errors,
    };
    Ok((plan, change))
}

/// ID mapping of a variant change (old letter → new letter or removed).
pub fn mapping_csv(plan: &VariantPlan) -> String {
    let i = &plan.info;
    let mut s = String::from("\u{feff}gender;collection;slot;drawable;old_texture;new_texture\r\n");
    for o in 0..i.variants.len() {
        let l = letter(o);
        let new = plan
            .index_changes
            .iter()
            .find(|c| c.old == l)
            .map(|c| c.new)
            .unwrap_or(Some(l));
        s.push_str(&format!(
            "{};{};{};{};{};{}\r\n",
            i.gender.as_str(),
            i.collection,
            i.slot_code,
            i.target.drawable,
            l,
            new.map(|c| c.to_string()).unwrap_or_else(|| "-".into())
        ));
    }
    s
}

/// Re-plan and execute. Refused if anything differs from the preview.
pub fn execute(
    p: &VariantPlan,
    extra: serde_json::Value,
    backup_root: &Path,
    ctx: &JobCtx,
) -> Result<TxnResult> {
    if !p.errors.is_empty() {
        return Err(CoreError::Invalid(
            "Der Plan enthält Fehler und kann nicht ausgeführt werden".into(),
        ));
    }
    let (fresh, change) = plan(&p.request)?;
    if !fresh.errors.is_empty() || fresh.ops != p.ops || fresh.index_changes != p.index_changes {
        return Err(CoreError::Invalid(
            "Die Dateien haben sich seit der Vorschau geändert. Bitte Vorschau neu erstellen."
                .into(),
        ));
    }
    let title = format!(
        "{} {} {:03}",
        fresh.info.collection, fresh.info.slot_code, fresh.info.target.drawable
    );
    let mut extra = extra;
    if let serde_json::Value::Object(m) = &mut extra {
        m.insert(
            "indexChanges".into(),
            serde_json::to_value(&fresh.index_changes)?,
        );
        m.insert("mappingCsv".into(), mapping_csv(&fresh).into());
    }
    txn::execute(
        &change,
        &title,
        "variants",
        std::slice::from_ref(&fresh.info.resource_root),
        extra,
        backup_root,
        ctx,
    )
}
