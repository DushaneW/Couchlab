//! "Get adb" against a local stand-in for Google's SDK repository, served
//! through the same OS curl the real download uses (`file://` URLs).
//! The manifest mimics the structure of Google's repository2-3.xml; the
//! archive is built here and contains no real adb.

use couchlab::platform_tools::{self, host_os};
use std::path::{Path, PathBuf};

struct Repo {
    dir: PathBuf,
    url: String,
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn file_url(dir: &Path) -> String {
    let p = dir.display().to_string().replace('\\', "/");
    if p.starts_with('/') { format!("file://{p}/") } else { format!("file:///{p}/") }
}

fn repo(name: &str, zip: &[u8], declared_sha1: Option<&str>) -> Repo {
    let dir = std::env::temp_dir().join(format!("couchlab-repo-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let archive = "platform-tools_r99.0.0-test.zip";
    std::fs::write(dir.join(archive), zip).unwrap();
    let sha1 = declared_sha1.map(str::to_string).unwrap_or_else(|| platform_tools::sha1_hex(zip));
    let license = "Test licence text for the simulated repository. ".repeat(10);
    let xml = format!(
        r#"<?xml version='1.0' encoding='utf-8'?>
<sdk:sdk-repository xmlns:sdk="http://schemas.android.com/sdk/android/repo/repository2/03">
  <license id="android-sdk-license" type="text">{license}</license>
  <remotePackage path="platform-tools">
    <revision><major>99</major><minor>0</minor><micro>0</micro></revision>
    <uses-license ref="android-sdk-license"/>
    <archives>
      <archive>
        <complete><size>{size}</size><checksum type="sha1">{sha1}</checksum><url>{archive}</url></complete>
        <host-os>{os}</host-os>
      </archive>
    </archives>
  </remotePackage>
</sdk:sdk-repository>
"#,
        size = zip.len(),
        os = host_os()
    );
    std::fs::write(dir.join(platform_tools::MANIFEST), xml).unwrap();
    Repo { url: file_url(&dir), dir }
}

fn data_dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("couchlab-getadb-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn adb_name() -> &'static str {
    if cfg!(windows) { "platform-tools/adb.exe" } else { "platform-tools/adb" }
}

#[test]
fn downloads_verifies_and_unpacks_after_licence_acceptance() {
    let zip = couchlab::unzip::build(&[
        (adb_name(), b"fake adb binary", true),
        ("platform-tools/NOTICE.txt", b"notice", false),
        ("unrelated/file", b"x", false),
    ]);
    let repo = repo("ok", &zip, None);
    let data = data_dir("ok");

    let offer = platform_tools::fetch_offer_from(&repo.url, &data).unwrap();
    assert_eq!(offer.revision, "99.0.0");
    assert_eq!(offer.size, zip.len() as u64);
    assert!(offer.license_text.starts_with("Test licence text"));

    let err = platform_tools::install_from(&repo.url, &data, "0000").unwrap_err().to_string();
    assert!(err.contains("licence changed"), "{err}");
    assert!(!data.join("platform-tools").exists(), "nothing is downloaded without acceptance");

    let (_, adb) = platform_tools::install_from(&repo.url, &data, &offer.license_sha1).unwrap();
    assert_eq!(adb, platform_tools::adb_path(&data));
    assert_eq!(std::fs::read(&adb).unwrap(), b"fake adb binary");
    assert!(data.join("platform-tools/NOTICE.txt").is_file());
    assert!(!data.join("unrelated").exists(), "only platform-tools/ is unpacked");
    assert!(std::fs::read_dir(data.join("tmp")).unwrap().next().is_none(), "temporary files are removed");

    // Installing again replaces the previous copy.
    platform_tools::install_from(&repo.url, &data, &offer.license_sha1).unwrap();
    assert!(adb.is_file());
    let _ = std::fs::remove_dir_all(data);
}

#[test]
fn a_tampered_archive_is_never_unpacked() {
    let zip = couchlab::unzip::build(&[(adb_name(), b"fake adb", false)]);
    let repo = repo("tampered", &zip, Some("1111111111111111111111111111111111111111"));
    let data = data_dir("tampered");
    let offer = platform_tools::fetch_offer_from(&repo.url, &data).unwrap();
    let err = platform_tools::install_from(&repo.url, &data, &offer.license_sha1).unwrap_err().to_string();
    assert!(err.contains("checksum"), "{err}");
    assert!(!data.join("platform-tools").exists());
    let _ = std::fs::remove_dir_all(data);
}

#[test]
fn an_archive_escaping_its_folder_is_refused() {
    let zip =
        couchlab::unzip::build(&[(adb_name(), b"fake adb", false), ("platform-tools/../../escaped", b"x", false)]);
    let repo = repo("slip", &zip, None);
    let data = data_dir("slip");
    let offer = platform_tools::fetch_offer_from(&repo.url, &data).unwrap();
    assert!(platform_tools::install_from(&repo.url, &data, &offer.license_sha1).is_err());
    assert!(!data.join("platform-tools").exists());
    assert!(!data.parent().unwrap().join("escaped").exists());
    let _ = std::fs::remove_dir_all(data);
}

#[test]
fn an_archive_without_adb_is_refused() {
    let zip = couchlab::unzip::build(&[("platform-tools/fastboot", b"x", false)]);
    let repo = repo("noadb", &zip, None);
    let data = data_dir("noadb");
    let offer = platform_tools::fetch_offer_from(&repo.url, &data).unwrap();
    let err = platform_tools::install_from(&repo.url, &data, &offer.license_sha1).unwrap_err().to_string();
    assert!(err.contains("does not contain adb"), "{err}");
    assert!(!data.join("platform-tools").exists());
    let _ = std::fs::remove_dir_all(data);
}
