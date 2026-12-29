//! Recognise clothing files however they are named or sorted into folders.
//!
//! Evidence, strongest first: the file name, the names stored inside the model
//! and texture files, YMT/shop meta files next to them, folder names. What
//! stays ambiguous is reported and never guessed.

use crate::fsutil;
use gta_formats::naming::{self, AssetExt, AssetRole, ClothingName, Gender, Slot, SlotKind};
use gta_formats::ymt::PedVariationInfo;
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

const MAX_FILE: u64 = 512 << 20;

pub(crate) struct Item {
    pub gender: Option<Gender>,
    pub files: Vec<(PathBuf, ClothingName)>,
    pub problem: Option<String>,
    /// (propMask, ownsCloth) if a YMT next to the files describes exactly this item.
    pub meta: Option<(u8, bool)>,
}

struct Asset {
    path: PathBuf,
    /// Source number, source folder name and folders below it.
    dirs: Vec<String>,
    name: ClothingName,
    /// The file name itself was readable (not just its content).
    named: bool,
    /// Marker of a renamed copy: "1" in `jbib_000_u (1).ydd`.
    copy: String,
}

#[derive(Default)]
struct Group {
    models: Vec<Asset>,
    others: Vec<Asset>,
}

/// A YMT or shop meta file; describes the pack around it, whatever its name is.
struct Descriptor {
    dirs: Vec<String>,
    gender: Option<Gender>,
    ymt: Option<PedVariationInfo>,
}

impl Descriptor {
    fn slots(&self) -> Vec<Slot> {
        let Some(s) = self.ymt.as_ref().map(|y| y.summary()) else {
            return Vec::new();
        };
        let comps = s.components.iter().filter(|c| c.1 > 0).map(|c| Slot {
            kind: SlotKind::Component,
            index: c.0,
        });
        let props = s.anchors.iter().filter(|a| a.1 > 0).map(|a| Slot {
            kind: SlotKind::Prop,
            index: a.0 as u8,
        });
        comps.chain(props).collect()
    }
}

pub(crate) fn recognize(
    sources: &[PathBuf],
    chosen: &BTreeMap<String, Gender>,
) -> (Vec<Item>, Vec<String>) {
    let mut warnings = Vec::new();
    let mut descriptors = Vec::new();
    let mut files: Vec<(PathBuf, Vec<String>)> = Vec::new();
    let mut seen = HashSet::new();
    for (i, source) in sources.iter().enumerate() {
        for p in crate::merge::walk_files(source) {
            if !seen.insert(p.clone()) {
                continue;
            }
            let mut dirs = vec![i.to_string()];
            let root = if source.is_dir() { Some(source.as_path()) } else { source.parent() };
            dirs.extend(root.and_then(Path::file_name).map(|n| n.to_string_lossy().to_lowercase()));
            if let Some(rel) = p.parent().and_then(|d| d.strip_prefix(root?).ok()) {
                dirs.extend(rel.components().map(|c| c.as_os_str().to_string_lossy().to_lowercase()));
            }
            match extension(&p).as_str() {
                "ydd" | "ytd" | "yld" => files.push((p, dirs)),
                "ymt" | "meta" => descriptors.extend(describe(&p, dirs)),
                _ => {}
            }
        }
    }
    files.sort();

    let mut groups: BTreeMap<String, Group> = BTreeMap::new();
    let mut nameless = Vec::new();
    for (path, dirs) in files {
        let file = path.file_name().unwrap_or_default().to_string_lossy().to_string();
        let (clean, copy) = clean_name(&file);
        let by_name = by_name(&clean, &dirs);
        if let Some(Err(ped)) = &by_name {
            warnings.push(format!("{file}: übersprungen (gehört zu einem anderen Ped: {ped})"));
            continue;
        }
        let named = by_name.is_some();
        let Some(mut name) = by_name.and_then(Result::ok).or_else(|| by_content(&path)) else {
            nameless.push((path, dirs, copy));
            continue;
        };
        name.gender = name.gender.or_else(|| gender_of(&dirs, &clean, name.slot, &descriptors));
        let asset = Asset { path, dirs, name, named, copy };
        add(&mut groups, asset);
    }
    // Neither name nor content help: folder names, the YMT or the only model next to it do.
    nameless.sort_by_key(|f| extension(&f.0) == "ytd");
    for (path, dirs, copy) in nameless {
        let file = path.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
        let ext = match extension(&path).as_str() {
            "ydd" => AssetExt::Ydd,
            "ytd" => AssetExt::Ytd,
            _ => AssetExt::Yld,
        };
        let role = match ext {
            AssetExt::Ydd => AssetRole::Drawable { variant: None },
            AssetExt::Ytd => AssetRole::Texture { letter: 'a', race: None },
            AssetExt::Yld => AssetRole::Physics { variant: None },
        };
        let owner = (ext != AssetExt::Ydd).then(|| owner_by_folder(&groups, &dirs, &file)).flatten();
        if let Some((key, name)) = owner {
            let name = ClothingName { role, ext, canonical: false, ..name };
            groups.get_mut(&key).unwrap().others.push(Asset { path, dirs, name, named: false, copy });
            continue;
        }
        let Some(slot) = slot_of(&dirs, &file, &descriptors) else {
            warnings.push(format!("{file}: übersprungen (Kleidungsart nicht erkennbar)"));
            continue;
        };
        let name = ClothingName {
            ped: None,
            gender: gender_of(&dirs, &file, slot, &descriptors),
            collection: None,
            has_prefix: false,
            slot,
            drawable: 0,
            role,
            suffix: None,
            ext,
            canonical: false,
        };
        add(&mut groups, Asset { path, dirs, name, named: false, copy });
    }

    let mut done: Vec<(Asset, Vec<Asset>, Option<String>)> = Vec::new();
    let mut orphans: Vec<Vec<Asset>> = Vec::new();
    for g in groups.into_values() {
        if g.models.is_empty() {
            orphans.push(g.others);
        } else {
            done.extend(split(g, &mut warnings));
        }
    }
    adopt(&mut done, &mut orphans);

    let mut items: Vec<Item> = Vec::new();
    for (model, others, problem) in done {
        let meta = own_meta(&model, &descriptors);
        items.push(finish(Some(model), others, problem, meta, chosen, &mut warnings));
    }
    for o in orphans {
        items.push(finish(None, o, None, None, chosen, &mut warnings));
    }
    (items, warnings)
}

fn extension(p: &Path) -> String {
    p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase()
}

fn add(groups: &mut BTreeMap<String, Group>, a: Asset) {
    let g = groups.entry(key(&a.name)).or_default();
    if a.name.ext == AssetExt::Ydd {
        g.models.push(a);
    } else {
        g.others.push(a);
    }
}

fn key(n: &ClothingName) -> String {
    format!(
        "{}|{}|{}|{:05}",
        n.gender.map(Gender::as_str).unwrap_or(""),
        n.collection.as_deref().unwrap_or("").to_ascii_lowercase(),
        n.slot.code(),
        n.drawable
    )
}

// ---------------------------------------------------------------- names

/// Undo what download sites and Explorer do to names; returns the copy marker separately.
fn clean_name(file: &str) -> (String, String) {
    let lower = file.to_lowercase().replace("%5e", "^");
    let (stem, ext) = lower.rsplit_once('.').unwrap_or((&lower, ""));
    let mut stem = stem.trim();
    let mut copy = String::new();
    loop {
        let before = stem;
        if let Some((s, n)) = stem.strip_suffix(')').and_then(|s| s.rsplit_once('(')) {
            if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) {
                copy.insert_str(0, n);
                stem = s.trim_end();
            }
        }
        for word in ["kopie", "copy"] {
            if let Some(s) = stem.strip_suffix(word).filter(|s| s.ends_with([' ', '-', '_'])) {
                copy.insert(0, 'c');
                stem = s.trim_end_matches([' ', '-', '_']);
            }
        }
        if stem == before {
            break;
        }
    }
    let mut out = String::new();
    for c in stem.chars() {
        let c = match c {
            ' ' | '-' => '_',
            '#' | '@' if !stem.contains('^') => '^',
            c => c,
        };
        if c != '_' || !out.ends_with('_') {
            out.push(c);
        }
    }
    (format!("{}.{ext}", out.trim_matches('_')), copy)
}

/// `Some(Err(ped))`: a readable name that belongs to another ped than the freemode ones.
fn by_name(clean: &str, dirs: &[String]) -> Option<Result<ClothingName, String>> {
    let ctx = naming::ped_context_from_path(dirs.iter().map(String::as_str));
    let mut n = naming::parse_file_name(clean, ctx.as_deref())
        .ok()
        .or_else(|| loose_name(clean, ctx.as_deref()))?;
    if n.gender.is_none() {
        if let Some(p) = n.ped.take().filter(|_| n.has_prefix) {
            let other = ["a_", "g_", "s_", "u_", "ig_", "cs_", "csb_", "hc_", "mp_", "player_"];
            if other.iter().any(|x| p.starts_with(x)) {
                return Some(Err(p));
            }
            n.collection = Some(p);
        }
    }
    Some(Ok(n))
}

/// Names without `^`, `_diff_` or texture letter: find the slot code anywhere in the name.
fn loose_name(clean: &str, ctx: Option<&str>) -> Option<ClothingName> {
    let (stem, ext) = clean.rsplit_once('.')?;
    let tokens: Vec<&str> = stem.split(['_', '^']).filter(|t| !t.is_empty()).collect();
    (0..tokens.len()).rev().find_map(|i| {
        let prop = i > 0 && matches!(tokens[i - 1], "p" | "ph");
        let start = if prop { i - 1 } else { i };
        let code = tokens[start..=i].join("_");
        Slot::from_code(&code)?;
        let mut rest: Vec<&str> = tokens[i + 1..].to_vec();
        if ext == "ytd" {
            if rest.first() != Some(&"diff") {
                rest.insert(0, "diff");
            }
            if rest.len() == 2 {
                rest.push("a");
            }
        }
        let prefix = tokens[..start].join("_");
        let freemode = prefix.starts_with("mp_m_freemode_01") || prefix.starts_with("mp_f_freemode_01");
        let body = format!("{code}_{}.{ext}", rest.join("_"));
        naming::parse_file_name(&body, if freemode { Some(&prefix) } else { ctx }).ok()
    })
}

/// Clothing names stored inside a model or texture file (`jbib_diff_017_a_uni`).
fn by_content(path: &Path) -> Option<ClothingName> {
    let bytes = fsutil::read_limited(path, MAX_FILE).ok()?;
    let data = gta_formats::rsc7::Resource::from_bytes(&bytes).ok()?.system.to_ascii_lowercase();
    let ext = extension(path);
    let word = |b: &u8| b.is_ascii_alphanumeric() || *b == b'_';
    let mut found: Vec<(ClothingName, usize)> = Vec::new();
    for (at, _) in data.windows(6).enumerate().filter(|(_, w)| *w == b"_diff_") {
        let start = data[..at].iter().rposition(|b| !word(b)).map_or(0, |i| i + 1);
        let end = data[at..].iter().position(|b| !word(b)).map_or(data.len(), |i| at + i);
        let Ok(text) = std::str::from_utf8(&data[start..end]) else {
            continue;
        };
        if let Some(n) = loose_name(&format!("{text}.ytd"), None) {
            match found.iter_mut().find(|(f, _)| f.slot == n.slot && f.drawable == n.drawable) {
                Some(f) => f.1 += 1,
                None => found.push((n, 1)),
            }
        }
    }
    let best = found.iter().map(|f| f.1).max()?;
    let mut n = found.into_iter().find(|f| f.1 == best)?.0;
    (n.gender, n.collection, n.ped, n.suffix, n.canonical) = (None, None, None, None, false);
    (n.role, n.ext) = match ext.as_str() {
        "ydd" => (AssetRole::Drawable { variant: None }, AssetExt::Ydd),
        "yld" => (AssetRole::Physics { variant: None }, AssetExt::Yld),
        _ => (n.role, AssetExt::Ytd),
    };
    Some(n)
}

// ---------------------------------------------------------------- surroundings

fn describe(p: &Path, dirs: Vec<String>) -> Option<Descriptor> {
    let bytes = fsutil::read_limited(p, 32 << 20).ok()?;
    let file = p.file_name()?.to_str()?;
    if extension(p) == "ymt" {
        let ymt = PedVariationInfo::parse(&bytes).ok()?;
        let gender = crate::merge::parse_ymt_name(file)
            .map(|n| n.0)
            .or_else(|| gender_prefix(ymt.dlc_name()));
        return Some(Descriptor { dirs, gender, ymt: Some(ymt) });
    }
    let text = String::from_utf8_lossy(&bytes).to_lowercase();
    if !text.contains("<shoppedapparel>") {
        return None;
    }
    let ped = text.split("<pedname>").nth(1)?.trim_start();
    Some(Descriptor { dirs, gender: Some(gender_prefix(ped)?), ymt: None })
}

fn gender_prefix(s: &str) -> Option<Gender> {
    let s = s.to_ascii_lowercase();
    match () {
        _ if s.starts_with("mp_m_") => Some(Gender::Male),
        _ if s.starts_with("mp_f_") => Some(Gender::Female),
        _ => None,
    }
}

/// Nearest folder (the file's own first) for which `f` has an answer.
fn upwards<'a, T>(
    dirs: &[String],
    descriptors: &'a [Descriptor],
    f: impl Fn(&[&'a Descriptor]) -> Option<T>,
) -> Option<T> {
    (1..=dirs.len()).rev().find_map(|n| {
        let near: Vec<&Descriptor> = descriptors.iter().filter(|d| d.dirs.starts_with(&dirs[..n])).collect();
        f(&near)
    })
}

fn unanimous(all: impl Iterator<Item = Gender>) -> Option<Gender> {
    let all: Vec<Gender> = all.collect();
    all.first().copied().filter(|g| all.iter().all(|x| x == g))
}

fn gender_of(dirs: &[String], file: &str, slot: Slot, descriptors: &[Descriptor]) -> Option<Gender> {
    // The first folder level that says anything decides; a contradiction there stays open.
    let described = upwards(dirs, descriptors, |near| {
        if !near.iter().any(|d| d.gender.is_some()) {
            return None;
        }
        Some(
            unanimous(near.iter().filter_map(|d| d.gender))
                .or_else(|| unanimous(near.iter().filter(|d| d.slots().contains(&slot)).filter_map(|d| d.gender))),
        )
    });
    std::iter::once(file)
        .chain(dirs.iter().rev().map(String::as_str))
        .find_map(gender_word)
        .or(described.flatten())
}

fn words(s: &str) -> impl Iterator<Item = &str> {
    s.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty())
}

fn gender_word(s: &str) -> Option<Gender> {
    if let Some(g) = gender_prefix(s) {
        return Some(g);
    }
    unanimous(words(s).filter_map(|w| match w {
        "female" | "females" | "woman" | "women" | "girl" | "girls" | "frau" | "frauen" | "damen" | "weiblich" | "f" | "w" => {
            Some(Gender::Female)
        }
        "male" | "males" | "man" | "men" | "boy" | "boys" | "mann" | "männer" | "maenner" | "herren" | "männlich" | "m" => {
            Some(Gender::Male)
        }
        _ => None,
    }))
}

/// Everyday words for clothing types in folder and file names.
const SLOT_WORDS: [(&str, &[&str]); 15] = [
    ("jbib", &["jbib", "top", "tops", "jacke", "jacken", "jacket", "jackets", "hoodie", "hoodies", "shirt", "shirts", "tshirt", "pulli", "pullover", "trikot", "oberteil", "oberteile", "sweater"]),
    ("lowr", &["lowr", "hose", "hosen", "pants", "trousers", "jeans", "legs", "shorts", "rock", "skirt"]),
    ("feet", &["feet", "schuh", "schuhe", "shoe", "shoes", "sneaker", "sneakers", "boots", "stiefel"]),
    ("accs", &["accs", "undershirt", "undershirts", "unterhemd", "unterhemden"]),
    ("uppr", &["uppr", "arms", "arme", "gloves", "handschuhe", "torso"]),
    ("berd", &["berd", "mask", "masks", "maske", "masken"]),
    ("hair", &["hair", "haare", "frisur", "frisuren"]),
    ("hand", &["hand", "bag", "bags", "tasche", "taschen", "rucksack", "backpack", "parachute"]),
    ("teef", &["teef", "chain", "chains", "kette", "ketten", "schal", "scarf", "krawatte", "tie"]),
    ("task", &["task", "vest", "vests", "weste", "westen", "armor", "armour"]),
    ("decl", &["decl", "decal", "decals", "badge", "badges", "abzeichen"]),
    ("p_head", &["hat", "hats", "hut", "hüte", "helmet", "helmets", "helm", "helme", "cap", "caps", "mütze"]),
    ("p_eyes", &["glasses", "brille", "brillen"]),
    ("p_ears", &["ears", "earring", "earrings", "ohrring", "ohrringe"]),
    ("p_lwrist", &["watch", "watches", "uhr", "uhren"]),
];

fn slot_of(dirs: &[String], file: &str, descriptors: &[Descriptor]) -> Option<Slot> {
    let stem = file.rsplit_once('.').map_or(file, |s| s.0);
    let by_word = |s: &str| {
        let mut hits: Vec<&str> =
            words(s).filter_map(|w| SLOT_WORDS.iter().find(|x| x.1.contains(&w)).map(|x| x.0)).collect();
        hits.dedup();
        (hits.len() == 1).then(|| Slot::from_code(hits[0])).flatten()
    };
    by_word(stem)
        .or_else(|| dirs.iter().skip(1).rev().find_map(|d| by_word(d)))
        .or_else(|| {
            upwards(dirs, descriptors, |near| {
                let mut slots: Vec<Slot> = near.iter().flat_map(|d| d.slots()).collect();
                slots.sort();
                slots.dedup();
                (!slots.is_empty()).then(|| (slots.len() == 1).then(|| slots[0]))
            })
            .flatten()
        })
}

/// The YMT values of a model that is the only one of its type in the nearest YMT.
fn own_meta(model: &Asset, descriptors: &[Descriptor]) -> Option<(u8, bool)> {
    let slot = model.name.slot;
    if slot.kind != SlotKind::Component {
        return None;
    }
    upwards(&model.dirs, descriptors, |near| {
        let ymts: Vec<&PedVariationInfo> = near.iter().filter_map(|d| d.ymt.as_ref()).collect();
        (!ymts.is_empty()).then(|| {
            (ymts.len() == 1 && ymts[0].drawable_count(slot.index) == 1)
                .then(|| ymts[0].drawable(slot.index, 0).map(|d| (d.prop_mask(), d.owns_cloth())))
                .flatten()
        })
    })
    .flatten()
}

// ---------------------------------------------------------------- matching

fn near(a: &[String], b: &[String]) -> usize {
    a.iter().zip(b).take_while(|(x, y)| x == y).count()
}

/// Model a file without any recognisable name belongs to: alone in the folder, or same name start.
fn owner_by_folder(groups: &BTreeMap<String, Group>, dirs: &[String], file: &str) -> Option<(String, ClothingName)> {
    let models: Vec<(&String, &Asset)> =
        groups.iter().flat_map(|(k, g)| g.models.iter().map(move |m| (k, m))).filter(|(_, m)| m.dirs == dirs).collect();
    let stem = |m: &Asset| m.path.file_stem().unwrap_or_default().to_string_lossy().to_lowercase();
    let same_start: Vec<_> = models.iter().filter(|(_, m)| file.starts_with(&stem(m))).collect();
    let longest = same_start.iter().max_by_key(|(_, m)| stem(m).len()).copied();
    let (k, m) = longest.or(if models.len() == 1 { models.first() } else { None })?;
    // Several models under one key would be told apart by folder only.
    (groups[*k].models.len() == 1).then(|| ((*k).clone(), m.name.clone()))
}

fn same_file(a: &Asset, b: &Asset) -> bool {
    let size = |x: &Asset| std::fs::metadata(&x.path).map(|m| m.len()).ok();
    let hash = |x: &Asset| crate::txn::hash_file(&x.path).ok();
    size(a).is_some() && size(a) == size(b) && hash(a).is_some() && hash(a) == hash(b)
}

type Matched = (Asset, Vec<Asset>, Option<String>);

/// Same type and number several times (folders of different packs, renamed copies):
/// textures go to the model in the nearest folder, then to the one with the same copy marker.
fn split(g: Group, warnings: &mut Vec<String>) -> Vec<Matched> {
    let mut out: Vec<Matched> = g.models.into_iter().map(|m| (m, Vec::new(), None)).collect();
    let mark = |a: &Asset| (a.copy.clone(), a.name.suffix.clone());
    for t in g.others {
        let score = |m: &Asset| (near(&m.dirs, &t.dirs), mark(m) == mark(&t));
        let best = out.iter().map(|m| score(&m.0)).max().unwrap();
        let hits: Vec<usize> = (0..out.len()).filter(|&i| score(&out[i].0) == best).collect();
        let first = hits[0];
        if hits.iter().any(|&i| !same_file(&out[i].0, &out[first].0)) {
            for &i in &hits {
                out[i].2 = Some("Textur nicht eindeutig: mehrere gleiche Modelle in einem Ordner".into());
            }
        }
        out[first].1.push(t);
    }
    // The same model once more, without anything new, is not another item.
    let mut kept: Vec<Matched> = Vec::new();
    out.sort_by_key(|m| m.1.is_empty());
    for m in out {
        let known = kept.iter().any(|k| {
            same_file(&k.0, &m.0) && m.1.iter().all(|t| k.1.iter().any(|x| same_file(x, t)))
        });
        if known {
            warnings.push(format!("{}: doppelt vorhanden, nur einmal übernommen", m.0.path.display()));
        } else {
            kept.push(m);
        }
    }
    kept
}

/// Give textures without a model to a model without textures, if only one fits.
fn adopt(done: &mut [Matched], orphans: &mut Vec<Vec<Asset>>) {
    let agree = |a: &ClothingName, b: &ClothingName| {
        a.slot == b.slot
            && (a.gender.is_none() || b.gender.is_none() || a.gender == b.gender)
            && (a.collection.is_none() || b.collection.is_none() || a.collection == b.collection)
    };
    // Two readable names with different numbers are two different items.
    let fits = |m: &Matched, o: &[Asset]| {
        m.1.is_empty() && !(m.0.named && o[0].named) && agree(&m.0.name, &o[0].name)
    };
    for by_number in [true, false] {
        let mut left = Vec::new();
        let all = std::mem::take(orphans);
        let kinds: Vec<_> = all.iter().map(|o| (o[0].dirs.clone(), o[0].name.clone())).collect();
        for (i, o) in all.into_iter().enumerate() {
            let hits: Vec<usize> = (0..done.len())
                .filter(|&d| fits(&done[d], &o))
                .filter(|&d| {
                    let m = &done[d].0;
                    if by_number {
                        by_content(&m.path).is_some_and(|n| n.slot == o[0].name.slot && n.drawable == o[0].name.drawable)
                    } else {
                        m.dirs == o[0].dirs
                            && kinds.iter().enumerate().all(|(j, k)| j == i || k.0 != m.dirs || !agree(&k.1, &m.name))
                    }
                })
                .collect();
            match hits[..] {
                [d] => done[d].1 = o,
                _ => left.push(o),
            }
        }
        *orphans = left;
    }
}

/// Common name for all files of an item, free texture letters, final gender.
fn finish(
    model: Option<Asset>,
    others: Vec<Asset>,
    mut problem: Option<String>,
    meta: Option<(u8, bool)>,
    chosen: &BTreeMap<String, Gender>,
    warnings: &mut Vec<String>,
) -> Item {
    let base = model.as_ref().or(others.first()).map(|a| a.name.clone()).expect("item without files");
    let gender = chosen
        .get(&model.as_ref().or(others.first()).unwrap().path.display().to_string())
        .copied()
        .or(base.gender)
        .or_else(|| unanimous(others.iter().filter_map(|a| a.name.gender)));
    let (mut textures, physics): (Vec<Asset>, Vec<Asset>) =
        others.into_iter().partition(|a| a.name.ext == AssetExt::Ytd);
    // Readable names keep their letter; the rest fills the gaps in file name order.
    textures.sort_by_key(|t| !t.named);
    let mut kept: Vec<Asset> = Vec::new();
    for mut t in textures {
        let AssetRole::Texture { letter, race } = t.name.role.clone() else {
            continue;
        };
        let used = |l: char| kept.iter().any(|k| k.name.texture_letter() == Some(l));
        if (!t.named || used(letter)) && kept.iter().any(|k| same_file(k, &t)) {
            warnings.push(format!("{}: Textur doppelt vorhanden, nur einmal übernommen", t.path.display()));
            continue;
        }
        if used(letter) {
            if t.named && kept.iter().all(|k| k.named) && t.copy.is_empty() {
                problem.get_or_insert(format!("Textur {letter} doppelt (verschiedene Rassen-Varianten)"));
            } else if let Some(l) = ('a'..='z').find(|l| !used(*l)) {
                t.name.role = AssetRole::Texture { letter: l, race };
            } else {
                problem.get_or_insert("mehr als 26 Texturen".into());
            }
        }
        kept.push(t);
    }
    let files = model.into_iter().chain(kept).chain(physics).map(|a| {
        let suffix = a.name.suffix.filter(|_| a.named && a.copy.is_empty());
        let name = ClothingName {
            role: a.name.role,
            ext: a.name.ext,
            suffix,
            gender,
            canonical: false,
            ..base.clone()
        };
        (a.path, name)
    });
    Item { gender, files: files.collect(), problem, meta }
}
