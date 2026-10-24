//! HTTP-level tests of the local UI server's access controls.

use couchlab::store::Store;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

struct Running {
    port: u16,
    token: String,
    _dir: TempDir,
}

struct TempDir(std::path::PathBuf);
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn start(name: &str) -> Running {
    let dir = std::env::temp_dir().join(format!("couchlab-http-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let store = Store::open(dir.clone()).unwrap();
    let launch = couchlab::server::bind(store, 0, None).unwrap();
    let url = launch.url.clone();
    let port: u16 = url.split(':').nth(2).unwrap().split('/').next().unwrap().parse().unwrap();
    let token = url.split("#token=").nth(1).unwrap().to_string();
    std::thread::spawn(move || couchlab::server::serve(launch));
    Running { port, token, _dir: TempDir(dir) }
}

fn request(port: u16, raw: &str) -> (u16, String) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    s.write_all(raw.as_bytes()).unwrap();
    let mut out = String::new();
    s.read_to_string(&mut out).unwrap();
    let status = out.split_whitespace().nth(1).unwrap().parse().unwrap();
    let body = out.split("\r\n\r\n").nth(1).unwrap_or("").to_string();
    (status, body)
}

fn get(r: &Running, path: &str, host: &str, token: Option<&str>) -> (u16, String) {
    let tok = token.map(|t| format!("X-Couchlab-Token: {t}\r\n")).unwrap_or_default();
    request(r.port, &format!("GET {path} HTTP/1.1\r\nHost: {host}\r\n{tok}Connection: close\r\n\r\n"))
}

#[test]
fn ui_assets_are_served_without_token() {
    let r = start("assets");
    let host = format!("127.0.0.1:{}", r.port);
    let (status, body) = get(&r, "/", &host, None);
    assert_eq!(status, 200);
    assert!(body.contains("<title>Couchlab</title>"), "{body}");
    assert_eq!(get(&r, "/app.js", &host, None).0, 200);
    assert_eq!(get(&r, "/../secret", &host, None).0, 404);
}

#[test]
fn api_requires_the_session_token() {
    let r = start("token");
    let host = format!("127.0.0.1:{}", r.port);
    assert_eq!(get(&r, "/api/status", &host, None).0, 401);
    assert_eq!(get(&r, "/api/status", &host, Some("wrong")).0, 401);
    let (status, body) = get(&r, "/api/status", &host, Some(&r.token));
    assert_eq!(status, 200, "{body}");
    assert!(body.contains("\"version\""));
}

#[test]
fn foreign_host_header_is_rejected() {
    // A page on evil.example that rebinds its DNS name to 127.0.0.1 sends
    // `Host: evil.example:<port>`.
    let r = start("host");
    let (status, _) = get(&r, "/api/status", &format!("evil.example:{}", r.port), Some(&r.token));
    assert_eq!(status, 403);
    assert_eq!(get(&r, "/", "evil.example", None).0, 403);
}

#[test]
fn cross_origin_post_is_rejected() {
    let r = start("origin");
    let body = r#"{"adb_path":null}"#;
    let raw = format!(
        "POST /api/settings HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nOrigin: https://evil.example\r\nX-Couchlab-Token: {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        r.port,
        r.token,
        body.len()
    );
    assert_eq!(request(r.port, &raw).0, 403);
}

#[test]
fn malformed_json_is_a_client_error() {
    let r = start("json");
    let body = "{not json";
    let raw = format!(
        "POST /api/plan HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nX-Couchlab-Token: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        r.port,
        r.token,
        body.len()
    );
    let (status, resp) = request(r.port, &raw);
    assert_eq!(status, 400, "{resp}");
    assert!(resp.contains("invalid request"));
}

fn post(r: &Running, path: &str, body: &str) -> (u16, String) {
    let raw = format!(
        "POST {path} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nX-Couchlab-Token: {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        r.port,
        r.token,
        body.len()
    );
    request(r.port, &raw)
}

fn api(r: &Running, path: &str) -> (u16, serde_json::Value) {
    let (status, body) = get(r, path, &format!("127.0.0.1:{}", r.port), Some(&r.token));
    (status, serde_json::from_str(&body).unwrap_or_else(|e| panic!("{path}: {e}: {body}")))
}

/// A server whose adb is the simulator, with a TV app APK configured.
fn start_with_sim(name: &str) -> Running {
    let dir = std::env::temp_dir().join(format!("couchlab-http-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/sim-google-tv.json");
    std::fs::copy(fixture, dir.join("fake-adb-state.json")).unwrap();
    let adb = dir.join(if cfg!(windows) { "adb.exe" } else { "adb" });
    std::fs::copy(env!("CARGO_BIN_EXE_couchlab-fake-adb"), &adb).unwrap();
    std::fs::write(dir.join("couchlab-tv.apk"), b"simulated apk").unwrap();
    let store = Store::open(dir.join("data")).unwrap();
    let config = couchlab::store::Config { companion_apk: Some(dir.join("couchlab-tv.apk")), ..Default::default() };
    store.save_config(&config).unwrap();
    let launch = couchlab::server::bind(store, 0, Some(adb)).unwrap();
    let port: u16 = launch.url.split(':').nth(2).unwrap().split('/').next().unwrap().parse().unwrap();
    let token = launch.url.split("#token=").nth(1).unwrap().to_string();
    std::thread::spawn(move || couchlab::server::serve(launch));
    Running { port, token, _dir: TempDir(dir) }
}

#[test]
fn setup_assistant_state_is_saved() {
    let r = start("setup");
    assert_eq!(api(&r, "/api/status").1["setup_done"], false);
    assert_eq!(post(&r, "/api/setup", r#"{"done":true}"#).0, 200);
    assert_eq!(api(&r, "/api/status").1["setup_done"], true);
}

#[test]
fn ping_identifies_couchlab() {
    let r = start("ping");
    assert_eq!(api(&r, "/api/ping").1["app"], "couchlab");
}

#[test]
fn adb_download_requires_licence_acceptance() {
    let r = start("adbdl");
    let (status, body) = post(&r, "/api/adb/install", r#"{"accept_license":false,"license_sha1":"x"}"#);
    assert_eq!(status, 400, "{body}");
    assert!(body.contains("licence must be accepted"));
}

#[test]
fn discovery_lists_tvs_announced_over_mdns() {
    let r = start_with_sim("discover");
    let (status, v) = api(&r, "/api/discover");
    assert_eq!(status, 200, "{v}");
    assert_eq!(v["available"], true);
    let services = v["services"].as_array().unwrap();
    assert!(services.iter().any(|s| s["kind"] == "pairing" && s["address"] == "192.168.1.30:37123"), "{v}");
}

#[test]
fn companion_can_be_updated_from_the_ui() {
    let r = start_with_sim("companion");
    let (status, v) = api(&r, "/api/companion");
    assert_eq!(status, 200, "{v}");
    assert_eq!(v["state"], "outdated", "{v}");
    assert_eq!(v["apk_found"], true);
    let (status, body) = post(&r, "/api/companion/install", "{}");
    assert_eq!(status, 200, "{body}");
    let v: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(v["installed"]["version_code"], 3);
    assert_eq!(v["status"]["state"], "current");
}

#[test]
fn device_snapshot_is_shared_between_screens_until_something_changes() {
    let r = start_with_sim("snapcache");
    let snapshot_reads = || {
        std::fs::read_to_string(r._dir.0.join("fake-adb-state.calls"))
            .unwrap_or_default()
            .lines()
            .filter(|l| l.contains("getprop"))
            .count()
    };
    for path in ["/api/doctor", "/api/packages", "/api/apps", "/api/inventory", "/api/companion"] {
        assert_eq!(api(&r, path).0, 200, "{path}");
    }
    assert_eq!(snapshot_reads(), 1, "five screens, one device read");
    assert_eq!(post(&r, "/api/connect", r#"{"address":"192.168.1.30"}"#).0, 200);
    assert_eq!(api(&r, "/api/doctor").0, 200);
    assert_eq!(snapshot_reads(), 2, "a (re)connection discards the cached read");
    let (status, body) = post(&r, "/api/scan", "{}");
    assert_eq!(status, 200, "{body}");
    assert!(body.contains("\"findings\""));
    let (_, list) = api(&r, "/api/scans");
    assert_eq!(list["scans"].as_array().unwrap().len(), 1);
}

fn wait_for_job(r: &Running, until: &[&str]) -> serde_json::Value {
    for _ in 0..300 {
        let (_, job) = api(r, "/api/job");
        if until.contains(&job["state"].as_str().unwrap_or("")) {
            return job;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    panic!("job did not reach {until:?}");
}

#[test]
fn one_click_optimization_measures_waits_applies_and_measures_again() {
    let r = start_with_sim("optimize");
    let (status, body) = post(&r, "/api/optimize", r#"{"profile":"fast-ui","measure":[]}"#);
    assert_eq!(status, 200, "{body}");
    let job = wait_for_job(&r, &["awaiting_confirmation", "failed"]);
    assert_eq!(job["state"], "awaiting_confirmation", "{job}");
    assert_eq!(job["items"].as_array().unwrap().len(), 3);
    // Nothing is changed while waiting, and other device actions are refused.
    let state: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(r._dir.0.join("fake-adb-state.json")).unwrap()).unwrap();
    assert_eq!(state["settings"]["global/window_animation_scale"], "1.0");
    assert_eq!(api(&r, "/api/doctor").0, 409);

    assert_eq!(post(&r, "/api/optimize/confirm", r#"{"confirmed":true}"#).0, 200);
    let job = wait_for_job(&r, &["optimized", "failed"]);
    assert_eq!(job["state"], "optimized", "{job}");
    let state: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(r._dir.0.join("fake-adb-state.json")).unwrap()).unwrap();
    assert_eq!(state["settings"]["global/window_animation_scale"], "0.5");
    for key in ["baseline_id", "after_id"] {
        assert_eq!(api(&r, &format!("/api/diagnoses/{}", job[key].as_str().unwrap())).0, 200);
    }
    let (_, journal) = api(&r, &format!("/api/journals/{}", job["journal_id"].as_str().unwrap()));
    assert_eq!(journal["entries"].as_array().unwrap().len(), 3);
}

#[test]
fn a_cancelled_optimization_changes_nothing() {
    let r = start_with_sim("optimize-cancel");
    assert_eq!(post(&r, "/api/optimize", r#"{"profile":"ambient"}"#).0, 200);
    wait_for_job(&r, &["awaiting_confirmation"]);
    assert_eq!(post(&r, "/api/job/cancel", "{}").0, 200);
    wait_for_job(&r, &["cancelled"]);
    let state: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(r._dir.0.join("fake-adb-state.json")).unwrap()).unwrap();
    assert!(state["settings"].get("secure/screensaver_components").is_none());
    assert!(api(&r, "/api/journals").1["journals"].as_array().unwrap().is_empty());
    assert_eq!(api(&r, "/api/doctor").0, 200, "the device is free again");
}

#[test]
fn app_manager_explains_unavailable_actions() {
    let r = start_with_sim("manage");
    let (status, v) = api(&r, "/api/apps/manage");
    assert_eq!(status, 200, "{v}");
    let find = |p: &str| v["apps"].as_array().unwrap().iter().find(|a| a["package"] == p).unwrap().clone();
    let shell = find("com.android.shell");
    assert!(shell["actions"]["disable"].as_str().unwrap().contains("Protected"), "{shell}");
    assert!(shell["actions"]["launch"].as_str().unwrap().contains("background component"));
    let player = find("org.example.mediaplayer");
    assert!(player["actions"]["launch"].is_null() && player["actions"]["disable"].is_null(), "{player}");
    assert_eq!(player["actions"]["risk"], "low");
    assert_eq!(player["cache_bytes"], 400_000_000u64);
    let launcher = find("com.google.android.apps.tv.launcherx");
    assert!(launcher["actions"]["disable"].as_str().unwrap().contains("home"), "{launcher}");
    let (_, d) = api(&r, "/api/apps/com.google.android.youtube.tv");
    assert_eq!(d["version_name"], "1.0");
    assert_eq!(post(&r, "/api/apps/org.example.mediaplayer/launch", "{}").0, 200);
}

fn delete(r: &Running, path: &str) -> u16 {
    let raw = format!(
        "DELETE {path} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nX-Couchlab-Token: {}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        r.port, r.token
    );
    request(r.port, &raw).0
}

fn measure(r: &Running) -> String {
    assert_eq!(post(r, "/api/diagnose", r#"{"packages":[],"runs":3}"#).0, 200);
    let job = wait_for_job(r, &["done", "failed"]);
    assert_eq!(job["state"], "done", "{job}");
    job["diagnosis_id"].as_str().unwrap().to_string()
}

#[test]
fn reports_export_as_html_and_json_redacted_by_default() {
    let r = start_with_sim("export");
    let id = measure(&r);
    let host = format!("127.0.0.1:{}", r.port);
    let (status, html) = get(&r, &format!("/api/diagnoses/{id}/report?format=html"), &host, Some(&r.token));
    assert_eq!(status, 200);
    assert!(html.starts_with("<!doctype html>") && html.contains("default-src 'none'") && !html.contains("<script"));
    assert!(!html.contains("SIMTV0001"), "serial redacted");
    let (_, js) = get(&r, &format!("/api/diagnoses/{id}/report?format=json"), &host, Some(&r.token));
    let v: serde_json::Value = serde_json::from_str(&js).unwrap();
    assert_eq!(v["id"], id.as_str());
    assert!(!js.contains("SIMTV0001"));
    let (_, full) = get(&r, &format!("/api/diagnoses/{id}/report?format=json&identifiers=1"), &host, Some(&r.token));
    assert!(full.contains("SIMTV0001"));
    assert_eq!(get(&r, &format!("/api/diagnoses/{id}/report?format=exe"), &host, Some(&r.token)).0, 400);
    let (status, body) = post(&r, &format!("/api/diagnoses/{id}/export"), r#"{"format":"html"}"#);
    assert_eq!(status, 200, "{body}");
    assert!(body.contains(".html"));
}

#[test]
fn history_can_be_turned_off_and_deleted() {
    let r = start_with_sim("history");
    let kept = measure(&r);
    assert_eq!(post(&r, "/api/preferences", r#"{"keep_history":false}"#).0, 200);
    let unsaved = measure(&r);
    let runs_dir = r._dir.0.join("data/runs");
    assert!(runs_dir.join(format!("{kept}.json")).is_file());
    assert!(!runs_dir.join(format!("{unsaved}.json")).exists(), "not written while history is off");
    let (_, list) = api(&r, "/api/diagnoses");
    let unsaved_row =
        list["diagnoses"].as_array().unwrap().iter().find(|d| d["id"] == unsaved.as_str()).unwrap().clone();
    assert_eq!(unsaved_row["saved"], false, "still visible for this session");
    assert_eq!(delete(&r, &format!("/api/diagnoses/{kept}")), 200);
    assert!(!runs_dir.join(format!("{kept}.json")).exists());
    assert_eq!(delete(&r, "/api/diagnoses/..%2Fconfig"), 400);

    // A journal with changes left to undo cannot be deleted, not even by "delete everything".
    let (_, body) = post(&r, "/api/plan", r#"{"profile":"fast-ui"}"#);
    let items: serde_json::Value = serde_json::from_str(&body).unwrap();
    let changes: Vec<serde_json::Value> =
        items["items"].as_array().unwrap().iter().map(|i| i["change"].clone()).collect();
    let (status, body) =
        post(&r, "/api/apply", &serde_json::json!({"changes": changes, "confirmed": true}).to_string());
    assert_eq!(status, 200, "{body}");
    let jid = serde_json::from_str::<serde_json::Value>(&body).unwrap()["journal"]["id"].as_str().unwrap().to_string();
    assert_eq!(delete(&r, &format!("/api/journals/{jid}")), 409);
    let (_, body) = post(&r, "/api/data/delete", r#"{"what":"everything"}"#);
    assert!(body.contains("\"kept_journals\":1"), "{body}");
    assert!(r._dir.0.join(format!("data/journals/{jid}.json")).is_file());
}

#[test]
fn partial_undo_and_device_registry() {
    let r = start_with_sim("restorecenter");
    let (_, body) = post(&r, "/api/plan", r#"{"profile":"fast-ui","disable":["com.example.vendor.promo"]}"#);
    let items: serde_json::Value = serde_json::from_str(&body).unwrap();
    let changes: Vec<serde_json::Value> =
        items["items"].as_array().unwrap().iter().map(|i| i["change"].clone()).collect();
    let (_, body) = post(&r, "/api/apply", &serde_json::json!({"changes": changes, "confirmed": true}).to_string());
    let journal = serde_json::from_str::<serde_json::Value>(&body).unwrap()["journal"].clone();
    let jid = journal["id"].as_str().unwrap();
    let (status, body) = post(&r, &format!("/api/journals/{jid}/restore"), r#"{"entries":[3]}"#);
    assert_eq!(status, 200, "{body}");
    let j: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(j["entries"][3]["status"], "restored");
    assert_eq!(j["entries"][0]["status"], "applied");
    assert!(j["restored_at"].is_null());

    let (_, reg) = api(&r, "/api/registry");
    let dev = &reg["devices"][0];
    assert_eq!(dev["connected"], true);
    assert_eq!(dev["journals_with_changes"], 1);
    let key = dev["key"].as_str().unwrap().to_string();
    assert_eq!(journal["device_key"], key.as_str());
    assert_eq!(post(&r, &format!("/api/registry/{key}"), r#"{"name":"Living room"}"#).0, 200);
    assert_eq!(api(&r, "/api/registry").1["devices"][0]["name"], "Living room");
    let (_, filtered) = api(&r, &format!("/api/journals?device={key}"));
    assert_eq!(filtered["journals"].as_array().unwrap().len(), 1);
    let (_, none) = api(&r, "/api/journals?device=tv-000000000000");
    assert!(none["journals"].as_array().unwrap().is_empty());
}

#[test]
fn profiles_can_be_exported_and_imported_safely() {
    let r = start_with_sim("profiles");
    let host = format!("127.0.0.1:{}", r.port);
    let (status, file) = get(&r, "/api/profiles/fast-ui/export", &host, Some(&r.token));
    assert_eq!(status, 200);
    let mut v: serde_json::Value = serde_json::from_str(&file).unwrap();
    assert_eq!(v["format"], "couchlab-profile");
    v["title"] = "My TV".into();
    let (status, body) = post(&r, "/api/profiles/import", &v.to_string());
    assert_eq!(status, 200, "{body}");
    let id = serde_json::from_str::<serde_json::Value>(&body).unwrap()["id"].as_str().unwrap().to_string();
    let (_, list) = api(&r, "/api/profiles");
    assert_eq!(list["user_profiles"][0]["title"], "My TV");
    let (status, plan) = post(&r, "/api/plan", &format!(r#"{{"profile":"{id}"}}"#));
    assert_eq!(status, 200, "{plan}");
    let evil = r#"{"format":"couchlab-profile","version":1,"title":"x","changes":[{"type":"set_setting","namespace":"global","key":"adb_enabled","value":"0"}]}"#;
    let (status, body) = post(&r, "/api/profiles/import", evil);
    assert_eq!(status, 400);
    assert!(body.contains("reviewed"), "{body}");
    assert_eq!(delete(&r, &format!("/api/profiles/{id}")), 200);
}

#[test]
fn two_tvs_are_compared_side_by_side() {
    let r = start_with_sim("twotvs");
    let a = measure(&r);
    // Same simulator, but report a different unit and build.
    let state_path = r._dir.0.join("fake-adb-state.json");
    let mut s: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&state_path).unwrap()).unwrap();
    s["props"]["ro.serialno"] = "OTHERTV".into();
    s["props"]["ro.build.fingerprint"] = "other/tv/tv:11/X/1:user/release-keys".into();
    std::fs::write(&state_path, serde_json::to_vec(&s).unwrap()).unwrap();
    assert_eq!(post(&r, "/api/connect", r#"{"address":"192.168.1.30"}"#).0, 200);
    let b = measure(&r);
    let host = format!("127.0.0.1:{}", r.port);
    let (_, md) = get(&r, &format!("/api/compare?before={a}&after={b}"), &host, Some(&r.token));
    assert!(md.contains("## Two TVs"), "{md}");
    assert!(md.contains("TV B"));
}

#[test]
fn a_second_start_reuses_the_running_instance() {
    let dir = std::env::temp_dir().join(format!("couchlab-http-instance-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let _cleanup = TempDir(dir.clone());
    let opts = || couchlab::server::UiOptions { port: 0, adb_override: None, open_browser: false };
    let store = Store::open(dir.clone()).unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let o = opts();
    std::thread::spawn(move || {
        let _ = couchlab::server::run_ui(store, o, |url| tx.send(url.to_string()).unwrap());
    });
    let first = rx.recv_timeout(Duration::from_secs(10)).unwrap();
    let running = couchlab::instance::running(&dir).expect("instance recorded and answering");
    assert_eq!(running.url(), first);
    match couchlab::server::run_ui(Store::open(dir.clone()).unwrap(), opts(), |_| {
        panic!("must not start a second server")
    })
    .unwrap()
    {
        couchlab::server::UiOutcome::AlreadyRunning(url) => assert_eq!(url, first),
    }
    // A stale record (wrong token) is not trusted.
    let stale = couchlab::instance::Instance { token: "00".into(), ..running };
    couchlab::store::write_json_atomic(&dir.join("instance.json"), &stale).unwrap();
    assert!(couchlab::instance::running(&dir).is_none());
}

#[test]
fn query_values_are_decoded() {
    use couchlab::server::percent_decode;
    assert_eq!(percent_decode("Sunset%20photo.png"), "Sunset photo.png");
    assert_eq!(percent_decode("a+b"), "a b");
    assert_eq!(percent_decode("bad%2"), "bad%2");
    assert_eq!(percent_decode("%zz%"), "%zz%");
    assert_eq!(percent_decode("%C3%B3"), "ó");
}

#[test]
fn image_sniffing() {
    use couchlab::server::image_kind;
    assert_eq!(image_kind(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0]), Some("png"));
    assert_eq!(image_kind(&[0xFF, 0xD8, 0xFF, 0xE0]), Some("jpg"));
    assert_eq!(image_kind(b"RIFF\0\0\0\0WEBPVP8 "), Some("webp"));
    assert_eq!(image_kind(b"<svg onload=alert(1)>"), None);
    assert_eq!(image_kind(b"GIF89a"), None);
}
