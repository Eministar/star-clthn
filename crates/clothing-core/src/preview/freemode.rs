//! Read-only Legacy assets via a local CodeWalker index, open RPF7 or loose files.
use super::*;
use rage_rpf::{RpfArchive, RpfEntryKind as Kind};
use std::io::{Read, Seek, SeekFrom};

struct Archive {
    file: std::fs::File,
    start: u64,
    size: u64,
    path: PathBuf,
}
impl Archive {
    fn bytes(&mut self, offset: u64, len: u64) -> Result<Vec<u8>> {
        if len > MAX_RESOURCE || offset.saturating_add(len) > self.size {
            return Err(invalid("RPF bounds"));
        }
        let mut data = vec![0; len as usize];
        self.file
            .seek(SeekFrom::Start(self.start + offset))
            .and_then(|_| self.file.read_exact(&mut data))
            .map_err(|e| CoreError::io(&self.path, e))?;
        Ok(data)
    }
    fn index(&mut self) -> Result<RpfArchive> {
        let h = self.bytes(0, 16)?;
        let word = |i: usize| u32::from_le_bytes(h[i..i + 4].try_into().unwrap());
        if word(0) != rage_rpf::RPF7_MAGIC {
            return Err(invalid("RPF7 required"));
        }
        if !matches!(word(12), 0 | 0x4e45504f) {
            return Err(invalid("Encrypted RPF7. Select an open Freemode source."));
        }
        if word(4) > 250000 || word(8) > 16 * 1024 * 1024 {
            return Err(invalid("RPF index limit"));
        }
        let data = self.bytes(0, 16 + 16 * u64::from(word(4)) + u64::from(word(8)))?;
        RpfArchive::parse(&data, "freemode.rpf", None).map_err(invalid)
    }
    fn open(path: PathBuf) -> Result<Self> {
        let file = std::fs::File::open(&path).map_err(|e| CoreError::io(&path, e))?;
        let size = file.metadata().map_err(|e| CoreError::io(&path, e))?.len();
        Ok(Self {
            file,
            path,
            start: 0,
            size,
        })
    }
    fn ped(mut self, ped: &str) -> Result<Source> {
        for _ in 0..3 {
            let toc = self.index()?;
            let mut found = Vec::new();
            for entry in &toc.entries {
                if entry.name_lower == ped {
                    if let Kind::Directory {
                        entries_index,
                        entries_count,
                    } = entry.kind
                    {
                        let dir = toc
                            .entries
                            .get(
                                entries_index as usize
                                    ..entries_index as usize + entries_count as usize,
                            )
                            .ok_or_else(|| invalid("RPF directory"))?;
                        let mut files = BTreeMap::new();
                        for e in dir {
                            if let Kind::ResourceFile {
                                file_offset,
                                file_size,
                                is_encrypted: false,
                                system_flags,
                                graphics_flags,
                            } = e.kind
                            {
                                if files
                                    .insert(
                                        e.name_lower.clone(),
                                        (
                                            u64::from(file_offset) * 512,
                                            u64::from(file_size),
                                            system_flags,
                                            graphics_flags,
                                        ),
                                    )
                                    .is_some()
                                {
                                    return Err(invalid("Duplicate ped file"));
                                }
                            }
                        }
                        found.push(files)
                    }
                }
            }
            if found.len() == 1 {
                return Ok(Source::Rpf(self, found.pop().unwrap()));
            }
            if !found.is_empty() {
                return Err(invalid("Ambiguous ped"));
            }
            let archives: Vec<_> = toc
                .entries
                .iter()
                .filter(|e| {
                    matches!(
                        e.name_lower.as_str(),
                        "streamedpeds_mp.rpf" | "cdimages.rpf"
                    )
                })
                .collect();
            let [e] = archives.as_slice() else {
                return Err(invalid("Freemode directory missing or ambiguous"));
            };
            let Kind::BinaryFile {
                file_offset,
                file_size: 0,
                uncompressed_size,
                is_encrypted: false,
            } = e.kind
            else {
                return Err(invalid("Unsupported nested RPF"));
            };
            let offset = u64::from(file_offset) * 512;
            if offset + u64::from(uncompressed_size) > self.size {
                return Err(invalid("Nested RPF bounds"));
            }
            self.start += offset;
            self.size = uncompressed_size.into();
        }
        Err(invalid("RPF nesting limit"))
    }
}
type Entry = (u64, u64, u32, u32);
#[derive(Serialize, serde::Deserialize)]
struct LegacyIndex {
    stamp: Stamp,
    entries: BTreeMap<String, Entry>,
}
impl Engine {
    fn index_path(&self) -> PathBuf {
        self.paths().data_dir.join("preview/legacy-v1.json")
    }
    pub fn register_legacy(&self, archive: &Path, data: &[u8]) -> Result<usize> {
        if data.len() > 4 * 1024 * 1024 {
            return Err(invalid("Index size"));
        }
        let entries: BTreeMap<String, Entry> = serde_json::from_slice(data)?;
        let stamp = stamp(archive)?;
        for (offset, len, _, _) in entries.values() {
            if *len < 16 || *len > MAX_RESOURCE || offset.saturating_add(*len) > stamp.1 {
                return Err(invalid("Archive index bounds"));
            }
        }
        for gender in ["m", "f"] {
            let ped = format!("mp_{gender}_freemode_01");
            for file in [
                ".yft",
                ".ymt",
                "/head_000_r.ydd",
                "/uppr_000_r.ydd",
                "/lowr_000_r.ydd",
                "/feet_000_r.ydd",
            ] {
                if !entries.contains_key(&format!("{ped}{file}"))
                    && !entries.contains_key(&format!("{ped}{}", file.replace("_r.ydd", "_u.ydd")))
                {
                    return Err(invalid(format!("Missing {ped}{file}")));
                }
            }
        }
        let count = entries.len();
        fsutil::write_json_atomic(&self.index_path(), &LegacyIndex { stamp, entries })?;
        Ok(count)
    }
    fn legacy_index(&self, path: &Path) -> Result<LegacyIndex> {
        let index: LegacyIndex = serde_json::from_slice(
            &fsutil::read_limited(&self.index_path(), 4 * 1024 * 1024)
                .map_err(|e| CoreError::io(&self.index_path(), e))?,
        )?;
        if index.stamp != stamp(path)? {
            return Err(invalid(
                "GTA installation changed. Refresh CodeWalker index.",
            ));
        }
        Ok(index)
    }
    pub fn legacy_count(&self) -> Result<usize> {
        let root = crate::settings::gta_installation(self.settings().gta_dir.as_deref())
            .ok_or_else(|| invalid("GTA V Legacy"))?;
        Ok(self.legacy_index(&root.join("x64v.rpf"))?.entries.len())
    }
}
enum Source {
    Loose(PathBuf),
    Rpf(Archive, BTreeMap<String, Entry>),
}
impl Source {
    fn from(engine: &Engine, ped: &str) -> Result<Self> {
        let settings = engine.settings();
        let file = if let Some(root) = &settings.freemode_dir {
            let root = Path::new(root);
            if !root.is_absolute() || root.to_string_lossy().starts_with(r"\\") {
                return Err(invalid("Local directory required"));
            }
            let dir = root.join(ped);
            if dir.is_dir() {
                return Ok(Self::Loose(dir));
            }
            root.join("streamedpeds_mp.rpf")
        } else {
            let root = crate::settings::gta_installation(settings.gta_dir.as_deref())
                .ok_or_else(|| invalid("GTA V Legacy"))?;
            let original = root.join("x64v.rpf");
            if engine.index_path().is_file() {
                let index = engine.legacy_index(&original)?;
                let prefix = format!("{ped}/");
                let entries = index
                    .entries
                    .into_iter()
                    .filter_map(|(path, e)| {
                        path.strip_prefix(&prefix).map(|name| (name.to_string(), e))
                    })
                    .collect();
                return Ok(Self::Rpf(Archive::open(original)?, entries));
            }
            let modified = root.join("mods/x64v.rpf");
            if modified.is_file() {
                modified
            } else {
                root.join("x64v.rpf")
            }
        };
        Archive::open(file)?.ped(ped)
    }
    fn has(&self, name: &str) -> bool {
        match self {
            Self::Loose(root) => root.join(name).is_file(),
            Self::Rpf(_, map) => map.contains_key(name),
        }
    }
    fn read(&mut self, name: &str, version: u32) -> Result<Vec<u8>> {
        match self {
            Self::Loose(root) => resource_bytes(&root.join(name), version),
            Self::Rpf(a, map) => {
                let &(off, len, sys, gfx) = map.get(name).ok_or_else(|| invalid(name))?;
                if len == 0xffffff {
                    return Err(invalid("RPF extended resource size"));
                }
                let mut bytes = a.bytes(off, len)?;
                if bytes.len() < 16 {
                    return Err(invalid("RPF resource truncated"));
                }
                // In-archive resources use directory flags in place of the loose RSC7 header.
                for (chunk, word) in bytes[..16].chunks_exact_mut(4).zip([
                    u32::from_le_bytes(*b"RSC7"),
                    ((sys >> 28) << 4) | (gfx >> 28),
                    sys,
                    gfx,
                ]) {
                    chunk.copy_from_slice(&word.to_le_bytes());
                }
                validate_resource(bytes, version)
            }
        }
    }
}
#[derive(Serialize)]
pub struct BodyPart {
    slot: String,
    pub(super) model: String,
    pub(super) geometry: Geometry,
    pub(super) maps: ModelTextures,
}

#[derive(Clone, Copy, serde::Deserialize)]
#[serde(default)]
pub struct Appearance {
    pub torso: u16,
    pub skin: u8,
    pub head: u16,
    pub hair: u16,
}
impl Default for Appearance {
    fn default() -> Self {
        Self {
            torso: 0,
            skin: 0,
            head: 0,
            hair: 1,
        }
    }
}

impl Engine {
    pub fn freemode(
        &self,
        gender: &str,
        appearance: Appearance,
        exclude: &[String],
    ) -> Result<Vec<BodyPart>> {
        let mut result = Vec::new();
        let mut budget = 128 * 1024 * 1024usize;
        for (slot, model, entry, dictionary, palettes) in self.base_assets(gender, appearance, exclude)? {
            let d = &entry.drawable;
            let lod = d.best_lod().ok_or_else(|| invalid("LOD"))?.level;
            let geometry = weighted_geometry(d, lod, Some(&palettes))?;
            let letter = if matches!(slot, "feet" | "lowr") {
                char::from(b'a' + appearance.skin)
            } else {
                'a'
            };
            let (materials, decoded, mut warnings) = material_images(d, dictionary.as_ref(), 1024);
            if dictionary.is_none() {
                warnings.push(format!("{slot}: no external YTD for {letter}"))
            }
            let mut images = BTreeMap::new();
            for (name, image) in decoded {
                images.insert(
                    name,
                    data_url(&texture_tools::png_bytes(&image).map_err(invalid)?),
                );
            }
            let size = geometry
                .meshes
                .iter()
                .map(|m| m.vertices.len() + m.indices.len() + m.skin.as_ref().map_or(0,String::len))
                .sum::<usize>()
                + images.values().map(String::len).sum::<usize>();
            budget = budget
                .checked_sub(size)
                .ok_or_else(|| invalid("Freemode preview limit"))?;
            result.push(BodyPart {
                slot: slot.into(),
                model,
                geometry,
                maps: ModelTextures {
                    materials,
                    images,
                    warnings,
                },
            });
        }
        Ok(result)
    }
    pub(super) fn base_assets(
        &self,
        gender: &str,
        appearance: Appearance,
        exclude: &[String],
    ) -> Result<Vec<(&'static str, String, DrawableEntry, Option<Dictionary>, ydd_guard::Palettes)>> {
        let ped = match gender {
            "male" => "mp_m_freemode_01",
            "female" => "mp_f_freemode_01",
            _ => return Err(invalid("gender")),
        };
        let Appearance {
            torso,
            skin,
            head,
            hair,
        } = appearance;
        if skin > 25 || torso > 999 || head > 999 || hair > 999 {
            return Err(invalid("Freemode index"));
        }
        let mut source = Source::from(self, ped)?;
        let mut result = vec![];

        for slot in ["head", "hair", "uppr", "jbib", "lowr", "feet"] {
            if exclude.iter().any(|s| s == slot) {
                continue;
            }
            let index = match slot {
                "uppr" => torso,
                "hair" => hair,
                "head" => head,
                _ => 0,
            };
            if (slot == "jbib" || (slot == "hair" && hair == 1))
                && !source.has(&format!("{slot}_{index:03}_u.ydd"))
            {
                continue;
            }
            let model = ["r", "u"]
                .map(|suffix| format!("{slot}_{index:03}_{suffix}.ydd"))
                .into_iter()
                .find(|f| source.has(f))
                .ok_or_else(|| invalid(format!("{ped}/{slot}_{index:03} missing")))?;
            let mut entries = parse_rigged(source.read(&model, rsc7::VERSION_YDD)?)?;
            if entries.len() != 1 {
                return Err(invalid("Ambiguous Freemode drawable"));
            }

            let letter = char::from(b'a' + skin);
            let letter = if matches!(slot, "head" | "hair" | "uppr" | "jbib") {
                'a'
            } else {
                letter
            };
            let dictionary = ["whi", "uni", "bla", "lat", "chi", "ara", "pak"]
                .map(|race| format!("{slot}_diff_{index:03}_{letter}_{race}.ytd"))
                .into_iter()
                .find(|f| source.has(f))
                .map(|f| {
                    source
                        .read(&f, rsc7::VERSION_YTD)
                        .and_then(|bytes| Dictionary::read_preview(&bytes).map_err(invalid))
                })
                .transpose()?;
            result.push((slot, model, entries.entries.pop().unwrap(), dictionary, entries.palettes.pop().unwrap()));
        }
        Ok(result)
    }
}
#[derive(Serialize)]
pub struct Joint {
    parent: i16,
    tag: u16,
    rotation: [f32; 4],
    translation: [f32; 3],
    scale: [f32; 3],
}

// Legacy FragType -> Drawable -> Skeleton -> 80-byte local bind transforms.
fn bind_pose(bytes: &[u8]) -> Result<Vec<Joint>> {
    use rage_formats::resource::{prepare_rsc7, u16_le, u32_le, u64_le, ResReader, SYSTEM_BASE};
    let (system, graphics) = prepare_rsc7(bytes).map_err(invalid)?;
    let reader = ResReader {
        system: &system,
        graphics: &graphics,
    };
    let bad = || invalid("Invalid Freemode skeleton");
    let frag = reader.resolve(SYSTEM_BASE, 0x38).ok_or_else(bad)?;
    let drawable = reader.resolve(u64_le(frag, 0x30), 0x20).ok_or_else(bad)?;
    let skeleton = reader
        .resolve(u64_le(drawable, 0x18), 0x60)
        .ok_or_else(bad)?;
    let count = u16_le(skeleton, 0x5e) as usize;
    if !(1..=1024).contains(&count) {
        return Err(bad());
    }
    let bones = reader
        .resolve(u64_le(skeleton, 0x20), 80 * count)
        .ok_or_else(bad)?;
    bones
        .chunks_exact(80)
        .enumerate()
        .map(|(index, raw)| {
            let parent = u16_le(raw, 0x32) as i16;
            if u16_le(raw, 0x42) as usize != index || parent < -1 || parent >= index as i16 {
                return Err(bad());
            }
            let scalar = |i: usize| f32::from_bits(u32_le(raw, i * 4));
            let rotation: [f32; 4] = std::array::from_fn(scalar);
            let translation: [f32; 3] = std::array::from_fn(|i| scalar(i + 4));
            let scale: [f32; 3] = std::array::from_fn(|i| scalar(i + 8));
            if !(0.98..=1.02).contains(&rotation.iter().map(|x| x * x).sum::<f32>())
                || !translation.iter().all(|v| v.abs() < 10.0)
                || !scale.iter().all(|v| v.abs() < 10.0)
            {
                return Err(bad());
            }
            Ok(Joint {
                parent,
                tag: u16_le(raw, 0x44),
                rotation,
                translation,
                scale,
            })
        })
        .collect()
}
impl Engine {
    pub fn freemode_skeleton(&self, gender: &str) -> Result<Vec<Joint>> {
        let name = match gender {
            "male" => "mp_m_freemode_01.yft",
            "female" => "mp_f_freemode_01.yft",
            _ => return Err(invalid("gender")),
        };
        let settings = self.settings();
        let data = if let Some(root) = settings.freemode_dir {
            let path = Path::new(&root);
            if !path.is_absolute() || root.starts_with(r"\") {
                return Err(invalid("Local directory required"));
            }
            resource_bytes(&path.join(name), 162)?
        } else {
            let path = crate::settings::gta_installation(settings.gta_dir.as_deref())
                .ok_or_else(|| invalid("GTA V Legacy"))?
                .join("x64v.rpf");
            let index = self.legacy_index(&path)?;
            Source::Rpf(Archive::open(path)?, index.entries).read(name, 162)?
        };
        bind_pose(&data)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires local Steam installation and private CodeWalker index"]
    fn legacy_live() {
        let dir = tempfile::tempdir().unwrap();
        let e = Engine::new(crate::settings::AppPaths::at(dir.path()));
        let root = crate::settings::gta_installation(None).unwrap();
        let data = std::fs::read(std::env::var_os("STAR_LEGACY_INDEX").unwrap()).unwrap();
        e.register_legacy(&root.join("x64v.rpf"), &data).unwrap();
        for gender in ["male", "female"] {
            let joints = e.freemode_skeleton(gender).unwrap();
            println!("{gender} joints {}", joints.len());
            assert!(joints.iter().any(|b| b.tag == 31086));
            for (slot, count) in [("head", 46), ("hair", 16), ("uppr", 16)] {
                let excluded = ["head", "hair", "uppr", "lowr", "jbib", "feet"]
                    .into_iter()
                    .filter(|s| *s != slot)
                    .map(str::to_owned)
                    .collect::<Vec<_>>();
                for i in 0..count {
                    let mut look = Appearance::default();
                    match slot {
                        "head" => look.head = i,
                        "hair" => look.hair = i,
                        _ => look.torso = i,
                    }
                    let entries = e
                        .base_assets(gender, look, &excluded)
                        .unwrap_or_else(|err| panic!("{gender}/{slot}/{i}: {err}"));
                    assert_eq!(entries.len(), 1);
                    let (_, model, entry, tex, _) = &entries[0];
                    let (maps, imgs, warnings) =
                        material_images(&entry.drawable, tex.as_ref(), 128);
                    assert!(
                        maps.iter().any(|m| m.external_diffuse.is_some()
                            && m.diffuse
                                .as_ref()
                                .is_some_and(|name| imgs.contains_key(name))),
                        "{gender}/{model}: {warnings:?}"
                    );
                }
            }
            let parts = e.freemode(gender, Appearance::default(), &[]).unwrap();
            assert_eq!(parts.len(), 6);
            for p in parts {
                println!(
                    "{} {} meshes={} textures={} {:?}",
                    gender,
                    p.model,
                    p.geometry.meshes.len(),
                    p.maps.images.len(),
                    p.maps.warnings
                );
                assert!(!p.geometry.meshes.is_empty());
                assert!(p.geometry.meshes.iter().all(|m|m.skin.is_some()),"{} {}",gender,p.model);
            }
        }
    }
    #[test]
    fn open_archive_limits_and_gender() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("streamedpeds_mp.rpf");
        let mut builder = rage_rpf::RpfBuilder::new(rage_rpf::RpfEncryption::Open);
        builder.add_file(
            "mp_f_freemode_01/head_000_r.ydd",
            rsc7::Resource::build_single_page(165, &[0; 256], &[0; 64]).unwrap(),
        );
        let mut bytes = builder.build(None).unwrap();
        std::fs::write(&path, &bytes).unwrap();
        let mut src = Archive::open(path.clone())
            .unwrap()
            .ped("mp_f_freemode_01")
            .unwrap();
        assert!(src.read("head_000_r.ydd", 165).is_ok());
        assert!(Archive::open(path.clone())
            .unwrap()
            .ped("mp_m_freemode_01")
            .is_err());
        bytes[12..16].copy_from_slice(&0x0fefffffu32.to_le_bytes());
        std::fs::write(&path, &bytes).unwrap();
        assert!(Archive::open(path).unwrap().index().is_err());
    }
}
