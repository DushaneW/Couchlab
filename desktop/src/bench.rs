//! Repeatable measurements. Each result states what kind of evidence it is:
//! an OS-reported duration (`am start -W`), a host-side wall-clock timing, or
//! renderer counters (`dumpsys gfxinfo`).

use crate::adb::{Adb, AdbError};
use crate::ident::{Component, PackageName};
use crate::inventory::{COUCHLAB_TV_PACKAGE, parse_meminfo, parse_package_list, parse_resolved_component};
use crate::stats::{Summary, summarize};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Evidence {
    /// Value reported by the Android framework itself.
    OsReported,
    /// Measured on the computer; includes USB/Wi-Fi transport time.
    HostTimed,
    /// Counters from the app's own renderer (HWUI) via dumpsys.
    RendererCounters,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LaunchSample {
    pub total_ms: u64,
    pub wait_ms: Option<u64>,
    /// COLD / WARM / HOT on Android 10+, absent on older versions.
    pub launch_state: Option<String>,
}

/// Parse `am start -W` output. `TotalTime` is preferred; very old releases
/// print only `ThisTime`.
pub fn parse_am_start(out: &str) -> Result<LaunchSample, String> {
    let field = |name: &str| out.lines().find_map(|l| l.trim().strip_prefix(name)?.trim().parse::<u64>().ok());
    if let Some(err) = out.lines().find(|l| l.starts_with("Error") || l.contains("Exception")) {
        return Err(err.trim().to_string());
    }
    if let Some(status) = out.lines().find_map(|l| l.trim().strip_prefix("Status:")) {
        let status = status.trim();
        if status != "ok" {
            return Err(format!("launch status {status}"));
        }
    }
    if out.lines().any(|l| l.contains("Activity not started")) {
        return Err("activity was already running; the launch was not cold".into());
    }
    let total_ms = field("TotalTime:").or_else(|| field("ThisTime:")).ok_or("no TotalTime in output")?;
    let launch_state = out.lines().find_map(|l| l.trim().strip_prefix("LaunchState:").map(|s| s.trim().to_string()));
    Ok(LaunchSample { total_ms, wait_ms: field("WaitTime:"), launch_state })
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct FrameStats {
    pub total_frames: u64,
    pub janky_frames: u64,
    pub janky_pct: f64,
    pub p50_ms: Option<u64>,
    pub p90_ms: Option<u64>,
    pub p95_ms: Option<u64>,
    pub p99_ms: Option<u64>,
}

/// Parse the summary block of `dumpsys gfxinfo <pkg>` (Android 6+). When a
/// process has several windows, the first summary (process total) is used.
pub fn parse_gfxinfo(out: &str) -> Option<FrameStats> {
    let num_after = |l: &str, prefix: &str| -> Option<u64> {
        l.trim().strip_prefix(prefix)?.split_whitespace().next()?.trim_end_matches("ms").parse().ok()
    };
    let mut s = FrameStats::default();
    let mut seen_total = false;
    for l in out.lines() {
        if !seen_total {
            if let Some(v) = num_after(l, "Total frames rendered:") {
                s.total_frames = v;
                seen_total = true;
            }
            continue;
        }
        if let Some(rest) = l.trim().strip_prefix("Janky frames:") {
            let mut parts = rest.split_whitespace();
            s.janky_frames = parts.next()?.parse().ok()?;
            s.janky_pct = parts
                .next()
                .and_then(|p| p.trim_matches(|c| c == '(' || c == ')' || c == '%').parse().ok())
                .unwrap_or(0.0);
        } else if let Some(v) = num_after(l, "50th percentile:") {
            s.p50_ms = Some(v);
        } else if let Some(v) = num_after(l, "90th percentile:") {
            s.p90_ms = Some(v);
        } else if let Some(v) = num_after(l, "95th percentile:") {
            s.p95_ms = Some(v);
        } else if let Some(v) = num_after(l, "99th percentile:") {
            s.p99_ms = Some(v);
            break;
        } else if l.trim().starts_with("Total frames rendered:") {
            break;
        }
    }
    seen_total.then_some(s)
}

/// Total PSS in kB from `dumpsys meminfo <pkg>`. Newer releases print an
/// `App Summary` with `TOTAL PSS:`; older ones a `TOTAL` row whose first
/// number is PSS.
pub fn parse_meminfo_pss(out: &str) -> Option<u64> {
    for l in out.lines() {
        let t = l.trim();
        if let Some(rest) = t.strip_prefix("TOTAL PSS:") {
            return rest.split_whitespace().next()?.parse().ok();
        }
    }
    out.lines()
        .map(str::trim)
        .find(|t| t.starts_with("TOTAL ") || t.starts_with("TOTAL\t"))
        .and_then(|t| t.split_whitespace().nth(1)?.parse().ok())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BenchResult {
    AppLaunch {
        package: PackageName,
        /// Pre-installed (system) app; third-party names are redacted in exports.
        is_system: Option<bool>,
        component: String,
        evidence: Evidence,
        warmup_discarded: bool,
        samples: Vec<LaunchSample>,
        failures: Vec<String>,
        summary: Option<Summary>,
        non_cold_runs: usize,
    },
    ShellRoundTrip {
        evidence: Evidence,
        samples_ms: Vec<f64>,
        summary: Option<Summary>,
        /// Median time to start adb on this computer without talking to the
        /// TV (`adb version`). On Windows this alone is tens of milliseconds,
        /// so the TV link is judged by the difference. Absent in 0.2.0 runs.
        #[serde(default)]
        host_overhead_ms: Option<f64>,
    },
    AmbientRender {
        evidence: Evidence,
        duration_s: u64,
        frames: FrameStats,
        pss_kb: Option<u64>,
    },
    MemorySnapshot {
        evidence: Evidence,
        mem_total_kb: Option<u64>,
        mem_available_kb: Option<u64>,
        process_count: Option<usize>,
    },
    /// Frame statistics while D-pad key events move the focus on Couchlab's
    /// own home screen: a proxy for how smoothly this TV draws a menu, not a
    /// measurement of other apps.
    Navigation {
        evidence: Evidence,
        key_events: usize,
        frames: FrameStats,
    },
}

impl BenchResult {
    pub fn key(&self) -> String {
        match self {
            BenchResult::AppLaunch { package, .. } => format!("app_launch:{package}"),
            BenchResult::ShellRoundTrip { .. } => "shell_round_trip".into(),
            BenchResult::AmbientRender { .. } => "ambient_render".into(),
            BenchResult::MemorySnapshot { .. } => "memory_snapshot".into(),
            BenchResult::Navigation { .. } => "navigation".into(),
        }
    }

    /// Values that comparisons operate on (lower is better for all of them).
    pub fn comparable_samples(&self) -> Option<Vec<f64>> {
        match self {
            BenchResult::AppLaunch { samples, .. } => Some(samples.iter().map(|s| s.total_ms as f64).collect()),
            BenchResult::ShellRoundTrip { samples_ms, .. } => Some(samples_ms.clone()),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct BenchOptions {
    pub runs: usize,
    /// Pause after force-stop so the device can settle between launches.
    pub settle: Duration,
}

impl Default for BenchOptions {
    fn default() -> Self {
        Self { runs: 5, settle: Duration::from_millis(1500) }
    }
}

/// Find the activity a user would open from the TV home screen.
pub fn resolve_launch_component(adb: &Adb, pkg: &PackageName) -> Result<Component, AdbError> {
    for category in ["android.intent.category.LEANBACK_LAUNCHER", "android.intent.category.LAUNCHER"] {
        let out = adb.shell(&format!(
            "cmd package resolve-activity --brief -a android.intent.action.MAIN -c {category} {pkg}"
        ))?;
        if let Some(c) = parse_resolved_component(&out) {
            if c.package() == pkg {
                return Ok(c);
            }
        }
    }
    Err(AdbError::Unexpected { what: format!("launch activity of {pkg}"), output: "no launcher activity".into() })
}

fn go_home(adb: &Adb) {
    // Best effort: leaving the app in the foreground does not invalidate the
    // next run because it starts with force-stop.
    let _ = adb.shell("input keyevent KEYCODE_HOME");
}

/// Cold-launch timing: force-stop, settle, `am start -W`, repeated. One extra
/// warm-up launch is performed first and discarded, so the measured runs do
/// not include first-read disk cache effects.
pub fn app_launch(
    adb: &Adb,
    pkg: &PackageName,
    opts: BenchOptions,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<BenchResult, AdbError> {
    app_launch_with(adb, pkg, opts, progress, &|| false)
}

/// Sleeps in short steps so a cancel request is noticed within ~100 ms.
pub fn sleep_unless(d: Duration, cancelled: &dyn Fn() -> bool) -> Result<(), AdbError> {
    let end = Instant::now() + d;
    while Instant::now() < end {
        if cancelled() {
            return Err(AdbError::Cancelled);
        }
        std::thread::sleep((end - Instant::now()).min(Duration::from_millis(100)));
    }
    if cancelled() { Err(AdbError::Cancelled) } else { Ok(()) }
}

/// [`app_launch`] that stops between launches when `cancelled()` turns true.
/// The app is force-stopped either way, so it is not left in the foreground.
pub fn app_launch_with(
    adb: &Adb,
    pkg: &PackageName,
    opts: BenchOptions,
    progress: &mut dyn FnMut(usize, usize),
    cancelled: &dyn Fn() -> bool,
) -> Result<BenchResult, AdbError> {
    let component = resolve_launch_component(adb, pkg)?;
    let is_system = adb.shell("pm list packages -s").ok().map(|o| parse_package_list(&o).contains(pkg));
    let mut samples = Vec::new();
    let mut failures = Vec::new();
    let total = opts.runs + 1;
    for i in 0..total {
        progress(i, total);
        adb.force_stop(pkg)?;
        if let Err(e) = sleep_unless(opts.settle, cancelled) {
            go_home(adb);
            return Err(e);
        }
        // A timed-out `am start -W` can still bring the app up; do not leave it in front.
        let out = adb.shell(&format!("am start -W -n {component}")).inspect_err(|_| {
            let _ = adb.force_stop(pkg);
            go_home(adb);
        })?;
        match parse_am_start(&out) {
            Ok(s) if i > 0 => samples.push(s),
            Ok(_) => {}
            Err(e) => failures.push(e),
        }
        go_home(adb);
    }
    adb.force_stop(pkg)?;
    progress(total, total);
    let values: Vec<f64> = samples.iter().map(|s| s.total_ms as f64).collect();
    let non_cold_runs = samples.iter().filter(|s| s.launch_state.as_deref().is_some_and(|st| st != "COLD")).count();
    Ok(BenchResult::AppLaunch {
        package: pkg.clone(),
        is_system,
        component: component.to_string(),
        evidence: Evidence::OsReported,
        warmup_discarded: true,
        summary: summarize(&values),
        samples,
        failures,
        non_cold_runs,
    })
}

/// Host-side timing of `adb shell true`: the cost of one command round trip.
/// High or erratic values point at a weak Wi-Fi link rather than the TV.
pub fn shell_round_trip(adb: &Adb, runs: usize) -> Result<BenchResult, AdbError> {
    let mut samples_ms = Vec::with_capacity(runs);
    let mut local_ms = Vec::with_capacity(runs);
    for _ in 0..runs {
        let start = Instant::now();
        adb.shell("true")?;
        samples_ms.push(start.elapsed().as_secs_f64() * 1000.0);
        // Interleaved, so both see the same load on this computer.
        let start = Instant::now();
        if adb.version().is_ok() {
            local_ms.push(start.elapsed().as_secs_f64() * 1000.0);
        }
    }
    Ok(BenchResult::ShellRoundTrip {
        evidence: Evidence::HostTimed,
        summary: summarize(&samples_ms),
        samples_ms,
        host_overhead_ms: summarize(&local_ms).map(|s| s.median),
    })
}

pub fn memory_snapshot(adb: &Adb) -> Result<BenchResult, AdbError> {
    let mem = parse_meminfo(&adb.shell("cat /proc/meminfo")?);
    // `ps -A` exists on Android 8+ (toybox); older ps lists all processes by default.
    let ps = adb.shell("ps -A").or_else(|_| adb.shell("ps"));
    let process_count = ps.ok().map(|o| o.lines().skip(1).filter(|l| !l.trim().is_empty()).count());
    Ok(BenchResult::MemorySnapshot {
        evidence: Evidence::OsReported,
        mem_total_kb: mem.get("MemTotal").copied(),
        mem_available_kb: mem.get("MemAvailable").copied(),
        process_count,
    })
}

/// Render the Couchlab ambient scene on the TV for `seconds` and read frame
/// statistics from the app's renderer. Requires the Couchlab TV app.
pub fn ambient_render(adb: &Adb, scene: &str, seconds: u64) -> Result<BenchResult, AdbError> {
    ambient_render_with(adb, scene, seconds, &|| false)
}

pub fn ambient_render_with(
    adb: &Adb,
    scene: &str,
    seconds: u64,
    cancelled: &dyn Fn() -> bool,
) -> Result<BenchResult, AdbError> {
    let scene_ok = !scene.is_empty() && scene.chars().all(|c| c.is_ascii_lowercase() || c == '_');
    if !scene_ok {
        return Err(AdbError::Unexpected { what: "scene id".into(), output: scene.into() });
    }
    // A running instance would only be brought to the front (am start then reports no launch).
    adb.shell(&format!("am force-stop {COUCHLAB_TV_PACKAGE}"))?;
    let start = adb.shell(&format!("am start -W -n {COUCHLAB_TV_PACKAGE}/.AmbientActivity --es scene {scene}"))?;
    parse_am_start(&start).map_err(|e| AdbError::Unexpected { what: "starting ambient scene".into(), output: e })?;
    // Let the first-frame work (shader compilation, bitmap allocation) pass before counting.
    let waited = sleep_unless(Duration::from_secs(2), cancelled)
        .and_then(|_| adb.shell(&format!("dumpsys gfxinfo {COUCHLAB_TV_PACKAGE} reset")))
        .and_then(|_| sleep_unless(Duration::from_secs(seconds), cancelled));
    if let Err(e) = waited {
        go_home(adb);
        return Err(e);
    }
    let gfx = adb.shell(&format!("dumpsys gfxinfo {COUCHLAB_TV_PACKAGE}"))?;
    let frames = parse_gfxinfo(&gfx)
        .ok_or_else(|| AdbError::Unexpected { what: "dumpsys gfxinfo".into(), output: gfx.clone() })?;
    let pss_kb = adb.shell(&format!("dumpsys meminfo {COUCHLAB_TV_PACKAGE}")).ok().and_then(|o| parse_meminfo_pss(&o));
    go_home(adb);
    Ok(BenchResult::AmbientRender { evidence: Evidence::RendererCounters, duration_s: seconds, frames, pss_kb })
}

/// D-pad key codes (19 up, 20 down, 21 left, 22 right) for one pass over the
/// home screen grid; sent with a single `input keyevent` per pass.
const NAV_PASS: &str = "22 22 22 22 20 21 21 21 21 20 22 22 22 19 19 21 21 21";
const NAV_PASSES: usize = 3;

/// Navigation scenario on the Couchlab TV home screen; needs the TV app.
pub fn navigation(adb: &Adb, cancelled: &dyn Fn() -> bool) -> Result<BenchResult, AdbError> {
    // HomeActivity is singleTask: if it is already running, am start only brings it to the
    // front and reports no launch (seen on the Android TV 11 emulator). Start from a clean state.
    adb.shell(&format!("am force-stop {COUCHLAB_TV_PACKAGE}"))?;
    let start = adb.shell(&format!("am start -W -n {COUCHLAB_TV_PACKAGE}/.HomeActivity"))?;
    parse_am_start(&start).map_err(|e| AdbError::Unexpected { what: "opening Couchlab home".into(), output: e })?;
    let run = || -> Result<FrameStats, AdbError> {
        sleep_unless(Duration::from_secs(2), cancelled)?;
        adb.shell(&format!("dumpsys gfxinfo {COUCHLAB_TV_PACKAGE} reset"))?;
        for _ in 0..NAV_PASSES {
            adb.shell(&format!("input keyevent {NAV_PASS}"))?;
            sleep_unless(Duration::from_millis(400), cancelled)?;
        }
        let gfx = adb.shell(&format!("dumpsys gfxinfo {COUCHLAB_TV_PACKAGE}"))?;
        parse_gfxinfo(&gfx).ok_or_else(|| AdbError::Unexpected { what: "dumpsys gfxinfo".into(), output: gfx })
    };
    let frames = run();
    go_home(adb);
    Ok(BenchResult::Navigation {
        evidence: Evidence::RendererCounters,
        key_events: NAV_PASS.split_whitespace().count() * NAV_PASSES,
        frames: frames?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn am_start_variants() {
        let modern = "Starting: Intent { cmp=com.x/.Main }\nStatus: ok\nLaunchState: COLD\nActivity: com.x/.Main\nTotalTime: 812\nWaitTime: 815\nComplete\n";
        let s = parse_am_start(modern).unwrap();
        assert_eq!((s.total_ms, s.wait_ms, s.launch_state.as_deref()), (812, Some(815), Some("COLD")));
        let old = "Starting: Intent { cmp=com.x/.Main }\nStatus: ok\nActivity: com.x/.Main\nThisTime: 700\nTotalTime: 701\nWaitTime: 730\nComplete\n";
        assert_eq!(parse_am_start(old).unwrap().total_ms, 701);
        assert!(parse_am_start("Starting: Intent\nError: Activity class {com.x/.Nope} does not exist.\n").is_err());
        assert!(parse_am_start("Starting: Intent\nStatus: timeout\n").is_err());
        assert!(parse_am_start("Warning: Activity not started, its current task has been brought to the front\nStatus: ok\nTotalTime: 0\n").is_err());
    }

    #[test]
    fn gfxinfo_summary() {
        let out = "Applications Graphics Acceleration Info:\nUptime: 1 Realtime: 1\n\n** Graphics info for pid 4242 [app.couchlab.tv] **\n\nStats since: 123ns\nTotal frames rendered: 300\nJanky frames: 12 (4.00%)\n50th percentile: 9ms\n90th percentile: 14ms\n95th percentile: 17ms\n99th percentile: 33ms\nNumber Missed Vsync: 3\n";
        let f = parse_gfxinfo(out).unwrap();
        assert_eq!((f.total_frames, f.janky_frames), (300, 12));
        assert!((f.janky_pct - 4.0).abs() < 1e-9);
        assert_eq!((f.p50_ms, f.p99_ms), (Some(9), Some(33)));
        assert!(parse_gfxinfo("No process found for: app.couchlab.tv\n").is_none());
    }

    #[test]
    fn meminfo_pss() {
        assert_eq!(
            parse_meminfo_pss(" App Summary\n  TOTAL PSS:    48211            TOTAL RSS:   99000\n"),
            Some(48211)
        );
        assert_eq!(parse_meminfo_pss("        TOTAL    36712    20000\n"), Some(36712));
        assert_eq!(parse_meminfo_pss("No process found\n"), None);
    }
}
