//! File system helpers. All writes of application-owned files go through
//! [`write_atomic`]: write to a temporary sibling, flush to disk, then rename.

use crate::error::{CoreError, Result};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

/// Folder for temporary files of `path`: same volume, but outside `stream`,
/// because FXServer serves everything it finds in there at startup.
pub fn staging_dir(path: &Path) -> Option<&Path> {
    path.ancestors()
        .skip(1)
        .find(|d| d.file_name().is_some_and(|n| n.eq_ignore_ascii_case("stream")))
        .unwrap_or(path)
        .parent()
}

/// Put `tmp` in the place of `path`. The old content is never written to, so
/// hardlinks to it (FXServer cache) stay valid. Fails instead of copying.
pub fn replace(tmp: &Path, path: &Path) -> Result<()> {
    let mut tries = 0;
    loop {
        // On Windows std::fs::rename uses MoveFileExW(MOVEFILE_REPLACE_EXISTING).
        match fs::rename(tmp, path) {
            // Someone may be reading the file right now (access denied, sharing violation).
            // Over SMB an open file can never be replaced, so wait up to 5 seconds.
            Err(e) if tries < 50 && matches!(e.raw_os_error(), Some(5 | 32)) && cfg!(windows) => {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            r => return r.map_err(|e| CoreError::io(path, e)),
        }
    }
}

pub fn write_atomic(path: &Path, data: &[u8]) -> Result<()> {
    let parents = path.parent().zip(staging_dir(path));
    let (parent, dir) =
        parents.ok_or_else(|| CoreError::Invalid(format!("no parent: {}", path.display())))?;
    fs::create_dir_all(parent).map_err(|e| CoreError::io(parent, e))?;
    let tmp = dir.join(format!(
        ".{}.{}.tmp",
        path.file_name().and_then(|n| n.to_str()).unwrap_or("file"),
        uuid::Uuid::new_v4().simple()
    ));
    let res = (|| -> std::io::Result<()> {
        let mut f = fs::File::create_new(&tmp)?;
        f.write_all(data)?;
        f.sync_all()
    })();
    let res = res.map_err(|e| CoreError::io(path, e)).and_then(|_| replace(&tmp, path));
    if res.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    res
}

pub fn write_json_atomic<T: serde::Serialize>(path: &Path, value: &T) -> Result<()> {
    write_atomic(path, &serde_json::to_vec_pretty(value)?)
}

pub fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T> {
    let data = fs::read(path).map_err(|e| CoreError::io(path, e))?;
    Ok(serde_json::from_slice(&data)?)
}

/// Read a whole file, refusing files larger than `limit` bytes.
pub fn read_limited(path: &Path, limit: u64) -> std::io::Result<Vec<u8>> {
    let f = fs::File::open(path)?;
    let len = f.metadata()?.len();
    if len > limit {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("file larger than {limit} bytes"),
        ));
    }
    let mut buf = Vec::with_capacity(len as usize);
    f.take(limit + 1).read_to_end(&mut buf)?;
    Ok(buf)
}

/// Turn a user supplied name into a safe Windows folder name.
pub fn sanitize_file_name(name: &str) -> String {
    const BAD: &[char] = &['<', '>', ':', '"', '/', '\\', '|', '?', '*'];
    let mut s: String = name
        .chars()
        .map(|c| {
            if BAD.contains(&c) || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    s = s.trim().trim_end_matches('.').to_string();
    const RESERVED: &[&str] = &[
        "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "LPT1", "LPT2", "LPT3",
    ];
    if s.is_empty() || RESERVED.contains(&s.to_ascii_uppercase().as_str()) {
        s.insert(0, '_');
    }
    s.chars().take(120).collect()
}

/// Return `base`, or `base (2)`, `base (3)`, ... whichever does not exist yet.
pub fn unique_dir(parent: &Path, base: &str) -> PathBuf {
    let first = parent.join(base);
    if !first.exists() {
        return first;
    }
    (2..10_000)
        .map(|i| parent.join(format!("{base} ({i})")))
        .find(|p| !p.exists())
        .unwrap_or(first)
}

/// Save a `data:image/...;base64` URL as a new file. Never replaces an existing one.
pub fn write_new_image(dir: &Path, name: &str, data_url: &str) -> Result<PathBuf> {
    use base64::Engine as _;
    let bad = || CoreError::Invalid("Ungültiges Bild.".into());
    let (kind, data) = data_url.split_once(";base64,").ok_or_else(bad)?;
    if !dir.is_absolute() || !dir.is_dir() || data.len() > 256 * 1024 * 1024 {
        return Err(bad());
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data)
        .map_err(|_| bad())?;
    let ext = match kind {
        "data:image/png" if bytes.starts_with(b"\x89PNG\r\n\x1a\n") => "png",
        "data:image/jpeg" if bytes.starts_with(b"\xff\xd8\xff") => "jpg",
        "data:image/webp" if bytes.starts_with(b"RIFF") => "webp",
        _ => return Err(bad()),
    };
    let base = sanitize_file_name(name);
    for i in 1..10_000 {
        let suffix = if i == 1 { String::new() } else { format!(" ({i})") };
        let path = dir.join(format!("{base}{suffix}.{ext}"));
        match fs::File::create_new(&path) {
            Ok(mut f) => {
                if let Err(e) = f.write_all(&bytes) {
                    drop(f);
                    let _ = fs::remove_file(&path);
                    return Err(CoreError::io(&path, e));
                }
                return Ok(path);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(CoreError::io(&path, e)),
        }
    }
    Err(bad())
}

/// macOS writes the metadata of `x.ytd` as `._x.ytd` next to it on SMB, exFAT
/// and FAT drives. These companions share the extension but are never resources.
pub fn is_apple_double(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|n| n.as_encoded_bytes().starts_with(b"._"))
}

pub fn dir_size(path: &Path) -> u64 {
    walkdir::WalkDir::new(path)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file())
        .filter_map(|e| e.metadata().ok())
        .map(|m| m.len())
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atomic_write_replaces() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("a.json");
        write_atomic(&p, b"one").unwrap();
        write_atomic(&p, b"two").unwrap();
        assert_eq!(fs::read(&p).unwrap(), b"two");
        assert_eq!(fs::read_dir(d.path()).unwrap().count(), 1);
    }

    #[test]
    fn images_never_replace_files() {
        use base64::Engine as _;
        let tmp = tempfile::tempdir().unwrap();
        let data = base64::engine::general_purpose::STANDARD.encode(b"\x89PNG\r\n\x1a\nx");
        let png = format!("data:image/png;base64,{data}");
        let first = write_new_image(tmp.path(), "a/b", &png).unwrap();
        let second = write_new_image(tmp.path(), "a/b", &png).unwrap();
        assert_eq!(first, tmp.path().join("a_b.png"));
        assert_eq!(second, tmp.path().join("a_b (2).png"));
        assert!(write_new_image(tmp.path(), "x", &png.replace("png", "jpeg")).is_err());
    }

    #[test]
    fn apple_double() {
        assert!(is_apple_double(Path::new("a/stream/._jbib_000_u.ydd")));
        assert!(!is_apple_double(Path::new("a/._stream/jbib_000_u.ydd")));
        assert!(!is_apple_double(Path::new("a/jbib_000_u.ydd")));
    }

    #[test]
    fn sanitize() {
        assert_eq!(sanitize_file_name("a/b:c?"), "a_b_c_");
        assert_eq!(sanitize_file_name("  con "), "_con");
        assert_eq!(sanitize_file_name("x..."), "x");
    }
}
