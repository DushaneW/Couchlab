//! Device inventory. Every field records where it came from, or why it could
//! not be obtained. Nothing is inferred or defaulted.

use crate::adb::{Adb, AdbError};
use crate::ident::{Component, PackageName};
use crate::snapshot::Snapshot;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(tag = "status", rename_all = "lowercase")]
pub enum Observed<T> {
    Observed { value: T, source: String },
    Unavailable { reason: String },
}

impl<T> Observed<T> {
    pub fn ok(value: T, source: impl Into<String>) -> Self {
        Observed::Observed { value, source: source.into() }
    }
    pub fn none(reason: impl Into<String>) -> Self {
        Observed::Unavailable { reason: reason.into() }
    }
    pub fn value(&self) -> Option<&T> {
        match self {
            Observed::Observed { value, .. } => Some(value),
            Observed::Unavailable { .. } => None,
        }
    }
}

/// Parse `getprop` output: lines of `[key]: [value]`. Multi-line values
/// (rare) keep only their first line.
pub fn parse_getprop(out: &str) -> BTreeMap<String, String> {
    out.lines()
        .filter_map(|l| {
            let l = l.strip_prefix('[')?;
            let (k, rest) = l.split_once("]: [")?;
            let v = rest.strip_suffix(']').unwrap_or(rest);
            Some((k.to_string(), v.to_string()))
        })
        .collect()
}

/// `/proc/meminfo` values in kB.
pub fn parse_meminfo(out: &str) -> BTreeMap<String, u64> {
    out.lines()
        .filter_map(|l| {
            let (k, v) = l.split_once(':')?;
            let num = v.split_whitespace().next()?.parse().ok()?;
            Some((k.trim().to_string(), num))
        })
        .collect()
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
pub struct Size {
    pub width: u32,
    pub height: u32,
}

/// `wm size` prints `Physical size: WxH` and, if overridden, `Override size: WxH`.
/// The effective size is the override when present.
pub fn parse_wm_size(out: &str) -> Option<(Size, Option<Size>)> {
    let parse = |prefix: &str| {
        out.lines().find_map(|l| {
            let (w, h) = l.trim().strip_prefix(prefix)?.trim().split_once('x')?;
            Some(Size { width: w.trim().parse().ok()?, height: h.trim().parse().ok()? })
        })
    };
    Some((parse("Physical size:")?, parse("Override size:")))
}

pub fn parse_wm_density(out: &str) -> Option<(u32, Option<u32>)> {
    let parse = |prefix: &str| out.lines().find_map(|l| l.trim().strip_prefix(prefix)?.trim().parse::<u32>().ok());
    Some((parse("Physical density:")?, parse("Override density:")))
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub struct DiskUsage {
    pub total_kb: u64,
    pub used_kb: u64,
    pub available_kb: u64,
}

/// `df -k <path>` (toybox): header line, then
/// `Filesystem 1K-blocks Used Available Use% Mounted on`. Long filesystem
/// names can wrap onto their own line, so numbers are taken from the last
/// line that has at least five fields with numeric columns 2–4.
pub fn parse_df(out: &str) -> Option<DiskUsage> {
    let joined: Vec<&str> = out.lines().skip(1).flat_map(|l| l.split_whitespace()).collect();
    // Find the first run of three integers followed by a percentage.
    joined.windows(4).find_map(|w| {
        if !w[3].ends_with('%') {
            return None;
        }
        Some(DiskUsage { total_kb: w[0].parse().ok()?, used_kb: w[1].parse().ok()?, available_kb: w[2].parse().ok()? })
    })
}

/// `pm list packages ...` → package names. Invalid names are dropped.
pub fn parse_package_list(out: &str) -> BTreeSet<PackageName> {
    out.lines()
        .filter_map(|l| l.trim().strip_prefix("package:"))
        // `-f` output is `package:/path/base.apk=com.x`; take the part after the last '='.
        .map(|rest| rest.rsplit('=').next().unwrap_or(rest))
        .filter_map(|p| PackageName::parse(p.trim()).ok())
        .collect()
}

/// `pm list features` → feature names.
pub fn parse_features(out: &str) -> BTreeSet<String> {
    out.lines()
        .filter_map(|l| l.trim().strip_prefix("feature:"))
        .map(|f| f.split('=').next().unwrap_or(f).to_string())
        .collect()
}

/// `cmd package resolve-activity --brief ...` prints a `priority=...` line
/// followed by the component, or `No activity found`.
pub fn parse_resolved_component(out: &str) -> Option<Component> {
    out.lines().rev().map(str::trim).find_map(|l| Component::parse(l).ok())
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct PackageCounts {
    pub total: usize,
    pub system: usize,
    pub third_party: usize,
    pub disabled: usize,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Inventory {
    pub manufacturer: Observed<String>,
    pub model: Observed<String>,
    pub device: Observed<String>,
    pub android_release: Observed<String>,
    pub sdk_int: Observed<u32>,
    pub build_fingerprint: Observed<String>,
    pub security_patch: Observed<String>,
    pub cpu_abi: Observed<String>,
    pub platform: Observed<String>,
    pub tv_platform: Observed<crate::capabilities::Platform>,
    pub fire_os: Observed<String>,
    pub display: Observed<Size>,
    pub display_override: Option<Size>,
    pub density_dpi: Observed<u32>,
    pub ram_total_kb: Observed<u64>,
    pub ram_available_kb: Observed<u64>,
    pub data_storage: Observed<DiskUsage>,
    pub packages: Observed<PackageCounts>,
    pub home_activity: Observed<Component>,
    pub screensaver: Observed<String>,
    pub couchlab_tv: Observed<String>,
    /// The device serial. Redacted from exports unless the user opts in.
    pub serial: String,
}

pub const GOOGLE_TV_LAUNCHER: &str = "com.google.android.apps.tv.launcherx";
pub const ANDROID_TV_LAUNCHER: &str = "com.google.android.tvlauncher";
pub const COUCHLAB_TV_PACKAGE: &str = "app.couchlab.tv";

pub fn collect(adb: &Adb) -> Result<Inventory, AdbError> {
    Ok(from_snapshot(&Snapshot::read(adb)?))
}

/// Build the inventory from a snapshot (no further adb calls).
pub fn from_snapshot(snap: &Snapshot) -> Inventory {
    use crate::snapshot::COMMANDS;
    let props = &snap.props;
    let prop = |k: &str| match props.get(k).filter(|v| !v.is_empty()) {
        Some(v) => Observed::ok(v.clone(), format!("getprop {k}")),
        None => Observed::none(format!("property {k} is not set on this device")),
    };
    // Output of COMMANDS[i], or the reason it is missing.
    let out = |i: usize| -> Result<&str, String> {
        match snap.result(i) {
            Some(r) if r.code == Some(0) => Ok(r.output.as_str()),
            Some(r) => Err(format!("{} failed: {}", COMMANDS[i], r.output.trim())),
            None => Err(format!("{} did not run", COMMANDS[i])),
        }
    };
    let sdk_int = match snap.sdk() {
        Some(v) => Observed::ok(v, "getprop ro.build.version.sdk"),
        None => Observed::none("ro.build.version.sdk missing or not a number"),
    };

    let (display, display_override) = match out(1).map(parse_wm_size) {
        Ok(Some((phys, over))) => (Observed::ok(phys, "wm size"), over),
        Ok(None) => (Observed::none("wm size output not recognised"), None),
        Err(e) => (Observed::none(e), None),
    };
    let density_dpi = match out(2).map(parse_wm_density) {
        Ok(Some((p, over))) => Observed::ok(over.unwrap_or(p), "wm density"),
        Ok(None) => Observed::none("wm density output not recognised"),
        Err(e) => Observed::none(e),
    };
    let (ram_total_kb, ram_available_kb) = match out(3).map(parse_meminfo) {
        Ok(m) => (
            m.get("MemTotal")
                .map_or(Observed::none("MemTotal missing"), |v| Observed::ok(*v, "/proc/meminfo MemTotal")),
            m.get("MemAvailable")
                .map_or(Observed::none("MemAvailable missing"), |v| Observed::ok(*v, "/proc/meminfo MemAvailable")),
        ),
        Err(e) => (Observed::none(e.clone()), Observed::none(e)),
    };
    let data_storage = match out(4).map(parse_df) {
        Ok(Some(d)) => Observed::ok(d, "df -k /data"),
        Ok(None) => Observed::none("df output not recognised"),
        Err(e) => Observed::none(e),
    };
    let packages = match (out(5), out(6), out(7)) {
        (Ok(_), Ok(_), Ok(_)) => Observed::ok(
            PackageCounts {
                total: snap.installed.len(),
                system: snap.system.len(),
                third_party: snap.installed.len() - snap.system.len().min(snap.installed.len()),
                disabled: snap.disabled.len(),
            },
            "pm list packages [-s|-d]",
        ),
        _ => Observed::none("package manager listing failed"),
    };
    let info = crate::capabilities::detect(snap);
    let tv_platform = Observed::ok(info.platform, format!("detected from {}", info.evidence.join(", ")));
    let fire_os = match (&info.fire_os, info.fire_os_inferred) {
        (Some(v), false) => Observed::ok(v.clone(), "getprop ro.build.mktg.fireos"),
        (Some(v), true) => Observed::ok(v.clone(), "inferred from the API level"),
        (None, _) => Observed::none("not a Fire TV"),
    };
    let home_activity = match out(9) {
        Ok(_) => {
            snap.home.clone().map_or(Observed::none("no single default home activity (a chooser may be shown)"), |c| {
                Observed::ok(c, "cmd package resolve-activity (HOME)")
            })
        }
        Err(e) => Observed::none(e),
    };
    let screensaver = match out(12) {
        // "default" means the key is unset and the TV uses its built-in screensaver.
        Ok(v) if v.trim() == "null" || v.trim().is_empty() => {
            Observed::ok("default".to_string(), "settings get secure screensaver_components")
        }
        Ok(v) => Observed::ok(v.trim().to_string(), "settings get secure screensaver_components"),
        Err(e) => Observed::none(e),
    };
    let couchlab_tv = match &snap.companion {
        Some(v) => Observed::ok(
            format!("{} (version code {})", v.version_name, v.version_code),
            "dumpsys package app.couchlab.tv",
        ),
        None => Observed::none("not installed"),
    };
    let platform = match props.get("ro.board.platform").or_else(|| props.get("ro.hardware")) {
        Some(v) if !v.is_empty() => Observed::ok(v.clone(), "getprop ro.board.platform / ro.hardware"),
        _ => Observed::none("platform property not set"),
    };

    Inventory {
        manufacturer: prop("ro.product.manufacturer"),
        model: prop("ro.product.model"),
        device: prop("ro.product.device"),
        android_release: prop("ro.build.version.release"),
        sdk_int,
        build_fingerprint: prop("ro.build.fingerprint"),
        security_patch: prop("ro.build.version.security_patch"),
        cpu_abi: prop("ro.product.cpu.abi"),
        platform,
        tv_platform,
        fire_os,
        display,
        display_override,
        density_dpi,
        ram_total_kb,
        ram_available_kb,
        data_storage,
        packages,
        home_activity,
        screensaver,
        couchlab_tv,
        serial: snap.serial.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn getprop_parsing() {
        let p = parse_getprop("[ro.product.model]: [Chromecast]\n[ro.empty]: []\ngarbage\n[ro.x]: [a]: [b]]\n");
        assert_eq!(p["ro.product.model"], "Chromecast");
        assert_eq!(p["ro.empty"], "");
        assert_eq!(p["ro.x"], "a]: [b]");
        assert_eq!(p.len(), 3);
    }

    #[test]
    fn wm_parsing() {
        let (p, o) = parse_wm_size("Physical size: 3840x2160\nOverride size: 1920x1080\n").unwrap();
        assert_eq!((p.width, p.height), (3840, 2160));
        assert_eq!(o, Some(Size { width: 1920, height: 1080 }));
        assert!(parse_wm_size("error: no display").is_none());
        assert_eq!(parse_wm_density("Physical density: 320\n"), Some((320, None)));
    }

    #[test]
    fn df_parsing_handles_wrapped_lines() {
        let normal = "Filesystem      1K-blocks    Used Available Use% Mounted on\n/dev/block/dm-5   5039616 3201232   1822000  64% /data\n";
        assert_eq!(parse_df(normal), Some(DiskUsage { total_kb: 5039616, used_kb: 3201232, available_kb: 1822000 }));
        let wrapped = "Filesystem 1K-blocks Used Available Use% Mounted on\n/dev/block/by-name/userdata\n  10000 4000 6000 40% /data\n";
        assert_eq!(parse_df(wrapped).unwrap().available_kb, 6000);
        assert_eq!(parse_df("df: /data: Permission denied\n"), None);
    }

    #[test]
    fn package_lists() {
        let s = parse_package_list("package:com.a.b\npackage:/system/app/X/X.apk=com.x.y\npackage:bad name\nnoise\n");
        let names: Vec<_> = s.iter().map(|p| p.as_str()).collect();
        assert_eq!(names, ["com.a.b", "com.x.y"]);
    }

    #[test]
    fn resolve_activity() {
        let out = "priority=0 preferredOrder=0 match=0x108000 specificIndex=-1 isDefault=true\ncom.google.android.apps.tv.launcherx/.home.HomeActivity\n";
        assert_eq!(
            parse_resolved_component(out).unwrap().to_string(),
            "com.google.android.apps.tv.launcherx/.home.HomeActivity"
        );
        assert!(parse_resolved_component("No activity found\n").is_none());
    }
}
