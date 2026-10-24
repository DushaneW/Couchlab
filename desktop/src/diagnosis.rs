//! A diagnosis run: inventory + measurements + findings derived from them.

use crate::adb::{Adb, AdbError};
use crate::bench::{self, BenchOptions, BenchResult};
use crate::capabilities::Platform;
use crate::ident::PackageName;
use crate::inventory;
use crate::store::{iso8601, new_id, unix_now};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Diagnosis {
    pub id: String,
    pub created: String,
    pub couchlab_version: String,
    /// Inventory is stored as JSON so old runs stay readable if fields change.
    pub inventory: serde_json::Value,
    pub results: Vec<BenchResult>,
    /// Measurements that were requested but could not be taken.
    pub errors: Vec<String>,
    pub device_model: String,
    pub device_fingerprint: String,
    /// Storage, memory and start-up apps, when the run included a quick scan.
    #[serde(default)]
    pub scan: Option<crate::scan::QuickScan>,
    /// [`crate::store::device_key`]; absent in runs from 0.2.0.
    #[serde(default)]
    pub device_key: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct DiagnosisRequest {
    pub launch_packages: Vec<PackageName>,
    pub launch_opts: BenchOptions,
    pub shell_runs: usize,
    /// Seconds of ambient rendering; `None` skips the test.
    pub ambient_seconds: Option<u64>,
    /// Include the quick scan (per-app storage, memory, start-up apps).
    pub quick_scan: bool,
    /// Include the navigation scenario on the Couchlab home screen.
    pub navigation: bool,
}

pub fn run(adb: &Adb, req: &DiagnosisRequest, progress: &mut dyn FnMut(&str)) -> Result<Diagnosis, AdbError> {
    run_with(adb, req, progress, &|| false)
}

/// [`run`] that stops at the next safe point once `cancelled()` is true and
/// returns [`AdbError::Cancelled`]; nothing partial is saved.
pub fn run_with(
    adb: &Adb,
    req: &DiagnosisRequest,
    progress: &mut dyn FnMut(&str),
    cancelled: &dyn Fn() -> bool,
) -> Result<Diagnosis, AdbError> {
    let check = || if cancelled() { Err(AdbError::Cancelled) } else { Ok(()) };
    progress("Reading device information");
    let snap = crate::snapshot::Snapshot::read(adb)?;
    let inv = inventory::from_snapshot(&snap);
    let mut results = Vec::new();
    let mut errors = Vec::new();
    let mut scan = None;

    if req.quick_scan {
        check()?;
        progress("Storage, memory and start-up apps");
        match crate::scan::run(adb, &snap) {
            Ok(s) => scan = Some(s),
            Err(e) => errors.push(format!("quick scan: {e}")),
        }
    }
    check()?;
    progress("Memory snapshot");
    match bench::memory_snapshot(adb) {
        Ok(r) => results.push(r),
        Err(e) => errors.push(format!("memory snapshot: {e}")),
    }
    if req.shell_runs > 0 {
        check()?;
        progress("Connection round trip");
        match bench::shell_round_trip(adb, req.shell_runs) {
            Ok(r) => results.push(r),
            Err(e) => errors.push(format!("connection round trip: {e}")),
        }
    }
    for pkg in &req.launch_packages {
        check()?;
        let label = format!("Cold launch of {pkg}");
        progress(&label);
        let mut p = |i: usize, n: usize| progress(&format!("{label} ({i}/{n})"));
        match bench::app_launch_with(adb, pkg, req.launch_opts, &mut p, cancelled) {
            Ok(r) => results.push(r),
            Err(AdbError::Cancelled) => return Err(AdbError::Cancelled),
            Err(e) => errors.push(format!("cold launch of {pkg}: {e}")),
        }
    }
    if let Some(secs) = req.ambient_seconds {
        check()?;
        if inv.couchlab_tv.value().is_some() {
            progress("Ambient scene rendering");
            match bench::ambient_render_with(adb, "low_tide", secs, cancelled) {
                Ok(r) => results.push(r),
                Err(AdbError::Cancelled) => return Err(AdbError::Cancelled),
                Err(e) => errors.push(format!("ambient rendering: {e}")),
            }
        } else {
            errors.push("ambient rendering: the Couchlab TV app is not installed".into());
        }
    }
    if req.navigation {
        check()?;
        if inv.couchlab_tv.value().is_some() {
            progress("Navigation test on the Couchlab home screen");
            match bench::navigation(adb, cancelled) {
                Ok(r) => results.push(r),
                Err(AdbError::Cancelled) => return Err(AdbError::Cancelled),
                Err(e) => errors.push(format!("navigation test: {e}")),
            }
        } else {
            errors.push("navigation test: the Couchlab TV app is not installed".into());
        }
    }

    let model = inv.model.value().cloned().unwrap_or_else(|| "unknown".into());
    let fingerprint = inv.build_fingerprint.value().cloned().unwrap_or_default();
    Ok(Diagnosis {
        id: new_id("diagnosis"),
        created: iso8601(unix_now()),
        couchlab_version: env!("CARGO_PKG_VERSION").into(),
        inventory: serde_json::to_value(&inv)
            .map_err(|e| AdbError::Unexpected { what: "inventory".into(), output: e.to_string() })?,
        results,
        errors,
        device_key: Some(snap.device_key()),
        device_model: model,
        device_fingerprint: fingerprint,
        scan,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Info,
    Notice,
    Warning,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Confidence {
    /// Several consistent samples, or a direct OS value.
    High,
    /// A single sample of a quantity that fluctuates.
    Low,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Finding {
    pub severity: Severity,
    pub title: String,
    pub evidence: String,
    pub confidence: Confidence,
    pub action: String,
}

fn obs<T: serde::de::DeserializeOwned>(inv: &serde_json::Value, key: &str) -> Option<T> {
    let v = inv.get(key)?;
    if v.get("status")?.as_str()? != "observed" {
        return None;
    }
    serde_json::from_value(v.get("value")?.clone()).ok()
}

/// Frame interval of the ambient scene during the rendering test (Motion "Normal").
pub const AMBIENT_FRAME_BUDGET_MS: u64 = 33;

/// Rules are intentionally few and each cites the measurement it uses.
pub fn findings(d: &Diagnosis) -> Vec<Finding> {
    let inv = &d.inventory;
    let mut out = Vec::new();

    if let Some(disk) = obs::<inventory::DiskUsage>(inv, "data_storage") {
        let pct = disk.available_kb as f64 / disk.total_kb.max(1) as f64 * 100.0;
        if disk.available_kb < 1_000_000 || pct < 10.0 {
            out.push(Finding {
                severity: Severity::Warning,
                title: "Little free storage".into(),
                evidence: format!(
                    "{:.2} GB free of {:.2} GB ({pct:.0}%) on /data (df).",
                    disk.available_kb as f64 / 1e6,
                    disk.total_kb as f64 / 1e6
                ),
                confidence: Confidence::High,
                action: "Android slows down and app updates fail when /data is nearly full. Clear the cache of \
                         large apps (Settings → Apps) or uninstall apps you do not use."
                    .into(),
            });
        }
    }

    for r in &d.results {
        match r {
            BenchResult::MemorySnapshot { mem_total_kb: Some(t), mem_available_kb: Some(a), .. } => {
                let pct = *a as f64 / (*t).max(1) as f64 * 100.0;
                if pct < 15.0 {
                    out.push(Finding {
                        severity: Severity::Notice,
                        title: "Low available memory at the time of measurement".into(),
                        evidence: format!(
                            "MemAvailable {} MB of {} MB ({pct:.0}%), single sample.",
                            a / 1024,
                            t / 1024
                        ),
                        confidence: Confidence::Low,
                        action: "Apps will be closed more often and relaunch cold. Re-run after a restart to see \
                                 whether background apps are the cause."
                            .into(),
                    });
                }
            }
            // Starting adb.exe alone costs tens of milliseconds on Windows; that is this
            // computer, not the TV, so it is subtracted before judging the link.
            BenchResult::ShellRoundTrip { summary: Some(s), host_overhead_ms, .. }
                if s.median - host_overhead_ms.unwrap_or(0.0) > 60.0
                    || s.q3 - host_overhead_ms.unwrap_or(0.0) > 150.0 =>
            {
                out.push(Finding {
                    severity: Severity::Info,
                    title: "Slow or unstable connection to the TV".into(),
                    evidence: format!(
                        "adb round trip median {:.0} ms, upper quartile {:.0} ms (host-timed){}.",
                        s.median,
                        s.q3,
                        host_overhead_ms
                            .map(|h| format!("; starting adb on this computer alone takes {h:.0} ms"))
                            .unwrap_or_default()
                    ),
                    confidence: Confidence::High,
                    action: "This affects only Couchlab's link, not the TV itself. Use Ethernet or 5 GHz Wi-Fi for \
                             more stable measurements."
                        .into(),
                });
            }
            BenchResult::AppLaunch { package, summary: Some(s), non_cold_runs, failures, .. } => {
                if s.median > 2500.0 {
                    out.push(Finding {
                        severity: Severity::Notice,
                        title: format!("Slow cold start: {package}"),
                        evidence: format!(
                            "Median {:.0} ms over {} cold launches (am start -W TotalTime).",
                            s.median, s.n
                        ),
                        confidence: Confidence::High,
                        action: "Cold start includes loading the app from storage. Check free storage and memory; \
                                 compare after any change using the same test."
                            .into(),
                    });
                }
                if *non_cold_runs > 0 {
                    out.push(Finding {
                        severity: Severity::Info,
                        title: format!("Some launches of {package} were not cold"),
                        evidence: format!("{non_cold_runs} run(s) reported a launch state other than COLD."),
                        confidence: Confidence::High,
                        action: "The app may keep a process alive after force-stop. Treat this result as optimistic."
                            .into(),
                    });
                }
                if !failures.is_empty() {
                    out.push(Finding {
                        severity: Severity::Info,
                        title: format!("{} launch attempt(s) of {package} failed", failures.len()),
                        evidence: failures.join("; "),
                        confidence: Confidence::High,
                        action: "Failed attempts are excluded from the statistics.".into(),
                    });
                }
            }
            BenchResult::Navigation { frames, .. } if frames.total_frames > 0 && frames.janky_pct > 10.0 => {
                out.push(Finding {
                    severity: Severity::Notice,
                    title: "Menus may not scroll smoothly on this TV".into(),
                    evidence: format!(
                        "{:.1}% janky frames of {} while moving the focus on Couchlab's home screen (dumpsys gfxinfo).",
                        frames.janky_pct, frames.total_frames
                    ),
                    confidence: Confidence::Low,
                    action: "This is measured on Couchlab's own screen as a proxy. Shorter animations (Fast UI) \
                             reduce the work per focus change; compare before and after."
                        .into(),
                });
            }
            // The scene draws at most every 33 ms (the test forces Motion "Normal"), so a frame is
            // late only beyond that. gfxinfo's "janky" counts frames over one 60 Hz refresh (16.7 ms),
            // which every frame of a slow GPU exceeds without any visible stutter at 30 fps.
            BenchResult::AmbientRender { frames, .. }
                if frames.total_frames > 0 && frames.p90_ms.is_some_and(|p| p > AMBIENT_FRAME_BUDGET_MS) =>
            {
                out.push(Finding {
                    severity: Severity::Notice,
                    title: "The ambient scene is too slow on this TV".into(),
                    evidence: format!(
                        "90% of frames took up to {} ms; the scene needs a frame every {AMBIENT_FRAME_BUDGET_MS} ms \
                         (dumpsys gfxinfo, {} frames).",
                        frames.p90_ms.unwrap_or(0),
                        frames.total_frames
                    ),
                    confidence: Confidence::High,
                    action: "In Couchlab TV settings, set Rendering to Automatic or Low power, or pick a still scene."
                        .into(),
                });
            }
            _ => {}
        }
    }

    if let Some(platform) = obs::<Platform>(inv, "tv_platform") {
        let has_saver = obs::<String>(inv, "screensaver").is_some_and(|v| v != "default");
        if platform == Platform::GoogleTv && !has_saver {
            out.push(Finding {
                severity: Severity::Info,
                title: "Screensaver is the Google TV default".into(),
                evidence: "secure/screensaver_components is unset.".into(),
                confidence: Confidence::High,
                action: "Google TV offers no menu for other screensavers; the 'Couchlab ambient screensaver' \
                         profile sets it reversibly."
                    .into(),
            });
        }
        if platform == Platform::AndroidOther {
            out.push(Finding {
                severity: Severity::Warning,
                title: "This device does not report the Android TV feature".into(),
                evidence: "android.software.leanback is missing from pm list features.".into(),
                confidence: Confidence::High,
                action: "Couchlab is designed for Android TV and Google TV; results on other devices are not \
                         representative."
                    .into(),
            });
        }
    }
    if inv.get("display_override").is_some_and(|v| !v.is_null()) {
        out.push(Finding {
            severity: Severity::Info,
            title: "Display size is overridden".into(),
            evidence: "wm size reports an override size.".into(),
            confidence: Confidence::High,
            action: "Some apps scale incorrectly with an override; `adb shell wm size reset` removes it.".into(),
        });
    }
    if let Some(scan) = &d.scan {
        out.extend(crate::scan::findings(scan));
    }
    out.sort_by_key(|f| std::cmp::Reverse(f.severity));
    out
}

/// Display order and labels of inventory fields.
const FIELD_ORDER: &[(&str, &str)] = &[
    ("manufacturer", "Manufacturer"),
    ("model", "Model"),
    ("device", "Device code name"),
    ("tv_platform", "TV platform"),
    ("android_release", "Android version"),
    ("sdk_int", "API level"),
    ("security_patch", "Security patch"),
    ("build_fingerprint", "Build fingerprint"),
    ("platform", "Chipset platform"),
    ("cpu_abi", "CPU ABI"),
    ("display", "Display"),
    ("density_dpi", "Density (dpi)"),
    ("ram_total_kb", "Memory"),
    ("ram_available_kb", "Memory available"),
    ("data_storage", "Storage (/data)"),
    ("packages", "Packages"),
    ("home_activity", "Home app"),
    ("screensaver", "Screensaver"),
    ("fire_os", "Fire OS"),
    ("couchlab_tv", "Couchlab TV app"),
];

fn pretty(key: &str, v: &serde_json::Value) -> String {
    let n = |k: &str| v.get(k).and_then(|x| x.as_u64()).unwrap_or(0);
    let gb = |kb: u64| format!("{:.2} GB", kb as f64 / 1e6);
    match key {
        "display" => format!("{} × {}", n("width"), n("height")),
        "ram_total_kb" | "ram_available_kb" => v.as_u64().map_or(v.to_string(), |kb| format!("{} MB", kb / 1024)),
        "data_storage" => format!("{} free of {}", gb(n("available_kb")), gb(n("total_kb"))),
        "packages" => format!(
            "{} installed ({} pre-installed, {} added by the user), {} disabled",
            n("total"),
            n("system"),
            n("third_party"),
            n("disabled")
        ),
        "tv_platform" => serde_json::from_value::<Platform>(v.clone()).map_or(v.to_string(), |p| p.label().to_string()),
        "screensaver" if v.as_str() == Some("default") => "Device default".into(),
        _ => match v {
            serde_json::Value::String(s) => s.clone(),
            other => other.to_string(),
        },
    }
}

/// Inventory fields in display order as (label, value or None, source or reason).
pub fn observed_fields(inv: &serde_json::Value) -> Vec<(String, Option<String>, String)> {
    FIELD_ORDER
        .iter()
        .filter_map(|(key, label)| {
            let v = inv.get(*key)?;
            let text = |k: &str| v.get(k).and_then(|s| s.as_str()).unwrap_or("").to_string();
            // Only meaningful on Fire TV.
            if *key == "fire_os" && v.get("status")?.as_str()? != "observed" {
                return None;
            }
            Some(match v.get("status")?.as_str()? {
                "observed" => (label.to_string(), Some(pretty(key, v.get("value")?)), text("source")),
                _ => (label.to_string(), None, text("reason")),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(results: Vec<BenchResult>) -> Diagnosis {
        Diagnosis {
            id: "t".into(),
            created: "t".into(),
            couchlab_version: "t".into(),
            inventory: serde_json::json!({}),
            results,
            errors: vec![],
            device_model: "t".into(),
            device_fingerprint: "t".into(),
            scan: None,
            device_key: None,
        }
    }

    #[test]
    fn host_start_up_cost_is_not_blamed_on_the_tv() {
        // Android TV 11 emulator on Windows 11: about 63 ms per adb shell, mostly starting adb.exe.
        let s = crate::stats::summarize(&[59.0, 61.0, 63.0, 96.0, 109.0]).unwrap();
        let rt = |h| BenchResult::ShellRoundTrip {
            evidence: crate::bench::Evidence::HostTimed,
            samples_ms: vec![],
            summary: Some(s.clone()),
            host_overhead_ms: h,
        };
        let slow = |d: &Diagnosis| findings(d).iter().any(|f| f.title.contains("connection"));
        assert!(slow(&with(vec![rt(None)])));
        assert!(!slow(&with(vec![rt(Some(45.0))])));
    }

    #[test]
    fn ambient_frames_are_judged_against_the_scene_budget() {
        let r = |p90| BenchResult::AmbientRender {
            evidence: crate::bench::Evidence::RendererCounters,
            duration_s: 10,
            frames: crate::bench::FrameStats {
                total_frames: 121,
                janky_frames: 121,
                janky_pct: 100.0,
                p50_ms: Some(21),
                p90_ms: Some(p90),
                p95_ms: None,
                p99_ms: None,
            },
            pss_kb: None,
        };
        let flagged = |d: &Diagnosis| findings(d).iter().any(|f| f.title.contains("ambient"));
        // 100% "janky" by gfxinfo's 60 Hz rule (emulator, software GPU) but within the 33 ms the scene needs.
        assert!(!flagged(&with(vec![r(25)])));
        assert!(flagged(&with(vec![r(48)])));
    }
}
