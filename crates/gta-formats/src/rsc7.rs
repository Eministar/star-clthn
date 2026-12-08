//! RSC7 resource container (GTA V gen8 PC).
//!
//! Layout: 16 byte header (`RSC7` magic, version, system flags, graphics flags)
//! followed by a raw-deflate stream containing the system segment immediately
//! followed by the graphics segment. Segment sizes are encoded as page counts
//! in the flags (see [`size_from_flags`]).

use flate2::read::DeflateDecoder;
use std::io::Read;

pub const MAGIC: u32 = 0x3743_5352; // "RSC7" little endian
pub const HEADER_LEN: usize = 16;
/// Hard upper bound for a decompressed resource. Protects against
/// manipulated headers / decompression bombs.
pub const MAX_DECOMPRESSED: u64 = 1 << 30;

pub const SYSTEM_BASE: u64 = 0x5000_0000;
pub const GRAPHICS_BASE: u64 = 0x6000_0000;

/// Known resource versions for clothing related types.
pub const VERSION_YTD: u32 = 13;
pub const VERSION_YDD: u32 = 165;
pub const VERSION_YMT: u32 = 2;

#[derive(Debug, thiserror::Error)]
pub enum Rsc7Error {
    #[error("file is too small to be a resource")]
    TooSmall,
    #[error("not an RSC7 resource (magic 0x{0:08X}); the file may be damaged or encrypted (e.g. FiveM asset escrow, which is not supported)")]
    BadMagic(u32),
    #[error("declared resource size {0} bytes exceeds the safety limit")]
    TooLarge(u64),
    #[error("decompression failed: {0}")]
    Decompress(String),
    #[error("decompressed data is {actual} bytes, header declares {expected}")]
    SizeMismatch { expected: u64, actual: u64 },
    #[error("resource size {0} does not fit in a single page")]
    PageTooLarge(u64),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct Rsc7Header {
    pub version: u32,
    pub system_flags: u32,
    pub graphics_flags: u32,
}

impl Rsc7Header {
    pub fn parse(bytes: &[u8]) -> Result<Self, Rsc7Error> {
        if bytes.len() < HEADER_LEN {
            return Err(Rsc7Error::TooSmall);
        }
        let rd = |o: usize| u32::from_le_bytes(bytes[o..o + 4].try_into().unwrap());
        let magic = rd(0);
        if magic != MAGIC {
            return Err(Rsc7Error::BadMagic(magic));
        }
        Ok(Self {
            version: rd(4),
            system_flags: rd(8),
            graphics_flags: rd(12),
        })
    }

    pub fn system_size(&self) -> u64 {
        size_from_flags(self.system_flags)
    }
    pub fn graphics_size(&self) -> u64 {
        size_from_flags(self.graphics_flags)
    }

    pub fn to_bytes(&self) -> [u8; HEADER_LEN] {
        let mut b = [0u8; HEADER_LEN];
        b[0..4].copy_from_slice(&MAGIC.to_le_bytes());
        b[4..8].copy_from_slice(&self.version.to_le_bytes());
        b[8..12].copy_from_slice(&self.system_flags.to_le_bytes());
        b[12..16].copy_from_slice(&self.graphics_flags.to_le_bytes());
        b
    }
}

/// Decode a segment size from RSC7 page flags.
pub fn size_from_flags(flags: u32) -> u64 {
    let f = flags as u64;
    let s0 = (f >> 27) & 0x1;
    let s1 = ((f >> 26) & 0x1) << 1;
    let s2 = ((f >> 25) & 0x1) << 2;
    let s3 = ((f >> 24) & 0x1) << 3;
    let s4 = ((f >> 17) & 0x7F) << 4;
    let s5 = ((f >> 11) & 0x3F) << 5;
    let s6 = ((f >> 7) & 0xF) << 6;
    let s7 = ((f >> 5) & 0x3) << 7;
    let s8 = ((f >> 4) & 0x1) << 8;
    let base = 0x200u64 << (f & 0xF);
    base * (s0 + s1 + s2 + s3 + s4 + s5 + s6 + s7 + s8)
}

/// Encode flags describing a single page large enough for `size` bytes.
/// `version_nibble` is stored in the top 4 bits. Returns `(flags, page_size)`.
///
/// Used for synthetic test resources. A production writer must reproduce the
/// game's multi-page layout and is not part of this milestone.
pub fn single_page_flags(size: u64, version_nibble: u32) -> Result<(u32, u64), Rsc7Error> {
    for ss in 0..=15u32 {
        let page = 0x200u64 << ss;
        if page >= size.max(1) {
            return Ok((((version_nibble & 0xF) << 28) | (1 << 27) | ss, page));
        }
    }
    Err(Rsc7Error::PageTooLarge(size))
}

/// A decompressed resource.
pub struct Resource {
    pub header: Rsc7Header,
    pub system: Vec<u8>,
    pub graphics: Vec<u8>,
}

impl Resource {
    /// Decompress a full resource file held in memory.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, Rsc7Error> {
        let header = Rsc7Header::parse(bytes)?;
        let sys = header.system_size();
        let gfx = header.graphics_size();
        let total = sys + gfx;
        if total > MAX_DECOMPRESSED {
            return Err(Rsc7Error::TooLarge(total));
        }
        let mut out = Vec::with_capacity(total as usize);
        DeflateDecoder::new(&bytes[HEADER_LEN..])
            .take(total + 1)
            .read_to_end(&mut out)
            .map_err(|e| Rsc7Error::Decompress(e.to_string()))?;
        if out.len() as u64 != total {
            return Err(Rsc7Error::SizeMismatch {
                expected: total,
                actual: out.len() as u64,
            });
        }
        let graphics = out.split_off(sys as usize);
        Ok(Self {
            header,
            system: out,
            graphics,
        })
    }

    /// Resolve a virtual pointer to `(segment, offset)`.
    pub fn resolve(&self, ptr: u64) -> Option<(&[u8], usize)> {
        match ptr >> 28 {
            5 => Some((&self.system, (ptr - SYSTEM_BASE) as usize)),
            6 => Some((&self.graphics, (ptr - GRAPHICS_BASE) as usize)),
            _ => None,
        }
    }

    /// Compress a resource from raw segment data (single page per segment).
    /// Intended for tests and synthetic fixtures.
    pub fn build_single_page(
        version: u32,
        system: &[u8],
        graphics: &[u8],
    ) -> Result<Vec<u8>, Rsc7Error> {
        use flate2::write::DeflateEncoder;
        use std::io::Write;
        let (sf, sp) = single_page_flags(system.len() as u64, (version >> 4) & 0xF)?;
        let (gf, gp) = if graphics.is_empty() {
            (((version & 0xF) << 28), 0)
        } else {
            single_page_flags(graphics.len() as u64, version & 0xF)?
        };
        let header = Rsc7Header {
            version,
            system_flags: sf,
            graphics_flags: gf,
        };
        let mut payload = Vec::with_capacity((sp + gp) as usize);
        payload.extend_from_slice(system);
        payload.resize(sp as usize, 0);
        payload.extend_from_slice(graphics);
        payload.resize((sp + gp) as usize, 0);
        let mut enc = DeflateEncoder::new(Vec::new(), flate2::Compression::default());
        enc.write_all(&payload)
            .map_err(|e| Rsc7Error::Decompress(e.to_string()))?;
        let comp = enc
            .finish()
            .map_err(|e| Rsc7Error::Decompress(e.to_string()))?;
        let mut out = header.to_bytes().to_vec();
        out.extend_from_slice(&comp);
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flags_decode() {
        // single base page of 0x2000 (ss = 4)
        assert_eq!(size_from_flags((1 << 27) | 4), 0x2000);
        // two pages of 16*base
        assert_eq!(size_from_flags(2 << 17), 2 * 16 * 0x200);
        assert_eq!(size_from_flags(0), 0);
    }

    #[test]
    fn roundtrip_single_page() {
        let sys = vec![7u8; 1000];
        let gfx = vec![9u8; 3000];
        let bytes = Resource::build_single_page(VERSION_YTD, &sys, &gfx).unwrap();
        let r = Resource::from_bytes(&bytes).unwrap();
        assert_eq!(r.header.version, VERSION_YTD);
        assert_eq!(&r.system[..1000], &sys[..]);
        assert_eq!(&r.graphics[..3000], &gfx[..]);
        assert_eq!(r.system.len() as u64, r.header.system_size());
    }

    #[test]
    fn rejects_garbage() {
        assert!(matches!(
            Rsc7Header::parse(b"short"),
            Err(Rsc7Error::TooSmall)
        ));
        assert!(matches!(
            Rsc7Header::parse(&[0u8; 32]),
            Err(Rsc7Error::BadMagic(0))
        ));
        // Valid header, corrupt payload
        let mut bytes = Resource::build_single_page(VERSION_YTD, &[1; 100], &[]).unwrap();
        bytes.truncate(20);
        assert!(Resource::from_bytes(&bytes).is_err());
        // Header declaring an absurd size
        let h = Rsc7Header {
            version: 13,
            system_flags: 0x7F << 17 | 0xF,
            graphics_flags: 0x7F << 17 | 0xF,
        };
        let mut b = h.to_bytes().to_vec();
        b.extend_from_slice(&[0; 8]);
        assert!(matches!(
            Resource::from_bytes(&b),
            Err(Rsc7Error::TooLarge(_))
        ));
    }
}
