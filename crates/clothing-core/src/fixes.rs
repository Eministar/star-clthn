//! Automatic fixes for validation issues.
//!
//! Three safety levels:
//! * **Safe**: lossless only. Missing mip maps are added and level 0 stays
//!   byte-identical.
//! * **Standard**: also re-compresses uncompressed textures (BC7), scales
//!   textures that are not a power of two to the nearest power of two, and
//!   renames files to their canonical name.
//! * **Maximum**: also downscales textures larger than the configured limit.
//!
//! Workflow: [`plan_fixes`] builds a preview that changes nothing.
//! [`execute_fixes`] first checks that every file is unchanged since planning
//! (size, mtime, BLAKE3). It then copies the original into a backup folder, writes
//! atomically, and reads back and compares the result. [`undo_fixes`] restores
//! the originals, but only if the files are still in the state the fix left them.

use crate::error::{CoreError, Result};
use crate::fsutil;
use crate::jobs::JobCtx;
use crate::texstudio::MAX_YTD_BYTES;
use gta_formats::texture_format::TextureFormat;
use gta_formats::ytd_write::Dictionary;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use texture_tools::EncodeOptions;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum FixLevel {
    #[default]
    Safe,
    Standard,
    Maximum,
}

/// Codes the auto-fix handles and the minimum level for each.
pub fn fix_level_for(code: &str) -> Option<FixLevel> {
    Some(match code {
        "MISSING_MIPMAPS" => FixLevel::Safe,
        "UNCOMPRESSED_TEXTURE" | "NPOT_TEXTURE" | "NON_CANONICAL_NAME" => FixLevel::Standard,
        "OVERSIZED_TEXTURE" => FixLevel::Maximum,
        _ => return None,
    })
}

/// What happens to one texture.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", tag = "mode")]
pub enum TextureChange {
    /// Lossless: append mip maps, level 0 unchanged.
    AddMipmaps,
    /// Decode and encode again (lossy).
    Reencode {
        format: TextureFormat,
        max_edge: u32,
        power_of_two: bool,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TextureFix {
    pub texture: String,
    pub issues: Vec<String>,
    pub width: u32,
    pub height: u32,
    pub format: String,
    pub levels: u32,
    pub change: TextureChange,
    /// Expected result, e.g. "1024×1024 BC7, 9 Mips".
    pub result: String,
    pub lossy: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FixAction {
    pub file_id: i64,
    pub path: String,
    pub file_name: String,
    pub source_root: String,
    pub size: i64,
    pub mtime: i64,
    pub source_hash: String,
    pub textures: Vec<TextureFix>,
    /// New file name (same folder).
    pub rename_to: Option<String>,
    pub lossy: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NotFixed {
    pub code: String,
    pub count: usize,
    /// Why: "manual" (no automatic fix), "level" (needs a higher level) or a text.
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FixPlan {
    pub level: FixLevel,
    pub max_texture_size: u32,
    pub actions: Vec<FixAction>,
    pub not_fixed: Vec<NotFixed>,
    pub texture_count: usize,
    pub rename_count: usize,
    pub lossy_count: usize,
}

#[derive(Debug, Clone)]
struct TexRow {
    width: u32,
    height: u32,
    format: TextureFormat,
    format_name: String,
    levels: u32,
}

fn is_pow2(v: u32) -> bool {
    v > 0 && v & (v - 1) == 0
}

/// Decide the change for one texture from the issues that apply at `level`.
fn decide(
    t: &TexRow,
    codes: &[String],
    level: FixLevel,
    max_size: u32,
) -> std::result::Result<(TextureChange, Vec<String>), String> {
    let active: Vec<String> = codes
        .iter()
        .filter(|c| fix_level_for(c).is_some_and(|l| l <= level))
        .cloned()
        .collect();
    if active.is_empty() {
        return Err("level".into());
    }
    let only_mips = active.iter().all(|c| c == "MISSING_MIPMAPS");
    if only_mips {
        if !texture_tools::can_encode(t.format) {
            return Err(format!(
                "Format {} kann nicht erweitert werden",
                t.format_name
            ));
        }
        if t.format.is_block_compressed()
            && (!t.width.is_multiple_of(4) || !t.height.is_multiple_of(4))
        {
            return Err("Größe ist kein Vielfaches von 4".into());
        }
        return Ok((TextureChange::AddMipmaps, active));
    }
    let has = |c: &str| active.iter().any(|x| x == c);
    let format = if has("UNCOMPRESSED_TEXTURE") {
        TextureFormat::Bc7
    } else if texture_tools::can_encode(t.format) {
        t.format
    } else {
        return Err(format!(
            "Format {} kann nicht neu kodiert werden",
            t.format_name
        ));
    };
    let edge = t.width.max(t.height);
    let max_edge = if has("OVERSIZED_TEXTURE") {
        max_size.min(edge)
    } else {
        edge.next_power_of_two().max(4)
    };
    let power_of_two = has("NPOT_TEXTURE") || (is_pow2(t.width) && is_pow2(t.height));
    Ok((
        TextureChange::Reencode {
            format,
            max_edge,
            power_of_two,
        },
        active,
    ))
}

fn result_text(t: &TexRow, change: &TextureChange) -> String {
    match change {
        TextureChange::AddMipmaps => {
            let l = texture_tools::mip_levels(t.width, t.height, t.format, true);
            format!("{}×{} {}, {l} Mips", t.width, t.height, t.format_name)
        }
        TextureChange::Reencode {
            format,
            max_edge,
            power_of_two,
        } => {
            let (w, h) = texture_tools::target_size(t.width, t.height, *max_edge, *power_of_two);
            let l = texture_tools::mip_levels(w, h, *format, true);
            format!("{w}×{h} {}, {l} Mips", format.name())
        }
    }
}

// Read just the RSC7 header during planning. The actual output is checked again
// before committing, including for multi-texture dictionaries.
fn safe_mips_fit(
    path: &Path,
    rows: &BTreeMap<String, TexRow>,
    fixes: &[TextureFix],
) -> Option<bool> {
    use std::io::Read;
    let mut header = [0; 16];
    std::fs::File::open(path)
        .ok()?
        .read_exact(&mut header)
        .ok()?;
    let budget = gta_formats::rsc7::Rsc7Header::parse(&header)
        .ok()?
        .graphics_size();
    let mut bytes = 0u64;
    for (name, row) in rows {
        let levels = if fixes.iter().any(|f| f.texture == *name) {
            texture_tools::mip_levels(row.width, row.height, row.format, true) as u32
        } else {
            row.levels
        };
        bytes += row
            .format
            .total_size(row.width, row.height, levels)?
            .div_ceil(16)
            * 16;
    }
    Some(gta_formats::ytd_write::page_flags(bytes, 0).ok()?.1 <= budget)
}

/// Build a fix plan from the stored validation results. Changes nothing.
pub fn plan_fixes(conn: &Connection, level: FixLevel, max_texture_size: u32) -> Result<FixPlan> {
    let mut st = conn.prepare("SELECT code, params, file_ids FROM issues")?;
    let rows: Vec<(String, String, String)> = st
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<std::result::Result<_, _>>()?;

    // file -> texture -> codes ; file -> canonical name
    let mut tex_issues: BTreeMap<i64, BTreeMap<String, Vec<String>>> = BTreeMap::new();
    let mut renames: BTreeMap<i64, String> = BTreeMap::new();
    let mut not_fixed: BTreeMap<(String, String), usize> = BTreeMap::new();
    for (code, params, file_ids) in rows {
        let params: serde_json::Value = serde_json::from_str(&params).unwrap_or_default();
        let ids: Vec<i64> = serde_json::from_str(&file_ids).unwrap_or_default();
        match fix_level_for(&code) {
            None => *not_fixed.entry((code, "manual".into())).or_default() += 1,
            Some(l) if l > level && code == "NON_CANONICAL_NAME" => {
                *not_fixed.entry((code, "level".into())).or_default() += 1
            }
            Some(_) if code == "NON_CANONICAL_NAME" => {
                if let (Some(&id), Some(exp)) =
                    (ids.first(), params.get("expected").and_then(|v| v.as_str()))
                {
                    renames.insert(id, exp.to_string());
                }
            }
            Some(_) => {
                if let (Some(&id), Some(tex)) =
                    (ids.first(), params.get("texture").and_then(|v| v.as_str()))
                {
                    tex_issues
                        .entry(id)
                        .or_default()
                        .entry(tex.to_string())
                        .or_default()
                        .push(code);
                }
            }
        }
    }

    let mut file_ids: Vec<i64> = tex_issues.keys().chain(renames.keys()).copied().collect();
    file_ids.sort_unstable();
    file_ids.dedup();
    let mut fst = conn.prepare(
        "SELECT f.abs_path, f.file_name, f.size, f.mtime, s.root_path, f.hash FROM files f JOIN sources s ON s.id = f.source_id WHERE f.id = ?1",
    )?;
    let mut tst = conn.prepare("SELECT name, width, height, format, levels, format_raw FROM ytd_textures WHERE file_id = ?1")?;
    let mut actions = Vec::new();
    for id in file_ids {
        let Ok((path, file_name, size, mtime, root, source_hash)) = fst.query_row([id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
            ))
        }) else {
            continue;
        };
        let texrows: BTreeMap<String, TexRow> = tst
            .query_map([id], |r| {
                let f: String = r.get(3)?;
                Ok((
                    r.get::<_, String>(0)?,
                    TexRow {
                        width: r.get(1)?,
                        height: r.get(2)?,
                        format: TextureFormat::from_raw(r.get::<_, i64>(5)? as u32),
                        format_name: f,
                        levels: r.get(4)?,
                    },
                ))
            })?
            .collect::<std::result::Result<_, _>>()?;
        let mut textures = Vec::new();
        for (name, codes) in tex_issues.remove(&id).unwrap_or_default() {
            let Some(t) = texrows.get(&name) else {
                continue;
            };
            match decide(t, &codes, level, max_texture_size) {
                Ok((change, issues)) => {
                    let lossy = change != TextureChange::AddMipmaps;
                    // codes that apply only at a higher level stay listed as "level"
                    for c in codes.iter().filter(|c| !issues.contains(c)) {
                        *not_fixed.entry((c.clone(), "level".into())).or_default() += 1;
                    }
                    textures.push(TextureFix {
                        texture: name,
                        issues,
                        width: t.width,
                        height: t.height,
                        format: t.format_name.clone(),
                        levels: t.levels,
                        result: result_text(t, &change),
                        change,
                        lossy,
                    });
                }
                Err(reason) => {
                    for c in codes {
                        *not_fixed.entry((c, reason.clone())).or_default() += 1;
                    }
                }
            }
        }
        if level == FixLevel::Safe
            && !textures.is_empty()
            && safe_mips_fit(Path::new(&path), &texrows, &textures) != Some(true)
        {
            *not_fixed
                .entry((
                    "MISSING_MIPMAPS".into(),
                    "Grafikspeicherbedarf würde steigen oder ist unbekannt".into(),
                ))
                .or_default() += textures.len();
            continue;
        }
        let rename_to = renames.remove(&id).filter(|n| n != &file_name);
        if textures.is_empty() && rename_to.is_none() {
            continue;
        }
        let lossy = textures.iter().any(|t| t.lossy);
        actions.push(FixAction {
            file_id: id,
            path,
            file_name,
            source_root: root,
            size,
            mtime,
            source_hash,
            textures,
            rename_to,
            lossy,
        });
    }
    let not_fixed = not_fixed
        .into_iter()
        .map(|((code, reason), count)| NotFixed {
            code,
            count,
            reason,
        })
        .collect();
    Ok(FixPlan {
        level,
        max_texture_size,
        texture_count: actions.iter().map(|a| a.textures.len()).sum(),
        rename_count: actions.iter().filter(|a| a.rename_to.is_some()).count(),
        lossy_count: actions
            .iter()
            .flat_map(|a| &a.textures)
            .filter(|t| t.lossy)
            .count(),
        actions,
        not_fixed,
    })
}

// ---------------------------------------------------------------- execution

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FixedFile {
    /// Path before the fix.
    pub original_path: String,
    /// Path after the fix (differs on rename).
    pub path: String,
    /// Older rename-only runs may have no backup.
    pub backup_file: Option<String>,
    pub before: String,
    pub after: String,
    pub size_before: u64,
    pub size_after: u64,
    pub textures: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FixFailure {
    pub path: String,
    pub error: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FixManifest {
    pub created_at: String,
    pub level: FixLevel,
    pub files: Vec<FixedFile>,
    pub failed: Vec<FixFailure>,
    pub undone_at: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FixResult {
    pub backup_dir: Option<String>,
    pub files: Vec<FixedFile>,
    pub failed: Vec<FixFailure>,
    pub bytes_before: u64,
    pub bytes_after: u64,
    /// Source folders that need a re-import.
    pub source_roots: Vec<String>,
}

const MANIFEST: &str = "fixes.json";

fn hash(b: &[u8]) -> String {
    blake3::hash(b).to_hex().to_string()
}

fn mtime_ms(m: &std::fs::Metadata) -> i64 {
    m.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Apply the texture fixes to a dictionary in memory.
fn apply_textures(dict: &mut Dictionary, fixes: &[TextureFix]) -> Result<()> {
    for f in fixes {
        let i = dict
            .find(&f.texture)
            .ok_or_else(|| CoreError::NotFound(format!("Textur {}", f.texture)))?;
        let old = &dict.textures[i];
        let new = match &f.change {
            TextureChange::AddMipmaps => texture_tools::add_mipmaps(old)
                .map_err(|e| CoreError::Invalid(e.to_string()))?
                .ok_or_else(|| {
                    CoreError::Invalid(format!(
                        "{}: Mipmaps können nicht ergänzt werden",
                        f.texture
                    ))
                })?,
            TextureChange::Reencode {
                format,
                max_edge,
                power_of_two,
            } => {
                let img =
                    texture_tools::decode(old, 0).map_err(|e| CoreError::Invalid(e.to_string()))?;
                let opts = EncodeOptions {
                    format: Some(*format),
                    max_edge: Some(*max_edge),
                    power_of_two: *power_of_two,
                    mipmaps: true,
                    usage: old.usage(),
                    ..Default::default()
                };
                let (mut t, _) = texture_tools::encode(&img, &old.name, &opts)
                    .map_err(|e| CoreError::Invalid(e.to_string()))?;
                t.name = old.name.clone();
                t.name_bytes = old.name_bytes.clone();
                t.raw = old.raw;
                t
            }
        };
        dict.textures[i] = new;
    }
    Ok(())
}

/// Before/after preview of one planned texture fix (nothing is written).
/// Returns PNG bytes of both and the PSNR of the result against the original.
pub fn preview_texture_fix(
    path: &Path,
    fix: &TextureFix,
    max_edge: u32,
) -> Result<(Vec<u8>, Vec<u8>, f64)> {
    let data = fsutil::read_limited(path, MAX_YTD_BYTES).map_err(|e| CoreError::io(path, e))?;
    let dict = Dictionary::read(&data).map_err(|e| CoreError::Invalid(e.to_string()))?;
    let i = dict
        .find(&fix.texture)
        .ok_or_else(|| CoreError::NotFound(format!("Textur {}", fix.texture)))?;
    let mut after = dict.clone();
    apply_textures(&mut after, std::slice::from_ref(fix))?;
    let terr = |e: texture_tools::TexError| CoreError::Invalid(e.to_string());
    let a = texture_tools::decode(&dict.textures[i], 0).map_err(terr)?;
    let b = texture_tools::decode(&after.textures[i], 0).map_err(terr)?;
    let b_cmp = if (a.width(), a.height()) == (b.width(), b.height()) {
        b.clone()
    } else {
        image::imageops::resize(
            &b,
            a.width(),
            a.height(),
            image::imageops::FilterType::Triangle,
        )
    };
    let psnr = texture_tools::psnr(&a, &b_cmp);
    let pa = texture_tools::png_bytes(
        &texture_tools::preview(&dict.textures[i], max_edge).map_err(terr)?,
    )
    .map_err(terr)?;
    let pb = texture_tools::png_bytes(
        &texture_tools::preview(&after.textures[i], max_edge).map_err(terr)?,
    )
    .map_err(terr)?;
    Ok((pa, pb, psnr))
}

fn same_path_ignoring_case(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
}

fn fix_one(a: &FixAction, backup_dir: &Path, n: usize, manifest: &mut FixManifest) -> Result<()> {
    let path = PathBuf::from(&a.path);
    let meta = std::fs::metadata(&path).map_err(|e| CoreError::io(&path, e))?;
    if meta.len() as i64 != a.size || mtime_ms(&meta) != a.mtime {
        return Err(CoreError::Invalid(
            "Datei wurde seit der Analyse verändert – bitte neu analysieren".into(),
        ));
    }
    let original =
        fsutil::read_limited(&path, MAX_YTD_BYTES).map_err(|e| CoreError::io(&path, e))?;
    let before = hash(&original);
    if before != a.source_hash {
        return Err(CoreError::Invalid(
            "Dateiinhalt seit Import verändert".into(),
        ));
    }
    let mut target = path.clone();
    if let Some(name) = &a.rename_to {
        if name.contains(['/', '\\']) || name.is_empty() {
            return Err(CoreError::Invalid(format!("ungültiger Dateiname {name}")));
        }
        target = path.with_file_name(name);
        if target.exists() && !same_path_ignoring_case(&target, &path) {
            return Err(CoreError::AlreadyExists(target.display().to_string()));
        }
    }
    let mut written = original.clone();
    if !a.textures.is_empty() {
        let mut dict =
            Dictionary::read(&original).map_err(|e| CoreError::Invalid(e.to_string()))?;
        if let Some(slot) = crate::texstudio::file_slot(&path) {
            crate::texstudio::check_slot(
                slot,
                &path,
                dict.textures.iter().map(|t| t.name.as_str()),
            )?;
        }
        apply_textures(&mut dict, &a.textures)?;
        written = dict
            .write_verified()
            .map_err(|e| CoreError::Invalid(e.to_string()))?;
        let graphics = |bytes: &[u8]| {
            gta_formats::rsc7::Rsc7Header::parse(bytes)
                .map(|h| h.graphics_size())
                .map_err(|e| CoreError::Invalid(e.to_string()))
        };
        let size = graphics(&written)?;
        if size > graphics(&original)? && manifest.level == FixLevel::Safe {
            return Err(CoreError::Invalid(
                "Grafikspeicherbedarf würde steigen".into(),
            ));
        }
        if size > 16 * 1024 * 1024 && size > graphics(&original)? {
            return Err(CoreError::Invalid(
                "Grafikspeicher würde auf über 16 MiB steigen".into(),
            ));
        }
    }
    let b = backup_dir.join(format!("{n:05}_{}", a.file_name));
    fsutil::write_atomic(&b, &original)?;
    if std::fs::read(&b).map_err(|e| CoreError::io(&b, e))? != original {
        return Err(CoreError::Invalid("Sicherung weicht ab".into()));
    }
    let backup_file = Some(b.display().to_string());
    let record = FixedFile {
        original_path: a.path.clone(),
        path: target.display().to_string(),
        backup_file,
        before,
        after: hash(&written),
        size_before: original.len() as u64,
        size_after: written.len() as u64,
        textures: a.textures.len(),
    };
    // Persist recovery information before replacing anything.
    manifest.files.push(record);
    fsutil::write_json_atomic(&backup_dir.join(MANIFEST), manifest)?;
    if fsutil::read_limited(&path, MAX_YTD_BYTES).map_err(|e| CoreError::io(&path, e))? != original
    {
        return Err(CoreError::Invalid(
            "Datei während der Korrektur verändert".into(),
        ));
    }
    if target != path
        && target.try_exists().map_err(|e| CoreError::io(&target, e))?
        && !same_path_ignoring_case(&path, &target)
    {
        return Err(CoreError::AlreadyExists(target.display().to_string()));
    }
    // Rename first so a failed rename never leaves modified texture bytes behind.
    if target != path {
        std::fs::rename(&path, &target).map_err(|e| CoreError::io(&target, e))?;
    }
    if !a.textures.is_empty() {
        if let Err(e) = fsutil::write_atomic(&target, &written) {
            if target != path {
                std::fs::rename(&target, &path).map_err(|e| CoreError::io(&path, e))?;
            }
            return Err(e);
        }
        if std::fs::read(&target).map_err(|e| CoreError::io(&target, e))? != written {
            return Err(CoreError::Invalid("geschriebene Datei weicht ab".into()));
        }
    }
    Ok(())
}

/// Execute a plan. Each file is handled on its own; a failure skips only that file.
pub fn execute_fixes(plan: &FixPlan, backup_root: &Path, ctx: &JobCtx) -> Result<FixResult> {
    let dir = backup_root.join(format!(
        "{}_{}",
        chrono::Local::now().format("%Y%m%d_%H%M%S"),
        &uuid::Uuid::new_v4().simple().to_string()[..8]
    ));
    std::fs::create_dir_all(&dir).map_err(|e| CoreError::io(&dir, e))?;
    let mut manifest = FixManifest {
        created_at: chrono::Local::now().to_rfc3339(),
        level: plan.level,
        files: Vec::new(),
        failed: Vec::new(),
        undone_at: None,
    };
    fsutil::write_json_atomic(&dir.join(MANIFEST), &manifest)?;
    let total = plan.actions.len() as u64;
    let mut roots: Vec<String> = Vec::new();
    for (n, a) in plan.actions.iter().enumerate() {
        if ctx.is_cancelled() {
            break;
        }
        ctx.progress("fix", n as u64, total);
        let completed = manifest.files.len();
        match fix_one(a, &dir, n, &mut manifest) {
            Ok(()) => {
                if !roots.contains(&a.source_root) {
                    roots.push(a.source_root.clone());
                }
            }
            Err(e) => {
                if manifest.files.len() > completed {
                    let record = manifest.files.pop().unwrap();
                    if std::fs::read(&record.original_path)
                        .ok()
                        .is_none_or(|b| hash(&b) != record.before)
                    {
                        // Leave the journal and backup intact if rollback is uncertain.
                        return Err(e);
                    }
                }
                manifest.failed.push(FixFailure {
                    path: a.path.clone(),
                    error: e.to_string(),
                });
            }
        }
        // after every file so an interrupted run can still be undone
        fsutil::write_json_atomic(&dir.join(MANIFEST), &manifest)?;
    }
    ctx.progress("fix", total, total);
    let backup_dir = if manifest.files.is_empty() {
        let _ = std::fs::remove_dir_all(&dir);
        None
    } else {
        Some(dir.display().to_string())
    };
    Ok(FixResult {
        backup_dir,
        bytes_before: manifest.files.iter().map(|f| f.size_before).sum(),
        bytes_after: manifest.files.iter().map(|f| f.size_after).sum(),
        files: manifest.files,
        failed: manifest.failed,
        source_roots: roots,
    })
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FixUndoResult {
    pub restored: usize,
    /// Files that were changed after the fix and were left alone.
    pub skipped: Vec<String>,
    pub source_roots: Vec<String>,
}

/// Restore the originals of one fix run. Files changed after the fix are left alone.
pub fn undo_fixes(backup_dir: &Path, project_roots: &[String]) -> Result<FixUndoResult> {
    let mpath = backup_dir.join(MANIFEST);
    let mut m: FixManifest = fsutil::read_json(&mpath)?;
    if m.undone_at.is_some() {
        return Err(CoreError::Invalid(
            "Diese Korrektur wurde bereits rückgängig gemacht.".into(),
        ));
    }
    let mut restored = 0;
    let mut skipped = Vec::new();
    let mut roots = Vec::new();
    for f in m.files.iter().rev() {
        let now = Path::new(&f.path);
        let orig = Path::new(&f.original_path);
        let current = std::fs::read(now).ok().map(|b| hash(&b));
        if now == orig && current.as_deref() == Some(&f.before) {
            continue;
        }
        if current.as_deref() != Some(&f.after)
            && !(now != orig && current.as_deref() == Some(&f.before))
        {
            skipped.push(f.path.clone());
            continue;
        }
        let backup = f.backup_file.as_ref().and_then(|b| std::fs::read(b).ok());
        if f.backup_file.is_some() && backup.as_ref().is_none_or(|data| hash(data) != f.before) {
            skipped.push(f.path.clone());
            continue;
        }
        if now != orig {
            if orig.exists() && !same_path_ignoring_case(now, orig) {
                skipped.push(f.path.clone());
                continue;
            }
            std::fs::rename(now, orig).map_err(|e| CoreError::io(orig, e))?;
        }
        if let Some(data) = backup {
            if current.as_deref() != Some(&f.before) {
                if let Err(e) = fsutil::write_atomic(orig, &data) {
                    if now != orig {
                        std::fs::rename(orig, now).map_err(|e| CoreError::io(now, e))?;
                    }
                    return Err(e);
                }
            }
        }
        restored += 1;
        if let Some(r) = project_roots.iter().find(|r| orig.starts_with(r)) {
            if !roots.contains(r) {
                roots.push(r.clone());
            }
        }
    }
    if skipped.is_empty() {
        m.undone_at = Some(chrono::Local::now().to_rfc3339());
    } else {
        m.files.retain(|f| skipped.contains(&f.path));
    }
    fsutil::write_json_atomic(&mpath, &m)?;
    Ok(FixUndoResult {
        restored,
        skipped,
        source_roots: roots,
    })
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FixHistoryEntry {
    pub backup_dir: String,
    pub created_at: String,
    pub level: FixLevel,
    pub files: usize,
    pub failed: usize,
}

pub fn fix_history(backup_root: &Path) -> Vec<FixHistoryEntry> {
    let mut v: Vec<FixHistoryEntry> = std::fs::read_dir(backup_root)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let m: FixManifest = fsutil::read_json(&e.path().join(MANIFEST)).ok()?;
            if m.undone_at.is_some() || m.files.is_empty() {
                return None;
            }
            Some(FixHistoryEntry {
                backup_dir: e.path().display().to_string(),
                created_at: m.created_at,
                level: m.level,
                files: m.files.len(),
                failed: m.failed.len(),
            })
        })
        .collect();
    v.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    v
}
