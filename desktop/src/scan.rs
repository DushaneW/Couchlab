//! Quick scan: where the TV's storage and memory go, and which apps start
//! with it, read in ONE adb round trip on top of the device snapshot.
//!
//! Each source is only queried where the capability report says the
//! command exists; otherwise the scan says why that column is empty.

use crate::adb::{Adb, AdbError};
use crate::capabilities::{self, CapabilityId};
use crate::diagnosis::{Confidence, Finding, Severity};
use crate::ident::PackageName;
use crate::optimizer::parse_components;
use crate::snapshot::Snapshot;
use crate::store::{iso8601, new_id, unix_now};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

const DISKSTATS: &str = "dumpsys diskstats";
const MEMINFO: &str = "dumpsys meminfo";
const BOOT_RECEIVERS: &str = "cmd package query-receivers --brief -a android.intent.action.BOOT_COMPLETED";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppUsage {
    pub package: PackageName,
    pub system: bool,
    pub disabled: bool,
    pub apk_bytes: Option<u64>,
    pub data_bytes: Option<u64>,
    pub cache_bytes: Option<u64>,
    /// Memory of the app's processes at scan time (sum of PSS); `None` = not running.
    pub pss_kb: Option<u64>,
    pub starts_at_boot: bool,
    /// Has an entry on the TV home screen.
    pub tv_app: bool,
}

impl AppUsage {
    pub fn total_bytes(&self) -> u64 {
        self.apk_bytes.unwrap_or(0) + self.data_bytes.unwrap_or(0) + self.cache_bytes.unwrap_or(0)
    }
}

/// Whether a column could be filled, and from where or why not.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Source {
    pub available: bool,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuickScan {
    pub id: String,
    pub created: String,
    pub device_model: String,
    pub device_fingerprint: String,
    pub sizes: Source,
    pub memory: Source,
    pub boot: Source,
    pub apps: Vec<AppUsage>,
    pub data_free_kb: Option<u64>,
    pub data_total_kb: Option<u64>,
}

/// `dumpsys diskstats` (Android 8+): JSON-style arrays of package names and
/// sizes in bytes, index-aligned.
pub fn parse_diskstats(out: &str) -> BTreeMap<String, (u64, u64, u64)> {
    let arr = |prefix: &str| -> Option<serde_json::Value> {
        let line = out.lines().map(str::trim).find(|l| l.starts_with(prefix))?;
        serde_json::from_str(line[prefix.len()..].trim()).ok()
    };
    let (Some(names), Some(apk), Some(data), Some(cache)) =
        (arr("Package Names:"), arr("App Sizes:"), arr("App Data Sizes:"), arr("Cache Sizes:"))
    else {
        return BTreeMap::new();
    };
    let (Some(names), Some(apk), Some(data), Some(cache)) =
        (names.as_array(), apk.as_array(), data.as_array(), cache.as_array())
    else {
        return BTreeMap::new();
    };
    if apk.len() != names.len() || data.len() != names.len() || cache.len() != names.len() {
        return BTreeMap::new();
    }
    let n = |v: &serde_json::Value| v.as_u64().unwrap_or(0);
    names
        .iter()
        .enumerate()
        .filter_map(|(i, name)| Some((name.as_str()?.to_string(), (n(&apk[i]), n(&data[i]), n(&cache[i])))))
        .collect()
}

/// `Data-Free: 616384K / 5039616K total = 12% free` from diskstats.
pub fn parse_data_free(out: &str) -> Option<(u64, u64)> {
    let l = out.lines().map(str::trim).find(|l| l.starts_with("Data-Free:"))?;
    let mut nums = l["Data-Free:".len()..].split('/').map(|p| p.trim().split('K').next()?.trim().parse::<u64>().ok());
    Some((nums.next()??, nums.next()??))
}

/// The `Total PSS by process:` section of `dumpsys meminfo`, summed per
/// package (`com.x:remote` counts toward `com.x`).
pub fn parse_meminfo_by_process(out: &str) -> BTreeMap<String, u64> {
    let mut map = BTreeMap::new();
    let mut in_section = false;
    for l in out.lines() {
        let t = l.trim();
        if t.starts_with("Total PSS by process:") {
            in_section = true;
            continue;
        }
        if !in_section {
            continue;
        }
        if t.is_empty() || t.starts_with("Total ") {
            break;
        }
        let Some((kb, rest)) = t.split_once("K:") else { continue };
        let Ok(kb) = kb.replace(',', "").trim().parse::<u64>() else { continue };
        let Some(name) = rest.split_whitespace().next() else { continue };
        let pkg = name.split(':').next().unwrap_or(name);
        if PackageName::parse(pkg).is_ok() {
            *map.entry(pkg.to_string()).or_insert(0) += kb;
        }
    }
    map
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct PackageDetails {
    pub version_name: Option<String>,
    pub version_code: Option<u64>,
    pub first_install: Option<String>,
    pub last_update: Option<String>,
    pub target_sdk: Option<u32>,
}

/// The first package block of `dumpsys package <pkg>`.
pub fn parse_package_details(out: &str) -> PackageDetails {
    let mut d = PackageDetails::default();
    for l in out.lines().map(str::trim) {
        for field in l.split_whitespace() {
            if let Some(v) = field.strip_prefix("versionCode=") {
                d.version_code = d.version_code.or_else(|| v.parse().ok());
            } else if let Some(v) = field.strip_prefix("targetSdk=") {
                d.target_sdk = d.target_sdk.or_else(|| v.parse().ok());
            }
        }
        // Values are device output; keep them short and printable.
        let text = |v: &str| Some(v.chars().filter(|c| !c.is_control()).take(64).collect::<String>());
        if let Some(v) = l.strip_prefix("versionName=") {
            d.version_name = d.version_name.clone().or_else(|| text(v));
        } else if let Some(v) = l.strip_prefix("firstInstallTime=") {
            d.first_install = d.first_install.clone().or_else(|| text(v));
        } else if let Some(v) = l.strip_prefix("lastUpdateTime=") {
            d.last_update = d.last_update.clone().or_else(|| text(v));
        }
    }
    d
}

pub fn run(adb: &Adb, snap: &Snapshot) -> Result<QuickScan, AdbError> {
    let caps = capabilities::assess(snap);
    let mut commands = Vec::new();
    let sizes_ok = caps.usable(CapabilityId::AppSizes);
    let boot_ok = caps.usable(CapabilityId::BootApps);
    if sizes_ok {
        commands.push(DISKSTATS);
    }
    commands.push(MEMINFO);
    if boot_ok {
        commands.push(BOOT_RECEIVERS);
    }
    let results = adb.shell_batch(&commands, Duration::from_secs(60))?;
    let output = |cmd: &str| commands.iter().position(|c| *c == cmd).and_then(|i| results.get(i));
    Ok(build(
        snap,
        &caps,
        output(DISKSTATS).map(|r| r.ok()),
        output(MEMINFO).map(|r| r.ok()),
        output(BOOT_RECEIVERS).map(|r| r.ok()),
    ))
}

/// Assemble a scan from command outputs. `None` = not asked (capability
/// missing); `Some(None)` = asked but failed.
fn build(
    snap: &Snapshot,
    caps: &capabilities::Report,
    diskstats: Option<Option<&str>>,
    meminfo: Option<Option<&str>>,
    boot: Option<Option<&str>>,
) -> QuickScan {
    let source = |asked: Option<Option<&str>>, cap: CapabilityId, ok_note: &str| match asked {
        None => Source { available: false, note: caps.get(cap).reason.clone() },
        Some(None) => Source { available: false, note: "The TV refused or failed the command.".into() },
        Some(Some(_)) => Source { available: true, note: ok_note.into() },
    };
    let mut sizes_src =
        source(diskstats, CapabilityId::AppSizes, "dumpsys diskstats (sizes as last computed by Android)");
    let mem_src = source(meminfo, CapabilityId::AppMemory, "dumpsys meminfo (apps running at scan time)");
    let boot_src = source(boot, CapabilityId::BootApps, "cmd package query-receivers BOOT_COMPLETED");

    let sizes = diskstats.flatten().map(parse_diskstats).unwrap_or_default();
    // diskstats lists per-app sizes only after a background job has computed them
    // (seen missing on a freshly set-up Android TV 11 emulator). Say so rather than show zeros.
    if sizes_src.available && sizes.is_empty() {
        sizes_src = Source {
            available: false,
            note: "Android has not computed per-app sizes yet; it does so in a background job, usually once a \
                   day while the TV is idle. Try again later."
                .into(),
        };
    }
    // diskstats needs Android 8; df -k /data from the snapshot works everywhere.
    let free = diskstats.flatten().and_then(parse_data_free).or_else(|| {
        let df = snap.result(4).and_then(|r| r.ok()).and_then(crate::inventory::parse_df)?;
        Some((df.available_kb, df.total_kb))
    });
    let pss = meminfo.flatten().map(parse_meminfo_by_process).unwrap_or_default();
    let boot_pkgs: BTreeSet<String> = boot
        .flatten()
        .map(|o| parse_components(o).into_iter().map(|c| c.package().to_string()).collect())
        .unwrap_or_default();

    let apps = snap
        .installed
        .iter()
        .map(|p| {
            let s = sizes.get(p.as_str());
            AppUsage {
                package: p.clone(),
                system: snap.system.contains(p),
                disabled: snap.disabled.contains(p),
                apk_bytes: s.map(|s| s.0),
                data_bytes: s.map(|s| s.1),
                cache_bytes: s.map(|s| s.2),
                pss_kb: pss.get(p.as_str()).copied(),
                starts_at_boot: boot_pkgs.contains(p.as_str()),
                tv_app: snap.tv_launchable.contains(p),
            }
        })
        .collect();
    QuickScan {
        id: new_id("scan"),
        created: iso8601(unix_now()),
        device_model: snap.model(),
        device_fingerprint: snap.fingerprint(),
        sizes: sizes_src,
        memory: mem_src,
        boot: boot_src,
        apps,
        data_free_kb: free.map(|f| f.0),
        data_total_kb: free.map(|f| f.1),
    }
}

const MB: u64 = 1_000_000;

/// Conservative rules; each cites the numbers it used.
pub fn findings(s: &QuickScan) -> Vec<Finding> {
    let mut out = Vec::new();
    if s.sizes.available {
        let mut by_cache: Vec<&AppUsage> = s.apps.iter().filter(|a| a.cache_bytes.unwrap_or(0) >= 200 * MB).collect();
        by_cache.sort_by_key(|a| std::cmp::Reverse(a.cache_bytes));
        let total_cache: u64 = s.apps.iter().filter_map(|a| a.cache_bytes).sum();
        let low_space = matches!((s.data_free_kb, s.data_total_kb), (Some(f), Some(t)) if f * 10 < t);
        if !by_cache.is_empty() {
            out.push(Finding {
                severity: if low_space { Severity::Warning } else { Severity::Notice },
                title: "Apps with a large cache".into(),
                evidence: format!(
                    "{} (dumpsys diskstats). All app caches together: {:.1} GB.",
                    by_cache
                        .iter()
                        .take(5)
                        .map(|a| format!("{} {:.0} MB", a.package, a.cache_bytes.unwrap_or(0) as f64 / 1e6))
                        .collect::<Vec<_>>()
                        .join(", "),
                    total_cache as f64 / 1e9
                ),
                confidence: Confidence::High,
                action: "Cache is rebuilt as needed. Clearing it in the TV's Settings → Apps → (app) → Clear cache \
                         frees space without losing sign-ins; Couchlab does not clear caches itself."
                    .into(),
            });
        }
    }
    if s.memory.available {
        let mut heavy: Vec<&AppUsage> =
            s.apps.iter().filter(|a| !a.system && a.pss_kb.unwrap_or(0) >= 250_000).collect();
        heavy.sort_by_key(|a| std::cmp::Reverse(a.pss_kb));
        if !heavy.is_empty() {
            out.push(Finding {
                severity: Severity::Info,
                title: "Apps using a lot of memory right now".into(),
                evidence: heavy
                    .iter()
                    .map(|a| format!("{} {} MB", a.package, a.pss_kb.unwrap_or(0) / 1024))
                    .collect::<Vec<_>>()
                    .join(", ")
                    + " (PSS, single sample).",
                confidence: Confidence::Low,
                action: "A single sample. If these apps are not in use, closing background apps frees memory until \
                         they start again."
                    .into(),
            });
        }
    }
    if s.boot.available {
        let added: Vec<&AppUsage> = s.apps.iter().filter(|a| a.starts_at_boot && !a.system && !a.disabled).collect();
        if added.len() >= 3 {
            out.push(Finding {
                severity: Severity::Info,
                title: format!("{} apps you installed start with the TV", added.len()),
                evidence: added.iter().map(|a| a.package.as_str()).collect::<Vec<_>>().join(", "),
                confidence: Confidence::High,
                action: "Each one can slow down start-up a little. Disabling an app you do not use stops this; \
                         measure start-up apps before and after to see whether it helps."
                    .into(),
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adb::BatchResult;

    const DISKSTATS_OUT: &str = "Latency: 2ms [512B Data Write]\n\
        Data-Free: 616384K / 5039616K total = 12% free\n\
        System Size: 3000000000\n\
        Package Names: [\"com.a\",\"com.b\"]\n\
        App Sizes: [100,200]\n\
        App Data Sizes: [10,20]\n\
        Cache Sizes: [300000000,2]\n";

    #[test]
    fn diskstats_arrays() {
        let d = parse_diskstats(DISKSTATS_OUT);
        assert_eq!(d["com.a"], (100, 10, 300_000_000));
        assert_eq!(d["com.b"], (200, 20, 2));
        assert_eq!(parse_data_free(DISKSTATS_OUT), Some((616_384, 5_039_616)));
        // Misaligned arrays are rejected instead of attributing sizes to the wrong app.
        assert!(parse_diskstats(&DISKSTATS_OUT.replace("[100,200]", "[100]")).is_empty());
        assert!(parse_diskstats("Latency: 2ms\n").is_empty());
    }

    #[test]
    fn package_details() {
        let out = "Packages:\n  Package [com.x] (1a2b):\n    versionCode=812 minSdk=23 targetSdk=34\n    \
                   versionName=8.1.2\n    firstInstallTime=2026-01-02 10:00:00\n    lastUpdateTime=2026-09-01 12:30:00\n";
        let d = parse_package_details(out);
        assert_eq!((d.version_code, d.target_sdk), (Some(812), Some(34)));
        assert_eq!(d.version_name.as_deref(), Some("8.1.2"));
        assert_eq!(d.last_update.as_deref(), Some("2026-09-01 12:30:00"));
        assert_eq!(parse_package_details("Unable to find package: x"), PackageDetails::default());
    }

    #[test]
    fn meminfo_sections() {
        let out = "Applications Memory Usage (in Kilobytes):\nUptime: 1 Realtime: 1\n\n\
            Total RSS by process:\n    999,999K: com.rss.only (pid 1)\n\n\
            Total PSS by process:\n    186,000K: com.google.android.youtube.tv (pid 1002 / activities)\n\
                12,000K: com.google.android.youtube.tv:remote (pid 1003)\n\
                 9,500K: system (pid 900)\n\
                 1,000K: /system/bin/surfaceflinger (pid 500)\n\n\
            Total PSS by OOM adjustment:\n    5,000K: Native\n";
        let m = parse_meminfo_by_process(out);
        assert_eq!(m["com.google.android.youtube.tv"], 198_000);
        assert!(!m.contains_key("com.rss.only"));
        assert!(!m.keys().any(|k| k.contains('/')));
    }

    fn snap() -> Snapshot {
        let ok = |s: &str| BatchResult { code: Some(0), output: s.to_string() };
        let mut r: Vec<BatchResult> = (0..crate::snapshot::COMMANDS.len()).map(|_| ok("")).collect();
        r[0] = ok("[ro.build.version.sdk]: [31]\n[ro.product.model]: [T]\n");
        r[5] = ok("package:com.a\npackage:com.b\npackage:org.user.app\n");
        r[6] = ok("package:com.a\npackage:com.b\n");
        r[8] = ok("feature:android.software.leanback\n");
        Snapshot::from_results("s".into(), r).unwrap()
    }

    #[test]
    fn missing_capabilities_are_explained_not_guessed() {
        let s = snap();
        let caps = capabilities::assess(&s);
        let scan = build(&s, &caps, None, Some(None), Some(Some("x/.Boot\n")));
        assert!(!scan.sizes.available);
        assert!(scan.sizes.note.contains("diskstats"), "{}", scan.sizes.note);
        assert!(!scan.memory.available);
        assert!(scan.apps.iter().all(|a| a.apk_bytes.is_none() && a.pss_kb.is_none()));
        assert!(findings(&scan).is_empty());
    }

    #[test]
    fn free_space_falls_back_to_df() {
        let ok = |s: &str| BatchResult { code: Some(0), output: s.to_string() };
        let mut r: Vec<BatchResult> = (0..crate::snapshot::COMMANDS.len()).map(|_| ok("")).collect();
        r[0] = ok("[ro.build.version.sdk]: [25]
");
        r[4] = ok("Filesystem 1K-blocks Used Available Use% Mounted on
/dev/block/dm-0 8000 6000 2000 75% /data
");
        let s = Snapshot::from_results("s".into(), r).unwrap();
        let scan = build(&s, &capabilities::assess(&s), None, Some(Some("")), None);
        assert_eq!((scan.data_free_kb, scan.data_total_kb), (Some(2000), Some(8000)));
    }

    #[test]
    fn diskstats_without_a_package_list_is_not_reported_as_zero() {
        // Real output of a freshly booted Android TV 11 emulator.
        let real = "Latency: 0ms [512B Data Write]\nRecent Disk Write Speed data unavailable\n\
                    Data-Free: 9861392K / 10190136K total = 96% free\nFile-based Encryption: true\n";
        let s = snap();
        let scan = build(&s, &capabilities::assess(&s), Some(Some(real)), Some(Some("")), None);
        assert!(!scan.sizes.available);
        assert!(scan.sizes.note.contains("not computed"), "{}", scan.sizes.note);
        assert_eq!(scan.data_free_kb, Some(9_861_392), "free space is still read");
        let mut md = String::new();
        crate::report::scan_markdown(&mut md, &scan);
        assert!(!md.contains("0 MB"), "{md}");
    }

    #[test]
    fn findings_cite_numbers() {
        let s = snap();
        let caps = capabilities::assess(&s);
        let mem = "Total PSS by process:\n    300,000K: org.user.app (pid 5)\n\n";
        let scan = build(&s, &caps, Some(Some(DISKSTATS_OUT)), Some(Some(mem)), Some(Some("")));
        let f = findings(&scan);
        let cache = f.iter().find(|f| f.title.contains("large cache")).unwrap();
        assert!(cache.evidence.contains("com.a 300 MB"), "{}", cache.evidence);
        assert!(f.iter().any(|f| f.title.contains("memory") && f.evidence.contains("org.user.app 292 MB")));
    }
}
