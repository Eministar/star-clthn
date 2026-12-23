//! Variant generator: recolour textures and place a logo. Writes new `.ytd`
//! files only; adding them to a pack goes through [`crate::variants`].
use super::{tex_err, ytd_err, MAX_YTD_BYTES};
use crate::error::{CoreError, Result};
use crate::fsutil;
use gta_formats::texture_format::TextureFormat;
use gta_formats::ytd_write::Dictionary;
use image::{imageops, RgbaImage};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use texture_tools::EncodeOptions;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Color {
    #[serde(default)]
    pub name: String,
    pub hex: String,
}

/// Recolour only pixels close to `hex` (`tolerance` 0..1 of the RGB range).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Only {
    pub hex: String,
    pub tolerance: f32,
}

/// Centre and width as fractions of the texture, so one placement fits every size.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Logo {
    pub path: String,
    pub x: f32,
    pub y: f32,
    pub width: f32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields, default)]
pub struct Recipe {
    pub colors: Vec<Color>,
    pub only: Option<Only>,
    pub logo: Option<Logo>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Generated {
    /// Index into the source files.
    pub source: usize,
    /// Colour name, empty for logo-only results.
    pub label: String,
    pub path: String,
}

fn invalid(s: impl Into<String>) -> CoreError {
    CoreError::Invalid(s.into())
}

fn rgb(hex: &str) -> Result<[f32; 3]> {
    let v = hex
        .strip_prefix('#')
        .filter(|h| h.len() == 6)
        .and_then(|h| u32::from_str_radix(h, 16).ok())
        .ok_or_else(|| invalid(format!("{hex}: Farbe bitte als #rrggbb angeben")))?;
    Ok([(v >> 16) as u8, (v >> 8) as u8, v as u8].map(f32::from))
}

/// Tint towards `to`, keeping folds and shading (brightness relative to the recoloured area).
fn recolor(img: &mut RgbaImage, to: [f32; 3], only: Option<([f32; 3], f32)>) {
    let weight = |p: &[u8; 4]| {
        if p[3] == 0 {
            return 0.0;
        }
        only.map_or(1.0, |(c, tolerance)| {
            let d = (0..3).map(|i| (p[i] as f32 - c[i]).powi(2)).sum::<f32>().sqrt() / 441.7;
            // soft edge of 5 % avoids hard seams
            (1.0 - (d - tolerance) / 0.05).clamp(0.0, 1.0)
        })
    };
    let luma = |p: &[u8; 4]| 0.2126 * p[0] as f32 + 0.7152 * p[1] as f32 + 0.0722 * p[2] as f32;
    let (sum, total) = img.pixels().fold((0f64, 0f64), |(s, t), p| {
        let w = weight(&p.0);
        (s + (w * luma(&p.0)) as f64, t + w as f64)
    });
    let mean = ((sum / total.max(1.0)) as f32).max(1.0);
    for p in img.pixels_mut() {
        let (w, shade) = (weight(&p.0), luma(&p.0) / mean);
        for (v, target) in p.0.iter_mut().zip(to) {
            *v = (*v as f32 * (1.0 - w) + (target * shade).min(255.0) * w).round() as u8;
        }
    }
}

struct Prepared<'a> {
    recipe: &'a Recipe,
    colors: Vec<Option<[f32; 3]>>,
    only: Option<([f32; 3], f32)>,
    logo: Option<(RgbaImage, &'a Logo)>,
}

fn prepare(files: usize, recipe: &Recipe) -> Result<Prepared<'_>> {
    let mut colors = recipe
        .colors
        .iter()
        .map(|c| rgb(&c.hex).map(Some))
        .collect::<Result<Vec<_>>>()?;
    if colors.is_empty() {
        colors.push(None);
    }
    if files == 0 || files * colors.len() > crate::variants::MAX_VARIANTS {
        return Err(invalid(format!(
            "{} Ergebnisse – möglich sind 1 bis {}.",
            files * colors.len(),
            crate::variants::MAX_VARIANTS
        )));
    }
    let only = match &recipe.only {
        Some(o) if (0.0..=1.0).contains(&o.tolerance) => Some((rgb(&o.hex)?, o.tolerance)),
        Some(_) => return Err(invalid("Toleranz muss zwischen 0 und 1 liegen.")),
        None => None,
    };
    let logo = match &recipe.logo {
        Some(l)
            if (0.0..=1.0).contains(&l.x)
                && (0.0..=1.0).contains(&l.y)
                && (0.01..=1.0).contains(&l.width) =>
        {
            let img = texture_tools::load_rgba(Path::new(&l.path)).map_err(tex_err)?;
            Some((img, l))
        }
        Some(_) => return Err(invalid("Logo liegt außerhalb der Textur.")),
        None => None,
    };
    Ok(Prepared { recipe, colors, only, logo })
}

impl Prepared<'_> {
    fn label(&self, i: usize) -> String {
        self.recipe.colors.get(i).map(|c| c.name.trim().to_string()).unwrap_or_default()
    }
    fn render(&self, base: &RgbaImage, color: Option<[f32; 3]>) -> RgbaImage {
        let mut img = base.clone();
        if let Some(c) = color {
            recolor(&mut img, c, self.only);
        }
        if let Some((logo, at)) = &self.logo {
            let (w, h) = (img.width() as f32, img.height() as f32);
            let lw = (at.width * w).round().max(1.0);
            let lh = (lw * logo.height() as f32 / logo.width() as f32).round().max(1.0);
            // a very tall logo must not allocate more than the texture can show
            let scale = (h / lh).min(1.0);
            let (lw, lh) = ((lw * scale).max(1.0), (lh * scale).max(1.0));
            let small = imageops::resize(logo, lw as u32, lh as u32, imageops::FilterType::Lanczos3);
            let (x, y) = (at.x * w - lw / 2.0, at.y * h - lh / 2.0);
            imageops::overlay(&mut img, &small, x as i64, y as i64);
        }
        img
    }
}

fn open(path: &Path) -> Result<(Dictionary, usize)> {
    let bytes = fsutil::read_limited(path, MAX_YTD_BYTES).map_err(|e| CoreError::io(path, e))?;
    let dict = Dictionary::read(&bytes).map_err(ytd_err)?;
    let diffuse: Vec<usize> = (0..dict.textures.len())
        .filter(|&i| {
            dict.textures.len() == 1
                || dict.textures[i].name.to_ascii_lowercase().contains("_diff_")
        })
        .collect();
    let [index] = diffuse[..] else {
        return Err(invalid(format!(
            "{}: Farbtextur ist nicht eindeutig ({} Texturen).",
            path.display(),
            dict.textures.len()
        )));
    };
    Ok((dict, index))
}

/// Small PNG per result, in the same order as [`generate`]. Writes nothing.
/// An empty recipe shows the sources.
pub fn preview(files: &[PathBuf], recipe: &Recipe) -> Result<Vec<Vec<u8>>> {
    let p = prepare(files.len(), recipe)?;
    let mut out = Vec::new();
    for f in files {
        let (dict, i) = open(f)?;
        let base = texture_tools::preview(&dict.textures[i], 256).map_err(tex_err)?;
        for &c in &p.colors {
            out.push(texture_tools::png_bytes(&p.render(&base, c)).map_err(tex_err)?);
        }
    }
    Ok(out)
}

/// Write one `.ytd` per source and colour below `out_dir`. Size, texture name and,
/// where possible, format stay as in the source.
pub fn generate(files: &[PathBuf], recipe: &Recipe, out_dir: &Path) -> Result<Vec<Generated>> {
    if recipe.colors.is_empty() && recipe.logo.is_none() {
        return Err(invalid("Bitte mindestens eine Farbe oder ein Logo wählen."));
    }
    let p = prepare(files.len(), recipe)?;
    let mut out = Vec::new();
    for (source, f) in files.iter().enumerate() {
        let name = f.file_name().ok_or_else(|| invalid("Dateiname fehlt"))?;
        let (mut dict, i) = open(f)?;
        let old = dict.textures[i].clone();
        let base = texture_tools::decode(&old, 0).map_err(tex_err)?;
        for (n, &c) in p.colors.iter().enumerate() {
            let img = p.render(&base, c);
            let lossy_alpha = old.format == TextureFormat::Dxt1 && texture_tools::has_alpha(&img);
            let opts = EncodeOptions {
                format: Some(old.format)
                    .filter(|&f| texture_tools::can_encode(f) && !lossy_alpha),
                max_edge: Some(old.width.max(old.height) as u32),
                power_of_two: false,
                usage: old.usage(),
                ..Default::default()
            };
            let (mut t, _) = texture_tools::encode(&img, &old.name, &opts).map_err(tex_err)?;
            t.name_bytes = old.name_bytes.clone();
            t.raw = old.raw;
            dict.textures[i] = t;
            // own folder per result: the file name carries slot and race for the variant plan
            let path = out_dir.join(format!("{source}_{n}")).join(name);
            std::fs::create_dir_all(path.parent().unwrap_or(out_dir))
                .map_err(|e| CoreError::io(out_dir, e))?;
            fsutil::write_atomic(&path, &dict.write_verified().map_err(ytd_err)?)?;
            out.push(Generated {
                source,
                label: p.label(n),
                path: path.display().to_string(),
            });
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    #[test]
    fn recolours_fabric_keeps_badge_and_places_logo() {
        let tmp = tempfile::tempdir().unwrap();
        // grey fabric with light and dark half, red badge in the lower left corner
        let img = RgbaImage::from_fn(64, 64, |x, y| {
            if x < 16 && y >= 48 {
                Rgba([200, 0, 0, 255])
            } else if x < 32 {
                Rgba([100, 100, 100, 255])
            } else {
                Rgba([150, 150, 150, 255])
            }
        });
        let opts = EncodeOptions::default();
        let (tex, _) = texture_tools::encode(&img, "jbib_diff_000_a_whi", &opts).unwrap();
        let file = tmp.path().join("p^jbib_diff_000_a_whi.ytd");
        let dict = Dictionary { textures: vec![tex], ..Default::default() };
        std::fs::write(&file, dict.write_verified().unwrap()).unwrap();
        let before = std::fs::read(&file).unwrap();
        let logo = tmp.path().join("logo.png");
        RgbaImage::from_pixel(8, 8, Rgba([0, 255, 0, 255])).save(&logo).unwrap();
        let color = |name: &str, hex: &str| Color { name: name.into(), hex: hex.into() };
        let mut recipe = Recipe {
            colors: vec![color("Blau", "#0000c8"), color("Sand", "#c8b464")],
            only: Some(Only { hex: "#808080".into(), tolerance: 0.15 }),
            logo: Some(Logo { path: logo.display().to_string(), x: 0.75, y: 0.25, width: 0.25 }),
        };
        let out = tmp.path().join("out");
        let r = generate(std::slice::from_ref(&file), &recipe, &out).unwrap();
        assert_eq!(r.iter().map(|g| g.label.as_str()).collect::<Vec<_>>(), ["Blau", "Sand"]);
        assert!(r.iter().all(|g| g.path.ends_with("p^jbib_diff_000_a_whi.ytd")));
        let (d, i) = open(Path::new(&r[0].path)).unwrap();
        let t = &d.textures[i];
        assert_eq!((t.width, t.height, t.format), (64, 64, TextureFormat::Dxt1));
        assert_eq!(t.name, "jbib_diff_000_a_whi");
        let px = texture_tools::decode(t, 0).unwrap();
        let (dark, light) = (px.get_pixel(20, 20).0, px.get_pixel(36, 56).0);
        assert!(dark[0] < 20 && dark[2] > 100 && light[2] > dark[2] + 40, "{dark:?} {light:?}");
        let badge = px.get_pixel(5, 58).0;
        assert!(badge[0] > 180 && badge[2] < 20, "{badge:?}");
        assert!(px.get_pixel(48, 16).0[1] > 240, "logo");
        assert_eq!(before, std::fs::read(&file).unwrap());
        assert_eq!(preview(std::slice::from_ref(&file), &recipe).unwrap().len(), 2);

        recipe.colors[0].hex = "blau".into();
        assert!(preview(std::slice::from_ref(&file), &recipe).is_err());
        assert!(generate(&[file], &Recipe::default(), &out).is_err());
    }
}
