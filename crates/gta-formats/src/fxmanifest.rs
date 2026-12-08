//! Tolerant reader for FiveM `fxmanifest.lua` and legacy `__resource.lua`.
//!
//! This is not a Lua interpreter. It tokenises the file (strings, identifiers,
//! braces, comments) and extracts the well-known declarative directives that
//! clothing resources use. Dynamic Lua code is ignored.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct FxManifest {
    pub legacy: bool,
    pub fx_version: Option<String>,
    pub games: Vec<String>,
    pub files: Vec<String>,
    pub data_files: Vec<DataFile>,
    pub dependencies: Vec<String>,
    pub name: Option<String>,
    pub author: Option<String>,
    pub version: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DataFile {
    pub kind: String,
    pub path: String,
}

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Ident(String),
    Str(String),
    Open,
    Close,
    Other,
}

fn tokenize(src: &str) -> Vec<Tok> {
    let b = src.as_bytes();
    let mut i = 0;
    let mut out = Vec::new();
    // Long bracket `[[...]]` / `[==[...]==]` starting at `at`; returns (content_end, after)
    let long_bracket = |at: usize| -> Option<(usize, usize, usize)> {
        if b.get(at) != Some(&b'[') {
            return None;
        }
        let mut j = at + 1;
        let mut level = 0;
        while b.get(j) == Some(&b'=') {
            level += 1;
            j += 1;
        }
        if b.get(j) != Some(&b'[') {
            return None;
        }
        let start = j + 1;
        let close = format!("]{}]", "=".repeat(level));
        let end = src[start..]
            .find(&close)
            .map(|p| start + p)
            .unwrap_or(b.len());
        Some((start, end, (end + close.len()).min(b.len())))
    };
    while i < b.len() {
        let c = b[i];
        if c.is_ascii_whitespace() {
            i += 1;
        } else if c == b'-' && b.get(i + 1) == Some(&b'-') {
            if let Some((_, _, after)) = long_bracket(i + 2) {
                i = after;
            } else {
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
            }
        } else if c == b'"' || c == b'\'' {
            let mut s = Vec::new();
            i += 1;
            while i < b.len() && b[i] != c && b[i] != b'\n' {
                if b[i] == b'\\' && i + 1 < b.len() {
                    i += 1;
                }
                s.push(b[i]);
                i += 1;
            }
            i += 1;
            out.push(Tok::Str(String::from_utf8_lossy(&s).into_owned()));
        } else if let Some((s, e, after)) = long_bracket(i) {
            out.push(Tok::Str(src[s..e].to_string()));
            i = after;
        } else if c.is_ascii_alphabetic() || c == b'_' {
            let st = i;
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                i += 1;
            }
            out.push(Tok::Ident(src[st..i].to_string()));
        } else if c == b'{' {
            out.push(Tok::Open);
            i += 1;
        } else if c == b'}' {
            out.push(Tok::Close);
            i += 1;
        } else {
            if c != b'(' && c != b')' && c != b',' && c != b';' {
                out.push(Tok::Other);
            }
            i += 1;
        }
    }
    out
}

/// Read a string or `{ 'a', 'b' }` list at `pos`. Returns values and next position.
fn read_values(toks: &[Tok], pos: usize) -> (Vec<String>, usize) {
    match toks.get(pos) {
        Some(Tok::Str(s)) => (vec![s.clone()], pos + 1),
        Some(Tok::Open) => {
            let mut v = Vec::new();
            let mut p = pos + 1;
            while let Some(t) = toks.get(p) {
                match t {
                    Tok::Str(s) => v.push(s.clone()),
                    Tok::Close => {
                        p += 1;
                        break;
                    }
                    _ => {}
                }
                p += 1;
            }
            (v, p)
        }
        _ => (Vec::new(), pos),
    }
}

pub fn parse(src: &str, legacy: bool) -> FxManifest {
    let toks = tokenize(src);
    let mut m = FxManifest {
        legacy,
        ..Default::default()
    };
    let mut i = 0;
    while i < toks.len() {
        let Tok::Ident(id) = &toks[i] else {
            i += 1;
            continue;
        };
        let (vals, next) = read_values(&toks, i + 1);
        let first = vals.first().cloned();
        match id.as_str() {
            "fx_version" => m.fx_version = first,
            "game" | "games" => m.games.extend(vals),
            "file" | "files" => m.files.extend(vals),
            "dependency" | "dependencies" => m.dependencies.extend(vals),
            "name" => m.name = first,
            "author" => m.author = first,
            "version" => m.version = first,
            "data_file" => {
                if let Some(kind) = first {
                    let (p, after) = read_values(&toks, next);
                    if let Some(path) = p.into_iter().next() {
                        m.data_files.push(DataFile { kind, path });
                    }
                    i = after;
                    continue;
                }
            }
            _ => {}
        }
        i = next.max(i + 1);
    }
    m
}

/// Very small glob matcher for manifest `files` patterns (`*` and `**`).
pub fn glob_match(pattern: &str, path: &str) -> bool {
    let p = pattern.replace('\\', "/").to_ascii_lowercase();
    let s = path.replace('\\', "/").to_ascii_lowercase();
    fn rec(p: &[u8], s: &[u8]) -> bool {
        match p.first() {
            None => s.is_empty(),
            Some(b'*') => {
                let double = p.get(1) == Some(&b'*');
                let rest = if double { &p[2..] } else { &p[1..] };
                (0..=s.len()).any(|k| (double || !s[..k].contains(&b'/')) && rec(rest, &s[k..]))
            }
            Some(&c) => s.first() == Some(&c) && rec(&p[1..], &s[1..]),
        }
    }
    rec(p.as_bytes(), s.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"
-- comment line
fx_version 'cerulean'
game "gta5"
author 'Someone'
--[[ block
comment data_file 'X' 'y' ]]
files {
    'mp_m_freemode_01_mycoll.meta',
    "stream/**/*.ymt",
}
data_file 'SHOP_PED_APPAREL_META_FILE' 'mp_m_freemode_01_mycoll.meta'
data_file('DLC_ITYP_REQUEST')('stream/props.ytyp')
dependencies { 'base', [[other]] }
"#;

    #[test]
    fn parses_common_directives() {
        let m = parse(SAMPLE, false);
        assert_eq!(m.fx_version.as_deref(), Some("cerulean"));
        assert_eq!(m.games, vec!["gta5"]);
        assert_eq!(m.author.as_deref(), Some("Someone"));
        assert_eq!(m.files.len(), 2);
        assert_eq!(m.data_files.len(), 2);
        assert_eq!(m.data_files[0].kind, "SHOP_PED_APPAREL_META_FILE");
        assert_eq!(m.data_files[0].path, "mp_m_freemode_01_mycoll.meta");
        assert_eq!(m.data_files[1].path, "stream/props.ytyp");
        assert_eq!(m.dependencies, vec!["base", "other"]);
    }

    #[test]
    fn globbing() {
        assert!(glob_match("stream/**/*.ymt", "stream/a/b/x.ymt"));
        assert!(glob_match("*.meta", "x.meta"));
        assert!(!glob_match("*.meta", "dir/x.meta"));
        assert!(glob_match("Stream\\X.YMT", "stream/x.ymt"));
    }

    #[test]
    fn garbage_does_not_panic() {
        let _ = parse("data_file data_file { { '", false);
        let _ = parse("--[==[ unterminated", true);
        let _ = parse("\"unterminated\n files", false);
    }
}
