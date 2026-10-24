//! What the connected device is and what Couchlab can do with it.
//!
//! Decisions are made from what the device reports (properties, features,
//! command availability, installed launchers), never from the brand alone.
//! Each capability says why it is or is not available, so the UI can explain
//! a missing feature instead of failing with a generic error.

use crate::inventory::{ANDROID_TV_LAUNCHER, GOOGLE_TV_LAUNCHER};
use crate::snapshot::Snapshot;
use serde::{Deserialize, Serialize};

/// Couchlab TV's minimum Android API level (Android 6.0).
pub const COMPANION_MIN_SDK: u32 = 23;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Platform {
    GoogleTv,
    AndroidTv,
    /// Android TV with a manufacturer launcher instead of Google's.
    AndroidTvVendor,
    FireTv,
    /// Phone, tablet, or other Android device without the TV feature.
    AndroidOther,
}

impl Platform {
    pub fn label(self) -> &'static str {
        match self {
            Platform::GoogleTv => "Google TV",
            Platform::AndroidTv => "Android TV",
            Platform::AndroidTvVendor => "Android TV (manufacturer launcher)",
            Platform::FireTv => "Fire TV",
            Platform::AndroidOther => "Android device (not a TV)",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlatformInfo {
    pub platform: Platform,
    pub android_release: Option<String>,
    pub sdk: Option<u32>,
    /// e.g. "7" or "8.1". `fire_os_inferred` is true when it was derived from
    /// the API level because no Fire OS property was present.
    pub fire_os: Option<String>,
    pub fire_os_inferred: bool,
    pub evidence: Vec<String>,
}

fn is_amazon(s: &Snapshot) -> bool {
    s.prop("ro.product.manufacturer").is_some_and(|m| m.eq_ignore_ascii_case("amazon"))
        || s.features.iter().any(|f| f.starts_with("amazon.hardware.fire_tv"))
}

/// Fire OS major/minor from properties, falling back to the API level
/// (Fire OS 5 = API 22, 6 = 25, 7 = 28, 8 = 30).
fn fire_os_version(s: &Snapshot) -> (Option<String>, bool) {
    for key in ["ro.build.mktg.fireos", "ro.build.version.fireos"] {
        if let Some(v) = s.prop(key) {
            let digits: String = v
                .split(|c: char| !(c.is_ascii_digit() || c == '.'))
                .find(|p| p.chars().next().is_some_and(|c| c.is_ascii_digit()))
                .unwrap_or("")
                .to_string();
            let short: Vec<&str> = digits.split('.').filter(|p| !p.is_empty()).take(2).collect();
            if !short.is_empty() {
                return (Some(short.join(".")), false);
            }
        }
    }
    let inferred = match s.sdk() {
        Some(22) => Some("5"),
        Some(25) => Some("6"),
        Some(28) => Some("7"),
        Some(30) => Some("8"),
        _ => None,
    };
    (inferred.map(str::to_string), inferred.is_some())
}

pub fn detect(s: &Snapshot) -> PlatformInfo {
    let mut evidence = Vec::new();
    let has = |p: &str| s.installed.iter().any(|x| x.as_str() == p);
    let leanback = s.features.contains("android.software.leanback");
    let platform = if is_amazon(s) {
        evidence.push("manufacturer Amazon / Fire TV feature".into());
        Platform::FireTv
    } else if !leanback {
        evidence.push("android.software.leanback not reported".into());
        Platform::AndroidOther
    } else if has(GOOGLE_TV_LAUNCHER) {
        evidence.push(format!("{GOOGLE_TV_LAUNCHER} installed"));
        Platform::GoogleTv
    } else if has(ANDROID_TV_LAUNCHER) {
        evidence.push(format!("{ANDROID_TV_LAUNCHER} installed"));
        Platform::AndroidTv
    } else {
        evidence.push("leanback feature without a Google launcher".into());
        Platform::AndroidTvVendor
    };
    let (fire_os, fire_os_inferred) = if platform == Platform::FireTv { fire_os_version(s) } else { (None, false) };
    PlatformInfo {
        platform,
        android_release: s.prop("ro.build.version.release").map(str::to_string),
        sdk: s.sdk(),
        fire_os,
        fire_os_inferred,
        evidence,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Available,
    /// Works with restrictions or is experimental; `reason` says which.
    Limited,
    Unavailable,
    /// Couchlab cannot tell without trying.
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CapabilityId {
    Inventory,
    LaunchTiming,
    LaunchState,
    AppSizes,
    AppMemory,
    BootApps,
    FrameStats,
    PackageDisable,
    SettingsChanges,
    Screensaver,
    HomeScreen,
    CompanionInstall,
    WirelessPairing,
    Wallpapers,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Capability {
    pub id: CapabilityId,
    pub title: String,
    pub status: Status,
    /// Plain-language explanation shown to the user.
    pub reason: String,
    /// What would make it available, if anything.
    pub requires: Option<String>,
}

fn cap(id: CapabilityId, title: &str, status: Status, reason: impl Into<String>, requires: Option<&str>) -> Capability {
    Capability { id, title: title.into(), status, reason: reason.into(), requires: requires.map(str::to_string) }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Report {
    pub platform: PlatformInfo,
    pub capabilities: Vec<Capability>,
    pub companion: Option<crate::snapshot::CompanionVersion>,
}

impl Report {
    pub fn get(&self, id: CapabilityId) -> &Capability {
        self.capabilities.iter().find(|c| c.id == id).expect("every capability is always listed")
    }

    pub fn usable(&self, id: CapabilityId) -> bool {
        matches!(self.get(id).status, Status::Available | Status::Limited)
    }
}

pub fn assess(s: &Snapshot) -> Report {
    use CapabilityId::*;
    use Status::*;
    let p = detect(s);
    let sdk = p.sdk.unwrap_or(0);
    let fire = p.platform == Platform::FireTv;
    let companion = s.companion.is_some();
    let fire_8_1_plus = fire
        && p.fire_os.as_deref().is_some_and(|v| {
            let mut it = v.split('.').map(|x| x.parse::<u32>().unwrap_or(0));
            let (maj, min) = (it.next().unwrap_or(0), it.next().unwrap_or(0));
            maj > 8 || (maj == 8 && min >= 1)
        });

    let mut c = vec![cap(
        Inventory,
        "Device information",
        Available,
        "Read through adb shell; no extra permission needed.",
        None,
    )];

    c.push(if sdk >= 24 {
        cap(
            LaunchTiming,
            "App start-up timing",
            Available,
            "Measured with am start -W, which Android reports itself.",
            None,
        )
    } else {
        cap(
            LaunchTiming,
            "App start-up timing",
            Unavailable,
            "Couchlab finds an app's start screen with cmd package resolve-activity, which needs Android 7.0 or later.",
            Some("Android 7.0 (API 24)"),
        )
    });
    c.push(if sdk >= 29 {
        cap(LaunchState, "Cold/warm start detection", Available, "Android 10+ reports whether a start was cold.", None)
    } else {
        cap(
            LaunchState,
            "Cold/warm start detection",
            Limited,
            "Older Android does not report the launch state; Couchlab force-stops apps first, so starts should be cold, but it cannot confirm it.",
            Some("Android 10 (API 29)"),
        )
    });
    c.push(if sdk >= 26 {
        cap(AppSizes, "Storage used per app", Available, "From dumpsys diskstats.", None)
    } else {
        cap(
            AppSizes,
            "Storage used per app",
            Unavailable,
            "dumpsys diskstats lists per-app sizes only on Android 8.0 or later.",
            Some("Android 8.0 (API 26)"),
        )
    });
    c.push(cap(
        AppMemory,
        "Memory used per running app",
        Available,
        "From dumpsys meminfo; a snapshot of apps running at that moment.",
        None,
    ));
    c.push(if sdk >= 30 {
        cap(
            BootApps,
            "Apps that start with the TV",
            Available,
            "From cmd package query-receivers (BOOT_COMPLETED).",
            None,
        )
    } else {
        cap(
            BootApps,
            "Apps that start with the TV",
            Unavailable,
            "Listing boot receivers through the shell needs Android 11 or later.",
            Some("Android 11 (API 30)"),
        )
    });
    c.push(if companion {
        cap(
            FrameStats,
            "Animation smoothness",
            Available,
            "Frame statistics of the Couchlab TV app from dumpsys gfxinfo.",
            None,
        )
    } else {
        cap(
            FrameStats,
            "Animation smoothness",
            Unavailable,
            "Measured on Couchlab's own ambient scene, so the Couchlab TV app must be installed.",
            Some("Couchlab TV app"),
        )
    });
    c.push(if fire {
        cap(
            PackageDisable,
            "Disable and re-enable apps",
            Limited,
            "Fire OS may refuse to disable some Amazon system packages; Couchlab records any refusal and changes nothing in that case.",
            None,
        )
    } else {
        cap(PackageDisable, "Disable and re-enable apps", Available, "pm disable-user / pm enable; apps are not uninstalled.", None)
    });
    c.push(cap(
        SettingsChanges,
        "Reversible settings",
        Available,
        "settings get/put/delete; every change is journaled and read back.",
        None,
    ));

    c.push(if !companion {
        cap(
            Screensaver,
            "Couchlab screensaver",
            Unavailable,
            "The screensaver is part of the Couchlab TV app.",
            Some("Couchlab TV app"),
        )
    } else if fire_8_1_plus {
        cap(
            Screensaver,
            "Couchlab screensaver",
            Unavailable,
            "Fire OS 8.1 and later ignore a third-party screensaver selected through settings (reported by the Aerial Views project; not tested by Couchlab).",
            None,
        )
    } else if fire {
        cap(
            Screensaver,
            "Couchlab screensaver",
            Limited,
            "Selecting it through settings is reported to work before Fire OS 8.1; not tested by Couchlab.",
            None,
        )
    } else {
        cap(
            Screensaver,
            "Couchlab screensaver",
            Available,
            "Selected with settings put secure screensaver_components; Google TV has no menu for it.",
            None,
        )
    });

    c.push(if fire {
        cap(HomeScreen, "Couchlab as home screen", Unavailable, "Fire OS always returns to Amazon's home screen.", None)
    } else if p.platform == Platform::AndroidOther {
        cap(HomeScreen, "Couchlab as home screen", Unavailable, "Couchlab's home screen is designed for TVs.", None)
    } else if !companion {
        cap(HomeScreen, "Couchlab as home screen", Unavailable, "Install the Couchlab TV app first.", Some("Couchlab TV app"))
    } else if s.supports_set_home {
        cap(
            HomeScreen,
            "Couchlab as home screen",
            Limited,
            "Experimental: selected with pm set-home-activity. On the Android TV 11 emulator Couchlab became the home \
             app on paper but Home still opened the system launcher; Couchlab then marks the change as not verified. \
             Some Google TV builds may also switch back to their own launcher.",
            None,
        )
    } else {
        cap(
            HomeScreen,
            "Couchlab as home screen",
            Limited,
            "This TV's package manager cannot select a home app from the computer. Turn on 'Offer Couchlab as home screen' in the TV app and choose it when the TV asks after pressing Home; some TVs never ask.",
            None,
        )
    });

    c.push(if sdk >= COMPANION_MIN_SDK || sdk == 0 {
        cap(
            CompanionInstall,
            "Install Couchlab TV",
            Available,
            "Installed with adb install; no app store needed.",
            None,
        )
    } else {
        cap(
            CompanionInstall,
            "Install Couchlab TV",
            Unavailable,
            format!("Couchlab TV needs Android 6.0 (API {COMPANION_MIN_SDK}); this device reports API {sdk}."),
            Some("Android 6.0 (API 23)"),
        )
    });
    c.push(if sdk >= 30 {
        cap(
            WirelessPairing,
            "Wireless debugging (pairing code)",
            Available,
            "Android 11+ supports pairing with a 6-digit code.",
            None,
        )
    } else {
        cap(
            WirelessPairing,
            "Wireless debugging (pairing code)",
            Unavailable,
            "Before Android 11, use Network debugging (if the TV offers it) or a USB cable.",
            Some("Android 11 (API 30)"),
        )
    });
    c.push(if companion {
        cap(
            Wallpapers,
            "Send images to the TV",
            Limited,
            "Copied into the Couchlab TV app's folder with adb push; expected to work, not yet confirmed on a device.",
            None,
        )
    } else {
        cap(
            Wallpapers,
            "Send images to the TV",
            Unavailable,
            "Images are shown by the Couchlab TV app.",
            Some("Couchlab TV app"),
        )
    });

    Report { platform: p, capabilities: c, companion: s.companion.clone() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adb::BatchResult;

    fn snap(
        props: &[(&str, &str)],
        features: &[&str],
        packages: &[&str],
        pm_help_set_home: bool,
        companion: bool,
    ) -> Snapshot {
        let getprop: String = props.iter().map(|(k, v)| format!("[{k}]: [{v}]\n")).collect();
        let mut pk: Vec<String> = packages.iter().map(|p| format!("package:{p}")).collect();
        if companion {
            pk.push("package:app.couchlab.tv".into());
        }
        let feats: String = features.iter().map(|f| format!("feature:{f}\n")).collect();
        let ok = |s: &str| BatchResult { code: Some(0), output: s.to_string() };
        let mut r: Vec<BatchResult> = (0..crate::snapshot::COMMANDS.len()).map(|_| ok("")).collect();
        r[0] = ok(&getprop);
        r[5] = ok(&pk.join("\n"));
        r[8] = ok(&feats);
        r[14] = ok(if pm_help_set_home { "set-home-activity [--user USER_ID] TARGET" } else { "" });
        r[15] = ok("versionCode=2 minSdk=23\nversionName=0.2.0\n");
        Snapshot::from_results("s".into(), r).unwrap()
    }

    fn status(r: &Report, id: CapabilityId) -> Status {
        r.get(id).status
    }

    #[test]
    fn google_tv_with_companion() {
        let s = snap(
            &[("ro.build.version.sdk", "31"), ("ro.product.manufacturer", "Google")],
            &["android.software.leanback"],
            &[GOOGLE_TV_LAUNCHER],
            true,
            true,
        );
        let r = assess(&s);
        assert_eq!(r.platform.platform, Platform::GoogleTv);
        assert_eq!(status(&r, CapabilityId::Screensaver), Status::Available);
        assert_eq!(status(&r, CapabilityId::HomeScreen), Status::Limited);
        assert_eq!(status(&r, CapabilityId::BootApps), Status::Available);
        assert_eq!(r.companion.as_ref().unwrap().version_code, 2);
    }

    #[test]
    fn fire_tv_is_not_treated_as_android_tv() {
        let s = snap(
            &[("ro.build.version.sdk", "30"), ("ro.product.manufacturer", "Amazon")],
            &["android.software.leanback", "amazon.hardware.fire_tv"],
            &[],
            false,
            true,
        );
        let r = assess(&s);
        assert_eq!(r.platform.platform, Platform::FireTv);
        assert_eq!(r.platform.fire_os.as_deref(), Some("8"));
        assert!(r.platform.fire_os_inferred);
        assert_eq!(status(&r, CapabilityId::HomeScreen), Status::Unavailable);
        assert_eq!(status(&r, CapabilityId::PackageDisable), Status::Limited);
        // 8 (inferred) is below 8.1, so the screensaver is only "limited".
        assert_eq!(status(&r, CapabilityId::Screensaver), Status::Limited);

        let s81 = snap(
            &[
                ("ro.build.version.sdk", "30"),
                ("ro.product.manufacturer", "Amazon"),
                ("ro.build.mktg.fireos", "Fire OS 8.1.2.3"),
            ],
            &["android.software.leanback"],
            &[],
            false,
            true,
        );
        let r81 = assess(&s81);
        assert_eq!(r81.platform.fire_os.as_deref(), Some("8.1"));
        assert!(!r81.platform.fire_os_inferred);
        assert_eq!(status(&r81, CapabilityId::Screensaver), Status::Unavailable);
    }

    #[test]
    fn old_android_tv_limits() {
        let s = snap(
            &[("ro.build.version.sdk", "22")],
            &["android.software.leanback"],
            &[ANDROID_TV_LAUNCHER],
            false,
            false,
        );
        let r = assess(&s);
        assert_eq!(r.platform.platform, Platform::AndroidTv);
        assert_eq!(status(&r, CapabilityId::CompanionInstall), Status::Unavailable);
        assert_eq!(status(&r, CapabilityId::LaunchTiming), Status::Unavailable);
        assert_eq!(status(&r, CapabilityId::AppSizes), Status::Unavailable);
        assert_eq!(status(&r, CapabilityId::Screensaver), Status::Unavailable);
        assert!(r.get(CapabilityId::CompanionInstall).reason.contains("API 22"));
    }

    #[test]
    fn phone_and_vendor_tv() {
        let phone = assess(&snap(&[("ro.build.version.sdk", "34")], &[], &[], true, true));
        assert_eq!(phone.platform.platform, Platform::AndroidOther);
        assert_eq!(status(&phone, CapabilityId::HomeScreen), Status::Unavailable);
        let vendor = assess(&snap(&[("ro.build.version.sdk", "28")], &["android.software.leanback"], &[], false, true));
        assert_eq!(vendor.platform.platform, Platform::AndroidTvVendor);
        assert!(vendor.get(CapabilityId::HomeScreen).reason.contains("cannot select a home app"));
    }
}
