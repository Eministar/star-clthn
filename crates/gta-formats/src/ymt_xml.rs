//! `CPedVariationInfo` as XML in the notation CodeWalker reads and writes.
//!
//! Reading also accepts the notation of older addon tools (`value` attributes,
//! `hash_XXXXXXXX` names). Elements this module does not know are an error, so
//! nothing is dropped silently when a file is written again.

use crate::meta::{joaat, MetaError};
use crate::ymt::*;
use roxmltree::Node;
use std::collections::BTreeMap;
use std::fmt::Write;

#[derive(Clone, Copy)]
enum Kind {
    Bool,
    U8,
    U16,
    U32,
    /// Bit field shown as a signed number.
    Bits,
    Hash,
    Floats,
    VfxComponent,
    RenderFlags,
    AnchorPoint,
}
use Kind::*;

/// (name, hash in the binary schema, offset, kind). Order as in the schema.
type Field = (&'static str, u32, usize, Kind);

const ROOT: &[Field] = &[
    ("bHasTexVariations", 0x49A0_E46C, 0, Bool),
    ("bHasDrawblVariations", 0xF392_8A70, 1, Bool),
    ("bHasLowLODs", 0x364F_037B, 2, Bool),
    ("bIsSuperLOD", 0x12CA_F91F, 3, Bool),
];
const TEXTURE: &[Field] = &[
    ("texId", 0x6A6B_87C3, 0, U8),
    ("distribution", 0x3689_6D17, 1, U8),
];
const DRAWABLE: &[Field] = &[
    ("propMask", 0xAECF_E243, 0, U8),
    ("numAlternatives", 0xA743_1FBA, 1, U8),
];
const CLOTH: &[Field] = &[("ownsCloth", 0xA893_A361, 24, Bool)];
const COMP_INFO: &[Field] = &[
    ("pedXml_audioID", 0x2FD0_8CEF, 0, Hash),
    ("pedXml_audioID2", 0xFC50_7D28, 4, Hash),
    ("pedXml_expressionMods", 0x07AE_529D, 8, Floats),
    ("flags", 0x67D2_6872, 28, U32),
    ("inclusions", 0x817A_F4D5, 32, Bits),
    ("exclusions", 0x7203_9CC8, 36, Bits),
    ("pedXml_vfxComps", 0x6032_815C, 40, VfxComponent),
    ("pedXml_flags", 0x7E10_3C8B, 42, U16),
    ("pedXml_compIdx", 0xD12F_579D, 44, U8),
    ("pedXml_drawblIdx", 0xFA1F_27BF, 45, U8),
];
const PROP_TEXTURE: &[Field] = &[
    ("inclusions", 0x817A_F4D5, 0, Bits),
    ("exclusions", 0x7203_9CC8, 4, Bits),
    ("texId", 0x6A6B_87C3, 8, U8),
    ("inclusionId", 0x7388_DDF9, 9, U8),
    ("exclusionId", 0xE3A9_488A, 10, U8),
    ("distribution", 0x3689_6D17, 11, U8),
];
const PROP_HEAD: &[Field] = &[
    ("audioId", 0xBFD6_3D3B, 0, Hash),
    ("expressionMods", 0x3831_6765, 4, Floats),
];
const PROP_TAIL: &[Field] = &[
    ("renderFlags", 0xFCB2_E6C0, 40, RenderFlags),
    ("propFlags", 0x3F96_B72D, 44, U32),
    ("flags", 0x67D2_6872, 48, U16),
    ("anchorId", 0xA2CB_2BDC, 50, U8),
    ("propId", 0xE384_F7EC, 51, U8),
    ("stickyness", 0xAC88_7A91, 52, U8),
];
const ANCHOR: &[Field] = &[("anchor", 0x7019_CA89, 16, AnchorPoint)];

const COMPONENTS: [&str; 14] = [
    "PV_COMP_INVALID",
    "PV_COMP_HEAD",
    "PV_COMP_BERD",
    "PV_COMP_HAIR",
    "PV_COMP_UPPR",
    "PV_COMP_LOWR",
    "PV_COMP_HAND",
    "PV_COMP_FEET",
    "PV_COMP_TEEF",
    "PV_COMP_ACCS",
    "PV_COMP_TASK",
    "PV_COMP_DECL",
    "PV_COMP_JBIB",
    "PV_COMP_MAX",
];
const ANCHORS: [&str; 14] = [
    "ANCHOR_HEAD",
    "ANCHOR_EYES",
    "ANCHOR_EARS",
    "ANCHOR_MOUTH",
    "ANCHOR_LEFT_HAND",
    "ANCHOR_RIGHT_HAND",
    "ANCHOR_LEFT_WRIST",
    "ANCHOR_RIGHT_WRIST",
    "ANCHOR_HIP",
    "ANCHOR_LEFT_FOOT",
    "ANCHOR_RIGHT_FOOT",
    "ANCHOR_PH_L_HAND",
    "ANCHOR_PH_R_HAND",
    "NUM_ANCHORS",
];
const RENDER_FLAGS: [&str; 3] = ["PRF_ALPHA", "PRF_DECAL", "PRF_CUTOUT"];

fn bad(s: impl Into<String>) -> MetaError {
    MetaError::Unsupported(s.into())
}

// ---------------------------------------------------------------- values

fn u32_at(raw: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([raw[o], raw[o + 1], raw[o + 2], raw[o + 3]])
}

fn hash_text(h: u32) -> String {
    match h {
        0 => String::new(),
        h if h == joaat("none") => "none".into(),
        h => format!("hash_{h:08X}"),
    }
}

fn show(raw: &[u8], &(_, _, o, kind): &Field) -> String {
    match kind {
        Bool => (raw[o] != 0).to_string(),
        U8 => raw[o].to_string(),
        U16 => u16::from_le_bytes([raw[o], raw[o + 1]]).to_string(),
        U32 => u32_at(raw, o).to_string(),
        Bits => (u32_at(raw, o) as i32).to_string(),
        Hash => hash_text(u32_at(raw, o)),
        Floats => (0..5)
            .map(|i| f32::from_bits(u32_at(raw, o + i * 4)).to_string())
            .collect::<Vec<_>>()
            .join(" "),
        VfxComponent => {
            let v = i16::from_le_bytes([raw[o], raw[o + 1]]);
            usize::try_from(i32::from(v) + 1)
                .ok()
                .and_then(|i| COMPONENTS.get(i))
                .map_or(v.to_string(), |s| s.to_string())
        }
        RenderFlags => {
            let v = u32_at(raw, o);
            if v >> RENDER_FLAGS.len() != 0 {
                return (v as i32).to_string();
            }
            let set = (0..RENDER_FLAGS.len()).filter(|i| v & (1 << i) != 0);
            set.map(|i| RENDER_FLAGS[i]).collect::<Vec<_>>().join(", ")
        }
        AnchorPoint => {
            let v = u32_at(raw, o);
            ANCHORS
                .get(v as usize)
                .map_or((v as i32).to_string(), |s| s.to_string())
        }
    }
}

fn number(s: &str, min: i64, max: i64) -> Result<i64, MetaError> {
    s.parse::<i64>()
        .ok()
        .filter(|v| (min..=max).contains(v))
        .ok_or_else(|| bad(format!("„{s}“ ist kein gültiger Wert")))
}

fn text_hash(s: &str) -> Result<u32, MetaError> {
    match s.strip_prefix("hash_") {
        Some(hex) => u32::from_str_radix(hex, 16).map_err(|_| bad(format!("„{s}“ ist kein Hash"))),
        None if s.is_empty() => Ok(0),
        None => Ok(joaat(s)),
    }
}

fn put(raw: &mut [u8], &(_, _, o, kind): &Field, node: Node) -> Result<(), MetaError> {
    let attribute = node.attribute("value").map(str::trim);
    let s = attribute.unwrap_or_else(|| node.text().unwrap_or("").trim());
    let word = |v: i64| (v as u32).to_le_bytes();
    let any = |s: &str| number(s, i32::MIN.into(), u32::MAX.into());
    let named = |names: &[&str], first: i64| {
        let i = names.iter().position(|n| *n == s);
        i.map(|i| i as i64 + first).map_or_else(|| any(s), Ok)
    };
    match kind {
        Bool => {
            raw[o] = match s {
                "true" | "1" => 1,
                "false" | "0" => 0,
                _ => return Err(bad(format!("„{s}“ ist weder true noch false"))),
            }
        }
        U8 => raw[o] = number(s, 0, 255)? as u8,
        U16 => raw[o..o + 2].copy_from_slice(&(number(s, 0, 65535)? as u16).to_le_bytes()),
        U32 | Bits => raw[o..o + 4].copy_from_slice(&word(any(s)?)),
        Hash => {
            let h = match attribute {
                Some(v) if v.parse::<u32>().is_ok() => any(v)? as u32,
                _ => text_hash(s)?,
            };
            raw[o..o + 4].copy_from_slice(&h.to_le_bytes());
        }
        Floats => {
            let values: Vec<&str> = if elements(node).next().is_some() {
                elements(node)
                    .filter_map(|i| i.attribute("value"))
                    .collect()
            } else {
                s.split_whitespace().collect()
            };
            if values.len() != 5 {
                return Err(bad(format!("{} Werte statt 5", values.len())));
            }
            for (i, v) in values.iter().enumerate() {
                let f: f32 = v
                    .parse()
                    .map_err(|_| bad(format!("„{v}“ ist keine Zahl")))?;
                raw[o + i * 4..o + i * 4 + 4].copy_from_slice(&f.to_le_bytes());
            }
        }
        VfxComponent => {
            let v = named(&COMPONENTS, -1)?;
            let v = i16::try_from(v).map_err(|_| bad(format!("„{s}“ ist kein gültiger Wert")))?;
            raw[o..o + 2].copy_from_slice(&v.to_le_bytes());
        }
        AnchorPoint => raw[o..o + 4].copy_from_slice(&word(named(&ANCHORS, 0)?)),
        RenderFlags => {
            let v = match any(s) {
                Ok(v) => v,
                Err(_) => s
                    .split(',')
                    .map(str::trim)
                    .filter(|p| !p.is_empty())
                    .try_fold(0, |acc, p| {
                        let i = RENDER_FLAGS.iter().position(|n| *n == p);
                        i.map(|i| acc | 1 << i)
                            .ok_or_else(|| bad(format!("„{p}“ ist unbekannt")))
                    })?,
            };
            raw[o..o + 4].copy_from_slice(&word(v));
        }
    }
    Ok(())
}

// ---------------------------------------------------------------- reading

fn elements<'a, 'i>(n: Node<'a, 'i>) -> impl Iterator<Item = Node<'a, 'i>> {
    n.children().filter(|c| c.is_element())
}

/// Written by older addon tools next to the named fields, without a counterpart in the format.
const IGNORED: &str = "hash_233906F4";

fn find<'a, 'i>(n: Node<'a, 'i>, name: &str, hash: u32) -> Option<Node<'a, 'i>> {
    elements(n).find(|c| c.has_tag_name(name)).or_else(|| {
        let alias = format!("hash_{hash:08X}");
        elements(n).find(|c| c.has_tag_name(alias.as_str()))
    })
}

/// Fill `raw` and reject elements that are neither a field nor in `other`.
fn read(raw: &mut [u8], n: Node, fields: &[&[Field]], other: &[&str]) -> Result<(), MetaError> {
    let known = |tag: &str| {
        tag == IGNORED
            || other.contains(&tag)
            || fields.iter().copied().flatten().any(|(name, hash, ..)| {
                tag == *name || tag.eq_ignore_ascii_case(&format!("hash_{hash:08X}"))
            })
    };
    if let Some(c) = elements(n).find(|c| !known(c.tag_name().name())) {
        return Err(bad(format!(
            "unbekanntes Element <{}> in <{}>",
            c.tag_name().name(),
            n.tag_name().name()
        )));
    }
    for f in fields.iter().copied().flatten() {
        if let Some(c) = find(n, f.0, f.1) {
            put(raw, f, c).map_err(|e| bad(format!("<{}>: {e}", f.0)))?;
        }
    }
    Ok(())
}

fn need<'a, 'i>(n: Node<'a, 'i>, name: &str) -> Result<Node<'a, 'i>, MetaError> {
    elements(n)
        .find(|c| c.has_tag_name(name))
        .ok_or_else(|| bad(format!("<{name}> fehlt")))
}

fn list<'a, 'i>(n: Node<'a, 'i>, name: &str) -> Result<Vec<Node<'a, 'i>>, MetaError> {
    let Some(list) = elements(n).find(|c| c.has_tag_name(name)) else {
        return Ok(Vec::new());
    };
    let items: Vec<_> = elements(list).collect();
    if let Some(c) = items.iter().find(|c| !c.has_tag_name("Item")) {
        return Err(bad(format!("<{}> in <{name}>", c.tag_name().name())));
    }
    Ok(items)
}

fn bytes(n: Node) -> Result<Vec<u8>, MetaError> {
    let mut out = Vec::new();
    for v in n.text().unwrap_or("").split_whitespace() {
        out.push(number(v, 0, 255)? as u8);
    }
    Ok(out)
}

pub(crate) fn parse(text: &str) -> Result<PedVariationInfo, MetaError> {
    let doc = roxmltree::Document::parse(text.trim_start_matches('\u{feff}').trim_start())
        .map_err(|e| bad(format!("XML: {e}")))?;
    let root = doc.root_element();
    if !root.has_tag_name("CPedVariationInfo") {
        return Err(bad(format!(
            "<{}> statt <CPedVariationInfo>",
            root.tag_name().name()
        )));
    }
    let dlc = need(root, "dlcName")?;
    let dlc = dlc.attribute("value").or(dlc.text()).unwrap_or("").trim();
    let name = match root.attribute("name") {
        Some(n) if !n.trim().is_empty() => n.trim(),
        _ => dlc,
    };
    let mut y = PedVariationInfo::new_empty(name)?;
    y.xml = true;
    read(
        &mut y.root,
        root,
        &[ROOT],
        &[
            "availComp",
            "aComponentData3",
            "aSelectionSets",
            "compInfos",
            "propInfo",
            "dlcName",
        ],
    )?;
    y.root[104..108].copy_from_slice(&text_hash(dlc)?.to_le_bytes());
    y.avail_comp = bytes(need(root, "availComp")?)?
        .try_into()
        .map_err(|_| bad("<availComp> braucht 12 Werte"))?;
    if !list(root, "aSelectionSets")?.is_empty() {
        return Err(bad("aSelectionSets is not empty"));
    }
    for c in list(root, "aComponentData3")? {
        read(&mut [], c, &[], &["numAvailTex", "aDrawblData3"])?;
        let mut comp = Component {
            raw: Default::default(),
            drawables: Vec::new(),
        };
        for d in list(c, "aDrawblData3")? {
            let mut dr = Drawable {
                raw: [0; 48],
                textures: Vec::new(),
            };
            read(&mut dr.raw, d, &[DRAWABLE], &["aTexData", "clothData"])?;
            if let Some(cloth) = elements(d).find(|c| c.has_tag_name("clothData")) {
                read(&mut dr.raw, cloth, &[CLOTH], &[])?;
            }
            for t in list(d, "aTexData")? {
                let mut raw = [0, 255, 0];
                read(&mut raw, t, &[TEXTURE], &[])?;
                dr.textures.push(raw);
            }
            comp.drawables.push(dr);
        }
        y.components.push(comp);
    }
    for i in list(root, "compInfos")? {
        let mut raw = [0; 48];
        read(&mut raw, i, &[COMP_INFO], &[])?;
        for (name, hash, ..) in &COMP_INFO[8..] {
            find(i, name, *hash).ok_or_else(|| bad(format!("<{name}> fehlt")))?;
        }
        y.comp_infos.push(raw);
    }
    if let Some(props) = elements(root).find(|c| c.has_tag_name("propInfo")) {
        read(
            &mut [],
            props,
            &[],
            &["numAvailProps", "aPropMetaData", "aAnchors"],
        )?;
        for p in list(props, "aPropMetaData")? {
            let mut m = PropMeta {
                raw: [0; 56],
                textures: Vec::new(),
            };
            read(&mut m.raw, p, &[PROP_HEAD, PROP_TAIL], &["texData"])?;
            for t in list(p, "texData")? {
                let mut raw = [0; PROP_TEX_SIZE];
                raw[11] = 255;
                read(&mut raw, t, &[PROP_TEXTURE], &[])?;
                m.textures.push(raw);
            }
            y.prop_metas.push(m);
        }
        for a in list(props, "aAnchors")? {
            let mut raw = [0; 24];
            read(&mut raw, a, &[ANCHOR], &["props"])?;
            let props = bytes(need(a, "props")?)?;
            y.anchors.push(Anchor { raw, props });
        }
    }
    if y.components.iter().any(|c| c.drawables.len() > MAX_INDEX)
        || y.anchors.iter().any(|a| a.props.len() > MAX_INDEX)
        || y.components.len() > 12
        || y.comp_infos.len() > u16::MAX as usize
        || y.prop_metas.len() > u16::MAX as usize
    {
        return Err(bad("zu viele Einträge"));
    }
    Ok(y)
}

// ---------------------------------------------------------------- writing

struct Out(String);

impl Out {
    fn line(&mut self, depth: usize, s: &str) {
        let _ = writeln!(self.0, "{:depth$}{s}", "");
    }
    fn text(&mut self, depth: usize, tag: &str, s: &str) {
        let s = s.replace('&', "&amp;").replace('<', "&lt;");
        self.line(depth, &format!("<{tag}>{s}</{tag}>"));
    }
    fn fields(&mut self, depth: usize, raw: &[u8], fields: &[Field]) {
        for f in fields {
            let v = show(raw, f);
            match f.3 {
                Bool | U8 | U16 | U32 => self.line(depth, &format!("<{} value=\"{v}\" />", f.0)),
                _ => self.text(depth, f.0, &v),
            }
        }
    }
    /// `<tag itemType="..">` with one `<Item>` per element.
    fn list<T>(
        &mut self,
        depth: usize,
        (tag, item): (&str, &str),
        items: &[T],
        mut each: impl FnMut(&mut Self, &T),
    ) {
        if items.is_empty() {
            return self.line(depth, &format!("<{tag} itemType=\"{item}\" />"));
        }
        self.line(depth, &format!("<{tag} itemType=\"{item}\">"));
        for i in items {
            self.line(depth + 1, "<Item>");
            each(self, i);
            self.line(depth + 1, "</Item>");
        }
        self.line(depth, &format!("</{tag}>"));
    }
}

fn numbers(b: &[u8]) -> String {
    b.iter().map(u8::to_string).collect::<Vec<_>>().join(" ")
}

impl PedVariationInfo {
    fn dlc_text(&self) -> String {
        if joaat(self.dlc_name()) == self.dlc_name_hash() {
            self.dlc_name().to_string()
        } else {
            hash_text(self.dlc_name_hash())
        }
    }

    pub fn to_xml(&self) -> String {
        let name = self
            .dlc_name()
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('"', "&quot;");
        let mut o = Out("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n".into());
        o.line(0, &format!("<CPedVariationInfo name=\"{name}\">"));
        o.fields(1, &self.root, ROOT);
        o.text(1, "availComp", &numbers(&self.avail_comp));
        o.list(
            1,
            ("aComponentData3", "CPVComponentData"),
            &self.components,
            |o, c| {
                let total: usize = c.drawables.iter().map(|d| d.textures.len()).sum();
                o.line(3, &format!("<numAvailTex value=\"{}\" />", total & 0xFF));
                o.list(
                    3,
                    ("aDrawblData3", "CPVDrawblData"),
                    &c.drawables,
                    |o, d| {
                        o.fields(5, &d.raw, DRAWABLE);
                        o.list(5, ("aTexData", "CPVTextureData"), &d.textures, |o, t| {
                            o.fields(7, t, TEXTURE)
                        });
                        o.line(5, "<clothData>");
                        o.fields(6, &d.raw, CLOTH);
                        o.line(5, "</clothData>");
                    },
                );
            },
        );
        o.list(
            1,
            ("aSelectionSets", "CPedSelectionSet"),
            &[(); 0],
            |_, _| {},
        );
        o.list(
            1,
            ("compInfos", "CComponentInfo"),
            &self.comp_infos,
            |o, i| o.fields(3, i, COMP_INFO),
        );
        o.line(1, "<propInfo>");
        o.line(
            2,
            &format!(
                "<numAvailProps value=\"{}\" />",
                self.prop_metas.len() & 0xFF
            ),
        );
        o.list(
            2,
            ("aPropMetaData", "CPedPropMetaData"),
            &self.prop_metas,
            |o, p| {
                o.fields(4, &p.raw, PROP_HEAD);
                o.list(4, ("texData", "CPedPropTexData"), &p.textures, |o, t| {
                    o.fields(6, t, PROP_TEXTURE)
                });
                o.fields(4, &p.raw, PROP_TAIL);
            },
        );
        o.list(2, ("aAnchors", "CAnchorProps"), &self.anchors, |o, a| {
            o.text(4, "props", &numbers(&a.props));
            o.fields(4, &a.raw, ANCHOR);
        });
        o.line(1, "</propInfo>");
        o.text(1, "dlcName", &self.dlc_text());
        o.line(0, "</CPedVariationInfo>");
        o.0
    }

    /// Every value by entry, for comparisons. Keys: (0 general, 1 component, 2 prop; slot; index).
    pub fn values(&self) -> BTreeMap<(u8, u8, usize), BTreeMap<&'static str, String>> {
        let mut all: BTreeMap<_, BTreeMap<_, _>> = BTreeMap::new();
        let mut add = |key: (u8, u8, usize), raw: &[u8], fields: &[Field]| {
            let e = all.entry(key).or_default();
            e.extend(fields.iter().map(|f| (f.0, show(raw, f))));
        };
        add((0, 0, 0), &self.root, ROOT);
        for (cid, &a) in self
            .avail_comp
            .iter()
            .enumerate()
            .filter(|(_, a)| **a != 255)
        {
            for (i, d) in self.components[a as usize].drawables.iter().enumerate() {
                add((1, cid as u8, i), &d.raw, DRAWABLE);
                add((1, cid as u8, i), &d.raw, CLOTH);
            }
        }
        for i in &self.comp_infos {
            add((1, i[44], i[45] as usize), i, &COMP_INFO[..8]);
        }
        for p in &self.prop_metas {
            let key = (2, p.anchor(), p.prop_id() as usize);
            add(key, &p.raw, PROP_HEAD);
            add(key, &p.raw, &PROP_TAIL[..3]);
            add(key, &p.raw, &PROP_TAIL[5..]);
        }
        let mut set = |key, name, v: String| {
            all.entry(key).or_default().insert(name, v);
        };
        set((0, 0, 0), "dlcName", self.dlc_text());
        for (cid, &a) in self
            .avail_comp
            .iter()
            .enumerate()
            .filter(|(_, a)| **a != 255)
        {
            for (i, d) in self.components[a as usize].drawables.iter().enumerate() {
                let race = |t: &[u8; TEX_SIZE]| {
                    let name = crate::naming::TEXTURE_RACES.get(t[0] as usize);
                    name.map_or(t[0].to_string(), |r| r.to_string())
                };
                let races: Vec<_> = d.textures.iter().map(race).collect();
                let dist: Vec<_> = d.textures.iter().map(|t| t[1]).collect();
                set((1, cid as u8, i), "aTexData", races.join(", "));
                set((1, cid as u8, i), "distribution", numbers(&dist));
            }
        }
        for p in &self.prop_metas {
            let t: Vec<String> = p
                .textures
                .iter()
                .map(|t| {
                    PROP_TEXTURE
                        .iter()
                        .map(|f| show(t, f))
                        .collect::<Vec<_>>()
                        .join("/")
                })
                .collect();
            set(
                (2, p.anchor(), p.prop_id() as usize),
                "texData",
                t.join(", "),
            );
        }
        all
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> PedVariationInfo {
        let mut y = PedVariationInfo::new_empty("mp_m_test").unwrap();
        y.add_drawable(11, &[0, 1], 17, true).unwrap();
        y.add_drawable(4, &[0], 1, false).unwrap();
        y.add_prop(0, 3).unwrap();
        y.comp_infos[0][8..12].copy_from_slice(&0.25f32.to_le_bytes());
        y.prop_metas[0].raw[40] = 0b101;
        y
    }

    #[test]
    fn names_match_the_binary_schema() {
        let schema = crate::ymt_schema::ped_variation_prefix();
        for f in [
            ROOT,
            TEXTURE,
            DRAWABLE,
            COMP_INFO,
            PROP_TEXTURE,
            PROP_HEAD,
            PROP_TAIL,
            ANCHOR,
        ]
        .concat()
        {
            let mut entry = f.1.to_le_bytes().to_vec();
            entry.extend((f.2 as i32).to_le_bytes());
            assert!(schema.windows(8).any(|w| w == entry), "{} at {}", f.0, f.2);
        }
    }

    #[test]
    fn xml_and_binary_hold_the_same_data() {
        let y = sample();
        let text = y.to_xml();
        assert!(text.contains("<renderFlags>PRF_ALPHA, PRF_CUTOUT</renderFlags>"));
        assert!(text.contains("<anchor>ANCHOR_HEAD</anchor>"));
        let mut again = PedVariationInfo::parse(text.as_bytes()).unwrap();
        assert!(again.xml);
        // an XML file is written as XML again
        assert_eq!(again.to_bytes().unwrap(), text.as_bytes());
        again.xml = false;
        assert_eq!(again.to_bytes().unwrap(), y.to_bytes().unwrap());
        assert_eq!(again.values(), y.values());
    }

    #[test]
    fn older_notation() {
        let text = r#"<CPedVariationInfo>
  <availComp content="char_array">
    255 255 255 255 255 255 255 255 255 255 255 0
  </availComp>
  <aComponentData3><Item><numAvailTex value="1" /><aDrawblData3><Item>
    <propMask value="17" /><numAlternatives value="0" />
    <aTexData><Item><texId value="1" /><distribution value="255" /></Item></aTexData>
    <clothData><ownsCloth value="true" /></clothData></Item></aDrawblData3></Item></aComponentData3>
  <compInfos><Item><hash_2FD08CEF value="493038497" />
    <hash_07AE529D><Item value="0" /><Item value="0" /><Item value="0.5" /><Item value="0" /><Item value="0" /></hash_07AE529D>
    <pedXml_compIdx value="11" /><pedXml_drawblIdx value="0" />
    <hash_233906F4 value="493038497" /><hash_D12F579D value="493038497" /></Item></compInfos>
  <propInfo><numAvailProps value="0" /><aPropMetaData>
    </aPropMetaData><aAnchors></aAnchors></propInfo>
  <dlcName>myaddon</dlcName></CPedVariationInfo>"#;
        let y = PedVariationInfo::parse(text.as_bytes()).unwrap();
        assert_eq!(y.dlc_name(), "myaddon");
        let d = y.drawable(11, 0).unwrap();
        assert_eq!(
            (d.prop_mask(), d.owns_cloth(), d.textures[0][0]),
            (17, true, 1)
        );
        let v = &y.values()[&(1, 11, 0)];
        assert_eq!(v["pedXml_audioID"], "none");
        assert_eq!(v["pedXml_expressionMods"], "0 0 0.5 0 0");

        let fails = |from: &str, to: &str| {
            assert!(text.contains(from));
            PedVariationInfo::parse(text.replace(from, to).as_bytes())
                .unwrap_err()
                .to_string()
        };
        assert!(fails("<propInfo>", "<propInfo><extra />").contains("extra"));
        assert!(fails("propMask value=\"17\"", "propMask value=\"300\"").contains("300"));
        assert!(fails("255 0\n", "255 7\n").contains("availComp"));
        assert!(fails("</dlcName>", "").contains("XML"));
    }
}
