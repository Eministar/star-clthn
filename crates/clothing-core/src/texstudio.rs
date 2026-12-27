//! Texture Studio: edit one texture dictionary (`.ytd`) in memory and save it
//! safely, plus batch conversion of images into `.ytd` files.
//!
//! Safety rules:
//! * nothing is written until [`Studio::save`]; overwriting a file always
//!   copies the previous version into the backup folder first
//! * the written file is read back and compared before the call returns
//! * conversions never overwrite existing files

pub mod generate;
pub mod layers;

use crate::error::{CoreError, Result};
use crate::fsutil;
use crate::jobs::JobCtx;
use gta_formats::naming::{self, Slot};
use gta_formats::texture_format::TextureFormat;

use gta_formats::ytd_write::{Dictionary, TextureData};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use texture_tools::{EncodeOptions, EncodeReport};

/// Largest `.ytd` the studio opens.
pub const MAX_YTD_BYTES: u64 = 512 * 1024 * 1024;
const UNDO_STEPS: usize = 10;

pub(crate) fn file_slot(path: &Path) -> Option<Slot> {
    naming::parse_file_name(path.file_name()?.to_str()?, None)
        .ok()
        .map(|n| n.slot)
}

/// Drawable numbers can change on import. Recognisable diffuse slots must agree.
pub(crate) fn check_slot<'a>(
    slot: Slot,
    path: &Path,
    names: impl Iterator<Item = &'a str>,
) -> Result<()> {
    for source in file_slot(path).into_iter().chain(names.filter_map(|name| {
        let lower = name.to_ascii_lowercase();
        let body = lower.rsplit('^').next()?;
        let (prefix, _) = body.split_once("_diff_")?;
        Slot::from_code(prefix)
    })) {
        if source != slot {
            return Err(CoreError::Invalid(format!(
                "{}: Textur für {} passt nicht zu {}",
                path.display(),
                source.code(),
                slot.code()
            )));
        }
    }
    Ok(())
}

pub(crate) fn check_texture_file(path: &Path, slot: Slot) -> Result<()> {
    let bytes = fsutil::read_limited(path, MAX_YTD_BYTES).map_err(|e| CoreError::io(path, e))?;
    let dict = gta_formats::ytd::parse(&bytes).map_err(ytd_err)?;
    if dict.textures.is_empty() {
        return Err(CoreError::Invalid(format!("{}: leere YTD", path.display())));
    }
    check_slot(slot, path, dict.textures.iter().map(|t| t.name.as_str()))
}

fn tex_err(e: texture_tools::TexError) -> CoreError {
    CoreError::Invalid(e.to_string())
}
fn ytd_err(e: gta_formats::ytd::YtdError) -> CoreError {
    CoreError::Invalid(e.to_string())
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StudioTexture {
    pub content_hash: String,
    pub index: usize,
    pub name: String,
    pub width: u16,
    pub height: u16,
    pub format: TextureFormat,
    pub format_name: String,
    pub levels: u8,
    pub bytes: u64,
    pub usage: u8,
    /// Hints such as "no mip maps", "uncompressed".
    pub hints: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StudioInfo {
    pub path: Option<String>,
    pub textures: Vec<StudioTexture>,
    pub total_bytes: u64,
    pub dirty: bool,
    pub can_undo: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveResult {
    pub path: String,
    pub bytes: u64,
    pub backup: Option<String>,
}

/// Hints for one texture (shown in the UI and used by the optimizer).
pub fn hints(t: &TextureData) -> Vec<String> {
    let mut h = Vec::new();
    if !t.width.is_power_of_two() || !t.height.is_power_of_two() {
        h.push("Kantenlänge keine Zweierpotenz".into());
    }
    if t.levels == 1 && t.width.max(t.height) > 64 {
        h.push("keine Mipmaps".into());
    }
    if !t.format.is_block_compressed() && t.width.max(t.height) >= 256 {
        h.push(format!(
            "unkomprimiert ({:.1} MB)",
            t.data.len() as f64 / 1_048_576.0
        ));
    }
    if t.width.max(t.height) > 4096 {
        h.push("größer als 4096 px".into());
    }
    h
}

fn describe(i: usize, t: &TextureData) -> StudioTexture {
    StudioTexture {
        content_hash: blake3::hash(&t.data).to_hex().to_string(),
        index: i,
        name: t.name.clone(),
        width: t.width,
        height: t.height,
        format: t.format,
        format_name: t.format.name(),
        levels: t.levels,
        bytes: t.data.len() as u64,
        usage: t.usage(),
        hints: hints(t),
    }
}

/// ASCII texture name from a file name: `jbib_diff_000_a_uni.png` -> `jbib_diff_000_a_uni`.
pub fn texture_name_from_path(p: &Path) -> String {
    let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("texture");
    let s: String = stem
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let s = s.trim_matches('_');
    if s.is_empty() {
        "texture".into()
    } else {
        s.chars().take(64).collect()
    }
}

/// An open texture dictionary.
#[derive(Default)]
pub struct Studio {
    path: Option<PathBuf>,
    dict: Dictionary,
    dirty: bool,
    opened_hash: Option<blake3::Hash>,
    undo: Vec<Dictionary>,
}

impl Studio {
    pub fn new_empty() -> Self {
        Self::default()
    }

    pub fn open(path: &Path) -> Result<Self> {
        let bytes =
            fsutil::read_limited(path, MAX_YTD_BYTES).map_err(|e| CoreError::io(path, e))?;
        let dict = Dictionary::read(&bytes).map_err(ytd_err)?;
        Ok(Self {
            path: Some(path.to_path_buf()),
            dict,
            dirty: false,
            opened_hash: Some(blake3::hash(&bytes)),
            undo: Vec::new(),
        })
    }

    pub fn info(&self) -> StudioInfo {
        StudioInfo {
            path: self.path.as_ref().map(|p| p.display().to_string()),
            textures: self
                .dict
                .textures
                .iter()
                .enumerate()
                .map(|(i, t)| describe(i, t))
                .collect(),
            total_bytes: self.dict.textures.iter().map(|t| t.data.len() as u64).sum(),
            dirty: self.dirty,
            can_undo: !self.undo.is_empty(),
        }
    }

    pub fn dictionary(&self) -> &Dictionary {
        &self.dict
    }

    fn texture(&self, index: usize) -> Result<&TextureData> {
        self.dict
            .textures
            .get(index)
            .ok_or_else(|| CoreError::NotFound(format!("Textur {index}")))
    }

    /// Record the current state for undo, then mark dirty.
    fn checkpoint(&mut self) {
        self.undo.push(self.dict.clone());
        if self.undo.len() > UNDO_STEPS {
            self.undo.remove(0);
        }
        self.dirty = true;
    }

    pub fn undo(&mut self) -> bool {
        match self.undo.pop() {
            Some(d) => {
                self.dict = d;
                self.dirty = true;
                true
            }
            None => false,
        }
    }

    /// PNG preview of a texture, scaled to `max_edge`.
    pub fn preview_png(&self, index: usize, max_edge: u32) -> Result<Vec<u8>> {
        let img = texture_tools::preview(self.texture(index)?, max_edge.clamp(16, 4096))
            .map_err(tex_err)?;
        texture_tools::png_bytes(&img).map_err(tex_err)
    }

    fn unique_name(&self, base: &str, except: Option<usize>) -> String {
        let taken = |n: &str| {
            self.dict.textures.iter().enumerate().any(|(i, t)| {
                Some(i) != except
                    && gta_formats::meta::joaat(n) == gta_formats::meta::joaat_bytes(&t.name_bytes)
            })
        };
        if !taken(base) {
            return base.to_string();
        }
        (2..)
            .map(|n| format!("{base}_{n}"))
            .find(|c| !taken(c))
            .unwrap()
    }

    /// Add images as new textures.
    pub fn add_images(
        &mut self,
        files: &[PathBuf],
        opts: &EncodeOptions,
    ) -> Result<Vec<EncodeReport>> {
        if self.dict.textures.len() + files.len() > gta_formats::ytd_write::MAX_TEXTURES {
            return Err(CoreError::Invalid("zu viele Texturen in einer YTD".into()));
        }
        // encode everything first: a failing file changes nothing
        let mut out = Vec::new();
        for f in files {
            let (t, r) =
                texture_tools::import_file(f, &texture_name_from_path(f), opts).map_err(tex_err)?;
            out.push((t, r));
        }
        self.checkpoint();
        let mut reports = Vec::new();
        for (mut t, r) in out {
            let name = self.unique_name(&t.name, None);
            t.set_name(&name).map_err(CoreError::Invalid)?;
            self.dict.textures.push(t);
            reports.push(r);
        }
        Ok(reports)
    }

    /// Replace the pixels of a texture with an image; name and header fields stay.
    pub fn replace(
        &mut self,
        index: usize,
        file: &Path,
        opts: &EncodeOptions,
    ) -> Result<EncodeReport> {
        let old = self.texture(index)?.clone();
        let opts = EncodeOptions {
            usage: old.usage(),
            ..opts.clone()
        };
        let (mut t, r) = texture_tools::import_file(file, &old.name, &opts).map_err(tex_err)?;
        t.name = old.name.clone();
        t.name_bytes = old.name_bytes.clone();
        t.raw = old.raw;
        self.checkpoint();
        self.dict.textures[index] = t;
        Ok(r)
    }

    pub fn composite(&mut self, index:usize, name:&str, original:&str, png:&[u8], opts:&EncodeOptions)->Result<EncodeReport>{
        let old=self.texture(index)?;
        if old.name!=name || blake3::hash(&old.data).to_hex().as_str()!=original {
            return Err(CoreError::Invalid("Textur wurde zwischenzeitlich verändert".into()));
        }
        let dimensions=(u32::from(old.width),u32::from(old.height));
        if png.len()>96*1024*1024 || dimensions.0.max(dimensions.1)>4096 ||
            image::ImageReader::with_format(std::io::Cursor::new(png),image::ImageFormat::Png).into_dimensions().ok()!=Some(dimensions){
            return Err(CoreError::Invalid("Ungültige PNG-Größe".into()));
        }
        let img=image::load_from_memory_with_format(png,image::ImageFormat::Png).map_err(|e|CoreError::Invalid(e.to_string()))?.into_rgba8();
        let options=EncodeOptions{usage:old.usage(),..opts.clone()};
        let (mut t,report)=texture_tools::encode(&img,name,&options).map_err(tex_err)?;
        t.name_bytes=old.name_bytes.clone();
        t.raw=old.raw;
        self.checkpoint();
        self.dict.textures[index]=t;
        Ok(report)
    }

    /// Re-compress textures (decode the largest level, encode with `opts`).
    pub fn recompress(
        &mut self,
        indices: &[usize],
        opts: &EncodeOptions,
    ) -> Result<Vec<(usize, EncodeReport)>> {
        let mut out = Vec::new();
        for &i in indices {
            let old = self.texture(i)?;
            let img = texture_tools::decode(old, 0).map_err(tex_err)?;
            let opts = EncodeOptions {
                usage: old.usage(),
                ..opts.clone()
            };
            let (mut t, r) = texture_tools::encode(&img, &old.name, &opts).map_err(tex_err)?;
            t.name = old.name.clone();
            t.name_bytes = old.name_bytes.clone();
            t.raw = old.raw;
            out.push((i, t, r));
        }
        self.checkpoint();
        Ok(out
            .into_iter()
            .map(|(i, t, r)| {
                self.dict.textures[i] = t;
                (i, r)
            })
            .collect())
    }

    pub fn rename(&mut self, index: usize, name: &str) -> Result<()> {
        self.texture(index)?;
        let name = name.trim();
        if self.unique_name(name, Some(index)) != name {
            return Err(CoreError::AlreadyExists(format!("Textur „{name}“")));
        }
        let mut t = self.dict.textures[index].clone();
        t.set_name(name).map_err(CoreError::Invalid)?;
        self.checkpoint();
        self.dict.textures[index] = t;
        Ok(())
    }

    pub fn remove(&mut self, index: usize) -> Result<()> {
        self.texture(index)?;
        self.checkpoint();
        self.dict.textures.remove(index);
        Ok(())
    }

    /// Export one texture as `.png` or `.dds` (by extension). Never overwrites.
    pub fn export(&self, index: usize, path: &Path, overwrite: bool) -> Result<()> {
        let t = self.texture(index)?;
        if path.exists() && !overwrite {
            return Err(CoreError::AlreadyExists(path.display().to_string()));
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let data = match ext.as_str() {
            "png" => texture_tools::png_bytes(&texture_tools::decode(t, 0).map_err(tex_err)?)
                .map_err(tex_err)?,
            "dds" => texture_tools::to_dds(t).map_err(tex_err)?,
            "ytd" => {
                let d = Dictionary {
                    textures: vec![t.clone()],
                    ..Default::default()
                };
                d.write_verified().map_err(ytd_err)?
            }
            _ => return Err(CoreError::Invalid("Export als .png, .dds oder .ytd".into())),
        };
        fsutil::write_atomic(path, &data)
    }

    /// Save to `path` (default: the opened file). An existing file is copied
    /// into `backup_root` first. The result is read back and verified.
    pub fn save(&mut self, path: Option<&Path>, backup_root: &Path) -> Result<SaveResult> {
        let target = path
            .map(Path::to_path_buf)
            .or_else(|| self.path.clone())
            .ok_or_else(|| CoreError::Invalid("kein Speicherort".into()))?;
        if self.dict.textures.is_empty() {
            return Err(CoreError::Invalid(
                "Eine YTD ohne Texturen wird nicht gespeichert".into(),
            ));
        }
        if let Some(slot) = file_slot(&target) {
            check_slot(
                slot,
                &target,
                self.dict.textures.iter().map(|t| t.name.as_str()),
            )?;
        }
        let bytes = self.dict.write_verified().map_err(ytd_err)?;
        if self.path.as_ref() == Some(&target) {
            let current = fsutil::read_limited(&target, MAX_YTD_BYTES)
                .map_err(|e| CoreError::io(&target, e))?;
            if self.opened_hash != Some(blake3::hash(&current)) {
                return Err(CoreError::Invalid("YTD wurde extern geändert. Bitte neu öffnen oder unter anderem Namen speichern.".into()));
            }
        }
        let backup = if target.exists() {
            let dir = backup_root.join(format!(
                "{}_{}",
                chrono::Local::now().format("%Y%m%d_%H%M%S"),
                &uuid::Uuid::new_v4().simple().to_string()[..8]
            ));
            std::fs::create_dir_all(&dir).map_err(|e| CoreError::io(&dir, e))?;
            let b = dir.join(target.file_name().unwrap_or_default());
            std::fs::copy(&target, &b).map_err(|e| CoreError::io(&b, e))?;
            std::fs::write(dir.join("original_path.txt"), target.display().to_string())
                .map_err(|e| CoreError::io(&dir, e))?;
            Some(b.display().to_string())
        } else {
            None
        };
        fsutil::write_atomic(&target, &bytes)?;
        let written = std::fs::read(&target).map_err(|e| CoreError::io(&target, e))?;
        if written != bytes {
            return Err(CoreError::Invalid(format!(
                "{}: geschriebene Datei weicht ab",
                target.display()
            )));
        }
        self.opened_hash = Some(blake3::hash(&bytes));
        self.path = Some(target.clone());
        self.dirty = false;
        Ok(SaveResult {
            path: target.display().to_string(),
            bytes: bytes.len() as u64,
            backup,
        })
    }
}

// ------------------------------------------------------------------ batch conversion

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConvertedFile {
    pub source: String,
    pub output: Option<String>,
    pub report: Option<EncodeReport>,
    pub error: Option<String>,
}

/// Convert images into one `.ytd` each (`<stem>.ytd`, texture name = stem).
/// Existing files are never overwritten: such entries get an error.
pub fn convert_images(
    files: &[PathBuf],
    out_dir: &Path,
    opts: &EncodeOptions,
    ctx: &JobCtx,
) -> Result<Vec<ConvertedFile>> {
    std::fs::create_dir_all(out_dir).map_err(|e| CoreError::io(out_dir, e))?;
    let mut out = Vec::new();
    let total = files.len() as u64;
    for (i, f) in files.iter().enumerate() {
        ctx.check()?;
        ctx.progress("convert", i as u64, total);
        let name = texture_name_from_path(f);
        let dest = out_dir.join(format!("{name}.ytd"));
        let mut entry = ConvertedFile {
            source: f.display().to_string(),
            output: None,
            report: None,
            error: None,
        };
        if dest.exists() {
            entry.error = Some(format!(
                "{} existiert bereits – nicht überschrieben",
                dest.display()
            ));
            out.push(entry);
            continue;
        }
        let res = texture_tools::import_file(f, &name, opts)
            .map_err(tex_err)
            .and_then(|(t, r)| {
                let d = Dictionary {
                    textures: vec![t],
                    ..Default::default()
                };
                let bytes = d.write_verified().map_err(ytd_err)?;
                if dest.exists() {
                    return Err(CoreError::AlreadyExists(dest.display().to_string()));
                }
                fsutil::write_atomic(&dest, &bytes)?;
                Ok(r)
            });
        match res {
            Ok(r) => {
                entry.output = Some(dest.display().to_string());
                entry.report = Some(r);
            }
            Err(e) => entry.error = Some(e.to_string()),
        }
        out.push(entry);
    }
    ctx.progress("done", total, total);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(dir: &Path, name: &str, w: u32, h: u32) -> PathBuf {
        let p = dir.join(name);
        image::RgbaImage::from_fn(w, h, |x, y| image::Rgba([x as u8, y as u8, 90, 255]))
            .save(&p)
            .unwrap();
        p
    }

    #[test]
    fn layer_composite_preserves_identity_and_refuses_stale_edits() {
        let tmp=tempfile::tempdir().unwrap();
        let file=png(tmp.path(),"patch.png",64,64);
        let mut s=Studio::new_empty();
        let opts=EncodeOptions::default();
        s.add_images(std::slice::from_ref(&file),&opts).unwrap();
        let old=s.dictionary().textures[0].clone();
        let hash=s.info().textures[0].content_hash.clone();
        let img=image::RgbaImage::from_pixel(64,64,image::Rgba([255,0,0,255]));
        let bytes=texture_tools::png_bytes(&img).unwrap();
        s.composite(0,&old.name,&hash,&bytes,&opts).unwrap();
        assert_eq!(s.dictionary().textures[0].name_bytes,old.name_bytes);
        assert!(s.composite(0,&old.name,&hash,&bytes,&opts).is_err());
        assert!(s.undo());
        assert_eq!(s.dictionary().textures[0],old);
    }

    #[test]
    fn studio_edit_save_and_backup() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path();
        let (a, b) = (png(d, "red shirt.png", 128, 128), png(d, "b.png", 64, 32));
        let mut s = Studio::new_empty();
        let r = s
            .add_images(&[a.clone(), b.clone()], &EncodeOptions::default())
            .unwrap();
        assert_eq!(r.len(), 2);
        assert_eq!(s.info().textures[0].name, "red_shirt");
        // same image again gets a unique name
        s.add_images(std::slice::from_ref(&a), &EncodeOptions::default())
            .unwrap();
        assert_eq!(s.info().textures[2].name, "red_shirt_2");
        assert!(s.rename(2, "b").is_err(), "duplicate name");
        s.rename(2, "logo").unwrap();
        s.remove(1).unwrap();
        assert!(s.undo());
        assert_eq!(s.info().textures.len(), 3);
        s.remove(1).unwrap();
        let ytd = d.join("out.ytd");
        let r = s.save(Some(&ytd), &d.join("bk")).unwrap();
        assert!(r.backup.is_none());
        let reopened = Studio::open(&ytd).unwrap();
        let names: Vec<String> = reopened
            .info()
            .textures
            .iter()
            .map(|t| t.name.clone())
            .collect();
        assert_eq!(names.len(), 2);
        assert!(names.contains(&"logo".to_string()) && names.contains(&"red_shirt".to_string()));
        // overwrite keeps a backup of the previous version
        let before = std::fs::read(&ytd).unwrap();
        let mut s2 = reopened;
        s2.replace(
            0,
            &b,
            &EncodeOptions {
                profile: texture_tools::Profile::Quality,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(s2.info().textures[0].format, TextureFormat::Bc7);
        let r2 = s2.save(None, &d.join("bk")).unwrap();
        assert_eq!(std::fs::read(r2.backup.unwrap()).unwrap(), before);
        assert!(
            s.save(None, &d.join("bk")).is_err(),
            "stale editor must not overwrite s2"
        );
        // export never overwrites by default
        s2.export(0, &d.join("t.png"), false).unwrap();
        assert!(s2.export(0, &d.join("t.png"), false).is_err());
        s2.export(0, &d.join("t.dds"), false).unwrap();
        // a failing import changes nothing
        let n = s2.info().textures.len();
        std::fs::write(d.join("bad.png"), b"x").unwrap();
        assert!(s2
            .add_images(&[a, d.join("bad.png")], &EncodeOptions::default())
            .is_err());
        assert_eq!(s2.info().textures.len(), n);
    }

    #[test]
    fn batch_convert_never_overwrites() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path();
        let a = png(d, "jbib_diff_000_a_uni.png", 256, 256);
        let out = d.join("out");
        let r = convert_images(
            std::slice::from_ref(&a),
            &out,
            &EncodeOptions::default(),
            &JobCtx::detached(),
        )
        .unwrap();
        assert!(r[0].error.is_none(), "{:?}", r[0].error);
        let t =
            gta_formats::ytd::parse(&std::fs::read(out.join("jbib_diff_000_a_uni.ytd")).unwrap())
                .unwrap();
        assert_eq!(t.textures[0].name, "jbib_diff_000_a_uni");
        let r = convert_images(&[a], &out, &EncodeOptions::default(), &JobCtx::detached()).unwrap();
        assert!(r[0]
            .error
            .as_deref()
            .unwrap()
            .contains("nicht überschrieben"));
    }
}
