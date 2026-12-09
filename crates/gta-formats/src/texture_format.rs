use serde::{Deserialize, Serialize};

/// Texture formats as stored in gen8 `grcTexture` (D3D9 `D3DFORMAT` / FourCC values).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TextureFormat {
    A8R8G8B8,
    X8R8G8B8,
    A1R5G5B5,
    A8,
    A8B8G8R8,
    L8,
    Dxt1,
    Dxt3,
    Dxt5,
    /// BC4
    Ati1,
    /// BC5 – typically normal maps
    Ati2,
    Bc7,
    Unknown(u32),
}

impl TextureFormat {
    pub fn from_raw(v: u32) -> Self {
        match v {
            21 => Self::A8R8G8B8,
            22 => Self::X8R8G8B8,
            25 => Self::A1R5G5B5,
            28 => Self::A8,
            32 => Self::A8B8G8R8,
            50 => Self::L8,
            0x3154_5844 => Self::Dxt1,
            0x3354_5844 => Self::Dxt3,
            0x3554_5844 => Self::Dxt5,
            0x3149_5441 => Self::Ati1,
            0x3249_5441 => Self::Ati2,
            0x2037_4342 => Self::Bc7,
            o => Self::Unknown(o),
        }
    }

    pub fn to_raw(self) -> u32 {
        match self {
            Self::A8R8G8B8 => 21,
            Self::X8R8G8B8 => 22,
            Self::A1R5G5B5 => 25,
            Self::A8 => 28,
            Self::A8B8G8R8 => 32,
            Self::L8 => 50,
            Self::Dxt1 => 0x3154_5844,
            Self::Dxt3 => 0x3354_5844,
            Self::Dxt5 => 0x3554_5844,
            Self::Ati1 => 0x3149_5441,
            Self::Ati2 => 0x3249_5441,
            Self::Bc7 => 0x2037_4342,
            Self::Unknown(v) => v,
        }
    }

    pub fn name(self) -> String {
        match self {
            Self::A8R8G8B8 => "A8R8G8B8".into(),
            Self::X8R8G8B8 => "X8R8G8B8".into(),
            Self::A1R5G5B5 => "A1R5G5B5".into(),
            Self::A8 => "A8".into(),
            Self::A8B8G8R8 => "A8B8G8R8".into(),
            Self::L8 => "L8".into(),
            Self::Dxt1 => "DXT1 (BC1)".into(),
            Self::Dxt3 => "DXT3 (BC2)".into(),
            Self::Dxt5 => "DXT5 (BC3)".into(),
            Self::Ati1 => "ATI1 (BC4)".into(),
            Self::Ati2 => "ATI2 (BC5)".into(),
            Self::Bc7 => "BC7".into(),
            Self::Unknown(v) => format!("Unknown(0x{v:08X})"),
        }
    }

    pub fn is_block_compressed(self) -> bool {
        matches!(
            self,
            Self::Dxt1 | Self::Dxt3 | Self::Dxt5 | Self::Ati1 | Self::Ati2 | Self::Bc7
        )
    }

    /// Bytes per 4x4 block for BC formats, bytes per pixel otherwise.
    fn unit_bytes(self) -> Option<u64> {
        Some(match self {
            Self::Dxt1 | Self::Ati1 => 8,
            Self::Dxt3 | Self::Dxt5 | Self::Ati2 | Self::Bc7 => 16,
            Self::A8R8G8B8 | Self::X8R8G8B8 | Self::A8B8G8R8 => 4,
            Self::A1R5G5B5 => 2,
            Self::A8 | Self::L8 => 1,
            Self::Unknown(_) => return None,
        })
    }

    /// Size in bytes of one mip level.
    pub fn level_size(self, width: u32, height: u32) -> Option<u64> {
        let u = self.unit_bytes()?;
        let (w, h) = (width.max(1) as u64, height.max(1) as u64);
        Some(if self.is_block_compressed() {
            w.div_ceil(4) * h.div_ceil(4) * u
        } else {
            w * h * u
        })
    }

    /// Total size of a full mip chain with `levels` levels.
    pub fn total_size(self, width: u32, height: u32, levels: u32) -> Option<u64> {
        if levels > u32::BITS {
            return None;
        }
        let mut total = 0u64;
        for l in 0..levels.max(1) {
            total += self.level_size((width >> l).max(1), (height >> l).max(1))?;
        }
        Some(total)
    }
}

/// Number of mip levels of a full chain down to 1x1.
pub fn full_mip_count(width: u32, height: u32) -> u32 {
    32 - width.max(height).max(1).leading_zeros()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raw_roundtrip() {
        for f in [
            TextureFormat::Dxt1,
            TextureFormat::Dxt5,
            TextureFormat::Ati2,
            TextureFormat::Bc7,
            TextureFormat::A8R8G8B8,
        ] {
            assert_eq!(TextureFormat::from_raw(f.to_raw()), f);
        }
    }

    #[test]
    fn sizes() {
        assert_eq!(
            TextureFormat::Dxt1.level_size(512, 512),
            Some(512 * 512 / 2)
        );
        assert_eq!(TextureFormat::Dxt5.level_size(2, 2), Some(16));
        assert_eq!(TextureFormat::A8R8G8B8.level_size(4, 4), Some(64));
        assert_eq!(full_mip_count(1024, 512), 11);
        assert_eq!(TextureFormat::Dxt5.total_size(4, 4, 3), Some(48));
    }
}
