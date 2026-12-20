use super::*;
use crate::outfits::Pick;
use rage_render::render::{render_parts, RenderPart};

impl Engine {
    pub fn render_outfit(
        &self,
        picks: &[Pick],
        body: bool,
        appearance: freemode::Appearance,
        view: &str,
    ) -> Result<(Vec<u8>, Vec<String>)> {
        let _gate = RENDER_GATE.lock().unwrap_or_else(|e| e.into_inner());
        let p = self.current()?;
        crate::outfits::preview(&p, "Preview", picks)?;
        let conn = p.conn()?;
        let mut slots = vec![];
        let mut gender = String::new();
        let mut scene = vec![];
        let mut warnings = vec![];
        let mut images = BTreeMap::new();
        let mut budget = 128 * 1024 * 1024usize;
        let mut append = |entry: DrawableEntry, dict: Option<Dictionary>| -> Result<()> {
            let d = &entry.drawable;
            let geo = geometry(d, d.best_lod().ok_or_else(|| invalid("LOD"))?.level)?;
            let (_, maps, notes) = material_images(d, dict.as_ref(), 512);
            warnings.extend(notes);
            let bytes = geo
                .meshes
                .iter()
                .map(|m| m.vertices.len() + m.indices.len())
                .sum::<usize>()
                + maps.values().map(|i| i.as_raw().len()).sum::<usize>();
            budget = budget
                .checked_sub(bytes)
                .ok_or_else(|| invalid("Outfit budget"))?;
            for (name, img) in maps {
                let key = rage_formats::rage_joaat(&name);
                if let Some((old, other)) = images.get(&key) {
                    if old != &name || other != &img {
                        return Err(invalid(format!("Conflicting material {name}")));
                    }
                }
                images.insert(key, (name, img));
            }
            scene.push(entry);
            Ok(())
        };
        for pick in picks {
            let detail = crate::catalog::get_item(&conn, pick.item_id)?;
            let [model] = detail.drawables.as_slice() else {
                return Err(invalid("Ambiguous model"));
            };
            gender = detail.item.gender.ok_or_else(|| invalid("gender"))?;
            slots.push(detail.item.slot_code);
            let mut entries = read_ydd(Path::new(&model.abs_path))?;
            if entries.len() != 1 {
                return Err(invalid("Ambiguous model"));
            }
            let dict = pick
                .variant_id
                .map(|id| {
                    let variant = detail
                        .variations
                        .iter()
                        .find(|v| v.file.id == id)
                        .ok_or_else(|| invalid("variant"))?;
                    read_dictionary(Path::new(&variant.file.abs_path))
                })
                .transpose()?;
            append(entries.remove(0), dict)?;
        }
        if body {
            for (_, _, entry, dict, _) in self.base_assets(&gender, appearance, &slots)? {
                append(entry, dict)?
            }
        }
        let raw: Vec<_> = images
            .into_iter()
            .map(|(name_hash, (name, img))| rage_formats::ytd::YtdTexture {
                name_hash,
                name,
                width: img.width() as u16,
                height: img.height() as u16,
                depth: 1,
                levels: 1,
                stride: (img.width() * 4) as u16,
                format: rage_formats::ytd::TextureFormat::A8B8G8R8,
                pixel_data: img.into_raw(),
            })
            .collect();
        let mut textures = TextureSet::new();
        textures.push_layer(&raw);
        let parts: Vec<_> = scene.iter().map(|e| RenderPart::new(&e.drawable)).collect();
        let (_, image, _) = render_parts(
            &parts,
            &textures,
            &RenderOptions {
                width: 768,
                height: 768,
                background: [0; 4],
                facing: Facing::NegativeY,
                vertex_colors: false,
                ..Default::default()
            },
            &[view.parse::<View>().map_err(invalid)?],
        )
        .map_err(invalid)?
        .pop()
        .ok_or_else(|| invalid("Render"))?;
        if !image.pixels().any(|pixel| pixel[3] != 0) {
            return Err(invalid("Empty render"));
        }
        Ok((texture_tools::png_bytes(&image).map_err(invalid)?, warnings))
    }
}
