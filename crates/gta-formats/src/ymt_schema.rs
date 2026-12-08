//! Structure and enum descriptions for `CPedVariationInfo` meta files.
//!
//! A binary meta file carries a self-describing schema (structure infos,
//! member entries and enum infos) in front of its data blocks. To create a
//! YMT from scratch this schema is generated here from a table.
//!
//! The table was read from YMTs produced by common community tools and is
//! verified byte-for-byte against real files by the `ymt_samples` test
//! (`schema_matches_real_files`). It contains only type descriptions (name
//! hashes, member offsets and data types), no game content.

use crate::rsc7::SYSTEM_BASE;

/// Member entry: (name hash, data offset, data type, reference index, reference key).
type Entry = (u32, i32, u8, i16, u32);

struct StructDef {
    hash: u32,
    key: u32,
    unknown: u32,
    size: u32,
    entries: &'static [Entry],
}

struct EnumDef {
    hash: u32,
    key: u32,
    values: &'static [(u32, i32)],
}

const ARRAYINFO: u32 = 0x100;

const STRUCTS: &[StructDef] = &[
    // CPVTextureData (3)
    StructDef {
        hash: 0x3DCE_CA65,
        key: 0xFEAC_7FE2,
        unknown: 0,
        size: 3,
        entries: &[(0x6A6B_87C3, 0, 0x11, 0, 0), (0x3689_6D17, 1, 0x11, 0, 0)],
    },
    // CPVDrawblData__CPVClothComponentData (24)
    StructDef {
        hash: 0x8555_9CF3,
        key: 0x1E55_BE07,
        unknown: 0,
        size: 24,
        entries: &[(0xA893_A361, 0, 0x01, 0, 0)],
    },
    // CPVDrawblData (48)
    StructDef {
        hash: 0x5B7E_F462,
        key: 0x0765_36BE,
        unknown: 0x300,
        size: 48,
        entries: &[
            (0xAECF_E243, 0, 0x11, 0, 0),
            (0xA743_1FBA, 1, 0x11, 0, 0),
            (ARRAYINFO, 0, 0x05, 0, 0x3DCE_CA65),
            (0x4A92_222A, 8, 0x52, 2, 0),
            (0x92E6_8DB3, 24, 0x05, 0, 0x8555_9CF3),
        ],
    },
    // CPVComponentData (24)
    StructDef {
        hash: 0xD2E9_26F4,
        key: 0x78A5_141F,
        unknown: 0x300,
        size: 24,
        entries: &[
            (0xC8F5_438B, 0, 0x11, 0, 0),
            (ARRAYINFO, 0, 0x05, 0, 0x5B7E_F462),
            (0x68AC_8351, 8, 0x52, 1, 0),
        ],
    },
    // CComponentInfo (48)
    StructDef {
        hash: 0x6F41_9FC9,
        key: 0xDC2B_A2D2,
        unknown: 0x200,
        size: 48,
        entries: &[
            (0x2FD0_8CEF, 0, 0x4A, 0, 0),
            (0xFC50_7D28, 4, 0x4A, 0, 0),
            (ARRAYINFO, 0, 0x21, 0, 0),
            (0x07AE_529D, 8, 0x50, 2, 5),
            (0x67D2_6872, 28, 0x15, 0, 0),
            (0x817A_F4D5, 32, 0x65, 32, 0),
            (0x7203_9CC8, 36, 0x65, 32, 0),
            (0x6032_815C, 40, 0x64, 16, 0x34B4_A664),
            (0x7E10_3C8B, 42, 0x13, 0, 0),
            (0xD12F_579D, 44, 0x11, 0, 0),
            (0xFA1F_27BF, 45, 0x11, 0, 0),
        ],
    },
    // CPedPropTexData (12)
    StructDef {
        hash: 0x0F2B_A572,
        key: 0xA4F1_9689,
        unknown: 0x200,
        size: 12,
        entries: &[
            (0x817A_F4D5, 0, 0x65, 32, 0),
            (0x7203_9CC8, 4, 0x65, 32, 0),
            (0x6A6B_87C3, 8, 0x11, 0, 0),
            (0x7388_DDF9, 9, 0x11, 0, 0),
            (0xE3A9_488A, 10, 0x11, 0, 0),
            (0x3689_6D17, 11, 0x11, 0, 0),
        ],
    },
    // CPedPropMetaData (56)
    StructDef {
        hash: 0x05A2_B494,
        key: 0x78FB_596E,
        unknown: 0x300,
        size: 56,
        entries: &[
            (0xBFD6_3D3B, 0, 0x4A, 0, 0),
            (ARRAYINFO, 0, 0x21, 0, 0),
            (0x3831_6765, 4, 0x50, 1, 5),
            (ARRAYINFO, 0, 0x05, 0, 0x0F2B_A572),
            (0xF3B8_348A, 24, 0x52, 3, 0),
            (0xFCB2_E6C0, 40, 0x63, 3, 0xFB1C_EDD7),
            (0x3F96_B72D, 44, 0x15, 0, 0),
            (0x67D2_6872, 48, 0x13, 0, 0),
            (0xA2CB_2BDC, 50, 0x11, 0, 0),
            (0xE384_F7EC, 51, 0x11, 0, 0),
            (0xAC88_7A91, 52, 0x11, 0, 0),
        ],
    },
    // CAnchorProps (24)
    StructDef {
        hash: 0x815D_6E03,
        key: 0x180E_0DA4,
        unknown: 0x300,
        size: 24,
        entries: &[
            (ARRAYINFO, 0, 0x11, 0, 0),
            (0x8856_F65A, 0, 0x52, 0, 0),
            (0x7019_CA89, 16, 0x62, 0, 0xA8F3_C93D),
        ],
    },
    // CPedPropInfo (40)
    StructDef {
        hash: 0xAA68_1042,
        key: 0x6AD7_318B,
        unknown: 0x300,
        size: 40,
        entries: &[
            (0x9AE1_215F, 0, 0x11, 0, 0),
            (ARRAYINFO, 0, 0x05, 0, 0x05A2_B494),
            (0xE8A0_0D49, 8, 0x52, 1, 0),
            (ARRAYINFO, 0, 0x05, 0, 0x815D_6E03),
            (0x09AD_30FA, 24, 0x52, 3, 0),
        ],
    },
    // CPedVariationInfo (112)
    StructDef {
        hash: 0x1676_0659,
        key: 0xF042_3679,
        unknown: 0x300,
        size: 112,
        entries: &[
            (0x49A0_E46C, 0, 0x01, 0, 0),
            (0xF392_8A70, 1, 0x01, 0, 0),
            (0x364F_037B, 2, 0x01, 0, 0),
            (0x12CA_F91F, 3, 0x01, 0, 0),
            (ARRAYINFO, 0, 0x11, 0, 0),
            (0xB29B_E228, 4, 0x50, 4, 12),
            (ARRAYINFO, 0, 0x05, 0, 0xD2E9_26F4),
            (0xE248_9C4F, 16, 0x52, 6, 0),
            (ARRAYINFO, 0, 0x05, 0, 0x0F17_63DF),
            (0x7F04_9899, 32, 0x52, 8, 0),
            (ARRAYINFO, 0, 0x05, 0, 0x6F41_9FC9),
            (0x2353_2A3B, 48, 0x52, 10, 0),
            (0x8590_ADD8, 64, 0x05, 0, 0xAA68_1042),
            (0x8B56_6EA2, 104, 0x4A, 0, 0),
        ],
    },
];

const ENUMS: &[EnumDef] = &[
    // ePedVarComp
    EnumDef {
        hash: 0x34B4_A664,
        key: 0xCEF3_CD96,
        values: &[
            (0x1C6C_1DF7, -1),
            (0x451A_F524, 0),
            (0x2986_AB03, 1),
            (0xADF4_5CF6, 2),
            (0xDCFD_492A, 3),
            (0xC203_48D4, 4),
            (0xA67E_51A2, 5),
            (0x891E_F1D1, 6),
            (0x5AA4_D585, 7),
            (0xE01D_3A0E, 8),
            (0x3EAF_3C2A, 9),
            (0xD870_DE38, 10),
            (0x8DA3_4B66, 11),
            (0x36E4_E25A, 12),
        ],
    },
    // ePropRenderFlags
    EnumDef {
        hash: 0xFB1C_EDD7,
        key: 0x5C80_52A1,
        values: &[(0xDFFA_FA64, 0), (0xDEA3_391A, 1), (0xCA68_7C03, 2)],
    },
    // eAnchorPoints
    EnumDef {
        hash: 0xA8F3_C93D,
        key: 0x4E0B_7113,
        values: &[
            (0x8E6C_331C, 0),
            (0x4312_59DE, 1),
            (0x0724_7343, 2),
            (0x791E_381B, 3),
            (0x05F7_023A, 4),
            (0xDC28_74D4, 5),
            (0x37BF_6700, 6),
            (0x436D_4A61, 7),
            (0xA5A0_6FBE, 8),
            (0x419C_E7A8, 9),
            (0x69DF_2339, 10),
            (0x240C_D11C, 11),
            (0x8C95_CA76, 12),
            (0x27AC_DE7D, 13),
        ],
    },
];

/// Offset of the first structure info (after header 0x70 and the pages info).
const STRUCTS_OFFSET: usize = 0x1090;

/// Build the schema prefix (header + pages info + structure/enum infos),
/// ending where the block table starts. Header fields that depend on the
/// data (root block, block table, name, block count) are filled in by
/// [`crate::meta::Meta::to_bytes`].
pub fn ped_variation_prefix() -> Vec<u8> {
    let mut b = vec![0u8; STRUCTS_OFFSET];
    let w32 = |b: &mut Vec<u8>, o: usize, v: u32| b[o..o + 4].copy_from_slice(&v.to_le_bytes());
    let w64 = |b: &mut Vec<u8>, o: usize, v: u64| b[o..o + 8].copy_from_slice(&v.to_le_bytes());
    // rage::Meta header
    w32(&mut b, 0x00, 0x405B_C808); // vtable
    w32(&mut b, 0x04, 1);
    w64(&mut b, 0x08, SYSTEM_BASE + 0x70); // pages info
    w32(&mut b, 0x10, 0x5052_4430); // "0DRP"
    w32(&mut b, 0x14, 0x79);
    w32(&mut b, 0x1C, 1); // root block (1-based)
    b[0x48..0x4A].copy_from_slice(&(STRUCTS.len() as u16).to_le_bytes());
    b[0x4A..0x4C].copy_from_slice(&(ENUMS.len() as u16).to_le_bytes());
    // pages info at 0x70: system page count at +8 is written on save

    let entries_start = STRUCTS_OFFSET + STRUCTS.len() * 0x20;
    let n_entries: usize = STRUCTS.iter().map(|s| s.entries.len()).sum();
    let enums_off = entries_start + n_entries * 16;
    b.resize(enums_off, 0);
    let mut eoff = entries_start;
    for (i, s) in STRUCTS.iter().enumerate() {
        let o = STRUCTS_OFFSET + i * 0x20;
        w32(&mut b, o, s.hash);
        w32(&mut b, o + 4, s.key);
        w32(&mut b, o + 8, s.unknown);
        w64(&mut b, o + 0x10, SYSTEM_BASE + eoff as u64);
        w32(&mut b, o + 0x18, s.size);
        b[o + 0x1E..o + 0x20].copy_from_slice(&(s.entries.len() as u16).to_le_bytes());
        for &(h, off, ty, ri, rk) in s.entries {
            w32(&mut b, eoff, h);
            b[eoff + 4..eoff + 8].copy_from_slice(&off.to_le_bytes());
            b[eoff + 8] = ty;
            b[eoff + 10..eoff + 12].copy_from_slice(&ri.to_le_bytes());
            w32(&mut b, eoff + 12, rk);
            eoff += 16;
        }
    }
    w64(&mut b, 0x20, SYSTEM_BASE + STRUCTS_OFFSET as u64);
    w64(&mut b, 0x28, SYSTEM_BASE + enums_off as u64);

    // enum infos (0x18 each), then 16-aligned value lists
    let mut voff = (enums_off + ENUMS.len() * 0x18 + 15) & !15;
    b.resize(voff, 0);
    for (i, e) in ENUMS.iter().enumerate() {
        let o = enums_off + i * 0x18;
        w32(&mut b, o, e.hash);
        w32(&mut b, o + 4, e.key);
        w64(&mut b, o + 8, SYSTEM_BASE + voff as u64);
        w32(&mut b, o + 0x10, e.values.len() as u32);
        b.resize(voff + e.values.len() * 8, 0);
        for &(h, v) in e.values {
            w32(&mut b, voff, h);
            b[voff + 4..voff + 8].copy_from_slice(&v.to_le_bytes());
            voff += 8;
        }
        let aligned = (voff + 15) & !15;
        b.resize(aligned, 0);
        voff = aligned;
    }
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefix_layout() {
        let p = ped_variation_prefix();
        // Matches the offsets observed in real files.
        assert_eq!(p.len(), 0x16F0);
        assert_eq!(
            u64::from_le_bytes(p[0x28..0x30].try_into().unwrap()),
            SYSTEM_BASE + 0x15A0
        );
    }
}
