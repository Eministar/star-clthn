//! Writes YTDs with typical problems (no mips, uncompressed, NPOT) into a folder – for trying the auto-fix.
use gta_formats::texture_format::TextureFormat;
use gta_formats::ytd_write::Dictionary;
use texture_tools::{encode, EncodeOptions};

fn main() {
    let dir = std::path::PathBuf::from(
        std::env::args()
            .nth(1)
            .expect("usage: fix_demo <stream dir>"),
    );
    std::fs::create_dir_all(&dir).unwrap();
    let cases = [
        (
            "mp_m_freemode_01_demo^jbib_diff_000_a_uni.ytd",
            512,
            512,
            TextureFormat::Dxt1,
            false,
        ),
        (
            "mp_m_freemode_01_demo^jbib_diff_000_b_uni.ytd",
            512,
            512,
            TextureFormat::A8R8G8B8,
            true,
        ),
        (
            "mp_m_freemode_01_demo^jbib_diff_000_c_uni.ytd",
            300,
            200,
            TextureFormat::Dxt5,
            true,
        ),
        (
            "mp_m_freemode_01_demo^jbib_diff_1_a_uni.ytd",
            4096,
            4096,
            TextureFormat::Dxt1,
            true,
        ),
    ];
    for (name, w, h, format, mipmaps) in cases {
        let img = image::RgbaImage::from_fn(w, h, |x, y| {
            image::Rgba([
                (x * 7 % 256) as u8,
                (y * 3 % 256) as u8,
                ((x ^ y) % 256) as u8,
                255,
            ])
        });
        let opts = EncodeOptions {
            format: Some(format),
            mipmaps,
            power_of_two: false,
            max_edge: Some(8192),
            ..Default::default()
        };
        let (t, _) = encode(&img, "demo", &opts).unwrap();
        let p = dir.join(name);
        if p.exists() {
            eprintln!("exists, skipped: {}", p.display());
            continue;
        }
        std::fs::write(
            &p,
            Dictionary {
                textures: vec![t],
                ..Default::default()
            }
            .write()
            .unwrap(),
        )
        .unwrap();
        println!("{}", p.display());
    }
}
