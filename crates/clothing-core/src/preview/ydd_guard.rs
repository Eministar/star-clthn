//! Bound the work done by the native YDD parser on a single Legacy resource.
//! The individual pointers can be in bounds while the expanded graph is too
//! large, since buffers and pointer arrays can be referenced multiple times.

use crate::error::{CoreError, Result};
use rage_formats::resource::{prepare_rsc7, u16_le, u32_le, u64_le, ResReader, SYSTEM_BASE};

fn malformed() -> CoreError {
    CoreError::Invalid(
        "Die YDD-Struktur ist beschädigt oder überschreitet das Vorschau-Limit.".into(),
    )
}

pub(super) type Palettes = [Vec<Vec<u16>>;4];

pub(super) fn check(bytes: &[u8]) -> Result<Vec<Palettes>> {
    let mut palettes = Vec::new();
    let (system, graphics) = prepare_rsc7(bytes).map_err(|e| CoreError::Invalid(e.to_string()))?;
    let reader = ResReader {
        system: &system,
        graphics: &graphics,
    };
    let dictionary = reader.resolve(SYSTEM_BASE, 0x40).ok_or_else(malformed)?;
    let mut budget = 128 * 1024 * 1024u64;
    let mut charge = |size| -> Result<()> {
        budget = budget.checked_sub(size).ok_or_else(malformed)?;
        Ok(())
    };
    for pointer in pointers(
        &reader,
        u64_le(dictionary, 0x30),
        u16_le(dictionary, 0x38),
        256,
    )? {
        let drawable = reader.resolve(pointer, 0xD0).ok_or_else(malformed)?;
        if let Some(group) = reader.resolve(u64_le(drawable, 0x10), 0x40) {
            for shader in pointers(&reader, u64_le(group, 0x10), u16_le(group, 0x18), 512)? {
                let shader = reader.resolve(shader, 0x30).ok_or_else(malformed)?;
                let parameters = u64::from(shader[0x10]);
                // A parameter may contain up to 255 Vec4 values.
                charge(512 + parameters * 4096)?;
            }
            if let Some(dict) = reader.resolve(u64_le(group, 0x08), 0x40) {
                for texture in pointers(&reader, u64_le(dict, 0x30), u16_le(dict, 0x38), 512)? {
                    let texture = reader.resolve(texture, 0x90).ok_or_else(malformed)?;
                    let height = u64::from(u16_le(texture, 0x52));
                    let stride = u64::from(u16_le(texture, 0x56));
                    charge(512 + height * stride * 2)?;
                }
            }
        }
        let high = u64_le(drawable, 0x50);
        let levels = [
            if high == 0 {
                u64_le(drawable, 0xA0)
            } else {
                high
            },
            u64_le(drawable, 0x58),
            u64_le(drawable, 0x60),
            u64_le(drawable, 0x68),
        ];
        let mut per_lod: Palettes = Default::default();
        for (address, lod) in levels.into_iter().zip(&mut per_lod) {
            let Some(list) = reader.read_pointer_list_header(address) else {
                continue;
            };
            let count = if list.count == 0 {
                list.capacity
            } else {
                list.count
            };
            for model in pointers(&reader, list.pointer, count, 512)? {
                let model = reader.resolve(model, 0x30).ok_or_else(malformed)?;
                for geo in pointers(&reader, u64_le(model, 0x08), u16_le(model, 0x10), 512)? {
                    let geo = reader.resolve(geo, 0x98).ok_or_else(malformed)?;
                    // Preserve palette order alongside the parser's non-null meshes.
                    let count = usize::from(u16_le(geo, 0x72));
                    let palette = if (1..=256).contains(&count) {
                        reader.resolve(u64_le(geo, 0x68), 2*count)
                            .map(|ids|ids.chunks_exact(2).map(|p|u16_le(p,0)).collect::<Vec<_>>())
                            .unwrap_or_default()
                    } else { Vec::new() };
                    charge((palette.len() * 2 + 24) as u64)?;
                    lod.push(palette);
                    let mut vertices = u64::from(u16_le(geo, 0x60)) * u64::from(u16_le(geo, 0x70));
                    if let Some(vb) = reader.resolve(u64_le(geo, 0x18), 0x80) {
                        let legacy = u64::from(u32_le(vb, 0x18)) * u64::from(u16_le(vb, 0x08));
                        let gen9 = u64::from(u32_le(vb, 0x08)) * u64::from(u16_le(vb, 0x0C));
                        for (pointer, size) in [(0x10, legacy), (0x20, legacy), (0x18, gen9)] {
                            if size <= graphics.len().max(system.len()) as u64
                                && reader.resolve(u64_le(vb, pointer), size as usize).is_some()
                            {
                                vertices = vertices.max(size);
                            }
                        }
                    }
                    let indices = reader
                        .resolve(u64_le(geo, 0x38), 0x60)
                        .map_or(0, |b| u64::from(u32_le(b, 0x08)));
                    charge(512 + vertices + indices * 6)?;
                }
            }
        }
        palettes.push(per_lod);
    }
    Ok(palettes)
}

fn pointers<'a>(
    reader: &ResReader<'a>,
    address: u64,
    count: u16,
    limit: u16,
) -> Result<impl Iterator<Item = u64> + 'a> {
    if count > limit {
        return Err(malformed());
    }
    let bytes = if count == 0 {
        &[][..]
    } else {
        reader
            .resolve(address, usize::from(count) * 8)
            .ok_or_else(malformed)?
    };
    Ok(bytes
        .chunks_exact(8)
        .map(|p| u64_le(p, 0))
        .filter(|&p| p != 0))
}
