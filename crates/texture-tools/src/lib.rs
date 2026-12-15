//! Image import, block compression (BC1/BC3/BC5/BC7), mip maps, preview
//! decoding and PNG/DDS export for GTA V texture dictionaries.
//!
//! * Import: PNG, JPG, TGA, BMP, WEBP (decoded and compressed) and DDS
//!   (taken over without re-compression when the format is supported).
//! * Compression: Intel ISPC Texture Compressor (`intel_tex_2`).
//! * Decoding for preview/export: `bcdec_rs`.
//!
//! Every function works on untrusted input and returns errors instead of panicking.

use gta_formats::texture_format::{full_mip_count, TextureFormat};
use gta_formats::ytd_write::{TextureData, USAGE_DIFFUSE};
use image::{imageops::FilterType, RgbaImage};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Largest edge accepted from an imported image (before resizing).
pub const MAX_SOURCE_EDGE: u32 = 16384;

#[derive(Debug, thiserror::Error)]
pub enum TexError {
    #[error("{0}")]
    Image(String),
    #[error("DDS: {0}")]
    Dds(String),
    #[error("Format {0} wird nicht unterstützt")]
    Unsupported(String),
    #[error("{0}")]
    Invalid(String),
    #[error("{path}: {source}")]
    Io {
        path: String,
        source: std::io::Error,
    },
}

pub type Result<T> = std::result::Result<T, TexError>;

/// Compression profiles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Profile {
    /// BC7, up to 4096 px.
    Quality,
    /// DXT1 (DXT5 with transparency), up to 2048 px.
    Balanced,
    /// DXT1 (DXT5 with transparency), up to 1024 px.
    Small,
}

impl Profile {
    pub fn max_edge(self) -> u32 {
        match self {
            Profile::Quality => 4096,
            Profile::Balanced => 2048,
            Profile::Small => 1024,
        }
    }
    pub fn format(self, has_alpha: bool) -> TextureFormat {
        match self {
            Profile::Quality => TextureFormat::Bc7,
            Profile::Balanced | Profile::Small if has_alpha => TextureFormat::Dxt5,
            Profile::Balanced | Profile::Small => TextureFormat::Dxt1,
        }
    }
}

/// How to turn an image into a texture.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct EncodeOptions {
    pub profile: Profile,
    /// Override the profile's format (DXT1, DXT5, ATI2/BC5, BC7, A8R8G8B8).
    pub format: Option<TextureFormat>,
    /// Override the profile's largest edge.
    pub max_edge: Option<u32>,
    /// Round each edge to the nearest power of two (recommended for GTA V).
    pub power_of_two: bool,
    pub mipmaps: bool,
    /// Re-compress DDS files instead of taking their data over.
    pub recompress_dds: bool,
    /// `TextureUsage` (0x14 diffuse, 0x16 normal, 0x17 specular).
    pub usage: u8,
}

impl Default for EncodeOptions {
    fn default() -> Self {
        Self {
            profile: Profile::Balanced,
            format: None,
            max_edge: None,
            power_of_two: true,
            mipmaps: true,
            recompress_dds: false,
            usage: USAGE_DIFFUSE,
        }
    }
}

/// What an import/compression did – shown to the user.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct EncodeReport {
    pub source_width: u32,
    pub source_height: u32,
    pub width: u32,
    pub height: u32,
    pub format: TextureFormat,
    pub levels: u8,
    pub bytes: u64,
    pub has_alpha: bool,
    /// PSNR (dB) of the largest level against the (resized) source; `None` for lossless or copied data.
    pub psnr: Option<f64>,
    /// DDS data was taken over unchanged.
    pub copied: bool,
    pub notes: Vec<String>,
}

// ------------------------------------------------------------------ helpers

fn is_supported_target(f: TextureFormat) -> bool {
    matches!(
        f,
        TextureFormat::Dxt1
            | TextureFormat::Dxt5
            | TextureFormat::Ati2
            | TextureFormat::Bc7
            | TextureFormat::A8R8G8B8
    )
}

/// Whether any pixel is transparent.
pub fn has_alpha(img: &RgbaImage) -> bool {
    img.pixels().any(|p| p[3] != 255)
}

fn nearest_pow2(v: u32) -> u32 {
    let v = v.max(1);
    let lo = 1u32 << (31 - v.leading_zeros());
    let hi = lo << 1;
    if v - lo <= hi - v {
        lo
    } else {
        hi
    }
}

/// Target size for an image: limited to `max_edge` (aspect kept), optionally
/// power of two, at least 4 and a multiple of 4 for block formats.
pub fn target_size(w: u32, h: u32, max_edge: u32, pow2: bool) -> (u32, u32) {
    let scale = (max_edge as f64 / w.max(h) as f64).min(1.0);
    let (mut tw, mut th) = (
        ((w as f64) * scale).round().max(1.0) as u32,
        ((h as f64) * scale).round().max(1.0) as u32,
    );
    if pow2 {
        tw = nearest_pow2(tw).min(max_edge.max(4));
        th = nearest_pow2(th).min(max_edge.max(4));
    }
    tw = tw.max(4).div_ceil(4) * 4;
    th = th.max(4).div_ceil(4) * 4;
    (tw, th)
}

/// Mip levels written for a texture: down to a 4 px largest edge for block
/// formats (as most real clothing textures), down to 1×1 otherwise.
pub fn mip_levels(w: u32, h: u32, format: TextureFormat, mipmaps: bool) -> u8 {
    if !mipmaps {
        return 1;
    }
    let full = full_mip_count(w, h);
    let n = if format.is_block_compressed() {
        full.saturating_sub(2)
    } else {
        full
    };
    n.clamp(1, 16) as u8
}

/// Copy `img` into a buffer padded to a multiple of 4 (edge pixels repeated).
fn padded(img: &RgbaImage) -> (Vec<u8>, u32, u32) {
    let (w, h) = img.dimensions();
    let (pw, ph) = (w.div_ceil(4) * 4, h.div_ceil(4) * 4);
    if (pw, ph) == (w, h) {
        return (img.as_raw().clone(), w, h);
    }
    let mut out = vec![0u8; (pw * ph * 4) as usize];
    for y in 0..ph {
        for x in 0..pw {
            let p = img.get_pixel(x.min(w - 1), y.min(h - 1));
            let o = ((y * pw + x) * 4) as usize;
            out[o..o + 4].copy_from_slice(&p.0);
        }
    }
    (out, pw, ph)
}

/// Encode one level.
fn encode_level(img: &RgbaImage, format: TextureFormat) -> Result<Vec<u8>> {
    use intel_tex_2::{bc1, bc3, bc5, bc7, RgSurface, RgbaSurface};
    let (w, h) = img.dimensions();
    if format == TextureFormat::A8R8G8B8 {
        let mut out = Vec::with_capacity((w * h * 4) as usize);
        for p in img.pixels() {
            out.extend_from_slice(&[p[2], p[1], p[0], p[3]]);
        }
        return Ok(out);
    }
    let (data, pw, ph) = padded(img);
    let surface = RgbaSurface {
        data: &data,
        width: pw,
        height: ph,
        stride: pw * 4,
    };
    Ok(match format {
        TextureFormat::Dxt1 => bc1::compress_blocks(&surface),
        TextureFormat::Dxt5 => bc3::compress_blocks(&surface),
        TextureFormat::Bc7 => {
            let s = if has_alpha(img) {
                bc7::alpha_basic_settings()
            } else {
                bc7::opaque_basic_settings()
            };
            bc7::compress_blocks(&s, &surface)
        }
        TextureFormat::Ati2 => {
            let rg: Vec<u8> = data
                .as_chunks::<4>()
                .0
                .iter()
                .flat_map(|p| [p[0], p[1]])
                .collect();
            bc5::compress_blocks(&RgSurface {
                data: &rg,
                width: pw,
                height: ph,
                stride: pw * 2,
            })
        }
        other => return Err(TexError::Unsupported(other.name())),
    })
}

/// Encode an image into a texture (resized, mip-mapped, compressed).
pub fn encode(
    img: &RgbaImage,
    name: &str,
    opts: &EncodeOptions,
) -> Result<(TextureData, EncodeReport)> {
    let (sw, sh) = img.dimensions();
    if sw == 0 || sh == 0 || sw > MAX_SOURCE_EDGE || sh > MAX_SOURCE_EDGE {
        return Err(TexError::Invalid(format!(
            "Bildgröße {sw}×{sh} wird nicht unterstützt (max. {MAX_SOURCE_EDGE})"
        )));
    }
    let alpha = has_alpha(img);
    let format = opts.format.unwrap_or_else(|| opts.profile.format(alpha));
    if !is_supported_target(format) {
        return Err(TexError::Unsupported(format.name()));
    }
    let mut notes = Vec::new();
    if alpha && format == TextureFormat::Dxt1 {
        return Err(TexError::Invalid(
            "DXT1 würde Transparenz entfernen. Bitte DXT5 oder BC7 wählen.".into(),
        ));
    }
    let max_edge = opts
        .max_edge
        .unwrap_or(opts.profile.max_edge())
        .clamp(4, MAX_SOURCE_EDGE);
    let (w, h) = target_size(sw, sh, max_edge, opts.power_of_two);
    if (w, h) != (sw, sh) {
        notes.push(format!("Größe {sw}×{sh} → {w}×{h}"));
    }
    let levels = mip_levels(w, h, format, opts.mipmaps);
    // all levels are resampled from the source (better than chaining)
    let level_imgs: Vec<RgbaImage> = (0..levels as u32)
        .map(|l| {
            let (lw, lh) = ((w >> l).max(1), (h >> l).max(1));
            if (lw, lh) == (sw, sh) {
                img.clone()
            } else {
                image::imageops::resize(img, lw, lh, FilterType::Lanczos3)
            }
        })
        .collect();
    use rayon::prelude::*;
    let encoded: Vec<Vec<u8>> = level_imgs
        .par_iter()
        .map(|li| encode_level(li, format))
        .collect::<Result<_>>()?;
    let data: Vec<u8> = encoded.concat();
    let tex = TextureData::new(name, w as u16, h as u16, format, levels, data, opts.usage);
    tex.validate().map_err(TexError::Invalid)?;
    let psnr = if format == TextureFormat::A8R8G8B8 {
        None
    } else {
        decode(&tex, 0).ok().map(|d| psnr(&level_imgs[0], &d))
    };
    let report = EncodeReport {
        source_width: sw,
        source_height: sh,
        width: w,
        height: h,
        format,
        levels,
        bytes: tex.data.len() as u64,
        has_alpha: alpha,
        psnr,
        copied: false,
        notes,
    };
    Ok((tex, report))
}

/// Formats this crate can encode (and therefore extend with mip maps).
pub fn can_encode(f: TextureFormat) -> bool {
    is_supported_target(f)
}

/// Lossless fix for a texture without mip maps: level 0 stays byte-identical,
/// the missing levels are generated from the decoded level 0 and encoded in
/// the same format. Returns `None` when the texture already has mip maps,
/// is too small or its format cannot be encoded.
pub fn add_mipmaps(t: &TextureData) -> Result<Option<TextureData>> {
    if t.levels > 1 || !can_encode(t.format) {
        return Ok(None);
    }
    let (w, h) = (t.width as u32, t.height as u32);
    if t.format.is_block_compressed() && (!w.is_multiple_of(4) || !h.is_multiple_of(4)) {
        return Ok(None);
    }
    let levels = mip_levels(w, h, t.format, true);
    if levels <= 1 {
        return Ok(None);
    }
    let base_range = t
        .level_range(0)
        .ok_or_else(|| TexError::Invalid("Level 0 fehlt".into()))?;
    let base = decode(t, 0)?;
    if t.format == TextureFormat::Dxt1 && has_alpha(&base) {
        return Err(TexError::Invalid(
            "DXT1-Mipmaps würden Transparenz verlieren".into(),
        ));
    }
    use rayon::prelude::*;
    let lower: Vec<Vec<u8>> = (1..levels as u32)
        .into_par_iter()
        .map(|l| {
            let img = image::imageops::resize(
                &base,
                (w >> l).max(1),
                (h >> l).max(1),
                FilterType::Lanczos3,
            );
            encode_level(&img, t.format)
        })
        .collect::<Result<_>>()?;
    let mut data = t.data[base_range].to_vec();
    for l in lower {
        data.extend_from_slice(&l);
    }
    let mut out = t.clone();
    out.levels = levels;
    out.data = data;
    out.validate().map_err(TexError::Invalid)?;
    Ok(Some(out))
}

/// Peak signal-to-noise ratio over RGBA in dB (∞ is reported as 99).
pub fn psnr(a: &RgbaImage, b: &RgbaImage) -> f64 {
    let mut se = 0f64;
    let mut n = 0f64;
    for (p, q) in a.pixels().zip(b.pixels()) {
        for c in 0..4 {
            let d = p[c] as f64 - q[c] as f64;
            se += d * d;
        }
        n += 4.0;
    }
    if se == 0.0 || n == 0.0 {
        return 99.0;
    }
    let mse = se / n;
    (10.0 * (255.0f64 * 255.0 / mse).log10()).min(99.0)
}

/// Decode one mip level to RGBA8.
pub fn decode(t: &TextureData, level: u8) -> Result<RgbaImage> {
    let range = t
        .level_range(level)
        .ok_or_else(|| TexError::Invalid(format!("Mip-Stufe {level} gibt es nicht")))?;
    let src = t
        .data
        .get(range)
        .ok_or_else(|| TexError::Invalid("Pixeldaten zu kurz".into()))?;
    let (w, h) = (
        (t.width as u32 >> level).max(1),
        (t.height as u32 >> level).max(1),
    );
    let mut out = RgbaImage::new(w, h);
    let mut block = |bytes: usize, f: &dyn Fn(&[u8], &mut [u8; 64])| -> Result<()> {
        let (bw, bh) = (w.div_ceil(4), h.div_ceil(4));
        if src.len() < (bw * bh) as usize * bytes {
            return Err(TexError::Invalid("Pixeldaten zu kurz".into()));
        }
        let mut px = [0u8; 64];
        for by in 0..bh {
            for bx in 0..bw {
                let o = ((by * bw + bx) as usize) * bytes;
                f(&src[o..o + bytes], &mut px);
                for y in 0..4 {
                    for x in 0..4 {
                        let (ix, iy) = (bx * 4 + x, by * 4 + y);
                        if ix < w && iy < h {
                            let p = ((y * 4 + x) * 4) as usize;
                            out.put_pixel(
                                ix,
                                iy,
                                image::Rgba([px[p], px[p + 1], px[p + 2], px[p + 3]]),
                            );
                        }
                    }
                }
            }
        }
        Ok(())
    };
    match t.format {
        TextureFormat::Dxt1 => block(8, &|s, d| bcdec_rs::bc1(s, d, 16))?,
        TextureFormat::Dxt3 => block(16, &|s, d| bcdec_rs::bc2(s, d, 16))?,
        TextureFormat::Dxt5 => block(16, &|s, d| bcdec_rs::bc3(s, d, 16))?,
        TextureFormat::Bc7 => block(16, &|s, d| bcdec_rs::bc7(s, d, 16))?,
        TextureFormat::Ati1 => block(8, &|s, d| {
            let mut r = [0u8; 16];
            bcdec_rs::bc4(s, &mut r, 4, false);
            for i in 0..16 {
                d[i * 4..i * 4 + 4].copy_from_slice(&[r[i], r[i], r[i], 255]);
            }
        })?,
        TextureFormat::Ati2 => block(16, &|s, d| {
            let mut rg = [0u8; 32];
            bcdec_rs::bc5(s, &mut rg, 8, false);
            for i in 0..16 {
                // reconstruct Z for normal maps so the preview looks familiar
                let (x, y) = (
                    rg[i * 2] as f32 / 127.5 - 1.0,
                    rg[i * 2 + 1] as f32 / 127.5 - 1.0,
                );
                let z = (1.0 - x * x - y * y).max(0.0).sqrt();
                d[i * 4..i * 4 + 4].copy_from_slice(&[
                    rg[i * 2],
                    rg[i * 2 + 1],
                    ((z + 1.0) * 127.5) as u8,
                    255,
                ]);
            }
        })?,
        TextureFormat::A8R8G8B8 | TextureFormat::X8R8G8B8 | TextureFormat::A8B8G8R8 => {
            let n = (w * h) as usize;
            if src.len() < n * 4 {
                return Err(TexError::Invalid("Pixeldaten zu kurz".into()));
            }
            for (i, p) in src.as_chunks::<4>().0.iter().take(n).enumerate() {
                let px = match t.format {
                    TextureFormat::A8B8G8R8 => [p[0], p[1], p[2], p[3]],
                    TextureFormat::X8R8G8B8 => [p[2], p[1], p[0], 255],
                    _ => [p[2], p[1], p[0], p[3]],
                };
                out.put_pixel(i as u32 % w, i as u32 / w, image::Rgba(px));
            }
        }
        TextureFormat::L8 | TextureFormat::A8 => {
            for (i, &v) in src.iter().take((w * h) as usize).enumerate() {
                let px = if t.format == TextureFormat::L8 {
                    [v, v, v, 255]
                } else {
                    [255, 255, 255, v]
                };
                out.put_pixel(i as u32 % w, i as u32 / w, image::Rgba(px));
            }
        }
        other => return Err(TexError::Unsupported(other.name())),
    }
    Ok(out)
}

/// Decode a level scaled to fit `max_edge` (for previews).
pub fn preview(t: &TextureData, max_edge: u32) -> Result<RgbaImage> {
    // pick the smallest level that is still at least max_edge large
    let mut level = 0u8;
    while level + 1 < t.levels
        && ((t.width as u32 >> (level + 1)).max(t.height as u32 >> (level + 1))) >= max_edge
    {
        level += 1;
    }
    let img = decode(t, level)?;
    let (w, h) = img.dimensions();
    if w.max(h) <= max_edge {
        return Ok(img);
    }
    let s = max_edge as f64 / w.max(h) as f64;
    Ok(image::imageops::resize(
        &img,
        ((w as f64 * s) as u32).max(1),
        ((h as f64 * s) as u32).max(1),
        FilterType::Triangle,
    ))
}

pub fn png_bytes(img: &RgbaImage) -> Result<Vec<u8>> {
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png)
        .map_err(|e| TexError::Image(e.to_string()))?;
    Ok(out.into_inner())
}

// ------------------------------------------------------------------ DDS

fn dds_formats(
    f: TextureFormat,
) -> Option<(Option<ddsfile::D3DFormat>, Option<ddsfile::DxgiFormat>)> {
    use ddsfile::{D3DFormat as D, DxgiFormat as X};
    Some(match f {
        TextureFormat::Dxt1 => (Some(D::DXT1), None),
        TextureFormat::Dxt3 => (Some(D::DXT3), None),
        TextureFormat::Dxt5 => (Some(D::DXT5), None),
        TextureFormat::Ati1 => (None, Some(X::BC4_UNorm)),
        TextureFormat::Ati2 => (None, Some(X::BC5_UNorm)),
        TextureFormat::Bc7 => (None, Some(X::BC7_UNorm)),
        TextureFormat::A8R8G8B8 => (Some(D::A8R8G8B8), None),
        TextureFormat::X8R8G8B8 => (Some(D::X8R8G8B8), None),
        TextureFormat::A8B8G8R8 => (Some(D::A8B8G8R8), None),
        TextureFormat::L8 => (Some(D::L8), None),
        TextureFormat::A8 => (Some(D::A8), None),
        _ => return None,
    })
}

/// Serialize a texture as `.dds` (DX10 header only for BC4/BC5/BC7).
pub fn to_dds(t: &TextureData) -> Result<Vec<u8>> {
    let (d3d, dxgi) =
        dds_formats(t.format).ok_or_else(|| TexError::Unsupported(t.format.name()))?;
    let mut dds = if let Some(format) = d3d {
        ddsfile::Dds::new_d3d(ddsfile::NewD3dParams {
            height: t.height as u32,
            width: t.width as u32,
            depth: None,
            format,
            mipmap_levels: Some(t.levels as u32),
            caps2: None,
        })
    } else {
        ddsfile::Dds::new_dxgi(ddsfile::NewDxgiParams {
            height: t.height as u32,
            width: t.width as u32,
            depth: None,
            format: dxgi.unwrap(),
            mipmap_levels: Some(t.levels as u32),
            array_layers: None,
            caps2: None,
            is_cubemap: false,
            resource_dimension: ddsfile::D3D10ResourceDimension::Texture2D,
            alpha_mode: ddsfile::AlphaMode::Unknown,
        })
    }
    .map_err(|e| TexError::Dds(e.to_string()))?;
    if dds.data.len() != t.data.len() {
        return Err(TexError::Dds(format!(
            "Datengröße {} statt {}",
            t.data.len(),
            dds.data.len()
        )));
    }
    dds.data.copy_from_slice(&t.data);
    let mut out = Vec::new();
    dds.write(&mut out)
        .map_err(|e| TexError::Dds(e.to_string()))?;
    Ok(out)
}

/// Read a `.dds` file. Supported: DXT1/3/5, BC4/5/7, A8R8G8B8, X8R8G8B8, A8B8G8R8, L8, A8.
pub fn from_dds(bytes: &[u8], name: &str, usage: u8) -> Result<TextureData> {
    use ddsfile::{D3DFormat as D, DxgiFormat as X};
    let dds = ddsfile::Dds::read(std::io::Cursor::new(bytes))
        .map_err(|e| TexError::Dds(e.to_string()))?;
    let format = if let Some(f) = dds.get_dxgi_format() {
        match f {
            X::BC1_UNorm | X::BC1_UNorm_sRGB => TextureFormat::Dxt1,
            X::BC2_UNorm | X::BC2_UNorm_sRGB => TextureFormat::Dxt3,
            X::BC3_UNorm | X::BC3_UNorm_sRGB => TextureFormat::Dxt5,
            X::BC4_UNorm => TextureFormat::Ati1,
            X::BC5_UNorm => TextureFormat::Ati2,
            X::BC7_UNorm | X::BC7_UNorm_sRGB => TextureFormat::Bc7,
            X::B8G8R8A8_UNorm | X::B8G8R8A8_UNorm_sRGB => TextureFormat::A8R8G8B8,
            X::R8G8B8A8_UNorm | X::R8G8B8A8_UNorm_sRGB => TextureFormat::A8B8G8R8,
            other => return Err(TexError::Unsupported(format!("DDS {other:?}"))),
        }
    } else if let Some(f) = dds.get_d3d_format() {
        match f {
            D::DXT1 => TextureFormat::Dxt1,
            D::DXT3 => TextureFormat::Dxt3,
            D::DXT5 => TextureFormat::Dxt5,
            D::A8R8G8B8 => TextureFormat::A8R8G8B8,
            D::X8R8G8B8 => TextureFormat::X8R8G8B8,
            D::A8B8G8R8 => TextureFormat::A8B8G8R8,
            D::L8 => TextureFormat::L8,
            D::A8 => TextureFormat::A8,
            other => return Err(TexError::Unsupported(format!("DDS {other:?}"))),
        }
    } else {
        // ATI1/ATI2 FourCC
        match dds.header.spf.fourcc.as_ref().map(|f| f.0) {
            Some(0x3149_5441) => TextureFormat::Ati1,
            Some(0x3249_5441) | Some(0x3255_4342) => TextureFormat::Ati2,
            Some(0x3155_4342) => TextureFormat::Ati1,
            _ => return Err(TexError::Unsupported("DDS-Format unbekannt".into())),
        }
    };
    if dds.header.depth.unwrap_or(1) > 1 || dds.get_num_array_layers() > 1 {
        return Err(TexError::Unsupported("Volume-/Cube-/Array-Texturen".into()));
    }
    let (w, h) = (dds.get_width(), dds.get_height());
    if w == 0 || h == 0 || w > 16384 || h > 16384 {
        return Err(TexError::Invalid(format!("DDS-Größe {w}×{h}")));
    }
    let levels = dds.get_num_mipmap_levels().clamp(1, full_mip_count(w, h));
    let size = format
        .total_size(w, h, levels)
        .ok_or_else(|| TexError::Unsupported(format.name()))? as usize;
    let data = dds
        .data
        .get(..size)
        .ok_or_else(|| TexError::Dds("Datei zu kurz".into()))?
        .to_vec();
    let t = TextureData::new(name, w as u16, h as u16, format, levels as u8, data, usage);
    t.validate().map_err(TexError::Invalid)?;
    Ok(t)
}

// ------------------------------------------------------------------ files

pub const IMAGE_EXTENSIONS: [&str; 7] = ["png", "jpg", "jpeg", "tga", "bmp", "webp", "dds"];

/// Load an image file as RGBA8 (DDS is decoded).
pub fn load_rgba(path: &Path) -> Result<RgbaImage> {
    let bytes = std::fs::read(path).map_err(|e| TexError::Io {
        path: path.display().to_string(),
        source: e,
    })?;
    if ext(path) == "dds" {
        let t = from_dds(&bytes, "x", USAGE_DIFFUSE)?;
        return decode(&t, 0);
    }
    let img = image::load_from_memory(&bytes)
        .map_err(|e| TexError::Image(format!("{}: {e}", path.display())))?;
    if img.width() > MAX_SOURCE_EDGE || img.height() > MAX_SOURCE_EDGE {
        return Err(TexError::Invalid(format!(
            "{}: Bild zu groß ({}×{})",
            path.display(),
            img.width(),
            img.height()
        )));
    }
    Ok(img.to_rgba8())
}

fn ext(path: &Path) -> String {
    path.extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}

/// Import an image file as a texture. DDS data is taken over unchanged
/// (unless `recompress_dds`); other images are compressed per `opts`.
pub fn import_file(
    path: &Path,
    name: &str,
    opts: &EncodeOptions,
) -> Result<(TextureData, EncodeReport)> {
    if ext(path) == "dds" && !opts.recompress_dds {
        let bytes = std::fs::read(path).map_err(|e| TexError::Io {
            path: path.display().to_string(),
            source: e,
        })?;
        let t = from_dds(&bytes, name, opts.usage)?;
        let mut notes = Vec::new();
        if !t.width.is_power_of_two() || !t.height.is_power_of_two() {
            notes.push("Kantenlänge ist keine Zweierpotenz".into());
        }
        if t.levels == 1 && t.width.max(t.height) > 64 {
            notes.push("keine Mipmaps – auf Entfernung kann die Textur flimmern".into());
        }
        let report = EncodeReport {
            source_width: t.width as u32,
            source_height: t.height as u32,
            width: t.width as u32,
            height: t.height as u32,
            format: t.format,
            levels: t.levels,
            bytes: t.data.len() as u64,
            has_alpha: false,
            psnr: None,
            copied: true,
            notes,
        };
        return Ok((t, report));
    }
    let img = load_rgba(path)?;
    encode(&img, name, opts)
}

/// Write `.png` of the largest level.
pub fn export_png(t: &TextureData, path: &Path) -> Result<()> {
    let bytes = png_bytes(&decode(t, 0)?)?;
    std::fs::write(path, bytes).map_err(|e| TexError::Io {
        path: path.display().to_string(),
        source: e,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gradient(w: u32, h: u32, alpha: bool) -> RgbaImage {
        RgbaImage::from_fn(w, h, |x, y| {
            image::Rgba([
                (x * 255 / w.max(1)) as u8,
                (y * 255 / h.max(1)) as u8,
                128,
                if alpha { (x % 256) as u8 } else { 255 },
            ])
        })
    }

    #[test]
    fn transparent_bc1_cannot_be_flattened_by_mips_or_recompression() {
        // Equal endpoints, selector 3 is transparent in BC1.
        let block = [0, 0, 0, 0, 255, 255, 255, 255];
        let t = TextureData::new("cutout", 8, 8, TextureFormat::Dxt1, 1, block.repeat(4), 0);
        let img = decode(&t, 0).unwrap();
        assert_eq!(img.get_pixel(0, 0)[3], 0);
        assert!(add_mipmaps(&t).is_err());
        assert!(encode(
            &img,
            "cutout",
            &EncodeOptions {
                format: Some(TextureFormat::Dxt1),
                ..Default::default()
            }
        )
        .is_err());
    }

    #[test]
    fn add_mipmaps_keeps_level0() {
        let img = gradient(128, 64, false);
        for f in [
            TextureFormat::Dxt1,
            TextureFormat::Bc7,
            TextureFormat::A8R8G8B8,
        ] {
            let opts = EncodeOptions {
                format: Some(f),
                mipmaps: false,
                ..Default::default()
            };
            let (t, _) = encode(&img, "t", &opts).unwrap();
            assert_eq!(t.levels, 1);
            let m = add_mipmaps(&t).unwrap().unwrap();
            assert_eq!(m.levels, mip_levels(128, 64, f, true));
            assert_eq!(&m.data[m.level_range(0).unwrap()], &t.data[..]);
            for l in 0..m.levels {
                decode(&m, l).unwrap();
            }
            assert!(add_mipmaps(&m).unwrap().is_none());
        }
    }

    #[test]
    fn sizes_and_levels() {
        assert_eq!(target_size(1000, 500, 2048, true), (1024, 512));
        assert_eq!(target_size(4096, 4096, 2048, true), (2048, 2048));
        assert_eq!(target_size(3000, 1000, 1024, false), (1024, 344));
        assert_eq!(target_size(2, 2, 1024, true), (4, 4));
        assert_eq!(mip_levels(1024, 1024, TextureFormat::Dxt1, true), 9); // ... 4x4
        assert_eq!(mip_levels(1024, 512, TextureFormat::A8R8G8B8, true), 11);
        assert_eq!(mip_levels(1024, 512, TextureFormat::Bc7, false), 1);
    }

    #[test]
    fn encode_decode_all_formats() {
        let img = gradient(256, 128, false);
        for f in [
            TextureFormat::Dxt1,
            TextureFormat::Dxt5,
            TextureFormat::Bc7,
            TextureFormat::Ati2,
            TextureFormat::A8R8G8B8,
        ] {
            let opts = EncodeOptions {
                format: Some(f),
                ..Default::default()
            };
            let (t, r) = encode(&img, "t", &opts).unwrap();
            t.validate().unwrap();
            assert_eq!((r.width, r.height, r.format), (256, 128, f));
            let back = decode(&t, 0).unwrap();
            assert_eq!(back.dimensions(), (256, 128));
            if f != TextureFormat::Ati2 {
                let p = psnr(&img, &back);
                assert!(p > 30.0, "{f:?}: psnr {p}");
            }
            // every level decodes
            for l in 0..t.levels {
                decode(&t, l).unwrap();
            }
        }
    }

    #[test]
    fn profiles_choose_formats() {
        let opaque = gradient(512, 512, false);
        let alpha = gradient(512, 512, true);
        let q = |img: &RgbaImage, p| {
            encode(
                img,
                "t",
                &EncodeOptions {
                    profile: p,
                    ..Default::default()
                },
            )
            .unwrap()
            .1
        };
        assert_eq!(q(&opaque, Profile::Quality).format, TextureFormat::Bc7);
        assert_eq!(q(&opaque, Profile::Balanced).format, TextureFormat::Dxt1);
        assert_eq!(q(&alpha, Profile::Balanced).format, TextureFormat::Dxt5);
        let small = q(&opaque, Profile::Small);
        assert_eq!((small.width, small.levels), (512, 8)); // 512 … 4
        let big = gradient(3000, 3000, false);
        assert_eq!(q(&big, Profile::Small).width, 1024);
    }

    #[test]
    fn dds_roundtrip() {
        for f in [
            TextureFormat::Dxt1,
            TextureFormat::Dxt5,
            TextureFormat::Bc7,
            TextureFormat::Ati2,
            TextureFormat::A8R8G8B8,
        ] {
            let img = gradient(64, 64, f != TextureFormat::Dxt1);
            let (t, _) = encode(
                &img,
                "d",
                &EncodeOptions {
                    format: Some(f),
                    ..Default::default()
                },
            )
            .unwrap();
            let dds = to_dds(&t).unwrap();
            let back = from_dds(&dds, "d", USAGE_DIFFUSE).unwrap();
            assert_eq!(
                (back.width, back.height, back.format, back.levels),
                (t.width, t.height, t.format, t.levels),
                "{f:?}"
            );
            assert_eq!(back.data, t.data);
        }
        assert!(from_dds(b"DDS garbage", "x", USAGE_DIFFUSE).is_err());
        assert!(from_dds(&[0u8; 200], "x", USAGE_DIFFUSE).is_err());
    }

    #[test]
    fn png_import_and_ytd() {
        let dir = std::env::temp_dir().join(format!("tt_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("in.png");
        gradient(300, 200, false).save(&p).unwrap();
        let (t, r) = import_file(&p, "jbib_diff_000_a_uni", &EncodeOptions::default()).unwrap();
        assert_eq!((r.width, r.height), (256, 256));
        assert!(r.psnr.unwrap() > 25.0);
        let mut d = gta_formats::ytd_write::Dictionary::default();
        d.textures.push(t);
        let bytes = d.write().unwrap();
        let parsed = gta_formats::ytd::parse(&bytes).unwrap();
        assert_eq!(parsed.textures[0].name, "jbib_diff_000_a_uni");
        assert!(load_rgba(&dir.join("missing.png")).is_err());
        std::fs::write(dir.join("bad.png"), b"nope").unwrap();
        assert!(load_rgba(&dir.join("bad.png")).is_err());
        std::fs::remove_dir_all(&dir).ok();
    }
}
