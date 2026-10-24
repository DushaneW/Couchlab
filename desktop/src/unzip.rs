//! Minimal ZIP reader for the one archive Couchlab downloads (Google's
//! platform-tools). Supports stored and deflated entries, checks every CRC,
//! and refuses any entry that would land outside the target directory.

use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

const EOCD_SIG: u32 = 0x0605_4b50;
const CENTRAL_SIG: u32 = 0x0201_4b50;
const LOCAL_SIG: u32 = 0x0403_4b50;
/// Upper bound for one extracted file; adb itself is a few MB.
const MAX_ENTRY: usize = 256 * 1024 * 1024;

fn bad(msg: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg.into())
}

fn u16_at(b: &[u8], at: usize) -> io::Result<u16> {
    b.get(at..at + 2).map(|s| u16::from_le_bytes([s[0], s[1]])).ok_or_else(|| bad("truncated zip"))
}

fn u32_at(b: &[u8], at: usize) -> io::Result<u32> {
    b.get(at..at + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]])).ok_or_else(|| bad("truncated zip"))
}

pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub name: String,
    method: u16,
    crc: u32,
    compressed: usize,
    size: usize,
    local_offset: usize,
    /// Unix mode bits, when the archive was made on a Unix system.
    pub mode: Option<u32>,
}

impl Entry {
    pub fn is_dir(&self) -> bool {
        self.name.ends_with('/')
    }
}

/// Relative path of an entry, or an error if it is absolute, contains `..`,
/// or uses a Windows drive or backslash (which would mean something
/// different on each platform).
pub fn safe_relative(name: &str) -> io::Result<PathBuf> {
    if name.is_empty() || name.contains('\\') || name.contains(':') || name.starts_with('/') {
        return Err(bad(format!("refusing zip entry {name:?}")));
    }
    let p = PathBuf::from(name);
    if p.components().any(|c| !matches!(c, Component::Normal(_))) {
        return Err(bad(format!("refusing zip entry {name:?}")));
    }
    Ok(p)
}

pub fn entries(zip: &[u8]) -> io::Result<Vec<Entry>> {
    // The end-of-central-directory record sits in the last 22 + 65535 bytes.
    let floor = zip.len().saturating_sub(22 + 65_535);
    let eocd = (floor..zip.len().saturating_sub(21))
        .rev()
        .find(|&i| u32_at(zip, i).is_ok_and(|s| s == EOCD_SIG))
        .ok_or_else(|| bad("not a zip file"))?;
    let count = u16_at(zip, eocd + 10)? as usize;
    let mut at = u32_at(zip, eocd + 16)? as usize;
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        if u32_at(zip, at)? != CENTRAL_SIG {
            return Err(bad("corrupt zip central directory"));
        }
        let made_by = u16_at(zip, at + 4)?;
        let flags = u16_at(zip, at + 8)?;
        let method = u16_at(zip, at + 10)?;
        let crc = u32_at(zip, at + 16)?;
        let compressed = u32_at(zip, at + 20)?;
        let size = u32_at(zip, at + 24)?;
        let name_len = u16_at(zip, at + 28)? as usize;
        let extra_len = u16_at(zip, at + 30)? as usize;
        let comment_len = u16_at(zip, at + 32)? as usize;
        let external = u32_at(zip, at + 38)?;
        let local = u32_at(zip, at + 42)?;
        if flags & 1 != 0 {
            return Err(bad("encrypted zip entries are not supported"));
        }
        if compressed == u32::MAX || size == u32::MAX || local == u32::MAX {
            return Err(bad("zip64 archives are not supported"));
        }
        let name = zip.get(at + 46..at + 46 + name_len).ok_or_else(|| bad("truncated zip"))?;
        let name = String::from_utf8(name.to_vec()).map_err(|_| bad("zip entry name is not UTF-8"))?;
        // Host 3 is Unix; its mode is in the upper 16 bits.
        let mode = (made_by >> 8 == 3).then_some(external >> 16).filter(|m| *m != 0);
        out.push(Entry {
            name,
            method,
            crc,
            compressed: compressed as usize,
            size: size as usize,
            local_offset: local as usize,
            mode,
        });
        at += 46 + name_len + extra_len + comment_len;
    }
    Ok(out)
}

pub fn read(zip: &[u8], e: &Entry) -> io::Result<Vec<u8>> {
    if e.size > MAX_ENTRY {
        return Err(bad(format!("{} is too large", e.name)));
    }
    let at = e.local_offset;
    if u32_at(zip, at)? != LOCAL_SIG {
        return Err(bad("corrupt zip local header"));
    }
    let start = at + 30 + u16_at(zip, at + 26)? as usize + u16_at(zip, at + 28)? as usize;
    let raw = zip.get(start..start + e.compressed).ok_or_else(|| bad("truncated zip"))?;
    let data = match e.method {
        0 => raw.to_vec(),
        8 => miniz_oxide::inflate::decompress_to_vec_with_limit(raw, e.size)
            .map_err(|err| bad(format!("{}: {err:?}", e.name)))?,
        m => return Err(bad(format!("{}: unsupported compression method {m}", e.name))),
    };
    if data.len() != e.size || crc32(&data) != e.crc {
        return Err(bad(format!("{}: checksum mismatch", e.name)));
    }
    Ok(data)
}

/// Extract the entries whose names start with `prefix` into `dest`.
/// Returns the number of files written.
pub fn extract(zip: &[u8], prefix: &str, dest: &Path) -> io::Result<usize> {
    let mut n = 0;
    for e in entries(zip)? {
        if !e.name.starts_with(prefix) {
            continue;
        }
        let rel = safe_relative(&e.name)?;
        let target = dest.join(&rel);
        if e.is_dir() {
            fs::create_dir_all(&target)?;
            continue;
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&target, read(zip, &e)?)?;
        #[cfg(unix)]
        if let Some(mode) = e.mode {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&target, fs::Permissions::from_mode(mode & 0o755))?;
        }
        n += 1;
    }
    Ok(n)
}

/// Builds a ZIP in memory. Used by tests and by the simulated Google
/// repository the integration tests serve; not used for real downloads.
pub fn build(files: &[(&str, &[u8], bool)]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data, deflate) in files {
        let (method, body) =
            if *deflate { (8u16, miniz_oxide::deflate::compress_to_vec(data, 6)) } else { (0u16, data.to_vec()) };
        let offset = out.len() as u32;
        let crc = crc32(data);
        let header = |sig: u32, central: bool| {
            let mut h = Vec::new();
            h.extend_from_slice(&sig.to_le_bytes());
            if central {
                h.extend_from_slice(&(3u16 << 8 | 20).to_le_bytes());
            }
            h.extend_from_slice(&20u16.to_le_bytes());
            h.extend_from_slice(&0u16.to_le_bytes());
            h.extend_from_slice(&method.to_le_bytes());
            h.extend_from_slice(&[0, 0, 0, 0]);
            h.extend_from_slice(&crc.to_le_bytes());
            h.extend_from_slice(&(body.len() as u32).to_le_bytes());
            h.extend_from_slice(&(data.len() as u32).to_le_bytes());
            h.extend_from_slice(&(name.len() as u16).to_le_bytes());
            h.extend_from_slice(&0u16.to_le_bytes());
            if central {
                // Comment length, disk number, internal attributes.
                h.extend_from_slice(&[0, 0, 0, 0, 0, 0]);
                h.extend_from_slice(&(0o100755u32 << 16).to_le_bytes());
                h.extend_from_slice(&offset.to_le_bytes());
            }
            h.extend_from_slice(name.as_bytes());
            h
        };
        out.extend(header(LOCAL_SIG, false));
        out.extend(&body);
        central.extend(header(CENTRAL_SIG, true));
    }
    let cd_offset = out.len() as u32;
    out.extend(&central);
    out.extend_from_slice(&EOCD_SIG.to_le_bytes());
    out.extend_from_slice(&[0, 0, 0, 0]);
    out.extend_from_slice(&(files.len() as u16).to_le_bytes());
    out.extend_from_slice(&(files.len() as u16).to_le_bytes());
    out.extend_from_slice(&(central.len() as u32).to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc_matches_known_value() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn round_trip_stored_and_deflated() {
        let big = vec![b'a'; 10_000];
        let zip = build(&[("platform-tools/adb", b"binary", false), ("platform-tools/NOTICE.txt", &big, true)]);
        let es = entries(&zip).unwrap();
        assert_eq!(es.len(), 2);
        assert_eq!(es[0].mode, Some(0o100755));
        assert_eq!(read(&zip, &es[1]).unwrap(), big);
        let dir = std::env::temp_dir().join(format!("couchlab-unzip-{}", crate::store::new_id("t")));
        assert_eq!(extract(&zip, "platform-tools/", &dir).unwrap(), 2);
        assert_eq!(fs::read(dir.join("platform-tools/adb")).unwrap(), b"binary");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn corrupt_data_is_detected() {
        let mut zip = build(&[("x/a", b"hello", false)]);
        let pos = zip.windows(5).position(|w| w == b"hello").unwrap();
        zip[pos] = b'j';
        let e = &entries(&zip).unwrap()[0];
        assert!(read(&zip, e).unwrap_err().to_string().contains("checksum"));
        assert!(entries(b"not a zip").is_err());
    }

    #[test]
    fn path_traversal_is_refused() {
        for name in ["../evil", "x/../../evil", "/abs", "C:/x", "a\\..\\b", ""] {
            assert!(safe_relative(name).is_err(), "{name}");
        }
        assert!(safe_relative("platform-tools/adb").is_ok());
        let zip = build(&[("platform-tools/../../evil", b"x", false)]);
        let dir = std::env::temp_dir().join(format!("couchlab-unzip-{}", crate::store::new_id("t")));
        assert!(extract(&zip, "platform-tools/", &dir).is_err());
        assert!(!dir.join("../evil").exists());
    }
}
