//! Parsing and canonical formatting of GTA V ped clothing file names.
//!
//! Supported patterns (case-insensitive):
//!
//! | Kind | Example |
//! |------|---------|
//! | Component drawable (addon) | `mp_m_freemode_01_mycoll^jbib_000_u.ydd` |
//! | Component texture (addon)  | `mp_m_freemode_01_mycoll^jbib_diff_000_a_uni.ytd` |
//! | Component cloth (addon)    | `mp_m_freemode_01_mycoll^jbib_000_u.yld` |
//! | Prop drawable (addon)      | `mp_m_freemode_01_p_mycoll^p_head_000.ydd` |
//! | Prop texture (addon)       | `mp_m_freemode_01_p_mycoll^p_head_diff_000_a.ytd` |
//! | Replacement (no `^`)       | `jbib_000_u.ydd` inside a `mp_m_freemode_01` folder |
//!
//! Parsing is deliberately lenient (missing zero padding, upper case, missing
//! `_u`/`_r`) so that such files can be *detected and corrected*. Whether a
//! name is already canonical is reported in [`ClothingName::canonical`].

use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
pub enum Gender {
    Male,
    Female,
}

impl Gender {
    pub fn freemode_ped(self) -> &'static str {
        match self {
            Gender::Male => "mp_m_freemode_01",
            Gender::Female => "mp_f_freemode_01",
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Gender::Male => "male",
            Gender::Female => "female",
        }
    }
    pub fn parse(s: &str) -> Option<Gender> {
        match s {
            "male" => Some(Gender::Male),
            "female" => Some(Gender::Female),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
pub enum SlotKind {
    Component,
    Prop,
}

impl SlotKind {
    pub fn as_str(self) -> &'static str {
        match self {
            SlotKind::Component => "component",
            SlotKind::Prop => "prop",
        }
    }
}

/// Ped component slots in `ePedVarComp` order (index == component id).
pub const COMPONENT_CODES: [&str; 12] = [
    "head", "berd", "hair", "uppr", "lowr", "hand", "feet", "teef", "accs", "task", "decl", "jbib",
];

/// Ped prop anchors in `eAnchorPoints` order (index == anchor id).
pub const PROP_CODES: [&str; 13] = [
    "p_head", "p_eyes", "p_ears", "p_mouth", "p_lhand", "p_rhand", "p_lwrist", "p_rwrist", "p_hip",
    "p_lfoot", "p_rfoot", "ph_lhand", "ph_rhand",
];

/// Race/skin suffixes used by component diffuse textures.
pub const TEXTURE_RACES: [&str; 11] = [
    "uni", "whi", "bla", "chi", "lat", "ara", "bal", "jam", "kor", "ita", "pak",
];

/// Race id as stored in `CPVTextureData.texId` (index into [`TEXTURE_RACES`]; `uni` = 0).
/// Verified against real packs: every `_whi` texture has texId 1, every `_uni` texId 0.
pub fn race_id(race: Option<&str>) -> u8 {
    race.and_then(|r| TEXTURE_RACES.iter().position(|x| x.eq_ignore_ascii_case(r)))
        .unwrap_or(0) as u8
}

/// Maximum number of texture variations per drawable (letters `a`..=`z`).
pub const MAX_TEXTURES_PER_DRAWABLE: usize = 26;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, PartialOrd, Ord)]
pub struct Slot {
    pub kind: SlotKind,
    pub index: u8,
}

impl Slot {
    pub fn code(&self) -> &'static str {
        match self.kind {
            SlotKind::Component => COMPONENT_CODES[self.index as usize],
            SlotKind::Prop => PROP_CODES[self.index as usize],
        }
    }

    pub fn from_code(code: &str) -> Option<Slot> {
        if let Some(i) = COMPONENT_CODES.iter().position(|c| *c == code) {
            return Some(Slot {
                kind: SlotKind::Component,
                index: i as u8,
            });
        }
        PROP_CODES.iter().position(|c| *c == code).map(|i| Slot {
            kind: SlotKind::Prop,
            index: i as u8,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AssetExt {
    Ydd,
    Ytd,
    Yld,
}

impl AssetExt {
    pub fn as_str(self) -> &'static str {
        match self {
            AssetExt::Ydd => "ydd",
            AssetExt::Ytd => "ytd",
            AssetExt::Yld => "yld",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum AssetRole {
    /// Drawable model (`.ydd`). `variant` is `u` (universal) or `r` (race) for components.
    Drawable { variant: Option<char> },
    /// Diffuse texture variation (`.ytd`).
    Texture { letter: char, race: Option<String> },
    /// Cloth physics (`.yld`).
    Physics { variant: Option<char> },
}

impl AssetRole {
    pub fn as_str(&self) -> &'static str {
        match self {
            AssetRole::Drawable { .. } => "drawable",
            AssetRole::Texture { .. } => "texture",
            AssetRole::Physics { .. } => "physics",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClothingName {
    /// Ped model name, e.g. `mp_m_freemode_01`. `None` if neither the name nor
    /// the folder context identified the ped.
    pub ped: Option<String>,
    pub gender: Option<Gender>,
    /// Addon collection (DLC) name, if any.
    pub collection: Option<String>,
    /// `true` if the file carried a `prefix^` part (addon / FiveM stream style).
    pub has_prefix: bool,
    pub slot: Slot,
    pub drawable: u16,
    pub role: AssetRole,
    /// Unparsed trailing tokens (e.g. `1` in `jbib_000_u_1.ydd`).
    pub suffix: Option<String>,
    pub ext: AssetExt,
    /// `true` if the input file name equals [`ClothingName::canonical_file_name`].
    pub canonical: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize)]
pub enum NameError {
    #[error("unsupported file extension")]
    UnsupportedExtension,
    #[error("unknown component or prop slot '{0}'")]
    UnknownSlot(String),
    #[error("missing or invalid drawable number")]
    BadDrawableNumber,
    #[error("missing or invalid texture letter (expected a-z)")]
    BadTextureLetter,
    #[error("texture file must contain '_diff_'")]
    MissingDiff,
    #[error("unknown texture race suffix '{0}'")]
    UnknownRace(String),
    #[error("malformed name: {0}")]
    Malformed(String),
}

struct PrefixInfo {
    ped: String,
    gender: Option<Gender>,
    collection: Option<String>,
}

fn parse_prefix(p: &str) -> PrefixInfo {
    for g in [Gender::Male, Gender::Female] {
        let base = g.freemode_ped();
        if let Some(rest) = p.strip_prefix(base) {
            let coll = if rest.is_empty() || rest == "_p" {
                None
            } else if let Some(c) = rest.strip_prefix("_p_") {
                Some(c)
            } else if let Some(c) = rest.strip_prefix('_') {
                Some(c)
            } else {
                continue;
            };
            return PrefixInfo {
                ped: base.to_string(),
                gender: Some(g),
                collection: coll.filter(|c| !c.is_empty()).map(str::to_string),
            };
        }
    }
    // Unknown (custom) ped: we cannot separate ped and collection reliably.
    let ped = p.strip_suffix("_p").unwrap_or(p).to_string();
    PrefixInfo {
        ped,
        gender: None,
        collection: None,
    }
}

fn parse_number(tok: Option<&&str>) -> Result<(u16, bool), NameError> {
    let t = tok.ok_or(NameError::BadDrawableNumber)?;
    if t.is_empty() || t.len() > 5 || !t.bytes().all(|b| b.is_ascii_digit()) {
        return Err(NameError::BadDrawableNumber);
    }
    let n: u32 = t.parse().map_err(|_| NameError::BadDrawableNumber)?;
    if n > u16::MAX as u32 {
        return Err(NameError::BadDrawableNumber);
    }
    let canonical_width = t.len() == format!("{:03}", n).len();
    Ok((n as u16, canonical_width))
}

/// Parse a clothing file name.
///
/// `context_ped` is used when the name has no `prefix^` part, e.g. replacement
/// files stored in a `mp_f_freemode_01` folder. It may itself be a prefix like
/// `mp_m_freemode_01_p`.
pub fn parse_file_name(
    file_name: &str,
    context_ped: Option<&str>,
) -> Result<ClothingName, NameError> {
    let lower = file_name.to_ascii_lowercase();
    let same_case = lower == file_name;
    let (stem, ext) = lower
        .rsplit_once('.')
        .ok_or(NameError::UnsupportedExtension)?;
    let ext = match ext {
        "ydd" => AssetExt::Ydd,
        "ytd" => AssetExt::Ytd,
        "yld" => AssetExt::Yld,
        _ => return Err(NameError::UnsupportedExtension),
    };

    let (prefix, body) = match stem.split_once('^') {
        Some((p, b)) => (Some(p), b),
        None => (None, stem),
    };
    if body.contains('^') {
        return Err(NameError::Malformed("more than one '^'".into()));
    }
    let has_prefix = prefix.is_some();
    let pinfo = prefix
        .or(context_ped)
        .filter(|p| !p.is_empty())
        .map(parse_prefix);

    let tokens: Vec<&str> = body.split('_').collect();
    if tokens.iter().any(|t| t.is_empty()) {
        return Err(NameError::Malformed("empty name segment".into()));
    }

    let (slot, rest) = if tokens[0] == "p" || tokens[0] == "ph" {
        let code = format!("{}_{}", tokens[0], tokens.get(1).copied().unwrap_or(""));
        let slot = Slot::from_code(&code).ok_or(NameError::UnknownSlot(code))?;
        (slot, &tokens[2.min(tokens.len())..])
    } else {
        let slot = Slot::from_code(tokens[0])
            .ok_or_else(|| NameError::UnknownSlot(tokens[0].to_string()))?;
        if slot.kind != SlotKind::Component {
            return Err(NameError::UnknownSlot(tokens[0].to_string()));
        }
        (slot, &tokens[1..])
    };
    let is_comp = slot.kind == SlotKind::Component;

    let mut canonical = same_case;
    let (drawable, role, extra): (u16, AssetRole, &[&str]) = match ext {
        AssetExt::Ydd | AssetExt::Yld => {
            let (n, w) = parse_number(rest.first())?;
            canonical &= w;
            let mut idx = 1;
            let variant = if is_comp {
                match rest.get(1) {
                    Some(&"u") => {
                        idx = 2;
                        Some('u')
                    }
                    Some(&"r") => {
                        idx = 2;
                        Some('r')
                    }
                    _ => {
                        canonical = false;
                        None
                    }
                }
            } else {
                None
            };
            let role = if ext == AssetExt::Ydd {
                AssetRole::Drawable { variant }
            } else {
                AssetRole::Physics { variant }
            };
            (n, role, &rest[idx.min(rest.len())..])
        }
        AssetExt::Ytd => {
            if rest.first() != Some(&"diff") {
                return Err(NameError::MissingDiff);
            }
            let (n, w) = parse_number(rest.get(1))?;
            canonical &= w;
            let letter_tok = rest.get(2).ok_or(NameError::BadTextureLetter)?;
            let mut chars = letter_tok.chars();
            let letter = match (chars.next(), chars.next()) {
                (Some(c), None) if c.is_ascii_lowercase() => c,
                _ => return Err(NameError::BadTextureLetter),
            };
            let mut idx = 3;
            let race = if is_comp {
                match rest.get(3) {
                    Some(r) if TEXTURE_RACES.contains(r) => {
                        idx = 4;
                        Some(r.to_string())
                    }
                    Some(r) if r.len() == 3 && r.bytes().all(|b| b.is_ascii_alphabetic()) => {
                        return Err(NameError::UnknownRace(r.to_string()))
                    }
                    _ => {
                        canonical = false;
                        None
                    }
                }
            } else {
                None
            };
            (
                n,
                AssetRole::Texture { letter, race },
                &rest[idx.min(rest.len())..],
            )
        }
    };

    let suffix = if extra.is_empty() {
        None
    } else {
        Some(extra.join("_"))
    };
    let name = ClothingName {
        ped: pinfo.as_ref().map(|p| p.ped.clone()),
        gender: pinfo.as_ref().and_then(|p| p.gender),
        collection: pinfo.as_ref().and_then(|p| p.collection.clone()),
        has_prefix,
        slot,
        drawable,
        role,
        suffix,
        ext,
        canonical: false,
    };
    let canonical = canonical && name.canonical_file_name() == file_name;
    Ok(ClothingName { canonical, ..name })
}

impl ClothingName {
    /// The `prefix` part before `^` (without the caret), if the name is addon-style.
    pub fn stream_prefix(&self) -> Option<String> {
        if !self.has_prefix {
            return None;
        }
        let ped = self.ped.as_deref()?;
        let mut s = ped.to_string();
        if self.slot.kind == SlotKind::Prop {
            s.push_str("_p");
        }
        if let Some(c) = &self.collection {
            s.push('_');
            s.push_str(c);
        }
        Some(s)
    }

    /// Canonical (GTA-conform, lower case, zero padded) file name.
    pub fn canonical_file_name(&self) -> String {
        let mut out = String::new();
        if let Some(p) = self.stream_prefix() {
            out.push_str(&p);
            out.push('^');
        }
        let code = self.slot.code();
        let is_comp = self.slot.kind == SlotKind::Component;
        match &self.role {
            AssetRole::Drawable { variant } | AssetRole::Physics { variant } => {
                out.push_str(&format!("{code}_{:03}", self.drawable));
                if is_comp {
                    out.push('_');
                    out.push(variant.unwrap_or('u'));
                }
            }
            AssetRole::Texture { letter, race } => {
                out.push_str(&format!("{code}_diff_{:03}_{letter}", self.drawable));
                if is_comp {
                    out.push('_');
                    out.push_str(race.as_deref().unwrap_or("uni"));
                }
            }
        }
        if let Some(s) = &self.suffix {
            out.push('_');
            out.push_str(s);
        }
        out.push('.');
        out.push_str(self.ext.as_str());
        out
    }

    /// Key that identifies the clothing item (drawable slot) this file belongs to.
    pub fn item_key(&self) -> ItemKey {
        ItemKey {
            ped: self.ped.clone().unwrap_or_default(),
            collection: self.collection.clone().unwrap_or_default(),
            slot: self.slot,
            drawable: self.drawable,
        }
    }

    pub fn texture_letter(&self) -> Option<char> {
        match self.role {
            AssetRole::Texture { letter, .. } => Some(letter),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ItemKey {
    pub ped: String,
    pub collection: String,
    pub slot: Slot,
    pub drawable: u16,
}

impl fmt::Display for ItemKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}:{}:{}_{:03}",
            self.ped,
            self.collection,
            self.slot.code(),
            self.drawable
        )
    }
}

/// Find a ped context (e.g. `mp_f_freemode_01` or `mp_m_freemode_01_p`) in the
/// folder components of a relative path. Used for replacement-style files.
pub fn ped_context_from_path<'a, I: IntoIterator<Item = &'a str>>(components: I) -> Option<String> {
    let mut found = None;
    for c in components {
        let l = c.to_ascii_lowercase();
        if l.starts_with("mp_m_freemode_01") || l.starts_with("mp_f_freemode_01") {
            found = Some(l);
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addon_component_drawable() {
        let n = parse_file_name("mp_m_freemode_01_mycoll^jbib_000_u.ydd", None).unwrap();
        assert_eq!(n.gender, Some(Gender::Male));
        assert_eq!(n.collection.as_deref(), Some("mycoll"));
        assert_eq!(
            n.slot,
            Slot {
                kind: SlotKind::Component,
                index: 11
            }
        );
        assert_eq!(n.drawable, 0);
        assert_eq!(n.role, AssetRole::Drawable { variant: Some('u') });
        assert!(n.canonical);
    }

    #[test]
    fn addon_component_texture() {
        let n = parse_file_name("mp_f_freemode_01_x^uppr_diff_012_c_whi.ytd", None).unwrap();
        assert_eq!(n.gender, Some(Gender::Female));
        assert_eq!(n.drawable, 12);
        assert_eq!(
            n.role,
            AssetRole::Texture {
                letter: 'c',
                race: Some("whi".into())
            }
        );
        assert!(n.canonical);
    }

    #[test]
    fn addon_prop() {
        let d = parse_file_name("mp_m_freemode_01_p_hats^p_head_007.ydd", None).unwrap();
        assert_eq!(d.slot.kind, SlotKind::Prop);
        assert_eq!(d.slot.index, 0);
        assert_eq!(d.collection.as_deref(), Some("hats"));
        assert!(d.canonical, "{}", d.canonical_file_name());
        let t = parse_file_name("mp_m_freemode_01_p_hats^p_head_diff_007_b.ytd", None).unwrap();
        assert_eq!(
            t.role,
            AssetRole::Texture {
                letter: 'b',
                race: None
            }
        );
        assert!(t.canonical);
        let h = parse_file_name("mp_f_freemode_01_p^ph_lhand_001.ydd", None).unwrap();
        assert_eq!(h.slot.index, 11);
        assert_eq!(h.collection, None);
        assert!(h.canonical);
    }

    #[test]
    fn replacement_with_folder_context() {
        let n = parse_file_name("jbib_005_r.ydd", Some("mp_f_freemode_01")).unwrap();
        assert_eq!(n.gender, Some(Gender::Female));
        assert!(!n.has_prefix);
        assert!(n.canonical);
        assert_eq!(n.canonical_file_name(), "jbib_005_r.ydd");
    }

    #[test]
    fn non_canonical_detected_and_corrected() {
        let n = parse_file_name("MP_M_FREEMODE_01_Coll^JBIB_5_U.ydd", None).unwrap();
        assert!(!n.canonical);
        assert_eq!(
            n.canonical_file_name(),
            "mp_m_freemode_01_coll^jbib_005_u.ydd"
        );
        let t = parse_file_name("mp_m_freemode_01_coll^jbib_diff_005_a.ytd", None).unwrap();
        assert!(!t.canonical);
        assert_eq!(
            t.canonical_file_name(),
            "mp_m_freemode_01_coll^jbib_diff_005_a_uni.ytd"
        );
    }

    #[test]
    fn suffix_is_preserved() {
        let n = parse_file_name("mp_m_freemode_01^feet_003_u_1.ydd", None).unwrap();
        assert_eq!(n.suffix.as_deref(), Some("1"));
        assert!(n.canonical);
    }

    #[test]
    fn errors() {
        assert_eq!(
            parse_file_name("foo.png", None),
            Err(NameError::UnsupportedExtension)
        );
        assert!(matches!(
            parse_file_name("mp_m_freemode_01^xxxx_000_u.ydd", None),
            Err(NameError::UnknownSlot(_))
        ));
        assert_eq!(
            parse_file_name("jbib_abc_u.ydd", None),
            Err(NameError::BadDrawableNumber)
        );
        assert_eq!(
            parse_file_name("jbib_000_a_uni.ytd", None),
            Err(NameError::MissingDiff)
        );
        assert_eq!(
            parse_file_name("jbib_diff_000_aa_uni.ytd", None),
            Err(NameError::BadTextureLetter)
        );
        assert!(matches!(
            parse_file_name("jbib_diff_000_a_xyz.ytd", None),
            Err(NameError::UnknownRace(_))
        ));
        assert!(parse_file_name("a^b^jbib_000_u.ydd", None).is_err());
        assert!(parse_file_name("jbib__000_u.ydd", None).is_err());
    }

    #[test]
    fn ped_context() {
        let c = ped_context_from_path(["stream", "mp_m_freemode_01_p", "x.ydd"]);
        assert_eq!(c.as_deref(), Some("mp_m_freemode_01_p"));
        let n = parse_file_name("p_eyes_002.ydd", c.as_deref()).unwrap();
        assert_eq!(n.gender, Some(Gender::Male));
        assert_eq!(n.slot.kind, SlotKind::Prop);
    }

    #[test]
    fn item_key_groups_model_and_textures() {
        let a = parse_file_name("mp_m_freemode_01_c^jbib_001_u.ydd", None).unwrap();
        let b = parse_file_name("mp_m_freemode_01_c^jbib_diff_001_d_uni.ytd", None).unwrap();
        assert_eq!(a.item_key(), b.item_key());
    }
}
