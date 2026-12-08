//! Binary RAGE meta resources (`.ymt` with RSC7 version 2).
//!
//! Layout of the system segment:
//!
//! ```text
//! 0x00  rage::Meta header (0x70)        – pointers to structure/enum infos, block table, name
//! 0x70  pages info                       – page counts (filled again on write)
//!       structure infos + entries        – schema (kept byte-identical)
//!       enum infos + entries             – schema (kept byte-identical)
//!       block table (n × 16)             – { struct name hash, length, data pointer }
//!       data blocks                      – one block per structure type
//!       name string
//! ```
//!
//! Pointers *between* data blocks are `MetaPOINTER`s: `(block_index + 1) | (offset << 12)`.
//! They are independent of the absolute position of a block, so blocks can be
//! re-laid out freely. Everything before the block table (the schema) is kept
//! byte-for-byte; only the block table, the blocks and the name are rewritten.
//!
//! Page rule: no block may cross a page boundary. The writer uses pages of
//! equal size (`0x2000 << n`), encoded through the 16×base page class.

use crate::rsc7::{Resource, Rsc7Error, Rsc7Header, SYSTEM_BASE, VERSION_YMT};

#[derive(Debug, thiserror::Error)]
pub enum MetaError {
    #[error(transparent)]
    Resource(#[from] Rsc7Error),
    #[error("unexpected resource version {0} (expected {VERSION_YMT} for binary meta)")]
    Version(u32),
    #[error("meta structure out of bounds at 0x{0:X}")]
    OutOfBounds(u64),
    #[error("unsupported meta layout: {0}")]
    Unsupported(String),
    #[error("structure type 0x{0:08X} is not declared in this file's schema")]
    MissingStructInfo(u32),
    #[error("resource too large for the meta writer ({0} bytes)")]
    TooLarge(u64),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    pub struct_hash: u32,
    pub data: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct StructInfo {
    pub name_hash: u32,
    pub size: u32,
}

#[derive(Debug, Clone)]
pub struct Meta {
    /// Bytes `0 .. block table` of the original system segment (header + schema).
    prefix: Vec<u8>,
    pub root_block: usize,
    pub name: String,
    pub blocks: Vec<Block>,
    pub structs: Vec<StructInfo>,
}

fn rd_u16(b: &[u8], o: usize) -> Result<u16, MetaError> {
    b.get(o..o + 2)
        .map(|s| u16::from_le_bytes([s[0], s[1]]))
        .ok_or(MetaError::OutOfBounds(o as u64))
}
fn rd_u32(b: &[u8], o: usize) -> Result<u32, MetaError> {
    b.get(o..o + 4)
        .map(|s| u32::from_le_bytes(s.try_into().unwrap()))
        .ok_or(MetaError::OutOfBounds(o as u64))
}
fn rd_u64(b: &[u8], o: usize) -> Result<u64, MetaError> {
    b.get(o..o + 8)
        .map(|s| u64::from_le_bytes(s.try_into().unwrap()))
        .ok_or(MetaError::OutOfBounds(o as u64))
}
fn sys_off(ptr: u64) -> Result<usize, MetaError> {
    if ptr >> 28 != 5 {
        return Err(MetaError::Unsupported(format!(
            "pointer 0x{ptr:X} outside system segment"
        )));
    }
    Ok((ptr - SYSTEM_BASE) as usize)
}

/// Encode a MetaPOINTER (block index is 0-based).
pub fn meta_pointer(block: usize, offset: usize) -> u32 {
    ((block as u32 + 1) & 0xFFF) | ((offset as u32) << 12)
}

/// Decode a MetaPOINTER into (0-based block index, offset). `None` for null.
pub fn decode_pointer(p: u32) -> Option<(usize, usize)> {
    if p == 0 {
        return None;
    }
    let b = (p & 0xFFF) as usize;
    if b == 0 {
        return None;
    }
    Some((b - 1, (p >> 12) as usize))
}

impl Meta {
    pub fn parse(bytes: &[u8]) -> Result<Meta, MetaError> {
        let res = Resource::from_bytes(bytes)?;
        if res.header.version != VERSION_YMT {
            return Err(MetaError::Version(res.header.version));
        }
        let s = &res.system;
        let root_block = rd_u32(s, 0x1C)? as usize;
        let structs_ptr = rd_u64(s, 0x20)?;
        let blocks_ptr = rd_u64(s, 0x30)?;
        let name_ptr = rd_u64(s, 0x38)?;
        let enc_ptr = rd_u64(s, 0x40)?;
        let n_structs = rd_u16(s, 0x48)? as usize;
        let n_blocks = rd_u16(s, 0x4C)? as usize;
        if enc_ptr != 0 {
            return Err(MetaError::Unsupported("encrypted strings section".into()));
        }
        if root_block == 0 || root_block > n_blocks {
            return Err(MetaError::Unsupported(format!(
                "root block index {root_block}"
            )));
        }
        let table = sys_off(blocks_ptr)?;
        let mut structs = Vec::with_capacity(n_structs);
        if n_structs > 0 {
            let so = sys_off(structs_ptr)?;
            for i in 0..n_structs {
                let b = so + i * 0x20;
                structs.push(StructInfo {
                    name_hash: rd_u32(s, b)?,
                    size: rd_u32(s, b + 0x18)?,
                });
            }
        }
        let mut blocks = Vec::with_capacity(n_blocks);
        for i in 0..n_blocks {
            let b = table + i * 16;
            let hash = rd_u32(s, b)?;
            let len = rd_u32(s, b + 4)? as usize;
            let off = sys_off(rd_u64(s, b + 8)?)?;
            if off < table + n_blocks * 16 {
                return Err(MetaError::Unsupported(
                    "data block placed before the block table".into(),
                ));
            }
            let data = s
                .get(off..off + len)
                .ok_or(MetaError::OutOfBounds(off as u64))?
                .to_vec();
            blocks.push(Block {
                struct_hash: hash,
                data,
            });
        }
        let name = if name_ptr != 0 {
            let o = sys_off(name_ptr)?;
            let tail = s.get(o..).ok_or(MetaError::OutOfBounds(o as u64))?;
            let end = tail
                .iter()
                .take(256)
                .position(|&c| c == 0)
                .ok_or(MetaError::OutOfBounds(o as u64))?;
            String::from_utf8_lossy(&tail[..end]).into_owned()
        } else {
            String::new()
        };
        Ok(Meta {
            prefix: s[..table].to_vec(),
            root_block: root_block - 1,
            name,
            blocks,
            structs,
        })
    }

    /// Create a meta file from a schema prefix (see [`crate::ymt_schema`]).
    /// `blocks[root_block]` is the root structure.
    pub fn from_schema(
        prefix: Vec<u8>,
        name: &str,
        root_block: usize,
        blocks: Vec<Block>,
    ) -> Result<Meta, MetaError> {
        let n_structs = rd_u16(&prefix, 0x48)? as usize;
        let so = sys_off(rd_u64(&prefix, 0x20)?)?;
        let mut structs = Vec::with_capacity(n_structs);
        for i in 0..n_structs {
            let b = so + i * 0x20;
            structs.push(StructInfo {
                name_hash: rd_u32(&prefix, b)?,
                size: rd_u32(&prefix, b + 0x18)?,
            });
        }
        if root_block >= blocks.len() {
            return Err(MetaError::Unsupported("root block out of range".into()));
        }
        Ok(Meta {
            prefix,
            root_block,
            name: name.to_string(),
            blocks,
            structs,
        })
    }

    /// Header + schema bytes in front of the block table.
    pub fn prefix(&self) -> &[u8] {
        &self.prefix
    }

    pub fn struct_size(&self, hash: u32) -> Option<u32> {
        self.structs
            .iter()
            .find(|s| s.name_hash == hash)
            .map(|s| s.size)
    }

    pub fn block_index(&self, hash: u32) -> Option<usize> {
        self.blocks.iter().position(|b| b.struct_hash == hash)
    }

    /// Serialise to a complete RSC7 file.
    pub fn to_bytes(&self) -> Result<Vec<u8>, MetaError> {
        let largest = self
            .blocks
            .iter()
            .map(|b| b.data.len())
            .chain([self.prefix.len() + 16 * self.blocks.len() + 16])
            .max()
            .unwrap_or(0);
        let mut page = 0x2000usize;
        let mut shift = 0u32;
        while page < largest {
            page <<= 1;
            shift += 1;
            if shift > 15 {
                return Err(MetaError::TooLarge(largest as u64));
            }
        }
        let align16 = |v: usize| (v + 15) & !15;
        let place = |cursor: usize, len: usize| -> usize {
            let start = align16(cursor);
            if len > 0 && start / page != (start + len - 1) / page {
                start.div_ceil(page) * page
            } else {
                start
            }
        };

        let mut sys = self.prefix.clone();
        let table_off = place(sys.len(), self.blocks.len() * 16);
        sys.resize(table_off + self.blocks.len() * 16, 0);
        let mut offsets = Vec::with_capacity(self.blocks.len());
        for b in &self.blocks {
            let off = place(sys.len(), b.data.len());
            sys.resize(off, 0);
            sys.extend_from_slice(&b.data);
            offsets.push(off);
        }
        let name_off = if self.name.is_empty() {
            0
        } else {
            let off = place(sys.len(), self.name.len() + 1);
            sys.resize(off, 0);
            sys.extend_from_slice(self.name.as_bytes());
            sys.push(0);
            off
        };
        for (i, b) in self.blocks.iter().enumerate() {
            let t = table_off + i * 16;
            sys[t..t + 4].copy_from_slice(&b.struct_hash.to_le_bytes());
            sys[t + 4..t + 8].copy_from_slice(&(b.data.len() as u32).to_le_bytes());
            sys[t + 8..t + 16].copy_from_slice(&(SYSTEM_BASE + offsets[i] as u64).to_le_bytes());
        }
        sys[0x1C..0x20].copy_from_slice(&((self.root_block + 1) as u32).to_le_bytes());
        sys[0x30..0x38].copy_from_slice(&(SYSTEM_BASE + table_off as u64).to_le_bytes());
        let np = if name_off == 0 {
            0
        } else {
            SYSTEM_BASE + name_off as u64
        };
        sys[0x38..0x40].copy_from_slice(&np.to_le_bytes());
        sys[0x4C..0x4E].copy_from_slice(&(self.blocks.len() as u16).to_le_bytes());

        let pages = sys.len().div_ceil(page).max(1);
        if pages > 0x7F {
            return Err(MetaError::TooLarge(sys.len() as u64));
        }
        sys.resize(pages * page, 0);
        // pages info: system page count at +8, graphics page count at +9
        let pinfo = rd_u64(&sys, 0x08)?;
        if pinfo != 0 {
            let p = sys_off(pinfo)?;
            if p + 10 <= self.prefix.len() {
                sys[p + 8] = pages as u8;
                sys[p + 9] = 0;
            }
        }
        // 16×base page class: base = 0x200 << shift, page = 16 × base.
        let sys_flags = ((pages as u32) << 17) | shift;
        let gfx_flags = (VERSION_YMT & 0xF) << 28;
        let header = Rsc7Header {
            version: VERSION_YMT,
            system_flags: sys_flags,
            graphics_flags: gfx_flags,
        };
        debug_assert_eq!(header.system_size(), sys.len() as u64);
        use flate2::write::DeflateEncoder;
        use std::io::Write;
        let mut enc = DeflateEncoder::new(Vec::new(), flate2::Compression::best());
        enc.write_all(&sys)
            .map_err(|e| Rsc7Error::Decompress(e.to_string()))?;
        let comp = enc
            .finish()
            .map_err(|e| Rsc7Error::Decompress(e.to_string()))?;
        let mut out = header.to_bytes().to_vec();
        out.extend_from_slice(&comp);
        Ok(out)
    }
}

/// Jenkins one-at-a-time hash as used by RAGE (`joaat`), lower-cases ASCII.
pub fn joaat(s: &str) -> u32 {
    joaat_bytes(s.as_bytes())
}

/// [`joaat`] over raw bytes (lower-cases ASCII only).
pub fn joaat_bytes(s: &[u8]) -> u32 {
    let mut h: u32 = 0;
    for &b in s {
        h = h.wrapping_add(b.to_ascii_lowercase() as u32);
        h = h.wrapping_add(h << 10);
        h ^= h >> 6;
    }
    h = h.wrapping_add(h << 3);
    h ^= h >> 11;
    h.wrapping_add(h << 15)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pointers() {
        let p = meta_pointer(2, 0x210);
        assert_eq!(p, 0x0021_0003);
        assert_eq!(decode_pointer(p), Some((2, 0x210)));
        assert_eq!(decode_pointer(0), None);
    }

    #[test]
    fn joaat_known_values() {
        assert_eq!(joaat("adder"), 0xB779_A091);
        assert_eq!(joaat("ADDER"), 0xB779_A091);
    }
}
