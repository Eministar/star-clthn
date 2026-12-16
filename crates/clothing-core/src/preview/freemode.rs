//! Local read-only sources. Only explicitly open RPF7 containers are accepted.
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
                                ..
                            } = e.kind
                            {
                                if files
                                    .insert(
                                        e.name_lower.clone(),
                                        (u64::from(file_offset) * 512, u64::from(file_size)),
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
enum Source {
    Loose(PathBuf),
    Rpf(Archive, BTreeMap<String, (u64, u64)>),
}
impl Source {
    fn from(settings: &crate::settings::Settings, ped: &str) -> Result<Self> {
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
                let &(off, len) = map.get(name).ok_or_else(|| invalid(name))?;
                if len == 0xffffff {
                    return Err(invalid("RPF extended resource size"));
                }
                validate_resource(a.bytes(off, len)?, version)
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

impl Engine {
    pub fn freemode(
        &self,
        gender: &str,
        torso: u16,
        skin: u8,
        exclude: &[String],
    ) -> Result<Vec<BodyPart>> {
        let mut result = Vec::new();
        let mut budget = 128 * 1024 * 1024usize;
        for (slot, model, entry, dictionary) in self.base_assets(gender, torso, skin, exclude)? {
            let d = &entry.drawable;
            let lod = d.best_lod().ok_or_else(|| invalid("LOD"))?.level;
            let geometry = geometry(d, lod)?;
            let letter = char::from(b'a' + skin);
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
                .map(|m| m.vertices.len() + m.indices.len())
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
        torso: u16,
        skin: u8,
        exclude: &[String],
    ) -> Result<Vec<(&'static str, String, DrawableEntry, Option<Dictionary>)>> {
        let ped = match gender {
            "male" => "mp_m_freemode_01",
            "female" => "mp_f_freemode_01",
            _ => return Err(invalid("gender")),
        };
        if skin > 25 || torso > 999 {
            return Err(invalid("Freemode index"));
        }
        let mut source = Source::from(&self.settings(), ped)?;
        let mut result = vec![];

        for slot in ["head", "uppr", "lowr", "feet"] {
            if exclude.iter().any(|s| s == slot) {
                continue;
            }
            let index = if slot == "uppr" { torso } else { 0 };
            let model = ["r", "u"]
                .map(|suffix| format!("{slot}_{index:03}_{suffix}.ydd"))
                .into_iter()
                .find(|f| source.has(f))
                .ok_or_else(|| invalid(format!("{ped}/{slot}_{index:03} missing")))?;
            let entries = parse_model(source.read(&model, rsc7::VERSION_YDD)?)?;
            if entries.len() != 1 {
                return Err(invalid("Ambiguous Freemode drawable"));
            }

            let letter = char::from(b'a' + skin);
            let dictionary = ["whi", "uni"]
                .map(|race| format!("{slot}_diff_{index:03}_{letter}_{race}.ytd"))
                .into_iter()
                .find(|f| source.has(f))
                .map(|f| {
                    source
                        .read(&f, rsc7::VERSION_YTD)
                        .and_then(|bytes| Dictionary::read_preview(&bytes).map_err(invalid))
                })
                .transpose()?;
            result.push((slot, model, entries.into_iter().next().unwrap(), dictionary));
        }
        Ok(result)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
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
