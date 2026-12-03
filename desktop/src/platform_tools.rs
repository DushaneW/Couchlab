//! "Get adb": downloads Google's Android SDK Platform-Tools after the user
//! has seen and accepted Google's licence.
//!
//! Couchlab may not ship adb itself, so this is the only network access the
//! desktop app makes besides talking to the TV. Everything comes from Google's
//! own SDK repository (`dl.google.com`): the manifest names the archive, its
//! size, its SHA-1 and the licence that applies to it. The archive is checked
//! against both before anything is unpacked, and unpacked only below
//! Couchlab's data folder.
//!
//! Downloads use the operating system's `curl` (built into Windows 10 1803+
//! and macOS, standard on Linux), so Couchlab carries no TLS code of its own.

use crate::adb::{self, AdbError};
use serde::Serialize;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const REPOSITORY: &str = "https://dl.google.com/android/repository/";
pub const MANIFEST: &str = "repository2-3.xml";
/// Overrides [`REPOSITORY`]; tests point it at a `file://` directory.
pub const REPOSITORY_ENV: &str = "COUCHLAB_SDK_REPOSITORY";
const MAX_MANIFEST: u64 = 16 * 1024 * 1024;
const MAX_ARCHIVE: u64 = 200 * 1024 * 1024;
pub const INSTALL_DIR: &str = "platform-tools";

/// What Google currently offers for this computer.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Offer {
    pub revision: String,
    pub size: u64,
    pub sha1: String,
    /// Archive file name relative to the repository.
    pub archive: String,
    pub source: String,
    pub license_id: String,
    pub license_text: String,
    /// SHA-1 of `license_text`. The UI sends it back on acceptance so a
    /// licence that changed in between is never accepted silently.
    pub license_sha1: String,
}

pub fn host_os() -> &'static str {
    if cfg!(windows) {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macosx"
    } else {
        "linux"
    }
}

fn repository() -> String {
    std::env::var(REPOSITORY_ENV).ok().filter(|s| !s.is_empty()).unwrap_or_else(|| REPOSITORY.to_string())
}

fn invalid(msg: impl Into<String>) -> AdbError {
    AdbError::Unexpected { what: "Google SDK repository".into(), output: msg.into() }
}

/// Text between `<tag ...>` and `</tag>` at or after `from`.
fn element<'a>(xml: &'a str, tag: &str, from: usize) -> Option<(&'a str, usize)> {
    let open = format!("<{tag}");
    let mut at = from;
    loop {
        let start = at + xml.get(at..)?.find(&open)?;
        let after = start + open.len();
        // Must be the whole tag name, not a prefix of a longer one.
        match xml.as_bytes().get(after) {
            Some(b'>') | Some(b' ') | Some(b'\n') | Some(b'\t') | Some(b'\r') | Some(b'/') => {}
            _ => {
                at = after;
                continue;
            }
        }
        let body_start = after + xml.get(after..)?.find('>')? + 1;
        if xml.as_bytes()[body_start - 2] == b'/' {
            return Some(("", body_start));
        }
        let close = format!("</{tag}>");
        let end = body_start + xml.get(body_start..)?.find(&close)?;
        return Some((&xml[body_start..end], end + close.len()));
    }
}

fn attr<'a>(tag_start: &'a str, name: &str) -> Option<&'a str> {
    let key = format!("{name}=\"");
    let s = tag_start.find(&key)? + key.len();
    let e = s + tag_start.get(s..)?.find('"')?;
    tag_start.get(s..e)
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

/// Find the stable `platform-tools` package for `os` in Google's manifest.
pub fn parse_manifest(xml: &str, os: &str, source: &str) -> Result<Offer, AdbError> {
    let start =
        xml.find("<remotePackage path=\"platform-tools\">").ok_or_else(|| invalid("no platform-tools package"))?;
    let (pkg, _) = element(xml, "remotePackage", start).ok_or_else(|| invalid("unterminated package"))?;
    let (rev, _) = element(pkg, "revision", 0).ok_or_else(|| invalid("no revision"))?;
    let revision = {
        let n = |t: &str| element(rev, t, 0).map(|(v, _)| v.trim().to_string()).unwrap_or_else(|| "0".into());
        format!("{}.{}.{}", n("major"), n("minor"), n("micro"))
    };
    let lic_pos = pkg.find("<uses-license").ok_or_else(|| invalid("no licence reference"))?;
    let license_id = attr(&pkg[lic_pos..], "ref").ok_or_else(|| invalid("no licence reference"))?.to_string();

    let mut at = 0;
    let mut found = None;
    while let Some((archive, next)) = element(pkg, "archive", at) {
        at = next;
        let host = element(archive, "host-os", 0).map(|(v, _)| v.trim());
        // An archive without host-os works everywhere; an x86/arm-specific one
        // is skipped unless it matches (arm64 Windows is not handled yet).
        let arch_ok = element(archive, "host-arch", 0).is_none_or(|(a, _)| a.trim() == "x64");
        if (host == Some(os) || host.is_none()) && arch_ok {
            found = Some(archive);
            break;
        }
    }
    let archive = found.ok_or_else(|| invalid(format!("no platform-tools archive for {os}")))?;
    let (complete, _) = element(archive, "complete", 0).ok_or_else(|| invalid("no archive details"))?;
    let size: u64 = element(complete, "size", 0)
        .and_then(|(v, _)| v.trim().parse().ok())
        .ok_or_else(|| invalid("no archive size"))?;
    let sha_pos = complete.find("<checksum").ok_or_else(|| invalid("no checksum"))?;
    if attr(&complete[sha_pos..], "type") != Some("sha1") {
        return Err(invalid("unsupported checksum type"));
    }
    let sha1 = element(complete, "checksum", 0).map(|(v, _)| v.trim().to_ascii_lowercase()).unwrap_or_default();
    let name = element(complete, "url", 0).map(|(v, _)| v.trim().to_string()).unwrap_or_default();
    let name_ok = !name.is_empty()
        && name.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
        && name.ends_with(".zip");
    if !name_ok || sha1.len() != 40 || !sha1.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(invalid("unexpected archive name or checksum"));
    }
    if size == 0 || size > MAX_ARCHIVE {
        return Err(invalid(format!("unexpected archive size {size}")));
    }

    let lic_start = xml
        .find(&format!("<license id=\"{license_id}\""))
        .ok_or_else(|| invalid(format!("licence {license_id} not included")))?;
    let (text, _) = element(xml, "license", lic_start).ok_or_else(|| invalid("unterminated licence"))?;
    let license_text = unescape(text.trim());
    if license_text.len() < 200 {
        return Err(invalid("licence text is missing"));
    }
    Ok(Offer {
        revision,
        size,
        sha1,
        source: format!("{source}{name}"),
        archive: name,
        license_sha1: sha1_hex(license_text.as_bytes()),
        license_id,
        license_text,
    })
}

pub fn sha1_hex(b: &[u8]) -> String {
    sha1_smol::Sha1::from(b).digest().to_string()
}

fn curl() -> PathBuf {
    // Windows ships curl.exe in System32; using the full path avoids picking
    // up whatever else is called curl on PATH.
    if cfg!(windows) {
        if let Some(root) = std::env::var_os("SystemRoot") {
            let p = PathBuf::from(root).join("System32").join("curl.exe");
            if p.is_file() {
                return p;
            }
        }
        return PathBuf::from("curl.exe");
    }
    PathBuf::from("curl")
}

/// Download `url` to `to` with the OS curl: HTTPS only (and `file:` when the
/// repository was overridden for tests), bounded size and time.
fn download(url: &str, to: &Path, max: u64, timeout: Duration) -> Result<(), AdbError> {
    let protos = if url.starts_with("file:") { "=file" } else { "=https" };
    let args: Vec<String> = [
        "--fail",
        "--silent",
        "--show-error",
        "--location",
        "--proto",
        protos,
        "--proto-redir",
        "=https",
        "--max-filesize",
        &max.to_string(),
        "--output",
        &to.display().to_string(),
        url,
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let out = adb::run(&curl(), &args, timeout).map_err(|e| match e {
        AdbError::Spawn(_) => AdbError::NotFound(
            "could not start curl, which Couchlab uses for downloads. Install Platform-Tools manually.".into(),
        ),
        other => other,
    })?;
    if !out.success() {
        return Err(AdbError::Failed {
            args: format!("download {url}"),
            code: out.code,
            stderr: out.stderr.trim().to_string(),
        });
    }
    Ok(())
}

fn tmp_dir(data_dir: &Path) -> io::Result<PathBuf> {
    let d = data_dir.join("tmp");
    fs::create_dir_all(&d)?;
    Ok(d)
}

/// Read Google's manifest and describe what would be downloaded.
pub fn fetch_offer(data_dir: &Path) -> Result<Offer, AdbError> {
    fetch_offer_from(&repository(), data_dir)
}

/// [`fetch_offer`] from another repository location (tests use `file://`).
pub fn fetch_offer_from(base: &str, data_dir: &Path) -> Result<Offer, AdbError> {
    let tmp = tmp_dir(data_dir).map_err(AdbError::Spawn)?.join(crate::store::new_id("manifest"));
    let result = download(&format!("{base}{MANIFEST}"), &tmp, MAX_MANIFEST, Duration::from_secs(60))
        .and_then(|_| fs::read_to_string(&tmp).map_err(AdbError::Spawn));
    let _ = fs::remove_file(&tmp);
    parse_manifest(&result?, host_os(), base)
}

/// Where an installed copy's adb lives.
pub fn adb_path(data_dir: &Path) -> PathBuf {
    data_dir.join(INSTALL_DIR).join(if cfg!(windows) { "adb.exe" } else { "adb" })
}

/// Download, verify and unpack platform-tools into `data_dir/platform-tools`.
/// `accepted_license_sha1` must match the licence of the current offer.
pub fn install(data_dir: &Path, accepted_license_sha1: &str) -> Result<(Offer, PathBuf), AdbError> {
    install_from(&repository(), data_dir, accepted_license_sha1)
}

pub fn install_from(base: &str, data_dir: &Path, accepted_license_sha1: &str) -> Result<(Offer, PathBuf), AdbError> {
    // Re-read the manifest: the archive and checksum come from Google, never from the caller.
    let offer = fetch_offer_from(base, data_dir)?;
    if offer.license_sha1 != accepted_license_sha1 {
        return Err(invalid("the licence changed since it was shown; read and accept it again"));
    }
    let tmp = tmp_dir(data_dir).map_err(AdbError::Spawn)?;
    let zip_path = tmp.join(crate::store::new_id("platform-tools"));
    let result = (|| {
        download(&offer.source, &zip_path, offer.size + 1, Duration::from_secs(600))?;
        let bytes = fs::read(&zip_path).map_err(AdbError::Spawn)?;
        if bytes.len() as u64 != offer.size {
            return Err(invalid(format!("download is {} bytes, expected {}", bytes.len(), offer.size)));
        }
        let got = sha1_hex(&bytes);
        if got != offer.sha1 {
            return Err(invalid(format!("download checksum {got} does not match Google's {}", offer.sha1)));
        }
        // Unpack next to the final location, then swap, so a failure leaves any previous copy intact.
        let staging = data_dir.join(format!("{INSTALL_DIR}.new"));
        let _ = fs::remove_dir_all(&staging);
        crate::unzip::extract(&bytes, "platform-tools/", &staging).map_err(AdbError::Spawn)?;
        if !staging.join(INSTALL_DIR).join(if cfg!(windows) { "adb.exe" } else { "adb" }).is_file() {
            let _ = fs::remove_dir_all(&staging);
            return Err(invalid("the archive does not contain adb"));
        }
        let final_dir = data_dir.join(INSTALL_DIR);
        let old = data_dir.join(format!("{INSTALL_DIR}.old"));
        let _ = fs::remove_dir_all(&old);
        if final_dir.exists() {
            fs::rename(&final_dir, &old).map_err(|e| {
                AdbError::Spawn(io::Error::new(
                    e.kind(),
                    format!("could not replace the old platform-tools (is adb still running?): {e}"),
                ))
            })?;
        }
        fs::rename(staging.join(INSTALL_DIR), &final_dir).map_err(AdbError::Spawn)?;
        let _ = fs::remove_dir_all(&staging);
        let _ = fs::remove_dir_all(&old);
        Ok(())
    })();
    let _ = fs::remove_file(&zip_path);
    result?;
    Ok((offer.clone(), adb_path(data_dir)))
}

#[cfg(test)]
mod tests {
    use super::*;

    pub fn manifest(archive: &str, size: usize, sha1: &str) -> String {
        let license = "Terms and Conditions &amp; more. ".repeat(20);
        format!(
            r#"<?xml version='1.0' encoding='utf-8'?>
<sdk:sdk-repository xmlns:sdk="http://schemas.android.com/sdk/android/repo/repository2/03">
  <license id="android-sdk-license" type="text">{license}</license>
  <license id="android-sdk-preview-license" type="text">preview</license>
  <remotePackage path="platform-tools-preview">
    <revision><major>99</major></revision>
    <uses-license ref="android-sdk-preview-license"/>
    <archives><archive><complete><size>1</size><checksum type="sha1">0000000000000000000000000000000000000000</checksum><url>wrong.zip</url></complete></archive></archives>
  </remotePackage>
  <remotePackage path="platform-tools">
    <type-details/>
    <revision>
      <major>37</major>
      <minor>0</minor>
      <micro>1</micro>
    </revision>
    <display-name>Android SDK Platform-Tools</display-name>
    <uses-license ref="android-sdk-license"/>
    <channelRef ref="channel-0"/>
    <archives>
      <archive>
        <complete><size>9</size><checksum type="sha1">1111111111111111111111111111111111111111</checksum><url>pt-mac.zip</url></complete>
        <host-os>{other}</host-os>
      </archive>
      <archive>
        <complete>
          <size>{size}</size>
          <checksum type="sha1">{sha1}</checksum>
          <url>{archive}</url>
        </complete>
        <host-os>{os}</host-os>
      </archive>
    </archives>
  </remotePackage>
</sdk:sdk-repository>
"#,
            os = host_os(),
            // Decoy for a different host, listed first so the parser has to skip it.
            other = if host_os() == "macosx" { "linux" } else { "macosx" },
        )
    }

    #[test]
    fn parses_the_platform_tools_package_for_this_host() {
        let xml = manifest("platform-tools_r37.0.1-x.zip", 8_044_989, "e03e78b1d80b396f1c3358e31251cb31740e1110");
        let o = parse_manifest(&xml, host_os(), REPOSITORY).unwrap();
        assert_eq!(o.revision, "37.0.1");
        assert_eq!(o.size, 8_044_989);
        assert_eq!(o.archive, "platform-tools_r37.0.1-x.zip");
        assert_eq!(o.source, format!("{REPOSITORY}platform-tools_r37.0.1-x.zip"));
        assert_eq!(o.license_id, "android-sdk-license");
        assert!(o.license_text.starts_with("Terms and Conditions & more."));
        assert_eq!(o.license_sha1, sha1_hex(o.license_text.as_bytes()));
    }

    #[test]
    fn rejects_suspicious_manifests() {
        let sha = "e03e78b1d80b396f1c3358e31251cb31740e1110";
        for (name, size, sha1) in [
            ("../x.zip", 10, sha),
            ("https://evil.example/x.zip", 10, sha),
            ("x.exe", 10, sha),
            ("x.zip", 0, sha),
            ("x.zip", 10, "nothex"),
            ("x.zip", 900_000_000, sha),
        ] {
            assert!(parse_manifest(&manifest(name, size, sha1), host_os(), REPOSITORY).is_err(), "{name} {size}");
        }
        assert!(parse_manifest("<sdk/>", host_os(), REPOSITORY).is_err());
        let no_lic = manifest("x.zip", 10, sha).replace("<license id=\"android-sdk-license\"", "<license id=\"other\"");
        assert!(parse_manifest(&no_lic, host_os(), REPOSITORY).is_err());
    }

    #[test]
    fn element_does_not_match_tag_prefixes() {
        let xml = "<archives><x/></archives><archive><a>1</a></archive>";
        assert_eq!(element(xml, "archive", 0).map(|(v, _)| v), Some("<a>1</a>"));
    }
}
