//! Install, update and repair the Couchlab TV app from the desktop.

use crate::adb::{Adb, AdbError};
use crate::capabilities::{self, CapabilityId};
use crate::ident::PackageName;
use crate::inventory::COUCHLAB_TV_PACKAGE;
use crate::snapshot::{CompanionVersion, Snapshot};
use serde::Serialize;
use std::path::{Path, PathBuf};

/// Version of the TV app built from the same source as this desktop app.
/// `tv/AndroidManifest.xml` must carry the same versionCode (checked by a test).
pub const BUNDLED_VERSION_CODE: u64 = 3;
pub const BUNDLED_VERSION_NAME: &str = "0.3.0";
pub const APK_NAME: &str = "couchlab-tv.apk";

/// Where to find the APK: `COUCHLAB_TV_APK`, the configured path, next to
/// the executable (installer layout), or `dist/` in a source checkout.
pub fn locate_apk(configured: Option<&Path>) -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(p) = std::env::var_os("COUCHLAB_TV_APK") {
        candidates.push(PathBuf::from(p));
    }
    if let Some(p) = configured {
        candidates.push(p.to_path_buf());
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join(APK_NAME));
            candidates.push(dir.join("..").join("share").join("couchlab").join(APK_NAME));
            candidates.push(dir.join(format!("couchlab-tv-{BUNDLED_VERSION_NAME}-debug-signed.apk")));
        }
    }
    candidates.into_iter().find(|p| p.is_file())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    NotInstalled,
    Outdated,
    Current,
    /// Installed version is newer than the one bundled with this desktop app.
    Newer,
    /// The device cannot run the TV app.
    Incompatible,
}

#[derive(Debug, Clone, Serialize)]
pub struct Status {
    pub state: State,
    pub installed: Option<CompanionVersion>,
    pub bundled_version: &'static str,
    pub apk_found: bool,
    pub action: Option<&'static str>,
    pub reason: String,
}

pub fn status(snap: &Snapshot, apk: Option<&Path>) -> Status {
    let caps = capabilities::assess(snap);
    let install_cap = caps.get(CapabilityId::CompanionInstall);
    let installed = snap.companion.clone();
    let (state, action, reason) = if !caps.usable(CapabilityId::CompanionInstall) {
        (State::Incompatible, None, install_cap.reason.clone())
    } else {
        match &installed {
            None => (State::NotInstalled, Some("install"), "The TV app is not installed.".to_string()),
            Some(v) if v.version_code < BUNDLED_VERSION_CODE => (
                State::Outdated,
                Some("update"),
                format!("Version {} is installed; {} is available.", v.version_name, BUNDLED_VERSION_NAME),
            ),
            Some(v) if v.version_code > BUNDLED_VERSION_CODE => (
                State::Newer,
                None,
                format!("A newer version ({}) is installed than this desktop app carries.", v.version_name),
            ),
            Some(_) => (State::Current, Some("repair"), "Up to date. Repair reinstalls the same version.".to_string()),
        }
    };
    Status { state, installed, bundled_version: BUNDLED_VERSION_NAME, apk_found: apk.is_some(), action, reason }
}

#[derive(Debug, Clone, Serialize)]
pub struct InstallOutcome {
    pub installed: Option<CompanionVersion>,
    pub output: String,
}

/// Install or update (keeps the TV app's data). With `uninstall_first`, the
/// existing app and its settings are removed first; only used when the user
/// explicitly chose it after a signature mismatch.
pub fn install(adb: &Adb, apk: &Path, uninstall_first: bool) -> Result<InstallOutcome, AdbError> {
    let pkg = PackageName::parse(COUCHLAB_TV_PACKAGE).expect("static package name");
    let mut output = String::new();
    if uninstall_first {
        match adb.uninstall(&pkg) {
            Ok(t) => output.push_str(&t),
            // Not installed is fine; anything else stops here.
            Err(e)
                if e.to_string().contains("DELETE_FAILED_INTERNAL_ERROR")
                    || e.to_string().contains("Unknown package") => {}
            Err(e) => return Err(e),
        }
        output.push('\n');
    }
    output.push_str(&adb.install(apk)?);
    // Read back what is actually installed now.
    let snap = Snapshot::read(adb)?;
    Ok(InstallOutcome { installed: snap.companion, output })
}

pub const WALLPAPER_DIR: &str = "/sdcard/Android/data/app.couchlab.tv/files/wallpapers";
pub const WALLPAPER_PROVIDER: &str = "content://app.couchlab.tv.wallpapers";
/// Android 10 added `content write`; from Android 11 the shell may not write into
/// another app's `Android/data` folder, so newer TVs go through the TV app's provider.
const CONTENT_WRITE_SDK: u32 = 29;

/// Send an image to the TV app. `stem` must be `[A-Za-z0-9_-]{1,40}` and
/// `ext` one of png/jpg/webp (the server checks the content first).
/// Returns where it went, for the message to the user.
pub fn send_wallpaper(adb: &Adb, sdk: Option<u32>, local: &Path, stem: &str, ext: &str) -> Result<String, AdbError> {
    let name_ok = !stem.is_empty()
        && stem.len() <= 40
        && stem.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        && matches!(ext, "png" | "jpg" | "webp");
    if !name_ok {
        return Err(AdbError::Unexpected { what: "wallpaper name".into(), output: format!("{stem}.{ext}") });
    }
    if sdk.is_some_and(|s| s < CONTENT_WRITE_SDK) {
        let remote = format!("{WALLPAPER_DIR}/{stem}.{ext}");
        adb.shell(&format!("mkdir -p {WALLPAPER_DIR}"))?;
        adb.push(local, &remote)?;
        return Ok(remote);
    }
    // Stage in the shell's own temp folder, then let the TV app's provider store it.
    let staged = format!("/data/local/tmp/couchlab-upload.{ext}");
    adb.push(local, &staged)?;
    let uri = format!("{WALLPAPER_PROVIDER}/{stem}.{ext}");
    let written = adb.shell(&format!("content write --uri {uri} < {staged}"));
    let _ = adb.shell(&format!("rm -f {staged}"));
    let out = written?;
    // content write reports provider errors as text with exit status 0.
    if out.contains("Exception") || out.contains("Error") {
        let hint = if out.contains("Unknown URI") || out.contains("No content provider") {
            "Update the Couchlab TV app (TV app → Update); versions before 0.3.0 cannot receive images on Android 10+."
        } else {
            out.trim()
        };
        return Err(AdbError::Failed { args: "content write".into(), code: Some(0), stderr: hint.into() });
    }
    Ok(uri)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_version_matches_bundled_constant() {
        let manifest =
            std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../tv/AndroidManifest.xml")).unwrap();
        assert!(manifest.contains(&format!("android:versionCode=\"{BUNDLED_VERSION_CODE}\"")), "versionCode mismatch");
        assert!(manifest.contains(&format!("android:versionName=\"{BUNDLED_VERSION_NAME}\"")), "versionName mismatch");
    }
}
