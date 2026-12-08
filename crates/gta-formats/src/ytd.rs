//! Texture dictionary (`.ytd`, `rage::pgDictionary<grcTexture>`, resource version 13).
//!
//! Reads the list of textures with name, dimensions, format and mip levels.
//! Pixel data is located but not decoded here.

use crate::rsc7::{Resource, Rsc7Error, VERSION_YTD};
use crate::texture_format::TextureFormat;
use serde::Serialize;

const MAX_TEXTURES: usize = 4096;
const TEXTURE_STRUCT_LEN: usize = 0x90;

#[derive(Debug, thiserror::Error)]
pub enum YtdError {
    #[error(transparent)]
    Resource(#[from] Rsc7Error),
    #[error("unexpected resource version {0} (expected {VERSION_YTD})")]
    Version(u32),
    #[error("invalid pointer 0x{0:X}")]
    BadPointer(u64),
    #[error("structure out of bounds at 0x{0:X}")]
    OutOfBounds(u64),
    #[error("too many textures ({0})")]
    TooManyTextures(usize),
    #[error("{0}")]
    Invalid(String),
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct YtdTexture {
    pub name: String,
    pub width: u16,
    pub height: u16,
    pub depth: u16,
    pub stride: u16,
    pub format: TextureFormat,
    pub levels: u8,
    /// Expected byte size of the full mip chain (if the format is known).
    pub data_size: Option<u64>,
    /// Graphics segment offset of pixel data.
    pub data_offset: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TextureDictionary {
    pub version: u32,
    pub textures: Vec<YtdTexture>,
}

fn slice(res: &Resource, ptr: u64, len: usize) -> Result<&[u8], YtdError> {
    let (seg, off) = res.resolve(ptr).ok_or(YtdError::BadPointer(ptr))?;
    seg.get(off..off.checked_add(len).ok_or(YtdError::OutOfBounds(ptr))?)
        .ok_or(YtdError::OutOfBounds(ptr))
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

fn c_string(res: &Resource, ptr: u64) -> Result<String, YtdError> {
    if ptr == 0 {
        return Ok(String::new());
    }
    let (seg, off) = res.resolve(ptr).ok_or(YtdError::BadPointer(ptr))?;
    let tail = seg.get(off..).ok_or(YtdError::OutOfBounds(ptr))?;
    let end = tail
        .iter()
        .take(256)
        .position(|&b| b == 0)
        .ok_or(YtdError::OutOfBounds(ptr))?;
    Ok(String::from_utf8_lossy(&tail[..end]).into_owned())
}

pub fn parse(bytes: &[u8]) -> Result<TextureDictionary, YtdError> {
    let res = Resource::from_bytes(bytes)?;
    parse_resource(&res)
}

pub fn parse_resource(res: &Resource) -> Result<TextureDictionary, YtdError> {
    if res.header.version != VERSION_YTD {
        return Err(YtdError::Version(res.header.version));
    }
    let dict = slice(res, crate::rsc7::SYSTEM_BASE, 0x40)?;
    let tex_list_ptr = u64_at(dict, 0x30);
    let count = u16_at(dict, 0x38) as usize;
    if count > MAX_TEXTURES {
        return Err(YtdError::TooManyTextures(count));
    }
    let mut textures = Vec::with_capacity(count);
    if count == 0 {
        return Ok(TextureDictionary {
            version: res.header.version,
            textures,
        });
    }
    let ptrs = slice(res, tex_list_ptr, count * 8)?;
    for i in 0..count {
        let tp = u64_at(ptrs, i * 8);
        let t = slice(res, tp, TEXTURE_STRUCT_LEN)?;
        let name = c_string(res, u64_at(t, 0x28))?;
        let width = u16_at(t, 0x50);
        let height = u16_at(t, 0x52);
        let depth = u16_at(t, 0x54);
        let stride = u16_at(t, 0x56);
        let format = TextureFormat::from_raw(u32_at(t, 0x58));
        let levels = t[0x5D];
        let data_ptr = u64_at(t, 0x70);
        let data_offset = (data_ptr >> 28 == 6).then(|| data_ptr - crate::rsc7::GRAPHICS_BASE);
        textures.push(YtdTexture {
            name,
            width,
            height,
            depth,
            stride,
            format,
            levels,
            data_size: format.total_size(width as u32, height as u32, levels as u32),
            data_offset,
        });
    }
    Ok(TextureDictionary {
        version: res.header.version,
        textures,
    })
}

/// Synthetic YTD generation for tests and benchmarks.
///
/// The produced files follow the layout read by [`parse`] but use a single
/// page per segment and zeroed pixel data. They are **not** intended to be
/// loaded by the game.
#[doc(hidden)]
pub mod synthetic {
    use super::*;

    pub struct Spec<'a> {
        pub name: &'a str,
        pub width: u16,
        pub height: u16,
        pub format: TextureFormat,
        pub levels: u8,
    }

    fn align(v: usize, a: usize) -> usize {
        v.div_ceil(a) * a
    }

    pub fn build(textures: &[Spec<'_>]) -> Vec<u8> {
        let n = textures.len();
        let hashes_off = 0x40;
        let ptrs_off = align(hashes_off + n * 4, 16);
        let structs_off = align(ptrs_off + n * 8, 16);
        let names_off = structs_off + n * TEXTURE_STRUCT_LEN;
        let mut sys = vec![0u8; names_off];
        let mut gfx = Vec::new();
        let sb = crate::rsc7::SYSTEM_BASE;
        let gb = crate::rsc7::GRAPHICS_BASE;
        // dictionary header
        sys[0x18..0x1C].copy_from_slice(&1u32.to_le_bytes());
        sys[0x20..0x28].copy_from_slice(&(sb + hashes_off as u64).to_le_bytes());
        sys[0x28..0x2A].copy_from_slice(&(n as u16).to_le_bytes());
        sys[0x2A..0x2C].copy_from_slice(&(n as u16).to_le_bytes());
        sys[0x30..0x38].copy_from_slice(&(sb + ptrs_off as u64).to_le_bytes());
        sys[0x38..0x3A].copy_from_slice(&(n as u16).to_le_bytes());
        sys[0x3A..0x3C].copy_from_slice(&(n as u16).to_le_bytes());
        for (i, t) in textures.iter().enumerate() {
            let so = structs_off + i * TEXTURE_STRUCT_LEN;
            sys[ptrs_off + i * 8..ptrs_off + i * 8 + 8]
                .copy_from_slice(&(sb + so as u64).to_le_bytes());
            let name_ptr = sb + sys.len() as u64;
            sys.extend_from_slice(t.name.as_bytes());
            sys.push(0);
            let data_off = align(gfx.len(), 16);
            let size = t
                .format
                .total_size(t.width as u32, t.height as u32, t.levels as u32)
                .unwrap_or(0);
            gfx.resize(data_off + size as usize, 0);
            let s = &mut sys[so..so + TEXTURE_STRUCT_LEN];
            s[0x04..0x08].copy_from_slice(&1u32.to_le_bytes());
            s[0x28..0x30].copy_from_slice(&name_ptr.to_le_bytes());
            s[0x30..0x32].copy_from_slice(&1u16.to_le_bytes());
            s[0x50..0x52].copy_from_slice(&t.width.to_le_bytes());
            s[0x52..0x54].copy_from_slice(&t.height.to_le_bytes());
            s[0x54..0x56].copy_from_slice(&1u16.to_le_bytes());
            s[0x58..0x5C].copy_from_slice(&t.format.to_raw().to_le_bytes());
            s[0x5D] = t.levels;
            s[0x70..0x78].copy_from_slice(&(gb + data_off as u64).to_le_bytes());
        }
        Resource::build_single_page(VERSION_YTD, &sys, &gfx).expect("synthetic ytd too large")
    }
}

#[cfg(test)]
mod tests {
    use super::synthetic::{build, Spec};
    use super::*;

    #[test]
    fn roundtrip_synthetic() {
        let bytes = build(&[
            Spec {
                name: "jbib_diff_000_a_uni",
                width: 1024,
                height: 1024,
                format: TextureFormat::Dxt5,
                levels: 11,
            },
            Spec {
                name: "jbib_normal_000",
                width: 512,
                height: 256,
                format: TextureFormat::Ati2,
                levels: 1,
            },
        ]);
        let d = parse(&bytes).unwrap();
        assert_eq!(d.textures.len(), 2);
        assert_eq!(d.textures[0].name, "jbib_diff_000_a_uni");
        assert_eq!(d.textures[0].width, 1024);
        assert_eq!(d.textures[0].format, TextureFormat::Dxt5);
        assert_eq!(d.textures[0].levels, 11);
        assert_eq!(d.textures[1].format, TextureFormat::Ati2);
        assert_eq!(d.textures[1].height, 256);
        assert_eq!(d.textures[1].data_size, Some(512 * 256));
    }

    #[test]
    fn empty_dictionary() {
        let d = parse(&build(&[])).unwrap();
        assert!(d.textures.is_empty());
    }

    #[test]
    fn rejects_wrong_version_and_bad_pointers() {
        let bytes = Resource::build_single_page(165, &[0u8; 0x40], &[]).unwrap();
        assert!(matches!(parse(&bytes), Err(YtdError::Version(165))));
        let mut sys = vec![0u8; 0x40];
        sys[0x30..0x38].copy_from_slice(&0x5000_FFFFu64.to_le_bytes());
        sys[0x38] = 3;
        let bytes = Resource::build_single_page(VERSION_YTD, &sys, &[]).unwrap();
        assert!(parse(&bytes).is_err());
    }
}
