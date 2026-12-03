//! End-to-end tests of the desktop core against `couchlab-fake-adb`, a
//! stateful simulated device. These do not touch real hardware.

use couchlab::adb::{Adb, AdbError};
use couchlab::bench::{BenchOptions, BenchResult};
use couchlab::diagnosis::{self, DiagnosisRequest, Severity};
use couchlab::ident::{Component, Namespace, PackageName, SettingKey};
use couchlab::optimizer::{self, Change, EntryStatus, Journal, Prior};
use couchlab::report::{self, ReportOptions};
use couchlab::store::{Kind, Store};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::time::Duration;

struct Env {
    dir: PathBuf,
    adb: Adb,
    store: Store,
}

impl Env {
    fn new(name: &str, tweak: impl FnOnce(&mut Value)) -> Self {
        let dir = std::env::temp_dir().join(format!("couchlab-it-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/sim-google-tv.json");
        let mut state: Value = serde_json::from_slice(&std::fs::read(fixture).unwrap()).unwrap();
        tweak(&mut state);
        std::fs::write(dir.join("fake-adb-state.json"), serde_json::to_vec_pretty(&state).unwrap()).unwrap();
        let exe = dir.join(if cfg!(windows) { "adb.exe" } else { "adb" });
        link_or_copy(Path::new(env!("CARGO_BIN_EXE_couchlab-fake-adb")), &exe);
        let store = Store::open(dir.join("data")).unwrap();
        let mut adb = Adb::new(exe);
        adb.timeout = Duration::from_secs(10);
        Env { dir, adb, store }
    }

    fn device(&self) -> Adb {
        couchlab::select_device(&self.adb, None).unwrap()
    }

    fn state(&self) -> Value {
        serde_json::from_slice(&std::fs::read(self.dir.join("fake-adb-state.json")).unwrap()).unwrap()
    }

    fn shell_log(&self) -> String {
        std::fs::read_to_string(self.dir.join("fake-adb-state.log")).unwrap_or_default()
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn link_or_copy(src: &Path, dst: &Path) {
    #[cfg(unix)]
    {
        if std::os::unix::fs::symlink(src, dst).is_ok() {
            return;
        }
    }
    std::fs::copy(src, dst).unwrap();
}

fn pkg(s: &str) -> PackageName {
    PackageName::parse(s).unwrap()
}

fn fast() -> BenchOptions {
    BenchOptions { runs: 5, settle: Duration::ZERO }
}

#[test]
fn no_device_gives_actionable_message() {
    let env = Env::new("nodev", |s| s["devices"] = serde_json::json!([]));
    let err = couchlab::select_device(&env.adb, None).unwrap_err().to_string();
    assert!(err.contains("USB debugging"), "{err}");
}

#[test]
fn unauthorized_device_explains_the_prompt() {
    let env = Env::new("unauth", |s| s["devices"][0]["state"] = "unauthorized".into());
    let err = couchlab::select_device(&env.adb, None).unwrap_err().to_string();
    assert!(err.contains("Allow USB debugging"), "{err}");
}

#[test]
fn multiple_devices_require_a_choice() {
    let env = Env::new("multi", |s| {
        s["devices"] = serde_json::json!([
            {"serial": "SIMTV0001", "state": "device"},
            {"serial": "192.168.1.30:5555", "state": "device"}
        ])
    });
    let err = couchlab::select_device(&env.adb, None).unwrap_err().to_string();
    assert!(err.contains("Several devices"), "{err}");
    let serial = couchlab::ident::Serial::parse("SIMTV0001").unwrap();
    assert!(couchlab::select_device(&env.adb, Some(&serial)).is_ok());
}

#[test]
fn inventory_reports_values_and_sources() {
    let env = Env::new("inv", |_| {});
    let inv = couchlab::inventory::collect(&env.device()).unwrap();
    assert_eq!(inv.model.value().map(String::as_str), Some("Sim Google TV"));
    assert_eq!(inv.sdk_int.value(), Some(&31));
    assert_eq!(inv.display.value().map(|s| (s.width, s.height)), Some((1920, 1080)));
    assert_eq!(inv.ram_available_kb.value(), Some(&640_000));
    assert_eq!(inv.tv_platform.value(), Some(&couchlab::capabilities::Platform::GoogleTv));
    assert_eq!(inv.couchlab_tv.value().map(String::as_str), Some("0.1.0 (version code 1)"));
    assert_eq!(inv.screensaver.value().map(String::as_str), Some("default"), "unset means the device default");
}

#[test]
fn failing_commands_become_unavailable_fields_not_errors() {
    let env = Env::new("invfail", |s| {
        s["fail"] = serde_json::json!({ "cat /proc/meminfo": "cat: /proc/meminfo: Permission denied", "df -k /data": "df: denied" });
    });
    let inv = couchlab::inventory::collect(&env.device()).unwrap();
    let v = serde_json::to_value(&inv).unwrap();
    assert_eq!(v["ram_total_kb"]["status"], "unavailable");
    assert!(v["ram_total_kb"]["reason"].as_str().unwrap().contains("Permission denied"));
    assert_eq!(v["data_storage"]["status"], "unavailable");
    assert_eq!(v["model"]["status"], "observed");
}

#[test]
fn hung_device_command_times_out() {
    let env = Env::new("hang", |s| s["delay_ms"] = serde_json::json!({ "true": 60_000 }));
    let mut adb = env.device();
    adb.timeout = Duration::from_millis(300);
    let start = std::time::Instant::now();
    let err = adb.shell("true").unwrap_err();
    assert!(matches!(err, AdbError::Timeout { .. }), "{err}");
    // The bound is loose because process start-up on Windows (antivirus scan of
    // the freshly copied simulator) can take seconds under parallel tests; what
    // matters is that the 60 s hang was not waited for.
    assert!(start.elapsed() < Duration::from_secs(15), "{:?}", start.elapsed());
}

#[test]
fn missing_adb_executable_is_reported() {
    let adb = Adb::new(PathBuf::from("/nonexistent/couchlab/adb"));
    assert!(matches!(adb.devices().unwrap_err(), AdbError::Spawn(_)));
}

#[test]
fn cold_launch_benchmark_discards_warmup() {
    let env = Env::new("launch", |_| {});
    let r = couchlab::bench::app_launch(&env.device(), &pkg("com.google.android.youtube.tv"), fast(), &mut |_, _| {})
        .unwrap();
    let BenchResult::AppLaunch { samples, summary, is_system, component, .. } = r else { panic!() };
    // Fixture sequence: 1900 (warm-up, discarded), then 1240, 1310, 1275, 1290, 1350.
    assert_eq!(samples.iter().map(|s| s.total_ms).collect::<Vec<_>>(), [1240, 1310, 1275, 1290, 1350]);
    assert_eq!(summary.unwrap().median, 1290.0);
    assert_eq!(is_system, Some(true));
    assert_eq!(component, "com.google.android.youtube.tv/.app.home.TvShell");
    let log = env.shell_log();
    assert_eq!(log.matches("am force-stop com.google.android.youtube.tv").count(), 7);
}

#[test]
fn launch_of_app_without_tv_entry_fails_cleanly() {
    let env = Env::new("nolaunch", |_| {});
    let err = couchlab::bench::app_launch(&env.device(), &pkg("com.example.vendor.analytics"), fast(), &mut |_, _| {})
        .unwrap_err();
    assert!(err.to_string().contains("no launcher activity"), "{err}");
}

#[test]
fn diagnosis_produces_findings_and_report() {
    let env = Env::new("diag", |_| {});
    let req = DiagnosisRequest {
        launch_packages: vec![pkg("org.example.mediaplayer"), pkg("com.google.android.youtube.tv")],
        launch_opts: fast(),
        shell_runs: 3,
        ambient_seconds: Some(0),
        ..Default::default()
    };
    let d = diagnosis::run(&env.device(), &req, &mut |_| {}).unwrap();
    assert!(d.errors.is_empty(), "{:?}", d.errors);
    assert_eq!(d.results.len(), 5);
    let findings = diagnosis::findings(&d);
    let titles: Vec<_> = findings.iter().map(|f| f.title.as_str()).collect();
    assert!(titles.contains(&"Little free storage"), "{titles:?}");
    assert!(titles.iter().any(|t| t.starts_with("Slow cold start: org.example.mediaplayer")), "{titles:?}");
    assert!(titles.contains(&"Screensaver is the Google TV default"), "{titles:?}");
    assert_eq!(findings[0].severity, Severity::Warning);

    let md = report::markdown(&d, ReportOptions::default());
    assert!(!md.contains("SIMTV0001"), "serial leaked");
    assert!(!md.contains("org.example.mediaplayer"), "third-party package leaked");
    assert!(md.contains("third-party app #1"));
    assert!(md.contains("com.google.android.youtube.tv"), "system apps stay named");
    assert!(md.contains("median 3010 ms"), "{md}");
    assert!(md.contains("## Limitations"));
    let full = report::markdown(&d, ReportOptions { include_identifiers: true });
    assert!(full.contains("org.example.mediaplayer") && full.contains("SIMTV0001"));
    let key = d.device_key.clone().unwrap();
    assert!(!report::json(&d, ReportOptions::default()).contains(&key), "device key leaked");
    assert!(report::json(&d, ReportOptions { include_identifiers: true }).contains(&key));

    env.store.save(Kind::Run, &d.id, &d).unwrap();
    let back: diagnosis::Diagnosis = env.store.load(Kind::Run, &d.id).unwrap();
    assert_eq!(back.results.len(), 5);
}

#[test]
fn before_after_comparison_detects_change() {
    let env = Env::new("compare", |_| {});
    let req = DiagnosisRequest {
        launch_packages: vec![pkg("org.example.mediaplayer")],
        launch_opts: fast(),
        ..Default::default()
    };
    let before = diagnosis::run(&env.device(), &req, &mut |_| {}).unwrap();
    // Make the simulated app faster, as if a change had helped.
    let mut s = env.state();
    s["launch_ms"]["org.example.mediaplayer"] = serde_json::json!([2000, 1500, 1520, 1490, 1510, 1505]);
    s["launch_counter/org.example.mediaplayer"] = 0.into();
    std::fs::write(env.dir.join("fake-adb-state.json"), serde_json::to_vec(&s).unwrap()).unwrap();
    let after = diagnosis::run(&env.device(), &req, &mut |_| {}).unwrap();
    let md = report::compare_markdown(&before, &after);
    assert!(md.contains("| faster |"), "{md}");
}

#[test]
fn quick_scan_is_one_round_trip_and_finds_large_caches() {
    let env = Env::new("quickscan", |_| {});
    let adb = env.device();
    let snap = couchlab::snapshot::Snapshot::read(&adb).unwrap();
    let calls_before = std::fs::read_to_string(env.dir.join("fake-adb-state.calls")).unwrap().lines().count();
    let scan = couchlab::scan::run(&adb, &snap).unwrap();
    let calls = std::fs::read_to_string(env.dir.join("fake-adb-state.calls")).unwrap().lines().count();
    assert_eq!(calls - calls_before, 1, "quick scan must be a single adb invocation");
    assert!(scan.sizes.available && scan.memory.available && scan.boot.available);
    let player = scan.apps.iter().find(|a| a.package.as_str() == "org.example.mediaplayer").unwrap();
    assert_eq!(player.cache_bytes, Some(400_000_000));
    assert!(!player.system && player.tv_app && !player.starts_at_boot);
    let gms = scan.apps.iter().find(|a| a.package.as_str() == "com.google.android.gms").unwrap();
    assert_eq!(gms.pss_kb, Some(210_000));
    assert!(gms.starts_at_boot);
    assert_eq!(scan.data_free_kb, Some(616_384));
    let f = couchlab::scan::findings(&scan);
    let cache = f.iter().find(|f| f.title == "Apps with a large cache").expect("large cache finding");
    assert!(cache.evidence.starts_with("org.example.mediaplayer 400 MB"), "{}", cache.evidence);
}

#[test]
fn quick_scan_on_old_android_explains_missing_columns() {
    let env = Env::new("quickscan-old", |s| s["props"]["ro.build.version.sdk"] = "25".into());
    let adb = env.device();
    let snap = couchlab::snapshot::Snapshot::read(&adb).unwrap();
    let scan = couchlab::scan::run(&adb, &snap).unwrap();
    assert!(!scan.sizes.available && scan.sizes.note.contains("8.0"), "{}", scan.sizes.note);
    assert!(!scan.boot.available && scan.boot.note.contains("11"), "{}", scan.boot.note);
    assert!(scan.memory.available);
    let log = env.shell_log();
    assert!(!log.contains("diskstats") && !log.contains("query-receivers"), "unsupported commands must not be sent");
}

#[test]
fn deep_scan_includes_scan_and_navigation() {
    let env = Env::new("deep", |_| {});
    let req = DiagnosisRequest { quick_scan: true, navigation: true, ..Default::default() };
    let d = diagnosis::run(&env.device(), &req, &mut |_| {}).unwrap();
    assert!(d.errors.is_empty(), "{:?}", d.errors);
    assert!(d.scan.is_some());
    let nav = d.results.iter().find(|r| r.key() == "navigation").expect("navigation result");
    let v = serde_json::to_value(nav).unwrap();
    assert_eq!(v["key_events"], 54);
    assert_eq!(v["frames"]["total_frames"], 300);
    assert!(env.shell_log().contains("input keyevent 22 22"), "key events are sent in one command per pass");
    let md = report::markdown(&d, ReportOptions::default());
    assert!(md.contains("## Storage, memory and start-up apps"), "{md}");
    assert!(md.contains("Navigation on the Couchlab home screen"));
    assert!(!md.contains("org.example.mediaplayer"), "user-installed app names are redacted in the scan table too");
}

#[test]
fn a_running_diagnosis_can_be_cancelled() {
    let env = Env::new("cancel", |_| {});
    let req = DiagnosisRequest {
        launch_packages: vec![pkg("com.google.android.youtube.tv"), pkg("org.example.mediaplayer")],
        launch_opts: BenchOptions { runs: 5, settle: Duration::from_millis(300) },
        ..Default::default()
    };
    // Cancel as soon as the first launch test announces itself.
    let started = std::cell::Cell::new(false);
    let mut progress = |s: &str| {
        if s.starts_with("Cold launch") {
            started.set(true);
        }
    };
    let err = diagnosis::run_with(&env.device(), &req, &mut progress, &|| started.get()).unwrap_err();
    assert!(matches!(err, couchlab::adb::AdbError::Cancelled), "{err}");
    let log = env.shell_log();
    assert!(!log.contains("am start -W"), "no launch may happen after cancelling:\n{log}");
    assert!(log.contains("am force-stop com.google.android.youtube.tv"), "the app is left stopped");
}

#[test]
fn re_enabling_an_app_is_journaled_and_reversible() {
    let env = Env::new("enable", |s| s["packages"]["com.example.vendor.promo"]["enabled"] = false.into());
    let adb = env.device();
    let items =
        optimizer::plan(&adb, vec![Change::EnablePackage { package: pkg("com.example.vendor.promo") }]).unwrap();
    assert!(items[0].blocked.is_none() && !items[0].no_op);
    let out = optimizer::apply(&adb, &env.store, &items, "m", "fp").unwrap();
    assert_eq!(out.journal.entries[0].status, EntryStatus::Applied);
    assert!(out.journal.entries[0].verified);
    assert_eq!(env.state()["packages"]["com.example.vendor.promo"]["enabled"], true);
    optimizer::restore(&adb, &env.store, &out.journal.id).unwrap();
    assert_eq!(env.state()["packages"]["com.example.vendor.promo"]["enabled"], false, "undo disables it again");
}

#[test]
fn profiles_are_assessed_against_the_device() {
    use couchlab::optimizer::Availability;
    let env = Env::new("fits", |_| {});
    let adb = env.device();
    let snap = couchlab::snapshot::Snapshot::read(&adb).unwrap();
    let fits = optimizer::assess_profiles(&adb, &snap).unwrap();
    let fit = |id: &str| fits.iter().find(|f| f.id == id).unwrap().clone();
    assert_eq!(fit("balanced").availability, Availability::Available);
    assert!(fit("fast-ui").reversible && !fit("fast-ui").one_time);
    assert!(fit("low-memory").one_time);
    assert_eq!(fit("ambient").availability, Availability::Available);
    // The simulated TV does not offer Couchlab as a home candidate yet.
    let home = fit("clean-home");
    assert_eq!(home.availability, Availability::Unavailable);
    assert!(home.reason.unwrap().contains("Offer Couchlab as home screen"));
    assert!(home.experimental);

    let fire = Env::new("fits-fire", |s| {
        s["props"]["ro.product.manufacturer"] = "Amazon".into();
        s["props"]["ro.build.mktg.fireos"] = "Fire OS 8.1.0.3".into();
    });
    let snap = couchlab::snapshot::Snapshot::read(&fire.device()).unwrap();
    let fits = optimizer::assess_profiles(&fire.device(), &snap).unwrap();
    let ambient = fits.iter().find(|f| f.id == "ambient").unwrap();
    assert_eq!(ambient.availability, Availability::Unavailable);
    assert!(ambient.reason.as_ref().unwrap().contains("Fire OS 8.1"));
}

#[test]
fn partial_restore_undoes_only_the_chosen_entries() {
    let env = Env::new("partial", |_| {});
    let adb = env.device();
    let mut changes = optimizer::find_profile("fast-ui").unwrap().changes;
    changes.push(disable("com.example.vendor.promo"));
    let items = optimizer::plan(&adb, changes).unwrap();
    let j = optimizer::apply(&adb, &env.store, &items, "Sim", "fp").unwrap().journal;
    assert!(j.device_key.as_deref().unwrap().starts_with("tv-"));
    assert_eq!(j.restorable(), vec![0, 1, 2, 3]);
    let promo = 3;
    let r = optimizer::restore_entries(&adb, &env.store, &j.id, Some(&[promo])).unwrap();
    assert_eq!(r.entries[promo].status, EntryStatus::Restored);
    assert_eq!(r.entries[0].status, EntryStatus::Applied, "other entries stay applied");
    assert!(r.restored_at.is_none(), "the journal still has changes to undo");
    assert_eq!(env.state()["packages"]["com.example.vendor.promo"]["enabled"], true);
    assert_eq!(env.state()["settings"]["global/window_animation_scale"], "0.5");
    let r = optimizer::restore(&adb, &env.store, &j.id).unwrap();
    assert!(r.restored_at.is_some());
    assert_eq!(env.state()["settings"]["global/window_animation_scale"], "1.0");
    assert!(optimizer::restore_entries(&adb, &env.store, &j.id, Some(&[9])).is_err());
}

#[test]
fn unreviewed_settings_are_refused_even_through_the_api_types() {
    let env = Env::new("unreviewed", |_| {});
    let change = Change::SetSetting {
        namespace: Namespace::Global,
        key: SettingKey::parse("adb_enabled").unwrap(),
        value: "0".into(),
    };
    let items = optimizer::plan(&env.device(), vec![change]).unwrap();
    assert!(items[0].blocked.as_ref().unwrap().contains("reviewed"));
    let j = optimizer::apply(&env.device(), &env.store, &items, "Sim", "fp").unwrap().journal;
    assert_eq!(j.entries[0].status, EntryStatus::Skipped);
    assert!(!env.shell_log().contains("settings put global adb_enabled"));
}

#[test]
fn undoing_a_home_change_that_never_showed_still_hands_the_role_back() {
    // Android TV 11 emulator: set-home-activity made Couchlab the HOME role holder, but Home
    // still resolved to the system launcher, so the change looked like a no-op.
    let env = Env::new("homerole", |_| {});
    let adb = env.device();
    let launcher = "com.google.android.apps.tv.launcherx/.home.HomeActivity";
    let journal = Journal {
        id: "20261024T000000Z-home-000000".into(),
        created: "t".into(),
        device_model: "Sim".into(),
        device_fingerprint: "fp".into(),
        entries: vec![optimizer::JournalEntry {
            change: Change::SetHomeActivity { component: Component::parse("app.couchlab.tv/.HomeAlias").unwrap() },
            prior: Some(Prior::Home { component: Some(Component::parse(launcher).unwrap()) }),
            status: EntryStatus::Applied,
            verified: false,
            message: String::new(),
            at: "t".into(),
        }],
        restored_at: None,
        device_key: None,
    };
    env.store.save(Kind::Journal, &journal.id, &journal).unwrap();
    let r = optimizer::restore(&adb, &env.store, &journal.id).unwrap();
    assert_eq!(r.entries[0].status, EntryStatus::Restored);
    assert!(env.shell_log().contains(&format!("pm set-home-activity --user 0 {launcher}")), "{}", env.shell_log());
}

#[test]
fn wallpapers_go_through_the_tv_apps_provider_on_android_10_and_later() {
    let env = Env::new("wallpaper", |s| s["packages"]["app.couchlab.tv"]["version_code"] = 3.into());
    let adb = env.device();
    let img = env.dir.join("w.png");
    std::fs::write(&img, b"\x89PNG\r\n\x1a\nimage").unwrap();
    let to = couchlab::companion::send_wallpaper(&adb, Some(30), &img, "holiday", "png").unwrap();
    assert_eq!(to, "content://app.couchlab.tv.wallpapers/holiday.png");
    assert_eq!(env.state()["wallpapers"][0]["from"], "/data/local/tmp/couchlab-upload.png");
    assert!(env.shell_log().contains("rm -f /data/local/tmp/couchlab-upload.png"), "the staged copy is removed");
    // Android 9: the old way into the app's folder still works there.
    let old = couchlab::companion::send_wallpaper(&adb, Some(28), &img, "holiday", "png").unwrap();
    assert!(old.starts_with("/sdcard/Android/data/app.couchlab.tv/files/wallpapers/"));
    // A TV app from before 0.3.0 has no provider: explained, not silently ignored.
    let older = Env::new("wallpaper-old", |_| {});
    let err = couchlab::companion::send_wallpaper(&older.device(), Some(30), &img, "x", "png").unwrap_err();
    assert!(err.to_string().contains("Update the Couchlab TV app"), "{err}");
    assert!(couchlab::companion::send_wallpaper(&adb, Some(30), &img, "../x", "png").is_err());
}

#[test]
fn old_profile_ids_still_work() {
    assert_eq!(optimizer::find_profile("shorter-animations").unwrap().id, "fast-ui");
    assert_eq!(optimizer::find_profile("couchlab-screensaver").unwrap().id, "ambient");
    assert_eq!(optimizer::find_profile("couchlab-home").unwrap().id, "clean-home");
    assert!(optimizer::find_profile("nope").is_none());
}

fn disable(p: &str) -> Change {
    Change::DisablePackage { package: pkg(p) }
}

#[test]
fn plan_blocks_protected_home_and_keyboard() {
    let env = Env::new("plan", |_| {});
    let items = optimizer::plan(
        &env.device(),
        vec![
            disable("com.google.android.gms"),
            disable("com.google.android.apps.tv.launcherx"),
            disable("com.google.android.leanback.ime"),
            disable("com.mediatek.tvinput"),
            disable("com.not.installed"),
            disable("com.example.vendor.promo"),
            disable("com.example.vendor.analytics"),
            disable("org.example.mediaplayer"),
        ],
    )
    .unwrap();
    let blocked: Vec<_> = items.iter().map(|i| i.blocked.is_some()).collect();
    assert_eq!(blocked, [true, true, true, true, true, false, false, false]);
    assert!(items[1].blocked.as_ref().unwrap().contains("home screen"));
    use optimizer::Risk::*;
    assert_eq!(items[5].risk, Medium);
    assert_eq!(items[6].risk, High);
    assert_eq!(items[7].risk, Low);
    assert!(!env.shell_log().contains("disable-user"), "planning must not change anything");
}

#[test]
fn apply_and_restore_round_trip_is_verified() {
    let env = Env::new("roundtrip", |_| {});
    let adb = env.device();
    let original = env.state();
    let mut changes = vec![disable("com.example.vendor.promo"), disable("com.google.android.gms")];
    changes.extend(optimizer::find_profile("shorter-animations").unwrap().changes);
    let items = optimizer::plan(&adb, changes).unwrap();
    let out = optimizer::apply(&adb, &env.store, &items, "Sim", "fp").unwrap();
    let j = &out.journal;
    let statuses: Vec<_> = j.entries.iter().map(|e| (e.status, e.verified)).collect();
    assert_eq!(
        statuses,
        [
            (EntryStatus::Applied, true),
            (EntryStatus::Skipped, false),
            (EntryStatus::Applied, true),
            (EntryStatus::Applied, true),
            (EntryStatus::Applied, true),
        ]
    );
    assert!(!env.shell_log().contains("disable-user --user 0 com.google.android.gms"));
    let s = env.state();
    assert_eq!(s["packages"]["com.example.vendor.promo"]["enabled"], false);
    assert_eq!(s["settings"]["global/window_animation_scale"], "0.5");
    assert_eq!(s["settings"]["global/animator_duration_scale"], "0.5");

    // The journal on disk must match what was returned.
    let saved: Journal = env.store.load(Kind::Journal, &j.id).unwrap();
    assert_eq!(saved.entries.len(), 5);

    let restored = optimizer::restore(&adb, &env.store, &j.id).unwrap();
    assert!(restored.restored_at.is_some());
    let after = env.state();
    assert_eq!(after["packages"], original["packages"]);
    assert_eq!(after["settings"], original["settings"], "keys that did not exist must be deleted again");
    for e in &restored.entries {
        assert!(matches!(e.status, EntryStatus::Restored | EntryStatus::Skipped), "{:?}", e);
    }
}

#[test]
fn restore_does_not_overwrite_later_external_changes() {
    let env = Env::new("external", |_| {});
    let adb = env.device();
    let change = Change::SetSetting {
        namespace: Namespace::Global,
        key: SettingKey::parse("window_animation_scale").unwrap(),
        value: "0.5".into(),
    };
    let items = optimizer::plan(&adb, vec![change]).unwrap();
    let j = optimizer::apply(&adb, &env.store, &items, "Sim", "fp").unwrap().journal;
    // The user changes it again on the TV afterwards.
    adb.shell("settings put global window_animation_scale 1.5").unwrap();
    let r = optimizer::restore(&adb, &env.store, &j.id).unwrap();
    assert_eq!(r.entries[0].status, EntryStatus::RestoreSkipped);
    assert_eq!(env.state()["settings"]["global/window_animation_scale"], "1.5");
}

#[test]
fn refused_disable_is_recorded_as_failed() {
    let env = Env::new("refuse", |s| s["refuse_disable"] = serde_json::json!(["com.example.vendor.analytics"]));
    let adb = env.device();
    let items = optimizer::plan(&adb, vec![disable("com.example.vendor.analytics")]).unwrap();
    let j = optimizer::apply(&adb, &env.store, &items, "Sim", "fp").unwrap().journal;
    assert_eq!(j.entries[0].status, EntryStatus::Failed);
    assert!(j.entries[0].message.contains("protected package"), "{}", j.entries[0].message);
    // Failed entries are not "restored" — there is nothing to undo.
    let r = optimizer::restore(&adb, &env.store, &j.id).unwrap();
    assert_eq!(r.entries[0].status, EntryStatus::Failed);
    assert_eq!(env.state()["packages"]["com.example.vendor.analytics"]["enabled"], true);
}

#[test]
fn skipped_entries_reach_the_saved_journal() {
    let env = Env::new("skipsave", |_| {});
    let adb = env.device();
    let items = optimizer::plan(&adb, vec![disable("org.example.not.installed")]).unwrap();
    let j = optimizer::apply(&adb, &env.store, &items, "Sim", "fp").unwrap().journal;
    assert_eq!(j.entries[0].status, EntryStatus::Skipped);
    let saved: Journal = env.store.load(Kind::Journal, &j.id).unwrap();
    assert_eq!(saved.entries.len(), 1);
}

#[test]
fn pending_entry_from_a_crash_is_restored() {
    let env = Env::new("crash", |_| {});
    let adb = env.device();
    // Simulate: journal written as pending, change made, process died.
    adb.shell("pm disable-user --user 0 com.example.vendor.promo").unwrap();
    let journal = Journal {
        id: "20260101T000000Z-crash-000000".into(),
        created: "2026-01-01T00:00:00Z".into(),
        device_model: "Sim".into(),
        device_fingerprint: "fp".into(),
        entries: vec![optimizer::JournalEntry {
            change: disable("com.example.vendor.promo"),
            prior: Some(Prior::PackageEnabled { enabled: true }),
            status: EntryStatus::Pending,
            verified: false,
            message: String::new(),
            at: "t".into(),
        }],
        restored_at: None,
        device_key: None,
    };
    env.store.save(Kind::Journal, &journal.id, &journal).unwrap();
    let r = optimizer::restore(&adb, &env.store, &journal.id).unwrap();
    assert_eq!(r.entries[0].status, EntryStatus::Restored);
    assert_eq!(env.state()["packages"]["com.example.vendor.promo"]["enabled"], true);
}

#[test]
fn home_activity_requires_capability_and_candidate() {
    let comp = Component::parse("app.couchlab.tv/.HomeAlias").unwrap();
    let change = Change::SetHomeActivity { component: comp.clone() };

    let env = Env::new("home-nocap", |s| s["supports_set_home"] = false.into());
    let items = optimizer::plan(&env.device(), vec![change.clone()]).unwrap();
    assert!(items[0].blocked.as_ref().unwrap().contains("set-home-activity"));

    let env = Env::new("home-nocand", |_| {});
    let items = optimizer::plan(&env.device(), vec![change.clone()]).unwrap();
    assert!(items[0].blocked.as_ref().unwrap().contains("Offer Couchlab as home screen"));

    let env = Env::new("home-ok", |s| {
        s["home_candidates"].as_array_mut().unwrap().push("app.couchlab.tv/.HomeAlias".into());
    });
    let adb = env.device();
    let items = optimizer::plan(&adb, vec![change]).unwrap();
    assert!(items[0].blocked.is_none());
    let j = optimizer::apply(&adb, &env.store, &items, "Sim", "fp").unwrap().journal;
    assert_eq!((j.entries[0].status, j.entries[0].verified), (EntryStatus::Applied, true));
    assert_eq!(env.state()["home"], "app.couchlab.tv/.HomeAlias");
    optimizer::restore(&adb, &env.store, &j.id).unwrap();
    assert_eq!(env.state()["home"], "com.google.android.apps.tv.launcherx/.home.HomeActivity");
}

#[test]
fn tampered_journal_is_rejected() {
    let env = Env::new("tamper", |_| {});
    let path = env.store.path(Kind::Journal, "20260101T000000Z-x-000000").unwrap();
    std::fs::write(
        &path,
        r#"{"id":"x","created":"t","device_model":"m","device_fingerprint":"f","restored_at":null,
            "entries":[{"change":{"type":"disable_package","package":"com.x;reboot"},
            "prior":{"type":"package_enabled","enabled":true},"status":"applied","verified":true,"message":"","at":"t"}]}"#,
    )
    .unwrap();
    assert!(optimizer::restore(&env.device(), &env.store, "20260101T000000Z-x-000000").is_err());
    assert!(!env.shell_log().contains("reboot"));
}

#[test]
fn wireless_connect_and_pair() {
    let env = Env::new("net", |_| {});
    let hp = couchlab::ident::HostPort::parse("192.168.1.30", Some(5555)).unwrap();
    assert!(env.adb.connect(&hp).unwrap().starts_with("connected to"));
    let pair_target = couchlab::ident::HostPort::parse("192.168.1.30:37123", None).unwrap();
    assert!(env.adb.pair(&pair_target, "123456").is_ok());
    assert!(env.adb.pair(&pair_target, "000000").is_err());
    assert!(env.adb.pair(&pair_target, "12a456").is_err(), "non-numeric codes are rejected before adb runs");

    let refused = Env::new("net-refused", |s| s["connect_ok"] = false.into());
    let err = refused.adb.connect(&hp).unwrap_err().to_string();
    assert!(err.contains("Connection refused"), "{err}");
}

#[test]
fn snapshot_costs_one_adb_round_trip() {
    let env = Env::new("batch", |_| {});
    let adb = env.device();
    let calls = || std::fs::read_to_string(env.dir.join("fake-adb-state.calls")).unwrap_or_default().lines().count();
    let before = calls();
    let inv = couchlab::inventory::collect(&adb).unwrap();
    assert_eq!(calls() - before, 1, "inventory must be one batched adb call");
    assert_eq!(inv.model.value().map(String::as_str), Some("Sim Google TV"));
    let before = calls();
    optimizer::plan(&adb, optimizer::find_profile("shorter-animations").unwrap().changes).unwrap();
    assert_eq!(calls() - before, 2, "plan = snapshot + one batch of settings reads");
}

#[test]
fn batched_inventory_still_reports_individual_failures() {
    let env =
        Env::new("batchfail", |s| s["fail"] = serde_json::json!({ "df -k /data": "df: /data: Permission denied" }));
    let v = serde_json::to_value(couchlab::inventory::collect(&env.device()).unwrap()).unwrap();
    assert_eq!(v["data_storage"]["status"], "unavailable");
    assert!(v["data_storage"]["reason"].as_str().unwrap().contains("Permission denied"));
    assert_eq!(v["ram_total_kb"]["status"], "observed");
}

#[test]
fn disconnect_during_diagnosis_is_reported_not_hidden() {
    let env = Env::new("drop", |s| s["drop_after_calls"] = 3.into());
    let req = DiagnosisRequest {
        launch_packages: vec![pkg("com.google.android.youtube.tv")],
        launch_opts: fast(),
        shell_runs: 0,
        ambient_seconds: None,
        ..Default::default()
    };
    let d = diagnosis::run(&env.device(), &req, &mut |_| {});
    match d {
        Ok(d) => assert!(!d.errors.is_empty(), "measurements after the drop must be listed as not measured"),
        Err(e) => assert!(e.to_string().contains("offline"), "{e}"),
    }
}

#[test]
fn fire_tv_capabilities_from_simulator() {
    let env = Env::new("fire", |s| {
        s["props"]["ro.product.manufacturer"] = "Amazon".into();
        s["props"]["ro.build.version.sdk"] = "30".into();
        s["props"]["ro.build.mktg.fireos"] = "Fire OS 8.1.0.3".into();
        s["features"].as_array_mut().unwrap().push("amazon.hardware.fire_tv".into());
    });
    let snap = couchlab::snapshot::Snapshot::read(&env.device()).unwrap();
    let r = couchlab::capabilities::assess(&snap);
    assert_eq!(r.platform.platform, couchlab::capabilities::Platform::FireTv);
    // The screensaver profile must be blocked with the capability's reason.
    let items =
        optimizer::plan(&env.device(), optimizer::find_profile("couchlab-screensaver").unwrap().changes).unwrap();
    assert!(items[0].blocked.as_ref().unwrap().contains("Fire OS 8.1"), "{:?}", items[0].blocked);
}

#[test]
fn companion_install_update_and_errors() {
    let env = Env::new("companion", |s| {
        s["packages"].as_object_mut().unwrap().remove("app.couchlab.tv");
    });
    let adb = env.device();
    let apk = env.dir.join("couchlab-tv.apk");
    std::fs::write(&apk, b"not a real apk; the simulator does not read it").unwrap();
    let snap = couchlab::snapshot::Snapshot::read(&adb).unwrap();
    assert_eq!(couchlab::companion::status(&snap, Some(&apk)).state, couchlab::companion::State::NotInstalled);
    let out = couchlab::companion::install(&adb, &apk, false).unwrap();
    assert_eq!(out.installed.unwrap().version_code, 3);
    let snap = couchlab::snapshot::Snapshot::read(&adb).unwrap();
    assert_eq!(couchlab::companion::status(&snap, Some(&apk)).state, couchlab::companion::State::Current);

    let bad = Env::new("companion-bad", |s| {
        s["install_result"] = "Failure [INSTALL_FAILED_UPDATE_INCOMPATIBLE: Package app.couchlab.tv signatures do not match previously installed version]".into()
    });
    let err = couchlab::companion::install(&bad.device(), &apk, false).unwrap_err().to_string();
    let help = couchlab::repair::explain(&err).expect("signature mismatch must be explained");
    assert!(help.title.contains("different key"), "{}", help.title);
}
