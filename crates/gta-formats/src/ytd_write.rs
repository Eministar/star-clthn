//! Texture dictionary (`.ytd`) reading with pixel data, and writing.
//!
//! The written layout follows the files produced by the community tools that
//! the game is known to load (verified against 3,107 real clothing YTDs):
//!
//! * one page per segment; system page 0x2000-aligned, graphics page the
//!   smallest power of two (≥ 0x2000) that holds all pixel data
//! * system segment: dictionary (0x40) at 0, page-info block (0x1020) at 0x40,
//!   then texture structs (0x90 each), names, pointer list and hash list,
//!   ordered by size (largest first), 16-byte aligned
//! * textures sorted by `joaat(lowercase name)`; the hash list holds those hashes
//! * graphics segment: pixel data of each texture (all mip levels, tightly
//!   packed), largest first, 16-byte aligned
//! * `stride` = bytes per pixel row (block row / 4 for BC formats)
//!
//! Unknown header fields of existing textures are preserved byte for byte.

use crate::meta::joaat_bytes;
use crate::rsc7::{Resource, Rsc7Error, Rsc7Header, GRAPHICS_BASE, SYSTEM_BASE, VERSION_YTD};
use crate::texture_format::TextureFormat;
use crate::ytd::YtdError;
use serde::Serialize;

pub const DICT_LEN: usize = 0x40;
pub const PAGES_INFO_LEN: usize = 0x1020;
pub const TEXTURE_LEN: usize = 0x90;
pub const MAX_TEXTURES: usize = 1024;
pub const MAX_DIMENSION: u16 = 16384;
pub const MAX_NAME_LEN: usize = 255;

/// `TextureUsage` values seen in clothing dictionaries (byte at struct offset 0x40).
pub const USAGE_DIFFUSE: u8 = 0x14;
pub const USAGE_NORMAL: u8 = 0x16;
pub const USAGE_SPECULAR: u8 = 0x17;

/// Header of a new texture as written by the tools most real clothing files
/// come from (2,040 of 3,107 sampled textures).
fn default_header(usage: u8) -> [u8; TEXTURE_LEN] {
    let mut h = [0u8; TEXTURE_LEN];
    h[0..4].copy_from_slice(&0xB6F0_EE97u32.to_le_bytes());
    h[0x30..0x34].copy_from_slice(&0x0080_0001u32.to_le_bytes());
    h[0x40] = usage;
    h
}

fn default_dict_header() -> [u8; DICT_LEN] {
    let mut d = [0u8; DICT_LEN];
    d[0..4].copy_from_slice(&0x4057_3510u32.to_le_bytes());
    d[4..8].copy_from_slice(&1u32.to_le_bytes());
    d[0x18..0x1C].copy_from_slice(&1u32.to_le_bytes());
    d
}

/// A texture with its pixel data (all mip levels, largest first).
#[derive(Clone, PartialEq, Serialize)]
pub struct TextureData {
    /// Display name (lossy for non-ASCII names of existing files).
    pub name: String,
    /// Name as stored in the file; written back unchanged.
    #[serde(skip)]
    pub name_bytes: Vec<u8>,
    pub width: u16,
    pub height: u16,
    pub format: TextureFormat,
    pub levels: u8,
    #[serde(skip)]
    pub data: Vec<u8>,
    /// Raw 0x90-byte struct of the source (pointers are rewritten on save).
    #[serde(skip)]
    pub raw: [u8; TEXTURE_LEN],
}

impl std::fmt::Debug for TextureData {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TextureData")
            .field("name", &self.name)
            .field("width", &self.width)
            .field("height", &self.height)
            .field("format", &self.format)
            .field("levels", &self.levels)
            .field("data_len", &self.data.len())
            .finish()
    }
}

impl TextureData {
    /// A new texture with default header fields.
    pub fn new(
        name: &str,
        width: u16,
        height: u16,
        format: TextureFormat,
        levels: u8,
        data: Vec<u8>,
        usage: u8,
    ) -> Self {
        Self {
            name: name.to_string(),
            name_bytes: name.as_bytes().to_vec(),
            width,
            height,
            format,
            levels,
            data,
            raw: default_header(usage),
        }
    }

    /// Rename (new names must be ASCII).
    pub fn set_name(&mut self, name: &str) -> Result<(), String> {
        if name.is_empty()
            || name.len() > MAX_NAME_LEN
            || !name.is_ascii()
            || name.bytes().any(|b| b == 0 || b.is_ascii_control())
        {
            return Err(format!(
                "ungültiger Texturname „{name}“ (1–255 ASCII-Zeichen)"
            ));
        }
        self.name = name.to_string();
        self.name_bytes = name.as_bytes().to_vec();
        Ok(())
    }

    pub fn usage(&self) -> u8 {
        self.raw[0x40]
    }

    /// Bytes per pixel row as stored in the `stride` field.
    pub fn stride(&self) -> Option<u16> {
        let s = if self.format.is_block_compressed() {
            self.format.level_size(self.width as u32, 4)? / 4
        } else {
            self.format.level_size(self.width as u32, 1)?
        };
        u16::try_from(s).ok()
    }

    /// Byte range of one mip level inside `data`.
    pub fn level_range(&self, level: u8) -> Option<std::ops::Range<usize>> {
        if level >= self.levels {
            return None;
        }
        let (w, h) = (self.width as u32, self.height as u32);
        let start = if level == 0 {
            0
        } else {
            self.format.total_size(w, h, level as u32)? as usize
        };
        let len = self
            .format
            .level_size((w >> level).max(1), (h >> level).max(1))? as usize;
        Some(start..start + len)
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.name_bytes.is_empty()
            || self.name_bytes.len() > MAX_NAME_LEN
            || self.name_bytes.contains(&0)
        {
            return Err(format!("ungültiger Texturname „{}“", self.name));
        }
        if self.width == 0
            || self.height == 0
            || self.width > MAX_DIMENSION
            || self.height > MAX_DIMENSION
        {
            return Err(format!(
                "{}: ungültige Größe {}×{}",
                self.name, self.width, self.height
            ));
        }
        if let TextureFormat::Unknown(v) = self.format {
            return Err(format!("{}: unbekanntes Format 0x{v:08X}", self.name));
        }
        if self.format.is_block_compressed()
            && (!self.width.is_multiple_of(4) || !self.height.is_multiple_of(4))
        {
            return Err(format!(
                "{}: BC-Formate brauchen Kantenlängen, die durch 4 teilbar sind ({}×{})",
                self.name, self.width, self.height
            ));
        }
        let max_levels =
            crate::texture_format::full_mip_count(self.width as u32, self.height as u32);
        if self.levels == 0 || self.levels as u32 > max_levels {
            return Err(format!(
                "{}: {} Mip-Stufen (erlaubt 1–{max_levels})",
                self.name, self.levels
            ));
        }
        let expected = self
            .format
            .total_size(self.width as u32, self.height as u32, self.levels as u32)
            .unwrap_or(0);
        if self.data.len() as u64 != expected {
            return Err(format!(
                "{}: {} Byte Pixeldaten, erwartet {expected}",
                self.name,
                self.data.len()
            ));
        }
        Ok(())
    }
}

/// A texture dictionary with pixel data.
#[derive(Debug, Clone, PartialEq)]
pub struct Dictionary {
    pub textures: Vec<TextureData>,
    /// Raw dictionary header (VFT etc.); pointers/counts are rewritten on save.
    pub raw: [u8; DICT_LEN],
}

impl Default for Dictionary {
    fn default() -> Self {
        Self {
            textures: Vec::new(),
            raw: default_dict_header(),
        }
    }
}

fn u16_at(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}
fn u32_at(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes(b[o..o + 4].try_into().unwrap())
}
fn u64_at(b: &[u8], o: usize) -> u64 {
    u64::from_le_bytes(b[o..o + 8].try_into().unwrap())
}

fn slice(res: &Resource, ptr: u64, len: usize) -> Result<&[u8], YtdError> {
    let (seg, off) = res.resolve(ptr).ok_or(YtdError::BadPointer(ptr))?;
    seg.get(off..off.checked_add(len).ok_or(YtdError::OutOfBounds(ptr))?)
        .ok_or(YtdError::OutOfBounds(ptr))
}

impl Dictionary {
    /// Read a `.ytd` including pixel data.
    pub fn read(bytes: &[u8]) -> Result<Self, YtdError> {
        Self::read_impl(bytes, false)
    }

    /// Keep unknown texture entries addressable by index in a read-only
    /// preview. Editing still requires a fully readable dictionary.
    pub fn read_preview(bytes: &[u8]) -> Result<Self, YtdError> {
        Self::read_impl(bytes, true)
    }

    fn read_impl(bytes: &[u8], preview: bool) -> Result<Self, YtdError> {
        let res = Resource::from_bytes(bytes)?;
        if res.header.version != VERSION_YTD {
            return Err(YtdError::Version(res.header.version));
        }
        let dict = slice(&res, SYSTEM_BASE, DICT_LEN)?;
        let mut raw = [0u8; DICT_LEN];
        raw.copy_from_slice(dict);
        let count = u16_at(dict, 0x38) as usize;
        if count > MAX_TEXTURES {
            return Err(YtdError::TooManyTextures(count));
        }
        // The writer regenerates lookup keys and 2D strides. Refuse layouts
        // that would silently change which texture a drawable references.
        let keys = if !preview && count > 0 {
            if u16_at(dict, 0x28) as usize != count {
                return Err(YtdError::Invalid(
                    "Abweichende Anzahl von Texturschlüsseln".into(),
                ));
            }
            Some(slice(&res, u64_at(dict, 0x20), count * 4)?)
        } else {
            None
        };
        let mut textures = Vec::with_capacity(count);
        let mut pixels_read = 0u64;
        if count > 0 {
            let ptrs = slice(&res, u64_at(dict, 0x30), count * 8)?;
            for i in 0..count {
                let tp = u64_at(ptrs, i * 8);
                let t = slice(&res, tp, TEXTURE_LEN)?;
                let mut traw = [0u8; TEXTURE_LEN];
                traw.copy_from_slice(t);
                let name_ptr = u64_at(t, 0x28);
                let name_bytes = {
                    let (seg, off) = res
                        .resolve(name_ptr)
                        .ok_or(YtdError::BadPointer(name_ptr))?;
                    let tail = seg.get(off..).ok_or(YtdError::OutOfBounds(name_ptr))?;
                    let end = tail
                        .iter()
                        .take(MAX_NAME_LEN + 1)
                        .position(|&b| b == 0)
                        .ok_or(YtdError::OutOfBounds(name_ptr))?;
                    tail[..end].to_vec()
                };
                // names of existing files may be Latin-1 (e.g. "ä"); show them correctly
                let name = match std::str::from_utf8(&name_bytes) {
                    Ok(s) => s.to_string(),
                    Err(_) => name_bytes.iter().map(|&b| b as char).collect(),
                };
                let (width, height) = (u16_at(t, 0x50), u16_at(t, 0x52));
                let format = TextureFormat::from_raw(u32_at(t, 0x58));
                let levels = t[0x5D];
                let data = match format.total_size(width.into(), height.into(), levels.into()) {
                    Some(size) => {
                        pixels_read += size;
                        if preview && pixels_read > 128 * 1024 * 1024 {
                            return Err(YtdError::Invalid(
                                "Die Texturdaten überschreiten das Vorschau-Limit.".into(),
                            ));
                        }
                        slice(&res, u64_at(t, 0x70), size as usize)?.to_vec()
                    }
                    None if preview && matches!(format, TextureFormat::Unknown(_)) => Vec::new(),
                    None => return Err(YtdError::OutOfBounds(tp)),
                };
                let texture = TextureData {
                    name,
                    name_bytes,
                    width,
                    height,
                    format,
                    levels,
                    data,
                    raw: traw,
                };
                if let Some(keys) = keys {
                    texture.validate().map_err(YtdError::Invalid)?;
                    if u32_at(keys, i * 4) != joaat_bytes(&texture.name_bytes)
                        || u16_at(t, 0x54) != 1
                        || texture.stride() != Some(u16_at(t, 0x56))
                    {
                        return Err(YtdError::Invalid(format!("{}: Texturschlüssel, Tiefe oder Zeilenbreite kann nicht erhalten werden", texture.name)));
                    }
                }
                textures.push(texture);
            }
        }
        Ok(Self { textures, raw })
    }

    pub fn find(&self, name: &str) -> Option<usize> {
        if let Some(index) = self.textures.iter().position(|t| t.name == name) {
            return Some(index);
        }
        let h = joaat_bytes(name.as_bytes());
        self.textures
            .iter()
            .position(|t| t.name.eq_ignore_ascii_case(name) && joaat_bytes(&t.name_bytes) == h)
    }

    /// Compare all mip bytes and texture identities after layout and compression.
    pub fn write_verified(&self) -> Result<Vec<u8>, YtdError> {
        let bytes = self.write()?;
        let check = Self::read(&bytes)?;
        if check.textures.len() != self.textures.len()
            || self.textures.iter().any(|a| {
                !check.textures.iter().any(|b| {
                    a.name_bytes == b.name_bytes
                        && a.width == b.width
                        && a.height == b.height
                        && a.format == b.format
                        && a.levels == b.levels
                        && a.usage() == b.usage()
                        && a.data == b.data
                })
            })
        {
            return Err(YtdError::Invalid("YTD-Selbsttest fehlgeschlagen".into()));
        }
        Ok(bytes)
    }

    /// Serialize to a `.ytd` file.
    pub fn write(&self) -> Result<Vec<u8>, YtdError> {
        let n = self.textures.len();
        if n > MAX_TEXTURES {
            return Err(YtdError::TooManyTextures(n));
        }
        for t in &self.textures {
            t.validate().map_err(YtdError::Invalid)?;
        }
        // sort by name hash; duplicate hashes are not allowed
        let mut order: Vec<(u32, usize)> = self
            .textures
            .iter()
            .enumerate()
            .map(|(i, t)| (joaat_bytes(&t.name_bytes), i))
            .collect();
        order.sort();
        for w in order.windows(2) {
            if w[0].0 == w[1].0 {
                return Err(YtdError::Invalid(format!(
                    "Texturnamen „{}“ und „{}“ ergeben denselben Hash",
                    self.textures[w[0].1].name, self.textures[w[1].1].name
                )));
            }
        }
        let sorted: Vec<&TextureData> = order.iter().map(|&(_, i)| &self.textures[i]).collect();

        // --- system layout
        enum Block {
            Tex(usize),
            Name(usize),
            List,
            Hashes,
        }
        let align = |v: usize| v.div_ceil(16) * 16;
        let mut blocks: Vec<(usize, Block)> = Vec::new();
        for i in 0..n {
            blocks.push((TEXTURE_LEN, Block::Tex(i)));
        }
        for (i, t) in sorted.iter().enumerate() {
            blocks.push((align(t.name_bytes.len() + 1), Block::Name(i)));
        }
        if n > 0 {
            blocks.push((align(n * 8), Block::List));
            blocks.push((align(n * 4), Block::Hashes));
        }
        blocks.sort_by_key(|b| std::cmp::Reverse(b.0)); // stable: largest first
        let mut pos = DICT_LEN + PAGES_INFO_LEN;
        let (mut tex_off, mut name_off, mut list_off, mut hash_off) =
            (vec![0; n], vec![0; n], 0, 0);
        for (len, b) in &blocks {
            match b {
                Block::Tex(i) => tex_off[*i] = pos,
                Block::Name(i) => name_off[*i] = pos,
                Block::List => list_off = pos,
                Block::Hashes => hash_off = pos,
            }
            pos += len;
        }
        let sys_len = pos;

        // --- graphics layout: largest first
        let mut gorder: Vec<usize> = (0..n).collect();
        gorder.sort_by(|&a, &b| sorted[b].data.len().cmp(&sorted[a].data.len()));
        let mut data_off = vec![0usize; n];
        let mut gpos = 0usize;
        for &i in &gorder {
            data_off[i] = gpos;
            gpos = align(gpos + sorted[i].data.len());
        }
        let gfx_len = gpos;

        let (sys_flags, sys_page) = page_flags(sys_len as u64, 0)?;
        let (gfx_flags, gfx_page) = if gfx_len == 0 {
            ((VERSION_YTD & 0xF) << 28, 0)
        } else {
            page_flags(gfx_len as u64, VERSION_YTD & 0xF)?
        };

        let mut sys = vec![0u8; sys_page as usize];
        let mut gfx = vec![0u8; gfx_page as usize];
        // dictionary
        sys[..DICT_LEN].copy_from_slice(&self.raw);
        sys[0x08..0x10].copy_from_slice(&(SYSTEM_BASE + DICT_LEN as u64).to_le_bytes());
        sys[0x20..0x28].copy_from_slice(
            &(if n > 0 {
                SYSTEM_BASE + hash_off as u64
            } else {
                0
            })
            .to_le_bytes(),
        );
        sys[0x28..0x2A].copy_from_slice(&(n as u16).to_le_bytes());
        sys[0x2A..0x2C].copy_from_slice(&(n as u16).to_le_bytes());
        sys[0x2C..0x30].fill(0);
        sys[0x30..0x38].copy_from_slice(
            &(if n > 0 {
                SYSTEM_BASE + list_off as u64
            } else {
                0
            })
            .to_le_bytes(),
        );
        sys[0x38..0x3A].copy_from_slice(&(n as u16).to_le_bytes());
        sys[0x3A..0x3C].copy_from_slice(&(n as u16).to_le_bytes());
        sys[0x3C..0x40].fill(0);
        // page info: one system page, one graphics page
        sys[DICT_LEN + 8] = 1;
        sys[DICT_LEN + 9] = u8::from(gfx_len > 0);
        for (i, t) in sorted.iter().enumerate() {
            let o = tex_off[i];
            let s = &mut sys[o..o + TEXTURE_LEN];
            s.copy_from_slice(&t.raw);
            s[0x28..0x30].copy_from_slice(&(SYSTEM_BASE + name_off[i] as u64).to_le_bytes());
            s[0x50..0x52].copy_from_slice(&t.width.to_le_bytes());
            s[0x52..0x54].copy_from_slice(&t.height.to_le_bytes());
            s[0x54..0x56].copy_from_slice(&1u16.to_le_bytes());
            let stride = t
                .stride()
                .ok_or_else(|| YtdError::Invalid(format!("{}: Zeilenbreite zu groß", t.name)))?;
            s[0x56..0x58].copy_from_slice(&stride.to_le_bytes());
            s[0x58..0x5C].copy_from_slice(&t.format.to_raw().to_le_bytes());
            s[0x5D] = t.levels;
            s[0x70..0x78].copy_from_slice(&(GRAPHICS_BASE + data_off[i] as u64).to_le_bytes());
            sys[name_off[i]..name_off[i] + t.name_bytes.len()].copy_from_slice(&t.name_bytes);
            sys[list_off + i * 8..list_off + i * 8 + 8]
                .copy_from_slice(&(SYSTEM_BASE + o as u64).to_le_bytes());
            sys[hash_off + i * 4..hash_off + i * 4 + 4].copy_from_slice(&order[i].0.to_le_bytes());
            gfx[data_off[i]..data_off[i] + t.data.len()].copy_from_slice(&t.data);
        }
        let header = Rsc7Header {
            version: VERSION_YTD,
            system_flags: sys_flags,
            graphics_flags: gfx_flags,
        };
        compress(header, &sys, &gfx).map_err(YtdError::Resource)
    }
}

/// Single-page flags as written by the tools real clothing files come from:
/// one page of `16 * (0x200 << ss)` bytes (bit 17), minimum 0x2000.
pub fn page_flags(size: u64, version_nibble: u32) -> Result<(u32, u64), Rsc7Error> {
    for ss in 0..=15u32 {
        let page = 0x2000u64 << ss;
        if page >= size.max(1) {
            return Ok((((version_nibble & 0xF) << 28) | (1 << 17) | ss, page));
        }
    }
    Err(Rsc7Error::PageTooLarge(size))
}

fn compress(header: Rsc7Header, sys: &[u8], gfx: &[u8]) -> Result<Vec<u8>, Rsc7Error> {
    use flate2::write::DeflateEncoder;
    use std::io::Write;
    let mut enc = DeflateEncoder::new(
        Vec::with_capacity((sys.len() + gfx.len()) / 2),
        flate2::Compression::default(),
    );
    enc.write_all(sys)
        .and_then(|_| enc.write_all(gfx))
        .map_err(|e| Rsc7Error::Decompress(e.to_string()))?;
    let comp = enc
        .finish()
        .map_err(|e| Rsc7Error::Decompress(e.to_string()))?;
    let mut out = header.to_bytes().to_vec();
    out.extend_from_slice(&comp);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tex(name: &str, w: u16, h: u16, f: TextureFormat, levels: u8, fill: u8) -> TextureData {
        let size = f.total_size(w as u32, h as u32, levels as u32).unwrap() as usize;
        TextureData::new(name, w, h, f, levels, vec![fill; size], USAGE_DIFFUSE)
    }

    #[test]
    fn write_read_roundtrip() {
        let mut d = Dictionary::default();
        d.textures
            .push(tex("asd", 1024, 1024, TextureFormat::Dxt5, 9, 7));
        d.textures.push(tex(
            "accs_diff_009_a_uni",
            1024,
            1024,
            TextureFormat::Dxt1,
            9,
            9,
        ));
        let bytes = d.write().unwrap();
        let r = Dictionary::read(&bytes).unwrap();
        // sorted by hash: accs_diff_009_a_uni (0x5d2dcdab) before asd (0xabd6fbf8)
        assert_eq!(
            r.textures
                .iter()
                .map(|t| t.name.as_str())
                .collect::<Vec<_>>(),
            ["accs_diff_009_a_uni", "asd"]
        );
        assert_eq!(r.textures[1].data, d.textures[0].data);
        assert_eq!(r.textures[0].data, d.textures[1].data);
        // the plain reader agrees
        let p = crate::ytd::parse(&bytes).unwrap();
        assert_eq!(p.textures[1].stride, 1024);
        assert_eq!(p.textures[0].stride, 512);
        // layout as in real files: largest pixel data first, dxt5 at 0, dxt1 after
        assert_eq!(p.textures[1].data_offset, Some(0));
        assert_eq!(p.textures[0].data_offset, Some(0x155550));
        let res = Resource::from_bytes(&bytes).unwrap();
        assert_eq!(res.system.len(), 0x2000);
        assert_eq!(res.graphics.len(), 0x200000);
        assert_eq!(res.header.system_flags, 0x20000);
        assert_eq!(res.header.graphics_flags, 0xD002_0008);
        assert_eq!(
            u32::from_le_bytes(res.system[0x20..0x24].try_into().unwrap()) as u64 >> 28,
            5
        );
        // rewriting what was read is byte-identical
        assert_eq!(r.write().unwrap(), bytes);
    }

    #[test]
    fn inconsistent_lookup_is_preview_only() {
        let mut d = Dictionary::default();
        d.textures.push(tex(
            "feet_diff_004_a_uni",
            64,
            64,
            TextureFormat::Dxt1,
            1,
            7,
        ));
        let mut res = Resource::from_bytes(&d.write_verified().unwrap()).unwrap();
        let off = (u64_at(&res.system, 0x20) - SYSTEM_BASE) as usize;
        res.system[off] ^= 1;
        let bytes = compress(res.header, &res.system, &res.graphics).unwrap();
        assert!(Dictionary::read_preview(&bytes).is_ok());
        assert!(Dictionary::read(&bytes).is_err());
    }

    #[test]
    fn validation() {
        let mut d = Dictionary::default();
        d.textures.push(tex("a", 64, 64, TextureFormat::Dxt1, 1, 0));
        d.textures[0].data.pop();
        assert!(d.write().is_err());
        let mut d = Dictionary::default();
        d.textures.push(tex("x", 64, 64, TextureFormat::Dxt1, 1, 0));
        d.textures.push(tex("X", 64, 64, TextureFormat::Dxt1, 1, 0));
        assert!(d.write().is_err(), "same hash (case-insensitive)");
        assert!(tex("ok", 4, 4, TextureFormat::Dxt1, 1, 0)
            .set_name("grün")
            .is_err());
        let mut d = Dictionary::default();
        d.textures
            .push(tex("odd", 64, 64, TextureFormat::Dxt1, 1, 0));
        d.textures[0].width = 62;
        assert!(d.write().is_err());
        let mut d = Dictionary::default();
        d.textures
            .push(tex("lv", 64, 64, TextureFormat::A8R8G8B8, 1, 0));
        d.textures[0].levels = 8;
        assert!(d.write().is_err());
        assert!(Dictionary::default().write().is_ok(), "empty dictionary");
    }

    #[test]
    fn level_ranges() {
        let t = tex("m", 16, 8, TextureFormat::Dxt1, 3, 0);
        assert_eq!(t.level_range(0), Some(0..64));
        assert_eq!(t.level_range(1), Some(64..80));
        assert_eq!(t.level_range(2), Some(80..88));
        assert_eq!(t.level_range(3), None);
    }
}
