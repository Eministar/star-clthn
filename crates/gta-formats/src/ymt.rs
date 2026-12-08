//! Ped variation YMT (`CPedVariationInfo`) on top of [`crate::meta`].
//!
//! The model keeps every structure's raw bytes and only interprets the fields
//! needed for editing (array pointers, counts, indices). Unknown fields are
//! therefore preserved exactly when a file is read and written again.
//!
//! Field offsets were taken from the structure infos embedded in real files
//! and are verified at load time against the declared structure sizes.

use crate::meta::{decode_pointer, meta_pointer, Block, Meta, MetaError};
use serde::Serialize;

pub const H_PED_VARIATION_INFO: u32 = 0x1676_0659;
pub const H_TEXTURE_DATA: u32 = 0x3DCE_CA65; // CPVTextureData (3)
pub const H_DRAWBL_DATA: u32 = 0x5B7E_F462; // CPVDrawblData (48)
pub const H_COMPONENT_DATA: u32 = 0xD2E9_26F4; // CPVComponentData (24)
pub const H_COMPONENT_INFO: u32 = 0x6F41_9FC9; // CComponentInfo (48)
pub const H_PROP_TEX_DATA: u32 = 0x0F2B_A572; // CPedPropTexData (12)
pub const H_PROP_META_DATA: u32 = 0x05A2_B494; // CPedPropMetaData (56)
pub const H_BYTES: u32 = 0x0000_0011; // raw byte arrays
pub const H_ANCHOR_PROPS: u32 = 0x815D_6E03; // CAnchorProps (24)

const ROOT_SIZE: usize = 112;
const DRAWBL_SIZE: usize = 48;
const COMP_SIZE: usize = 24;
const COMP_INFO_SIZE: usize = 48;
pub const TEX_SIZE: usize = 3;
const PROP_META_SIZE: usize = 56;
pub const PROP_TEX_SIZE: usize = 12;
const ANCHOR_SIZE: usize = 24;

/// Hard limit: drawable and texture indices are stored as `u8`.
pub const MAX_INDEX: usize = 255;

#[derive(Debug, Clone, PartialEq)]
pub struct Drawable {
    pub raw: [u8; DRAWBL_SIZE],
    pub textures: Vec<[u8; TEX_SIZE]>,
}

impl Drawable {
    pub fn prop_mask(&self) -> u8 {
        self.raw[0]
    }
    pub fn owns_cloth(&self) -> bool {
        self.raw[24] != 0
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Component {
    pub raw: [u8; COMP_SIZE],
    pub drawables: Vec<Drawable>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PropMeta {
    pub raw: [u8; PROP_META_SIZE],
    pub textures: Vec<[u8; PROP_TEX_SIZE]>,
}

impl PropMeta {
    pub fn anchor(&self) -> u8 {
        self.raw[50]
    }
    pub fn prop_id(&self) -> u8 {
        self.raw[51]
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Anchor {
    pub raw: [u8; ANCHOR_SIZE],
    /// Texture count of every prop on this anchor, indexed by prop id.
    pub props: Vec<u8>,
}

impl Anchor {
    pub fn anchor_id(&self) -> u32 {
        u32::from_le_bytes(self.raw[16..20].try_into().unwrap())
    }
}

#[derive(Debug, Clone)]
pub struct PedVariationInfo {
    meta: Meta,
    pub root: [u8; ROOT_SIZE],
    /// `availComp[component id]` = index into `components`, or 255.
    pub avail_comp: [u8; 12],
    pub components: Vec<Component>,
    pub comp_infos: Vec<[u8; COMP_INFO_SIZE]>,
    pub prop_metas: Vec<PropMeta>,
    pub anchors: Vec<Anchor>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct YmtSummary {
    pub dlc_name: String,
    /// (component id, drawable count, texture count)
    pub components: Vec<(u8, usize, usize)>,
    /// (anchor id, prop count)
    pub anchors: Vec<(u32, usize)>,
}

fn arr(b: &[u8], off: usize) -> (u32, usize) {
    let p = u32::from_le_bytes(b[off..off + 4].try_into().unwrap());
    let c = u16::from_le_bytes([b[off + 8], b[off + 9]]) as usize;
    (p, c)
}

fn set_arr(b: &mut [u8], off: usize, ptr: u32, count: usize) {
    b[off..off + 4].copy_from_slice(&ptr.to_le_bytes());
    b[off + 4..off + 8].copy_from_slice(&0u32.to_le_bytes());
    b[off + 8..off + 10].copy_from_slice(&(count as u16).to_le_bytes());
    b[off + 10..off + 12].copy_from_slice(&(count as u16).to_le_bytes());
    b[off + 12..off + 16].copy_from_slice(&0u32.to_le_bytes());
}

fn items(meta: &Meta, ptr: u32, count: usize, size: usize) -> Result<Vec<&[u8]>, MetaError> {
    if count == 0 {
        return Ok(Vec::new());
    }
    let (b, off) = decode_pointer(ptr)
        .ok_or_else(|| MetaError::Unsupported("null array with count".into()))?;
    let block = meta
        .blocks
        .get(b)
        .ok_or(MetaError::OutOfBounds(ptr as u64))?;
    let end = off + count * size;
    let data = block
        .data
        .get(off..end)
        .ok_or(MetaError::OutOfBounds(ptr as u64))?;
    Ok(data.chunks_exact(size).collect())
}

fn fixed<const N: usize>(s: &[u8]) -> [u8; N] {
    s.try_into().unwrap()
}

impl PedVariationInfo {
    pub fn parse(bytes: &[u8]) -> Result<Self, MetaError> {
        Self::from_meta(Meta::parse(bytes)?)
    }

    /// A new, empty ped variation file for the collection `dlc_name`
    /// (e.g. `mp_m_mypack`). Schema from [`crate::ymt_schema`].
    pub fn new_empty(dlc_name: &str) -> Result<Self, MetaError> {
        let mut root = [0u8; ROOT_SIZE];
        // bHasTexVariations, bHasDrawblVariations (as in tool-generated files)
        root[0] = 1;
        root[1] = 1;
        root[4..16].fill(255);
        root[104..108].copy_from_slice(&crate::meta::joaat(dlc_name).to_le_bytes());
        let meta = Meta::from_schema(
            crate::ymt_schema::ped_variation_prefix(),
            dlc_name,
            0,
            vec![Block {
                struct_hash: H_PED_VARIATION_INFO,
                data: root.to_vec(),
            }],
        )?;
        Self::from_meta(meta)
    }

    pub fn from_meta(meta: Meta) -> Result<Self, MetaError> {
        for (h, size) in [
            (H_PED_VARIATION_INFO, ROOT_SIZE),
            (H_TEXTURE_DATA, TEX_SIZE),
            (H_DRAWBL_DATA, DRAWBL_SIZE),
            (H_COMPONENT_DATA, COMP_SIZE),
            (H_COMPONENT_INFO, COMP_INFO_SIZE),
        ] {
            match meta.struct_size(h) {
                Some(s) if s as usize == size => {}
                Some(s) => {
                    return Err(MetaError::Unsupported(format!(
                        "struct 0x{h:08X} has size {s}, expected {size}"
                    )))
                }
                None => return Err(MetaError::MissingStructInfo(h)),
            }
        }
        let rb = &meta.blocks[meta.root_block];
        if rb.struct_hash != H_PED_VARIATION_INFO || rb.data.len() < ROOT_SIZE {
            return Err(MetaError::Unsupported(
                "root block is not CPedVariationInfo".into(),
            ));
        }
        let root: [u8; ROOT_SIZE] = fixed(&rb.data[..ROOT_SIZE]);
        let avail_comp: [u8; 12] = fixed(&root[4..16]);
        let (sel_ptr, sel_n) = arr(&root, 32);
        if sel_n != 0 || sel_ptr != 0 {
            return Err(MetaError::Unsupported("aSelectionSets is not empty".into()));
        }
        let (cp, cn) = arr(&root, 16);
        let mut components = Vec::with_capacity(cn);
        for c in items(&meta, cp, cn, COMP_SIZE)? {
            let (dp, dn) = arr(c, 8);
            let mut drawables = Vec::with_capacity(dn);
            for d in items(&meta, dp, dn, DRAWBL_SIZE)? {
                let (tp, tn) = arr(d, 8);
                let textures = items(&meta, tp, tn, TEX_SIZE)?
                    .into_iter()
                    .map(fixed)
                    .collect();
                drawables.push(Drawable {
                    raw: fixed(d),
                    textures,
                });
            }
            components.push(Component {
                raw: fixed(c),
                drawables,
            });
        }
        let (ip, inn) = arr(&root, 48);
        let comp_infos = items(&meta, ip, inn, COMP_INFO_SIZE)?
            .into_iter()
            .map(fixed)
            .collect();

        let (pmp, pmn) = arr(&root, 64 + 8);
        let (ap, an) = arr(&root, 64 + 24);
        let mut prop_metas = Vec::new();
        let mut anchors = Vec::new();
        if pmn > 0 || an > 0 {
            for (h, size) in [
                (H_PROP_META_DATA, PROP_META_SIZE),
                (H_PROP_TEX_DATA, PROP_TEX_SIZE),
                (H_ANCHOR_PROPS, ANCHOR_SIZE),
            ] {
                if meta.struct_size(h) != Some(size as u32) {
                    return Err(MetaError::MissingStructInfo(h));
                }
            }
            for m in items(&meta, pmp, pmn, PROP_META_SIZE)? {
                let (tp, tn) = arr(m, 24);
                let textures = items(&meta, tp, tn, PROP_TEX_SIZE)?
                    .into_iter()
                    .map(fixed)
                    .collect();
                prop_metas.push(PropMeta {
                    raw: fixed(m),
                    textures,
                });
            }
            for a in items(&meta, ap, an, ANCHOR_SIZE)? {
                let (pp, pn) = arr(a, 0);
                let props = items(&meta, pp, pn, 1)?.into_iter().map(|b| b[0]).collect();
                anchors.push(Anchor {
                    raw: fixed(a),
                    props,
                });
            }
        }
        let info = PedVariationInfo {
            meta,
            root,
            avail_comp,
            components,
            comp_infos,
            prop_metas,
            anchors,
        };
        info.check()?;
        Ok(info)
    }

    fn check(&self) -> Result<(), MetaError> {
        for (cid, &a) in self.avail_comp.iter().enumerate() {
            if a != 255 && a as usize >= self.components.len() {
                return Err(MetaError::Unsupported(format!(
                    "availComp[{cid}] = {a} out of range"
                )));
            }
        }
        Ok(())
    }

    pub fn dlc_name(&self) -> &str {
        &self.meta.name
    }

    /// `dlcName` hash stored in the root structure (joaat of the collection name).
    pub fn dlc_name_hash(&self) -> u32 {
        u32::from_le_bytes(self.root[104..108].try_into().unwrap())
    }

    pub fn summary(&self) -> YmtSummary {
        let mut components = Vec::new();
        for (cid, &a) in self.avail_comp.iter().enumerate() {
            if a != 255 {
                let c = &self.components[a as usize];
                components.push((
                    cid as u8,
                    c.drawables.len(),
                    c.drawables.iter().map(|d| d.textures.len()).sum(),
                ));
            }
        }
        YmtSummary {
            dlc_name: self.meta.name.clone(),
            components,
            anchors: self
                .anchors
                .iter()
                .map(|a| (a.anchor_id(), a.props.len()))
                .collect(),
        }
    }

    /// Number of drawables currently registered for a component id.
    pub fn drawable_count(&self, component_id: u8) -> usize {
        match self.avail_comp.get(component_id as usize) {
            Some(&a) if a != 255 => self.components[a as usize].drawables.len(),
            _ => 0,
        }
    }

    pub fn prop_count(&self, anchor_id: u8) -> usize {
        self.anchors
            .iter()
            .find(|a| a.anchor_id() == anchor_id as u32)
            .map(|a| a.props.len())
            .unwrap_or(0)
    }

    pub fn drawable(&self, component_id: u8, index: usize) -> Option<&Drawable> {
        let a = *self.avail_comp.get(component_id as usize)?;
        if a == 255 {
            return None;
        }
        self.components[a as usize].drawables.get(index)
    }

    /// Append a drawable to a component. `tex_ids` holds one race id per
    /// texture variation (see [`crate::naming::race_id`]). Returns the new drawable index.
    pub fn add_drawable(
        &mut self,
        component_id: u8,
        tex_ids: &[u8],
        prop_mask: u8,
        owns_cloth: bool,
    ) -> Result<usize, MetaError> {
        let textures = tex_ids.len();
        if component_id as usize >= 12 {
            return Err(MetaError::Unsupported(format!(
                "component id {component_id}"
            )));
        }
        if textures == 0 || textures > 26 {
            return Err(MetaError::Unsupported(format!(
                "{textures} textures (allowed 1-26)"
            )));
        }
        if self.avail_comp[component_id as usize] == 255 {
            // Insert a new component entry keeping aComponentData3 ordered by component id.
            let pos = self.avail_comp[..component_id as usize]
                .iter()
                .filter(|&&a| a != 255)
                .count();
            self.components.insert(
                pos,
                Component {
                    raw: [0; COMP_SIZE],
                    drawables: Vec::new(),
                },
            );
            let mut next = 0u8;
            for i in 0..12 {
                if self.avail_comp[i] != 255 || i == component_id as usize {
                    self.avail_comp[i] = next;
                    next += 1;
                }
            }
        }
        let ci = self.avail_comp[component_id as usize] as usize;
        let comp = &mut self.components[ci];
        let index = comp.drawables.len();
        if index >= MAX_INDEX {
            return Err(MetaError::Unsupported(format!(
                "component {component_id} already has {index} drawables (limit {MAX_INDEX} per collection)"
            )));
        }
        let mut raw = [0u8; DRAWBL_SIZE];
        raw[0] = prop_mask;
        raw[24] = owns_cloth as u8;
        let tex = tex_ids.iter().map(|&id| [id, 255, 0]).collect();
        comp.drawables.push(Drawable { raw, textures: tex });

        // CComponentInfo: copy an existing entry as template (keeps audio id etc.).
        let template = self
            .comp_infos
            .iter()
            .rev()
            .find(|c| c[44] == component_id)
            .or(self.comp_infos.last())
            .copied();
        let mut info = template.unwrap_or_else(|| {
            // pedXml_audioID = joaat("none"), as in tool-generated files
            let mut i = [0u8; COMP_INFO_SIZE];
            i[0..4].copy_from_slice(&crate::meta::joaat("none").to_le_bytes());
            i
        });
        if template.is_some() {
            // Reset per-drawable data, keep audio id (0..8).
            info[8..44].fill(0);
            info[46..].fill(0);
        }
        info[44] = component_id;
        info[45] = index as u8;
        let pos = self
            .comp_infos
            .iter()
            .position(|c| (c[44], c[45]) > (component_id, index as u8))
            .unwrap_or(self.comp_infos.len());
        self.comp_infos.insert(pos, info);
        Ok(index)
    }

    /// Append a prop to an anchor. Returns its new prop index.
    pub fn add_prop(&mut self, anchor_id: u8, textures: usize) -> Result<usize, MetaError> {
        if textures == 0 || textures > 26 {
            return Err(MetaError::Unsupported(format!(
                "{textures} textures (allowed 1-26)"
            )));
        }
        for h in [H_PROP_META_DATA, H_PROP_TEX_DATA, H_ANCHOR_PROPS] {
            if self.meta.struct_size(h).is_none() {
                return Err(MetaError::MissingStructInfo(h));
            }
        }
        let ai = match self
            .anchors
            .iter()
            .position(|a| a.anchor_id() == anchor_id as u32)
        {
            Some(i) => i,
            None => {
                let mut raw = [0u8; ANCHOR_SIZE];
                raw[16..20].copy_from_slice(&(anchor_id as u32).to_le_bytes());
                let pos = self
                    .anchors
                    .iter()
                    .position(|a| a.anchor_id() > anchor_id as u32)
                    .unwrap_or(self.anchors.len());
                self.anchors.insert(
                    pos,
                    Anchor {
                        raw,
                        props: Vec::new(),
                    },
                );
                pos
            }
        };
        if self.prop_metas.len() >= MAX_INDEX {
            // numAvailProps is a single byte.
            return Err(MetaError::Unsupported(format!(
                "collection already has {} props (limit {MAX_INDEX})",
                self.prop_metas.len()
            )));
        }
        let index = self.anchors[ai].props.len();
        if index >= MAX_INDEX {
            return Err(MetaError::Unsupported(format!(
                "anchor {anchor_id} already has {index} props"
            )));
        }
        self.anchors[ai].props.push(textures as u8);
        let mut raw = [0u8; PROP_META_SIZE];
        raw[50] = anchor_id;
        raw[51] = index as u8;
        let tex = (0..textures)
            .map(|k| {
                let mut t = [0u8; PROP_TEX_SIZE];
                t[8] = k as u8;
                t[11] = 255;
                t
            })
            .collect();
        let pos = self
            .prop_metas
            .iter()
            .position(|m| (m.anchor(), m.prop_id()) > (anchor_id, index as u8))
            .unwrap_or(self.prop_metas.len());
        self.prop_metas.insert(pos, PropMeta { raw, textures: tex });
        Ok(index)
    }

    /// Texture count of an existing prop.
    pub fn prop_texture_count(&self, anchor_id: u8, prop: usize) -> Option<usize> {
        self.prop_metas
            .iter()
            .find(|m| m.anchor() == anchor_id && m.prop_id() as usize == prop)
            .map(|m| m.textures.len())
    }

    /// Append texture variations (one race id each) to an existing drawable.
    /// Returns the index of the first new texture (= previous texture count).
    pub fn add_textures(
        &mut self,
        component_id: u8,
        drawable: usize,
        tex_ids: &[u8],
    ) -> Result<usize, MetaError> {
        let n = tex_ids.len();
        let a = *self.avail_comp.get(component_id as usize).unwrap_or(&255);
        let d = (a != 255)
            .then(|| self.components[a as usize].drawables.get_mut(drawable))
            .flatten()
            .ok_or_else(|| {
                MetaError::Unsupported(format!(
                    "drawable {drawable} of component {component_id} does not exist"
                ))
            })?;
        let first = d.textures.len();
        if n == 0 || first + n > 26 {
            return Err(MetaError::Unsupported(format!(
                "{first} + {n} textures (allowed up to 26)"
            )));
        }
        // Keep the distribution/padding bytes of the existing entries, set texId = race id.
        let template = d.textures.last().copied().unwrap_or([0, 255, 0]);
        d.textures
            .extend(tex_ids.iter().map(|&id| [id, template[1], template[2]]));
        Ok(first)
    }

    /// Texture entries (`CPedPropTexData`) of an existing prop.
    pub fn prop_textures(&self, anchor_id: u8, prop: usize) -> Option<&[[u8; PROP_TEX_SIZE]]> {
        self.prop_metas
            .iter()
            .find(|m| m.anchor() == anchor_id && m.prop_id() as usize == prop)
            .map(|m| m.textures.as_slice())
    }

    /// Replace the texture list of an existing drawable (reorder, remove,
    /// duplicate). Every entry is taken over unchanged.
    pub fn set_drawable_textures(
        &mut self,
        component_id: u8,
        drawable: usize,
        textures: Vec<[u8; TEX_SIZE]>,
    ) -> Result<(), MetaError> {
        if textures.is_empty() || textures.len() > 26 {
            return Err(MetaError::Unsupported(format!(
                "{} textures (allowed 1-26)",
                textures.len()
            )));
        }
        let a = *self.avail_comp.get(component_id as usize).unwrap_or(&255);
        let d = (a != 255)
            .then(|| self.components[a as usize].drawables.get_mut(drawable))
            .flatten()
            .ok_or_else(|| {
                MetaError::Unsupported(format!(
                    "drawable {drawable} of component {component_id} does not exist"
                ))
            })?;
        d.textures = textures;
        Ok(())
    }

    /// Replace the texture list of an existing prop. The texture index stored
    /// in each entry is renumbered to its new position; the texture count of
    /// the anchor is updated.
    pub fn set_prop_textures(
        &mut self,
        anchor_id: u8,
        prop: usize,
        textures: Vec<[u8; PROP_TEX_SIZE]>,
    ) -> Result<(), MetaError> {
        if textures.is_empty() || textures.len() > 26 {
            return Err(MetaError::Unsupported(format!(
                "{} textures (allowed 1-26)",
                textures.len()
            )));
        }
        let ai = self
            .anchors
            .iter()
            .position(|a| a.anchor_id() == anchor_id as u32)
            .filter(|&i| prop < self.anchors[i].props.len())
            .ok_or_else(|| {
                MetaError::Unsupported(format!("prop {prop} on anchor {anchor_id} does not exist"))
            })?;
        let m = self
            .prop_metas
            .iter_mut()
            .find(|m| m.anchor() == anchor_id && m.prop_id() as usize == prop)
            .ok_or_else(|| {
                MetaError::Unsupported(format!("prop {prop} on anchor {anchor_id} has no metadata"))
            })?;
        m.textures = textures
            .into_iter()
            .enumerate()
            .map(|(k, mut t)| {
                t[8] = k as u8;
                t
            })
            .collect();
        self.anchors[ai].props[prop] = m.textures.len() as u8;
        Ok(())
    }

    /// Append `n` texture variations to an existing prop. Returns the index of the first new texture.
    pub fn add_prop_textures(
        &mut self,
        anchor_id: u8,
        prop: usize,
        n: usize,
    ) -> Result<usize, MetaError> {
        let ai = self
            .anchors
            .iter()
            .position(|a| a.anchor_id() == anchor_id as u32)
            .filter(|&i| prop < self.anchors[i].props.len())
            .ok_or_else(|| {
                MetaError::Unsupported(format!("prop {prop} on anchor {anchor_id} does not exist"))
            })?;
        let m = self
            .prop_metas
            .iter_mut()
            .find(|m| m.anchor() == anchor_id && m.prop_id() as usize == prop)
            .ok_or_else(|| {
                MetaError::Unsupported(format!("prop {prop} on anchor {anchor_id} has no metadata"))
            })?;
        let first = m.textures.len();
        if n == 0 || first + n > 26 {
            return Err(MetaError::Unsupported(format!(
                "{first} + {n} textures (allowed up to 26)"
            )));
        }
        let template = m.textures.last().copied().unwrap_or_else(|| {
            let mut t = [0u8; PROP_TEX_SIZE];
            t[11] = 255;
            t
        });
        for k in first..first + n {
            let mut t = template;
            t[8] = k as u8;
            m.textures.push(t);
        }
        self.anchors[ai].props[prop] = (first + n) as u8;
        Ok(first)
    }

    /// Rebuild the data blocks and serialise the file.
    pub fn to_bytes(&self) -> Result<Vec<u8>, MetaError> {
        let mut meta = self.meta.clone();
        // Fixed block order as produced by common tools.
        let order = [
            H_PED_VARIATION_INFO,
            H_TEXTURE_DATA,
            H_DRAWBL_DATA,
            H_COMPONENT_DATA,
            H_COMPONENT_INFO,
            H_PROP_TEX_DATA,
            H_PROP_META_DATA,
            H_BYTES,
            H_ANCHOR_PROPS,
        ];
        let has_props = !self.prop_metas.is_empty() || !self.anchors.is_empty();
        let present: Vec<u32> = order
            .iter()
            .copied()
            .filter(|h| match *h {
                H_TEXTURE_DATA => self
                    .components
                    .iter()
                    .any(|c| c.drawables.iter().any(|d| !d.textures.is_empty())),
                H_DRAWBL_DATA => self.components.iter().any(|c| !c.drawables.is_empty()),
                H_COMPONENT_DATA => !self.components.is_empty(),
                H_COMPONENT_INFO => !self.comp_infos.is_empty(),
                H_PROP_TEX_DATA => self.prop_metas.iter().any(|m| !m.textures.is_empty()),
                H_PROP_META_DATA => !self.prop_metas.is_empty(),
                H_BYTES => self.anchors.iter().any(|a| !a.props.is_empty()),
                H_ANCHOR_PROPS => has_props,
                _ => true,
            })
            .collect();
        let idx = |h: u32| present.iter().position(|x| *x == h).expect("block present");
        let mut data: Vec<Vec<u8>> = vec![Vec::new(); present.len()];
        let align = |v: &mut Vec<u8>| v.resize((v.len() + 15) & !15, 0);

        // Append an array to block `h`, returning its MetaPOINTER.
        let push = |data: &mut Vec<Vec<u8>>, h: u32, bytes: &[u8]| -> u32 {
            if bytes.is_empty() {
                return 0;
            }
            let bi = idx(h);
            let b = &mut data[bi];
            align(b);
            let off = b.len();
            b.extend_from_slice(bytes);
            meta_pointer(bi, off)
        };

        // Textures + drawables per component
        let mut comps = Vec::new();
        for c in &self.components {
            let mut dbytes = Vec::new();
            for d in &c.drawables {
                let tbytes: Vec<u8> = d.textures.iter().flatten().copied().collect();
                let tp = push(&mut data, H_TEXTURE_DATA, &tbytes);
                let mut raw = d.raw;
                set_arr(&mut raw, 8, tp, d.textures.len());
                dbytes.extend_from_slice(&raw);
            }
            let dp = push(&mut data, H_DRAWBL_DATA, &dbytes);
            let mut raw = c.raw;
            let total: usize = c.drawables.iter().map(|d| d.textures.len()).sum();
            raw[0] = (total & 0xFF) as u8; // numAvailTex (u8, wraps like the reference tools)
            set_arr(&mut raw, 8, dp, c.drawables.len());
            comps.extend_from_slice(&raw);
        }
        let mut root = self.root;
        root[4..16].copy_from_slice(&self.avail_comp);
        let cp = push(&mut data, H_COMPONENT_DATA, &comps);
        set_arr(&mut root, 16, cp, self.components.len());
        let infos: Vec<u8> = self.comp_infos.iter().flatten().copied().collect();
        let ip = push(&mut data, H_COMPONENT_INFO, &infos);
        set_arr(&mut root, 48, ip, self.comp_infos.len());

        if has_props {
            let mut metas = Vec::new();
            for m in &self.prop_metas {
                let tbytes: Vec<u8> = m.textures.iter().flatten().copied().collect();
                let tp = push(&mut data, H_PROP_TEX_DATA, &tbytes);
                let mut raw = m.raw;
                set_arr(&mut raw, 24, tp, m.textures.len());
                metas.extend_from_slice(&raw);
            }
            let mp = push(&mut data, H_PROP_META_DATA, &metas);
            let mut anchors = Vec::new();
            for a in &self.anchors {
                let pp = push(&mut data, H_BYTES, &a.props);
                let mut raw = a.raw;
                set_arr(&mut raw, 0, pp, a.props.len());
                anchors.extend_from_slice(&raw);
            }
            let ap = push(&mut data, H_ANCHOR_PROPS, &anchors);
            root[64] = self.prop_metas.len() as u8; // numAvailProps
            set_arr(&mut root, 64 + 8, mp, self.prop_metas.len());
            set_arr(&mut root, 64 + 24, ap, self.anchors.len());
        } else {
            root[64] = 0;
            set_arr(&mut root, 64 + 8, 0, 0);
            set_arr(&mut root, 64 + 24, 0, 0);
        }
        data[idx(H_PED_VARIATION_INFO)] = root.to_vec();
        for d in data.iter_mut() {
            align(d);
        }
        meta.blocks = present
            .iter()
            .zip(data)
            .map(|(h, d)| Block {
                struct_hash: *h,
                data: d,
            })
            .collect();
        meta.root_block = idx(H_PED_VARIATION_INFO);
        meta.to_bytes()
    }
}

/// Minimal reader for CodeWalker-style XML `CPedVariationInfo` (as written by
/// several clothing tools). Only the values needed for merging are read.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct XmlDrawable {
    pub component: u8,
    pub index: usize,
    pub prop_mask: u8,
    pub textures: usize,
    pub owns_cloth: bool,
}

pub fn parse_xml_drawables(xml: &str) -> Option<Vec<XmlDrawable>> {
    if !xml.contains("<CPedVariationInfo") {
        return None;
    }
    let avail_start = xml.find("<availComp")?;
    let avail_body = &xml[xml[avail_start..].find('>')? + avail_start + 1..];
    let avail_body = &avail_body[..avail_body.find("</availComp>")?];
    let avail: Vec<u8> = avail_body
        .split_whitespace()
        .filter_map(|v| v.parse().ok())
        .collect();
    if avail.len() != 12 {
        return None;
    }
    let comp_section = {
        let s = xml.find("<aComponentData3>")?;
        let e = xml[s..].find("</aComponentData3>")? + s;
        &xml[s..e]
    };
    let value = |s: &str, tag: &str| -> Option<String> {
        let t = format!("<{tag} value=\"");
        let p = s.find(&t)? + t.len();
        Some(s[p..p + s[p..].find('"')?].to_string())
    };
    // Split into component <Item>s by aDrawblData3 blocks.
    let mut out = Vec::new();
    let mut rest = comp_section;
    let mut comp_index = 0usize;
    while let Some(ds) = rest.find("<aDrawblData3>") {
        let de = rest[ds..].find("</aDrawblData3>")? + ds;
        let drawables = &rest[ds..de];
        let component = avail.iter().position(|&a| a as usize == comp_index)? as u8;
        for (i, chunk) in drawables.split("<propMask").skip(1).enumerate() {
            let chunk = format!("<propMask{chunk}");
            let prop_mask = value(&chunk, "propMask")
                .and_then(|v| v.parse().ok())
                .unwrap_or(1);
            let textures = chunk.matches("<texId").count();
            let owns_cloth = value(&chunk, "ownsCloth")
                .map(|v| v == "true")
                .unwrap_or(false);
            out.push(XmlDrawable {
                component,
                index: i,
                prop_mask,
                textures,
                owns_cloth,
            });
        }
        rest = &rest[de..];
        comp_index += 1;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const XML: &str = r#"<CPedVariationInfo>
  <availComp content="char_array">
    255 255 255 255 255 255 255 255 255 255 255 0
  </availComp>
  <aComponentData3><Item><numAvailTex value="3" /><aDrawblData3>
    <Item><propMask value="17" /><aTexData><Item><texId value="0" /></Item><Item><texId value="1" /></Item></aTexData>
      <clothData><ownsCloth value="true" /></clothData></Item>
    <Item><propMask value="1" /><aTexData><Item><texId value="0" /></Item></aTexData>
      <clothData><ownsCloth value="false" /></clothData></Item>
  </aDrawblData3></Item></aComponentData3></CPedVariationInfo>"#;

    #[test]
    fn new_empty_roundtrip() {
        let y = PedVariationInfo::new_empty("mp_m_testpack").unwrap();
        let bytes = y.to_bytes().unwrap();
        let re = PedVariationInfo::parse(&bytes).unwrap();
        assert_eq!(re.dlc_name(), "mp_m_testpack");
        assert_eq!(re.dlc_name_hash(), crate::meta::joaat("mp_m_testpack"));
        assert!(re.components.is_empty() && re.prop_metas.is_empty());
        assert_eq!(re.avail_comp, [255; 12]);
    }

    #[test]
    fn build_from_scratch() {
        let mut y = PedVariationInfo::new_empty("mp_f_built").unwrap();
        assert_eq!(y.add_drawable(11, &[0, 0, 1], 1, false).unwrap(), 0);
        assert_eq!(y.add_drawable(4, &[0], 1, true).unwrap(), 0);
        assert_eq!(y.add_drawable(11, &[0], 17, false).unwrap(), 1);
        assert_eq!(y.add_prop(0, 2).unwrap(), 0);
        assert_eq!(y.add_prop(1, 1).unwrap(), 0);
        assert_eq!(y.add_prop(0, 1).unwrap(), 1);
        assert_eq!(y.add_textures(4, 0, &[1]).unwrap(), 1);
        assert_eq!(y.add_prop_textures(1, 0, 2).unwrap(), 1);
        let re = PedVariationInfo::parse(&y.to_bytes().unwrap()).unwrap();
        // availComp: lowr (4) -> 0, jbib (11) -> 1
        assert_eq!(re.avail_comp[4], 0);
        assert_eq!(re.avail_comp[11], 1);
        assert_eq!(re.drawable_count(11), 2);
        assert_eq!(
            re.drawable(11, 0)
                .unwrap()
                .textures
                .iter()
                .map(|t| t[0])
                .collect::<Vec<_>>(),
            vec![0, 0, 1]
        );
        assert_eq!(re.drawable(11, 1).unwrap().prop_mask(), 17);
        assert!(re.drawable(4, 0).unwrap().owns_cloth());
        assert_eq!(re.drawable(4, 0).unwrap().textures.len(), 2);
        // numAvailTex per component (byte at 0 of CPVComponentData)
        assert_eq!(re.components[1].raw[0], 4);
        // compInfos sorted (comp, drawable)
        let keys: Vec<(u8, u8)> = re.comp_infos.iter().map(|c| (c[44], c[45])).collect();
        assert_eq!(keys, vec![(4, 0), (11, 0), (11, 1)]);
        // props
        assert_eq!(re.root[64], 3);
        assert_eq!(re.prop_count(0), 2);
        assert_eq!(re.prop_texture_count(0, 0), Some(2));
        assert_eq!(re.prop_texture_count(1, 0), Some(3));
        let anchors: Vec<(u32, Vec<u8>)> = re
            .anchors
            .iter()
            .map(|a| (a.anchor_id(), a.props.clone()))
            .collect();
        assert_eq!(anchors, vec![(0, vec![2, 1]), (1, vec![3])]);
        let pm: Vec<(u8, u8)> = re
            .prop_metas
            .iter()
            .map(|m| (m.anchor(), m.prop_id()))
            .collect();
        assert_eq!(pm, vec![(0, 0), (0, 1), (1, 0)]);
        // prop texture texIds count up
        let ids: Vec<u8> = re.prop_metas[2].textures.iter().map(|t| t[8]).collect();
        assert_eq!(ids, vec![0, 1, 2]);
    }

    #[test]
    fn limits() {
        let mut y = PedVariationInfo::new_empty("mp_m_limits").unwrap();
        for i in 0..255 {
            assert_eq!(y.add_drawable(1, &[0], 1, false).unwrap(), i);
        }
        assert!(y.add_drawable(1, &[0], 1, false).is_err(), "256th drawable");
        assert!(
            y.add_drawable(2, &[0; 27], 1, false).is_err(),
            "27 textures"
        );
        assert!(y.add_drawable(12, &[0], 1, false).is_err(), "component 12");
        assert!(y.add_textures(1, 0, &[0; 26]).is_err(), "1 + 26 textures");
        assert_eq!(y.add_textures(1, 0, &[0; 25]).unwrap(), 1);
        let re = PedVariationInfo::parse(&y.to_bytes().unwrap()).unwrap();
        assert_eq!(re.drawable_count(1), 255);
        assert_eq!(re.drawable(1, 0).unwrap().textures.len(), 26);
    }

    #[test]
    fn rejects_garbage() {
        assert!(PedVariationInfo::parse(b"").is_err());
        assert!(PedVariationInfo::parse(&[0u8; 64]).is_err());
        let good = PedVariationInfo::new_empty("mp_m_x")
            .unwrap()
            .to_bytes()
            .unwrap();
        for cut in [16, 20, good.len() / 2] {
            assert!(
                PedVariationInfo::parse(&good[..cut]).is_err(),
                "truncated at {cut}"
            );
        }
    }

    #[test]
    fn xml_drawables() {
        let d = parse_xml_drawables(XML).unwrap();
        assert_eq!(d.len(), 2);
        assert_eq!(
            d[0],
            XmlDrawable {
                component: 11,
                index: 0,
                prop_mask: 17,
                textures: 2,
                owns_cloth: true
            }
        );
        assert_eq!(d[1].textures, 1);
        assert!(parse_xml_drawables("<foo/>").is_none());
    }
}
