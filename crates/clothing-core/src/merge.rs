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
    /// (component id, drawables) before the merge
    pub components: Vec<(u8, usize, usize)>,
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
    pub textures: usize,
    pub prop_mask: u8,
    pub owns_cloth: bool,
    pub files: Vec<PlannedFile>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MergePlan {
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
    created_files: Vec<String>,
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
            SlotKind::Component => t.ymt.add_drawable(comp_id, letters.len(), prop_mask, owns_cloth),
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
        source: source.display().to_string(),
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
    let fresh = plan_merge(Path::new(&plan.source), Path::new(&plan.target))?;
    let same = fresh.errors.is_empty()
        && fresh.targets.iter().map(|t| &t.ymt_hash).eq(plan.targets.iter().map(|t| &t.ymt_hash))
        && fresh.items.iter().map(|i| (i.files.len(), i.new_drawable)).eq(plan.items.iter().map(|i| (i.files.len(), i.new_drawable)));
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
            let idx = match it.kind {
                SlotKind::Component => y.add_drawable(it.slot_index, it.textures, it.prop_mask, it.owns_cloth),
                SlotKind::Prop => y.add_prop(it.slot_index, it.textures),
            }
            .map_err(|e| CoreError::Invalid(e.to_string()))?;
            if idx != it.new_drawable {
                return Err(CoreError::Invalid(format!("Nummer {idx} statt {} – Abbruch", it.new_drawable)));
            }
            touched = true;
        }
        if touched {
            let out = y.to_bytes().map_err(|e| CoreError::Invalid(e.to_string()))?;
            // Self-check: the written file must parse and contain the new entries.
            let check = PedVariationInfo::parse(&out).map_err(|e| CoreError::Invalid(format!("Selbsttest fehlgeschlagen: {e}")))?;
            for it in plan.items.iter().filter(|i| i.gender == t.gender) {
                let ok = match it.kind {
                    SlotKind::Component => check.drawable(it.slot_index, it.new_drawable).map(|d| d.textures.len()) == Some(it.textures),
                    SlotKind::Prop => check.prop_count(it.slot_index) > it.new_drawable,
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
        created_files: Vec::new(),
    };
    for (i, (p, _)) in new_ymts.iter().enumerate() {
        let bname = format!("{i}_{}", p.file_name().unwrap().to_string_lossy());
        std::fs::copy(p, bdir.join(&bname)).map_err(|e| CoreError::io(p, e))?;
        manifest.ymts.push((p.display().to_string(), bname));
    }
    fsutil::write_json_atomic(&bdir.join("merge.json"), &manifest)?;

    // Copy files
    let total = plan.items.iter().map(|i| i.files.len()).sum::<usize>() as u64;
    let mut done = 0u64;
    let rollback = |created: &[String], restore_ymts: bool| {
        for f in created.iter().rev() {
            let _ = std::fs::remove_file(f);
        }
        if restore_ymts {
            for (orig, bname) in &manifest.ymts {
                let _ = std::fs::copy(bdir.join(bname), orig);
            }
        }
    };
    let mut created: Vec<String> = Vec::new();
    for it in &plan.items {
        for f in &it.files {
            if let Err(e) = ctx.check().and_then(|_| copy_new(Path::new(&f.from), Path::new(&f.to))) {
                rollback(&created, false);
                return Err(e);
            }
            created.push(f.to.clone());
            done += 1;
            ctx.progress("copy", done, total);
        }
    }
    manifest.created_files = created.clone();
    fsutil::write_json_atomic(&bdir.join("merge.json"), &manifest)?;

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

/// Revert a merge using its backup folder.
pub fn undo_merge(backup_dir: &Path) -> Result<usize> {
    let manifest: BackupManifest = fsutil::read_json(&backup_dir.join("merge.json"))?;
    let mut removed = 0;
    for f in manifest.created_files.iter().rev() {
        if std::fs::remove_file(f).is_ok() {
            removed += 1;
        }
    }
    for (orig, bname) in &manifest.ymts {
        let data = std::fs::read(backup_dir.join(bname)).map_err(|e| CoreError::io(backup_dir.join(bname), e))?;
        fsutil::write_atomic(Path::new(orig), &data)?;
    }
    std::fs::rename(backup_dir, backup_dir.with_extension("undone")).ok();
    Ok(removed)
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
        .filter(|e| e.path().is_dir() && e.path().extension().is_none())
        .filter_map(|e| {
            let m: BackupManifest = fsutil::read_json(&e.path().join("merge.json")).ok()?;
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
