//! Local web UI: a loopback-only HTTP server with an embedded single-page
//! front end.
//!
//! Security model: the server binds to 127.0.0.1 only. Every `/api/` request
//! must carry a random per-launch token (delivered to the browser in the URL
//! fragment, which browsers never send to servers or put in Referer). The
//! `Host` header must name the loopback address, which defeats DNS-rebinding
//! attacks from web pages, and cross-origin requests are rejected.

use crate::adb::{self, Adb, AdbError, AdbLocation};
use crate::bench::BenchOptions;
use crate::diagnosis::{self, Diagnosis, DiagnosisRequest};
use crate::ident::{HostPort, PackageName, Serial};
use crate::inventory::COUCHLAB_TV_PACKAGE;
use crate::optimizer::{self, Change, Journal};
use crate::protect;
use crate::report::{self, ReportOptions};
use crate::store::{Config, Kind, Store};
use serde::Deserialize;
use serde_json::{Value, json};
use std::io::Read;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use tiny_http::{Header, Method, Request, Response, Server};

const INDEX_HTML: &str = include_str!("../ui/index.html");
const APP_CSS: &str = include_str!("../ui/app.css");
const APP_JS: &str = include_str!("../ui/app.js");
const FONT_400: &[u8] = include_bytes!("../ui/fonts/atkinson-hyperlegible-latin-400-normal.woff2");
const FONT_700: &[u8] = include_bytes!("../ui/fonts/atkinson-hyperlegible-latin-700-normal.woff2");
const MAX_BODY: usize = 25 * 1024 * 1024;

#[derive(Debug, Clone, serde::Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
enum JobState {
    Idle,
    Running {
        step: String,
    },
    Done {
        diagnosis_id: String,
    },
    Failed {
        error: String,
    },
    Cancelled,
    /// One-click optimization: baseline measured, plan ready, nothing changed yet.
    AwaitingConfirmation {
        baseline_id: String,
        items: Vec<optimizer::PlanItem>,
    },
    Optimized {
        baseline_id: String,
        after_id: String,
        journal_id: String,
    },
}

/// How long a device snapshot is reused between screens. Any change made
/// through Couchlab, and any (re)connection, discards it immediately.
const SNAPSHOT_TTL: std::time::Duration = std::time::Duration::from_secs(60);

struct State {
    store: Store,
    config: Config,
    adb: Result<AdbLocation, String>,
    selected: Option<Serial>,
    job: JobState,
    cancel: Arc<std::sync::atomic::AtomicBool>,
    snapshot: Option<(String, std::time::Instant, crate::snapshot::Snapshot)>,
    /// Delivers the user's answer to an optimization waiting for confirmation.
    confirm: Option<std::sync::mpsc::Sender<bool>>,
    /// Measurements kept only in memory while history is turned off.
    unsaved_runs: std::collections::HashMap<String, Diagnosis>,
    /// Registry key of the TV last read; survives cache invalidation, cleared on disconnect or switch.
    connected_key: Option<String>,
}

pub struct App {
    state: Mutex<State>,
    /// Serialises device access so a running benchmark is never disturbed.
    device: Mutex<()>,
    token: String,
    port: u16,
    /// Set by the Quit button; the process exits after answering.
    quit: std::sync::atomic::AtomicBool,
}

type Reply = Result<Response<std::io::Cursor<Vec<u8>>>, ApiError>;

#[derive(Debug)]
pub struct ApiError {
    status: u16,
    message: String,
}

impl ApiError {
    fn new(status: u16, message: impl Into<String>) -> Self {
        Self { status, message: message.into() }
    }
}

impl From<AdbError> for ApiError {
    fn from(e: AdbError) -> Self {
        let status = match e {
            AdbError::NotFound(_) => 503,
            AdbError::Invalid(_) => 400,
            _ => 502,
        };
        ApiError::new(status, e.to_string())
    }
}

impl From<std::io::Error> for ApiError {
    fn from(e: std::io::Error) -> Self {
        ApiError::new(500, e.to_string())
    }
}

fn header(name: &str, value: &str) -> Header {
    Header::from_bytes(name.as_bytes(), value.as_bytes()).expect("static header")
}

fn json_reply(v: Value) -> Reply {
    Ok(Response::from_data(serde_json::to_vec(&v).unwrap_or_default())
        .with_header(header("Content-Type", "application/json; charset=utf-8")))
}

fn text_reply(body: String, content_type: &str) -> Reply {
    Ok(Response::from_data(body.into_bytes()).with_header(header("Content-Type", content_type)))
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    // A panic in one request thread must not take the whole UI down.
    m.lock().unwrap_or_else(|p| p.into_inner())
}

fn random_token() -> std::io::Result<String> {
    let mut b = [0u8; 24];
    getrandom::getrandom(&mut b).map_err(|e| std::io::Error::other(e.to_string()))?;
    Ok(b.iter().map(|x| format!("{x:02x}")).collect())
}

impl App {
    fn adb_base(&self) -> Result<Adb, ApiError> {
        let st = lock(&self.state);
        match &st.adb {
            Ok(loc) => Ok(Adb::new(loc.path.clone())),
            Err(e) => Err(ApiError::new(503, e.clone())),
        }
    }

    fn device(&self) -> Result<Adb, ApiError> {
        let base = self.adb_base()?;
        let selected = lock(&self.state).selected.clone();
        Ok(crate::select_device(&base, selected.as_ref())?)
    }

    fn ensure_idle(&self) -> Result<(), ApiError> {
        match lock(&self.state).job {
            JobState::Running { .. } => Err(ApiError::new(409, "A measurement is running. Wait for it to finish.")),
            JobState::AwaitingConfirmation { .. } => {
                Err(ApiError::new(409, "An optimization is waiting for your confirmation. Confirm or cancel it first."))
            }
            _ => Ok(()),
        }
    }

    fn store(&self) -> Store {
        lock(&self.state).store.clone()
    }

    /// The device snapshot, reused for up to [`SNAPSHOT_TTL`] for the same serial.
    fn snapshot(&self, adb: &Adb) -> Result<crate::snapshot::Snapshot, ApiError> {
        let serial = adb.serial.as_ref().map(|s| s.to_string()).unwrap_or_default();
        if let Some((s, at, snap)) = &lock(&self.state).snapshot {
            if *s == serial && at.elapsed() < SNAPSHOT_TTL {
                return Ok(snap.clone());
            }
        }
        let snap = crate::snapshot::Snapshot::read(adb)?;
        let platform = crate::capabilities::detect(&snap).platform.label();
        // The registry is a convenience; failing to update it must not fail the request.
        let _ = self.store().touch_device(&snap.hardware_serial(), &snap.model(), &snap.fingerprint(), platform);
        let mut st = lock(&self.state);
        st.connected_key = Some(snap.device_key());
        st.snapshot = Some((serial, std::time::Instant::now(), snap.clone()));
        Ok(snap)
    }

    /// Saves a measurement, or keeps it in memory only when history is off.
    fn save_run(&self, d: &Diagnosis) -> Result<(), AdbError> {
        let mut st = lock(&self.state);
        if st.config.keep_history {
            st.store
                .save(Kind::Run, &d.id, d)
                .map_err(|e| AdbError::Unexpected { what: "saving measurement".into(), output: e.to_string() })?;
        } else {
            // Bounded: only the latest few are needed for comparisons on screen.
            if st.unsaved_runs.len() >= 20 {
                let oldest = st.unsaved_runs.keys().min().cloned();
                if let Some(k) = oldest {
                    st.unsaved_runs.remove(&k);
                }
            }
            st.unsaved_runs.insert(d.id.clone(), d.clone());
        }
        Ok(())
    }

    fn keep_history(&self) -> bool {
        lock(&self.state).config.keep_history
    }

    /// Called after anything that may change what the device reports.
    fn invalidate(&self) {
        lock(&self.state).snapshot = None;
    }

    fn companion_apk(&self) -> Option<PathBuf> {
        let configured = lock(&self.state).config.companion_apk.clone();
        crate::companion::locate_apk(configured.as_deref())
    }
}

pub struct Launch {
    pub url: String,
    pub server: Server,
    pub app: Arc<App>,
}

/// Bind the server. Port 0 picks a free port. `adb_override` (from the
/// command line) takes precedence over the saved configuration.
pub fn bind(store: Store, port: u16, adb_override: Option<PathBuf>) -> std::io::Result<Launch> {
    let config = store.load_config()?;
    let adb = adb::locate(adb_override.as_deref().or(config.adb_path.as_deref())).map_err(|e| e.to_string());
    let server = Server::http(("127.0.0.1", port)).map_err(|e| std::io::Error::other(e.to_string()))?;
    let port = server.server_addr().to_ip().map(|a| a.port()).unwrap_or(port);
    let token = random_token()?;
    let url = format!("http://127.0.0.1:{port}/#token={token}");
    let app = Arc::new(App {
        state: Mutex::new(State {
            store,
            config,
            adb,
            selected: None,
            job: JobState::Idle,
            cancel: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            snapshot: None,
            confirm: None,
            unsaved_runs: std::collections::HashMap::new(),
            connected_key: None,
        }),
        device: Mutex::new(()),
        token,
        port,
        quit: std::sync::atomic::AtomicBool::new(false),
    });
    Ok(Launch { url, server, app })
}

pub fn serve(launch: Launch) {
    let Launch { server, app, .. } = launch;
    for req in server.incoming_requests() {
        let app = Arc::clone(&app);
        thread::spawn(move || handle(&app, req));
    }
}

pub struct UiOptions {
    pub port: u16,
    pub adb_override: Option<PathBuf>,
    pub open_browser: bool,
}

pub enum UiOutcome {
    /// Another Couchlab was already running; its address.
    AlreadyRunning(String),
}

/// Start the UI, or hand over to an instance that is already running.
/// `ready` receives the address once the server listens. Only returns when
/// another instance took over; otherwise serves until Quit.
pub fn run_ui(store: Store, opts: UiOptions, ready: impl FnOnce(&str)) -> std::io::Result<UiOutcome> {
    let root = store.root().to_path_buf();
    if let Some(existing) = crate::instance::running(&root) {
        let url = existing.url();
        if opts.open_browser {
            let _ = open_browser(&url);
        }
        return Ok(UiOutcome::AlreadyRunning(url));
    }
    let launch = bind(store, opts.port, opts.adb_override)?;
    crate::instance::record(&root, launch.app.port, &launch.app.token)?;
    ready(&launch.url);
    if opts.open_browser {
        if let Err(e) = open_browser(&launch.url) {
            eprintln!("Could not open a browser ({e}); open the address above manually.");
        }
    }
    serve(launch);
    crate::instance::clear(&root);
    Err(std::io::Error::other("the UI server stopped"))
}

fn handle(app: &Arc<App>, mut req: Request) {
    let reply = route(app, &mut req);
    let response = match reply {
        Ok(r) => r,
        Err(e) => Response::from_data(
            serde_json::to_vec(&json!({ "error": e.message, "help": crate::repair::explain(&e.message) }))
                .unwrap_or_default(),
        )
        .with_status_code(e.status)
        .with_header(header("Content-Type", "application/json; charset=utf-8")),
    };
    let response = response
        .with_header(header("Cache-Control", "no-store"))
        .with_header(header("X-Content-Type-Options", "nosniff"))
        .with_header(header("Referrer-Policy", "no-referrer"))
        .with_header(header(
            "Content-Security-Policy",
            "default-src 'self'; img-src 'self' blob: data:; style-src 'self'; font-src 'self'; script-src 'self'; connect-src 'self'; frame-ancestors 'none'",
        ));
    // The browser may have gone away; there is nobody left to report to.
    let _ = req.respond(response);
    if app.quit.load(std::sync::atomic::Ordering::SeqCst) {
        crate::instance::clear(lock(&app.state).store.root());
        std::process::exit(0);
    }
}

fn font(bytes: &'static [u8]) -> Reply {
    Ok(Response::from_data(bytes.to_vec()).with_header(header("Content-Type", "font/woff2")))
}

fn get_header<'a>(req: &'a Request, name: &'static str) -> Option<&'a str> {
    req.headers().iter().find(|h| h.field.equiv(name)).map(|h| h.value.as_str())
}

fn check_origin(app: &App, req: &Request) -> Result<(), ApiError> {
    let host_ok = get_header(req, "Host")
        .is_some_and(|h| h == format!("127.0.0.1:{}", app.port) || h == format!("localhost:{}", app.port));
    if !host_ok {
        return Err(ApiError::new(403, "unexpected Host header"));
    }
    if let Some(origin) = get_header(req, "Origin") {
        let ok =
            origin == format!("http://127.0.0.1:{}", app.port) || origin == format!("http://localhost:{}", app.port);
        if !ok {
            return Err(ApiError::new(403, "cross-origin request rejected"));
        }
    }
    Ok(())
}

fn read_body(req: &mut Request) -> Result<Vec<u8>, ApiError> {
    if req.body_length().is_some_and(|n| n > MAX_BODY) {
        return Err(ApiError::new(413, "request body too large"));
    }
    let mut buf = Vec::new();
    req.as_reader().take(MAX_BODY as u64 + 1).read_to_end(&mut buf)?;
    if buf.len() > MAX_BODY {
        return Err(ApiError::new(413, "request body too large"));
    }
    Ok(buf)
}

fn parse_json<T: for<'de> Deserialize<'de>>(req: &mut Request) -> Result<T, ApiError> {
    let body = read_body(req)?;
    serde_json::from_slice(&body).map_err(|e| ApiError::new(400, format!("invalid request: {e}")))
}

fn query_param<'a>(url: &'a str, key: &str) -> Option<&'a str> {
    url.split_once('?')?.1.split('&').find_map(|kv| {
        let (k, v) = kv.split_once('=').unwrap_or((kv, ""));
        (k == key).then_some(v)
    })
}

fn route(app: &Arc<App>, req: &mut Request) -> Reply {
    check_origin(app, req)?;
    let url = req.url().to_string();
    let path = url.split('?').next().unwrap_or("/").to_string();
    let method = req.method().clone();

    if !path.starts_with("/api/") {
        return match (&method, path.as_str()) {
            (Method::Get, "/") | (Method::Get, "/index.html") => {
                text_reply(INDEX_HTML.into(), "text/html; charset=utf-8")
            }
            (Method::Get, "/app.css") => text_reply(APP_CSS.into(), "text/css; charset=utf-8"),
            (Method::Get, "/app.js") => text_reply(APP_JS.into(), "text/javascript; charset=utf-8"),
            (Method::Get, "/fonts/atkinson-400.woff2") => font(FONT_400),
            (Method::Get, "/fonts/atkinson-700.woff2") => font(FONT_700),
            _ => Err(ApiError::new(404, "not found")),
        };
    }

    // Constant-time comparison is unnecessary for a loopback-only token, but cheap.
    let token_ok = get_header(req, "X-Couchlab-Token").is_some_and(|t| {
        t.len() == app.token.len() && t.bytes().zip(app.token.bytes()).fold(0u8, |acc, (a, b)| acc | (a ^ b)) == 0
    });
    if !token_ok {
        return Err(ApiError::new(401, "missing or wrong session token; open the link printed by `couchlab ui`"));
    }

    let segs: Vec<&str> = path.trim_start_matches("/api/").split('/').filter(|s| !s.is_empty()).collect();
    match (method, segs.as_slice()) {
        (Method::Get, ["ping"]) => json_reply(json!({ "app": "couchlab", "version": env!("CARGO_PKG_VERSION") })),
        (Method::Post, ["quit"]) => quit(app),
        (Method::Get, ["status"]) => status(app),
        (Method::Post, ["settings"]) => settings(app, req),
        (Method::Post, ["setup"]) => setup(app, req),
        (Method::Get, ["adb", "offer"]) => adb_offer(app),
        (Method::Post, ["adb", "install"]) => adb_install(app, req),
        (Method::Get, ["discover"]) => discover(app),
        (Method::Get, ["companion"]) => companion_status(app),
        (Method::Post, ["companion", "install"]) => companion_install(app, req),
        (Method::Get, ["devices"]) => devices(app),
        (Method::Post, ["connect"]) => connect(app, req),
        (Method::Post, ["pair"]) => pair(app, req),
        (Method::Post, ["disconnect"]) => disconnect(app, req),
        (Method::Post, ["select"]) => select(app, req),
        (Method::Get, ["inventory"]) => inventory(app),
        (Method::Get, ["apps"]) => apps(app),
        (Method::Post, ["diagnose"]) => start_diagnosis(app, req),
        (Method::Get, ["job"]) => json_reply(serde_json::to_value(&lock(&app.state).job).unwrap_or_default()),
        (Method::Post, ["job", "cancel"]) => cancel_job(app),
        (Method::Post, ["scan"]) => quick_scan(app),
        (Method::Get, ["scans"]) => list_scans(app),
        (Method::Get, ["scans", id]) => get_scan(app, id),
        (Method::Get, ["diagnoses"]) => list_diagnoses(app, &url),
        (Method::Get, ["diagnoses", id]) => get_diagnosis(app, id),
        (Method::Delete, ["diagnoses", id]) => delete_record(app, Kind::Run, id),
        (Method::Delete, ["scans", id]) => delete_record(app, Kind::Scan, id),
        (Method::Get, ["diagnoses", id, "report"]) => get_report(app, id, &url),
        (Method::Post, ["diagnoses", id, "export"]) => export_report(app, id, req),
        (Method::Get, ["compare"]) => compare(app, &url),
        (Method::Post, ["preferences"]) => preferences(app, req),
        (Method::Post, ["data", "delete"]) => delete_data(app, req),
        (Method::Get, ["registry"]) => registry(app),
        (Method::Post, ["registry", key]) => rename_device(app, key, req),
        (Method::Post, ["profiles", "import"]) => import_profile(app, req),
        (Method::Get, ["profiles", id, "export"]) => export_profile(app, id),
        (Method::Delete, ["profiles", id]) => delete_record(app, Kind::Profile, id),
        (Method::Delete, ["journals", id]) => delete_journal(app, id),
        (Method::Get, ["doctor"]) => doctor(app),
        (Method::Get, ["profiles"]) => profiles(app),
        (Method::Post, ["optimize"]) => start_optimize(app, req),
        (Method::Post, ["optimize", "confirm"]) => confirm_optimize(app, req),
        (Method::Get, ["apps", "manage"]) => manage_apps(app),
        (Method::Get, ["apps", pkg]) => app_details(app, pkg),
        (Method::Post, ["apps", pkg, "launch"]) => launch_app(app, pkg),
        (Method::Get, ["packages"]) => packages(app),
        (Method::Post, ["plan"]) => plan(app, req),
        (Method::Post, ["apply"]) => apply(app, req),
        (Method::Get, ["journals"]) => list_journals(app, &url),
        (Method::Get, ["journals", id]) => get_journal(app, id),
        (Method::Post, ["journals", id, "restore"]) => restore(app, id, req),
        (Method::Post, ["wallpaper"]) => wallpaper(app, req, &url),
        (Method::Post, ["tv", "open"]) => tv_open(app, req),
        _ => Err(ApiError::new(404, "unknown endpoint")),
    }
}

fn status(app: &App) -> Reply {
    let (adb_loc, data_dir, configured, selected) = {
        let st = lock(&app.state);
        (st.adb.clone(), st.store.root().display().to_string(), st.config.adb_path.clone(), st.selected.clone())
    };
    let adb = match adb_loc {
        Ok(loc) => {
            let version = Adb::new(loc.path.clone()).version();
            json!({
                "found": true,
                "path": loc.path.display().to_string(),
                "source": loc.source,
                "version": version.as_ref().ok(),
                "error": version.err().map(|e| e.to_string()),
            })
        }
        Err(e) => json!({ "found": false, "error": e }),
    };
    let setup_done = lock(&app.state).config.setup_done;
    json_reply(json!({
        "version": env!("CARGO_PKG_VERSION"),
        "adb": adb,
        "configured_adb_path": configured.map(|p| p.display().to_string()),
        "data_dir": data_dir,
        "selected": selected.map(|s| s.to_string()),
        "setup_done": setup_done,
    }))
}

fn quit(app: &App) -> Reply {
    app.ensure_idle()?;
    // Never exit in the middle of a device write; journals stay consistent either way, but the user would not see the result.
    let Ok(_guard) = app.device.try_lock() else {
        return Err(ApiError::new(409, "Couchlab is working with the TV. Wait for it to finish."));
    };
    app.quit.store(true, std::sync::atomic::Ordering::SeqCst);
    json_reply(json!({ "ok": true }))
}

#[derive(Deserialize)]
struct SetupReq {
    done: bool,
}

fn setup(app: &App, req: &mut Request) -> Reply {
    let r: SetupReq = parse_json(req)?;
    let mut st = lock(&app.state);
    st.config.setup_done = r.done;
    st.store.save_config(&st.config)?;
    json_reply(json!({ "setup_done": r.done }))
}

/// Google's current platform-tools package and its licence, for the user to read.
fn adb_offer(app: &App) -> Reply {
    let root = app.store().root().to_path_buf();
    let offer = crate::platform_tools::fetch_offer(&root)?;
    json_reply(json!({
        "revision": offer.revision,
        "size": offer.size,
        "source": offer.source,
        "license_id": offer.license_id,
        "license_text": offer.license_text,
        "license_sha1": offer.license_sha1,
        "install_dir": root.join(crate::platform_tools::INSTALL_DIR).display().to_string(),
    }))
}

#[derive(Deserialize)]
struct AdbInstallReq {
    accept_license: bool,
    license_sha1: String,
}

fn adb_install(app: &App, req: &mut Request) -> Reply {
    let r: AdbInstallReq = parse_json(req)?;
    if !r.accept_license {
        return Err(ApiError::new(400, "The licence must be accepted before platform-tools are downloaded."));
    }
    app.ensure_idle()?;
    // Holding the device lock keeps adb unused while its files are replaced.
    let _guard = lock(&app.device);
    let root = app.store().root().to_path_buf();
    let (offer, adb_path) = crate::platform_tools::install(&root, &r.license_sha1)?;
    let mut st = lock(&app.state);
    st.config.accepted_licenses.retain(|l| l.id != offer.license_id);
    st.config.accepted_licenses.push(crate::store::AcceptedLicense {
        id: offer.license_id.clone(),
        sha1: offer.license_sha1.clone(),
        accepted_at: crate::store::iso8601(crate::store::unix_now()),
    });
    st.config.adb_path = Some(adb_path.clone());
    st.store.save_config(&st.config)?;
    st.adb = adb::locate(Some(&adb_path)).map_err(|e| e.to_string());
    drop(st);
    status(app)
}

/// TVs announcing wireless debugging on the local network (adb's own mDNS).
fn discover(app: &App) -> Reply {
    let adb = app.adb_base()?;
    match adb.mdns_services() {
        Ok(services) => json_reply(json!({ "available": true, "services": services })),
        Err(e) => json_reply(json!({
            "available": false,
            "services": [],
            "message": format!("This adb cannot discover TVs automatically ({e}). Enter the address by hand."),
        })),
    }
}

fn companion_status(app: &App) -> Reply {
    app.ensure_idle()?;
    let _guard = lock(&app.device);
    let adb = app.device()?;
    let snap = app.snapshot(&adb)?;
    let st = crate::companion::status(&snap, app.companion_apk().as_deref());
    json_reply(serde_json::to_value(st).unwrap_or_default())
}

#[derive(Deserialize)]
struct CompanionInstallReq {
    /// Only after the user chose "uninstall and reinstall" for a signature mismatch.
    #[serde(default)]
    uninstall_first: bool,
}

fn companion_install(app: &App, req: &mut Request) -> Reply {
    let r: CompanionInstallReq = parse_json(req)?;
    app.ensure_idle()?;
    let _guard = lock(&app.device);
    let adb = app.device()?;
    let snap = crate::snapshot::Snapshot::read(&adb)?;
    let apk = app.companion_apk();
    let st = crate::companion::status(&snap, apk.as_deref());
    if st.state == crate::companion::State::Incompatible {
        return Err(ApiError::new(409, st.reason));
    }
    let apk = apk.ok_or_else(|| {
        ApiError::new(
            404,
            "couchlab-tv.apk was not found next to Couchlab. Reinstall Couchlab or set COUCHLAB_TV_APK to the file.",
        )
    })?;
    let out = crate::companion::install(&adb, &apk, r.uninstall_first);
    app.invalidate();
    let out = out?;
    let after = crate::companion::status(&app.snapshot(&adb)?, Some(&apk));
    json_reply(json!({ "installed": out.installed, "output": out.output, "status": after }))
}

#[derive(Deserialize)]
struct SettingsReq {
    adb_path: Option<String>,
}

fn settings(app: &App, req: &mut Request) -> Reply {
    let r: SettingsReq = parse_json(req)?;
    let path = r.adb_path.map(|p| p.trim().to_string()).filter(|p| !p.is_empty()).map(PathBuf::from);
    let located = adb::locate(path.as_deref()).map_err(|e| e.to_string());
    if path.is_some() {
        if let Err(e) = &located {
            return Err(ApiError::new(400, e.clone()));
        }
    }
    let mut st = lock(&app.state);
    st.config.adb_path = path;
    st.store.save_config(&st.config)?;
    st.adb = located;
    drop(st);
    status(app)
}

fn devices(app: &App) -> Reply {
    let adb = app.adb_base()?;
    let list = adb.devices()?;
    let selected = lock(&app.state).selected.clone();
    let items: Vec<Value> = list
        .iter()
        .map(|d| {
            json!({
                "serial": d.serial.to_string(),
                "state": d.state,
                "model": d.model,
                "network": d.serial.is_network(),
                "help": d.state_help(),
                "selected": selected.as_ref() == Some(&d.serial),
            })
        })
        .collect();
    json_reply(json!({ "devices": items }))
}

#[derive(Deserialize)]
struct AddressReq {
    address: String,
    code: Option<String>,
}

fn connect(app: &App, req: &mut Request) -> Reply {
    let r: AddressReq = parse_json(req)?;
    let target = HostPort::parse(&r.address, Some(5555)).map_err(|e| ApiError::new(400, e.to_string()))?;
    let msg = app.adb_base()?.connect(&target)?;
    app.invalidate();
    json_reply(json!({ "message": msg }))
}

fn pair(app: &App, req: &mut Request) -> Reply {
    let r: AddressReq = parse_json(req)?;
    let target = HostPort::parse(&r.address, None)
        .map_err(|_| ApiError::new(400, "Enter the address and port shown under 'Pair device with pairing code'"))?;
    let code = r.code.unwrap_or_default();
    let msg = app.adb_base()?.pair(&target, code.trim())?;
    json_reply(json!({ "message": msg }))
}

#[derive(Deserialize)]
struct SerialReq {
    serial: String,
}

fn disconnect(app: &App, req: &mut Request) -> Reply {
    app.ensure_idle()?;
    let r: SerialReq = parse_json(req)?;
    let serial = Serial::parse(&r.serial).map_err(|e| ApiError::new(400, e.to_string()))?;
    if !serial.is_network() {
        return Err(ApiError::new(400, "USB devices are disconnected by unplugging the cable."));
    }
    let msg = app.adb_base()?.disconnect(&serial)?;
    app.invalidate();
    let mut st = lock(&app.state);
    st.connected_key = None;
    if st.selected.as_ref() == Some(&serial) {
        st.selected = None;
    }
    json_reply(json!({ "message": msg }))
}

fn select(app: &App, req: &mut Request) -> Reply {
    let r: SerialReq = parse_json(req)?;
    let serial = Serial::parse(&r.serial).map_err(|e| ApiError::new(400, e.to_string()))?;
    let adb = app.adb_base()?;
    crate::select_device(&adb, Some(&serial))?;
    app.invalidate();
    let mut st = lock(&app.state);
    st.selected = Some(serial);
    st.connected_key = None;
    json_reply(json!({ "ok": true }))
}

fn inventory(app: &App) -> Reply {
    app.ensure_idle()?;
    let _guard = lock(&app.device);
    let adb = app.device()?;
    let inv = crate::inventory::from_snapshot(&app.snapshot(&adb)?);
    json_reply(serde_json::to_value(inv).unwrap_or_default())
}

/// Apps with a TV home-screen entry, for choosing launch benchmarks.
fn apps(app: &App) -> Reply {
    app.ensure_idle()?;
    let _guard = lock(&app.device);
    let adb = app.device()?;
    let snap = app.snapshot(&adb)?;
    // BTreeSet: sorted and unique already.
    let items: Vec<Value> = snap
        .tv_launchable
        .iter()
        .map(|p| json!({ "package": p.as_str(), "system": snap.system.contains(p), "couchlab": p.as_str() == COUCHLAB_TV_PACKAGE }))
        .collect();
    json_reply(json!({ "apps": items }))
}

#[derive(Deserialize)]
struct DiagnoseReq {
    #[serde(default)]
    packages: Vec<String>,
    runs: Option<usize>,
    #[serde(default)]
    ambient: bool,
    /// Deep scan: also the quick scan and the navigation test.
    #[serde(default)]
    deep: bool,
}

fn cancel_job(app: &App) -> Reply {
    let st = lock(&app.state);
    if !matches!(st.job, JobState::Running { .. } | JobState::AwaitingConfirmation { .. }) {
        return Err(ApiError::new(409, "Nothing is running."));
    }
    st.cancel.store(true, std::sync::atomic::Ordering::SeqCst);
    if let Some(tx) = &st.confirm {
        let _ = tx.send(false);
    }
    json_reply(json!({ "cancelling": true }))
}

/// Marks the job as started; fails if another one is running or waiting.
fn begin_job(app: &App) -> Result<Arc<std::sync::atomic::AtomicBool>, ApiError> {
    app.ensure_idle()?;
    let mut st = lock(&app.state);
    if matches!(st.job, JobState::Running { .. } | JobState::AwaitingConfirmation { .. }) {
        return Err(ApiError::new(409, "Something is already running."));
    }
    st.job = JobState::Running { step: "Starting".into() };
    st.cancel.store(false, std::sync::atomic::Ordering::SeqCst);
    st.confirm = None;
    Ok(Arc::clone(&st.cancel))
}

/// Profiles, and how each fits the connected TV (when one is connected).
fn profiles(app: &App) -> Reply {
    let list = optimizer::profiles();
    let fits = (|| -> Result<_, ApiError> {
        app.ensure_idle()?;
        let _guard = lock(&app.device);
        let adb = app.device()?;
        let snap = app.snapshot(&adb)?;
        Ok(optimizer::assess_profiles(&adb, &snap)?)
    })();
    let store = app.store();
    let user: Vec<optimizer::UserProfile> = store
        .list(Kind::Profile)?
        .iter()
        .filter_map(|id| store.load::<optimizer::UserProfile>(Kind::Profile, id).ok())
        .collect();
    json_reply(json!({
        "profiles": list,
        "user_profiles": user,
        "fits": fits.as_ref().ok(),
        "fits_error": fits.as_ref().err().map(|e| e.message.clone()),
    }))
}

#[derive(Deserialize)]
struct OptimizeReq {
    profile: String,
    /// Apps the user chose to disable (profiles that accept them).
    #[serde(default)]
    disable: Vec<String>,
    /// Apps whose cold start is measured before and after (at most 3).
    #[serde(default)]
    measure: Vec<String>,
}

/// One-click optimization: measure → plan → wait for confirmation → apply
/// (journaled, verified) → measure again. The comparison and the journal's
/// Undo are offered by the UI from the ids in the final state.
fn start_optimize(app: &Arc<App>, req: &mut Request) -> Reply {
    let r: OptimizeReq = parse_json(req)?;
    let (_, _, mut changes) = any_profile(app, &r.profile)?;
    // Imported profiles are fixed lists; only built-in ones that ask for it take extra apps.
    let accepts = optimizer::find_profile(&r.profile).is_some_and(|p| p.accepts_packages);
    if !r.disable.is_empty() && !accepts {
        return Err(ApiError::new(400, "This profile does not disable apps."));
    }
    for p in &r.disable {
        changes.push(Change::DisablePackage {
            package: PackageName::parse(p).map_err(|e| ApiError::new(400, e.to_string()))?,
        });
    }
    if changes.is_empty() {
        return Err(ApiError::new(400, "Choose at least one app to disable."));
    }
    if changes.len() > 50 || r.measure.len() > 3 {
        return Err(ApiError::new(400, "Choose at most 50 changes and 3 apps to time."));
    }
    let measure = r
        .measure
        .iter()
        .map(|p| PackageName::parse(p))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| ApiError::new(400, e.to_string()))?;
    let adb = app.device()?;
    let cancel = begin_job(app)?;
    let (tx, rx) = std::sync::mpsc::channel();
    lock(&app.state).confirm = Some(tx);
    let worker = Arc::clone(app);
    thread::spawn(move || {
        let _guard = lock(&worker.device);
        let job = run_optimize(&worker, &adb, changes, measure, &cancel, &rx);
        worker.invalidate();
        let mut st = lock(&worker.state);
        st.confirm = None;
        st.job = match job {
            Ok(j) => j,
            Err(AdbError::Cancelled) => JobState::Cancelled,
            Err(e) => JobState::Failed { error: e.to_string() },
        };
    });
    json_reply(json!({ "started": true }))
}

fn run_optimize(
    app: &App,
    adb: &Adb,
    changes: Vec<Change>,
    measure: Vec<PackageName>,
    cancel: &std::sync::atomic::AtomicBool,
    confirm: &std::sync::mpsc::Receiver<bool>,
) -> Result<JobState, AdbError> {
    let cancelled = || cancel.load(std::sync::atomic::Ordering::SeqCst);
    let store = app.store();
    let save = |d: &Diagnosis| app.save_run(d);
    let companion = crate::snapshot::Snapshot::read(adb)?.companion.is_some();
    let request = DiagnosisRequest {
        launch_packages: measure,
        launch_opts: BenchOptions { runs: 5, ..BenchOptions::default() },
        shell_runs: 10,
        navigation: companion,
        ..Default::default()
    };
    let set_step = |s: &str| lock(&app.state).job = JobState::Running { step: s.to_string() };
    let mut progress = |s: &str| set_step(&format!("Before: {s}"));
    let before = diagnosis::run_with(adb, &request, &mut progress, &cancelled)?;
    save(&before)?;

    set_step("Planning");
    let items = optimizer::plan(adb, changes)?;
    if !items.iter().any(|i| i.blocked.is_none() && !(i.no_op && i.reversible)) {
        return Err(AdbError::Device(
            "Nothing to change: every change is already in place or not possible on this TV. The measurement \
             was saved under History."
                .into(),
        ));
    }
    lock(&app.state).job = JobState::AwaitingConfirmation { baseline_id: before.id.clone(), items: items.clone() };
    // Nothing is changed unless the user confirms within 30 minutes.
    match confirm.recv_timeout(std::time::Duration::from_secs(30 * 60)) {
        Ok(true) if !cancelled() => {}
        _ => return Err(AdbError::Cancelled),
    }

    set_step("Applying and checking each change");
    let outcome = optimizer::apply(adb, &store, &items, &before.device_model, &before.device_fingerprint)?;
    // Give the TV a moment to settle after closing apps or switching settings.
    crate::bench::sleep_unless(std::time::Duration::from_secs(3), &cancelled).map_err(|_| {
        AdbError::Device(format!(
            "Stopped after applying. The changes are in journal {}; undo them under History.",
            outcome.journal.id
        ))
    })?;
    let mut progress = |s: &str| set_step(&format!("After: {s}"));
    let after = diagnosis::run_with(adb, &request, &mut progress, &cancelled).map_err(|e| {
        AdbError::Device(format!(
            "The changes were applied (journal {}), but measuring afterwards failed: {e}",
            outcome.journal.id
        ))
    })?;
    save(&after)?;
    Ok(JobState::Optimized { baseline_id: before.id, after_id: after.id, journal_id: outcome.journal.id })
}

#[derive(Deserialize)]
struct ConfirmReq {
    confirmed: bool,
}

fn confirm_optimize(app: &App, req: &mut Request) -> Reply {
    let r: ConfirmReq = parse_json(req)?;
    let st = lock(&app.state);
    if !matches!(st.job, JobState::AwaitingConfirmation { .. }) {
        return Err(ApiError::new(409, "No optimization is waiting for confirmation."));
    }
    let tx = st.confirm.as_ref().ok_or_else(|| ApiError::new(409, "The optimization is no longer waiting."))?;
    tx.send(r.confirmed).map_err(|_| ApiError::new(409, "The optimization is no longer waiting."))?;
    json_reply(json!({ "ok": true }))
}

/// Why an action is not offered for an app, or `None` when it is.
fn app_actions(snap: &crate::snapshot::Snapshot, item: Option<&optimizer::PlanItem>, pkg: &PackageName) -> Value {
    let disabled = snap.disabled.contains(pkg);
    let launch = if disabled {
        Some("Disabled. Enable it first.")
    } else if !snap.tv_launchable.contains(pkg) {
        Some("No entry on the TV home screen; this is a background component.")
    } else {
        None
    };
    let disable = if disabled { Some("Already disabled.".to_string()) } else { item.and_then(|i| i.blocked.clone()) };
    json!({
        "launch": launch,
        "disable": disable,
        "enable": if disabled { None } else { Some("Already enabled.") },
        "risk": item.filter(|i| i.blocked.is_none() && !disabled).map(|i| i.risk),
    })
}

/// Application manager: every installed app with sizes, memory, start-up
/// and which actions are possible (and why not).
fn manage_apps(app: &App) -> Reply {
    app.ensure_idle()?;
    let _guard = lock(&app.device);
    let adb = app.device()?;
    let snap = app.snapshot(&adb)?;
    let scan = crate::scan::run(&adb, &snap)?;
    let changes = snap.installed.iter().map(|p| Change::DisablePackage { package: p.clone() }).collect();
    let items = optimizer::plan_with(&adb, &snap, changes)?;
    let apps: Vec<Value> = scan
        .apps
        .iter()
        .map(|a| {
            let item =
                items.iter().find(|i| matches!(&i.change, Change::DisablePackage { package } if *package == a.package));
            let mut v = serde_json::to_value(a).unwrap_or_default();
            v["actions"] = app_actions(&snap, item, &a.package);
            v["protected"] = json!(protect::static_reason(&a.package));
            v
        })
        .collect();
    json_reply(json!({ "apps": apps, "sizes": scan.sizes, "memory": scan.memory, "boot": scan.boot }))
}

fn app_details(app: &App, pkg: &str) -> Reply {
    let pkg = PackageName::parse(pkg).map_err(|e| ApiError::new(400, e.to_string()))?;
    app.ensure_idle()?;
    let _guard = lock(&app.device);
    let adb = app.device()?;
    let out = adb.shell(&format!("dumpsys package {pkg}"))?;
    json_reply(serde_json::to_value(crate::scan::parse_package_details(&out)).unwrap_or_default())
}

fn launch_app(app: &App, pkg: &str) -> Reply {
    let pkg = PackageName::parse(pkg).map_err(|e| ApiError::new(400, e.to_string()))?;
    app.ensure_idle()?;
    let _guard = lock(&app.device);
    let adb = app.device()?;
    let component = crate::bench::resolve_launch_component(&adb, &pkg)?;
    let out = adb.shell(&format!("am start -n {component}"))?;
    if out.contains("Error") {
        return Err(ApiError::new(502, format!("The TV could not open the app: {}", out.trim())));
    }
    json_reply(json!({ "ok": true, "component": component.to_string() }))
}

fn quick_scan(app: &App) -> Reply {
    app.ensure_idle()?;
    let _guard = lock(&app.device);
    let adb = app.device()?;
    let snap = app.snapshot(&adb)?;
    let scan = crate::scan::run(&adb, &snap)?;
    if app.keep_history() {
        app.store().save(Kind::Scan, &scan.id, &scan)?;
    }
    let findings = crate::scan::findings(&scan);
    json_reply(json!({ "scan": scan, "findings": findings }))
}

fn list_scans(app: &App) -> Reply {
    let store = app.store();
    let mut items = Vec::new();
    for id in store.list(Kind::Scan)?.into_iter().take(50) {
        match store.load::<crate::scan::QuickScan>(Kind::Scan, &id) {
            Ok(s) => items.push(json!({ "id": s.id, "created": s.created, "model": s.device_model })),
            Err(e) => items.push(json!({ "id": id, "error": e.to_string() })),
        }
    }
    json_reply(json!({ "scans": items }))
}

fn get_scan(app: &App, id: &str) -> Reply {
    let scan: crate::scan::QuickScan = app.store().load(Kind::Scan, id).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => ApiError::new(404, "no such scan"),
        _ => ApiError::new(400, e.to_string()),
    })?;
    let findings = crate::scan::findings(&scan);
    json_reply(json!({ "scan": scan, "findings": findings }))
}

fn start_diagnosis(app: &Arc<App>, req: &mut Request) -> Reply {
    let r: DiagnoseReq = parse_json(req)?;
    let launch_packages = r
        .packages
        .iter()
        .map(|p| PackageName::parse(p))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| ApiError::new(400, e.to_string()))?;
    if launch_packages.len() > 8 {
        return Err(ApiError::new(400, "Choose at most 8 apps per run."));
    }
    let runs = r.runs.unwrap_or(5).clamp(3, 20);
    let adb = app.device()?;
    let cancel = begin_job(app)?;
    let request = DiagnosisRequest {
        launch_packages,
        launch_opts: BenchOptions { runs, ..BenchOptions::default() },
        shell_runs: 10,
        ambient_seconds: r.ambient.then_some(10),
        quick_scan: r.deep,
        navigation: r.deep,
    };
    let worker = Arc::clone(app);
    thread::spawn(move || {
        let _guard = lock(&worker.device);
        let mut progress = |s: &str| lock(&worker.state).job = JobState::Running { step: s.to_string() };
        let cancelled = || cancel.load(std::sync::atomic::Ordering::SeqCst);
        let result = diagnosis::run_with(&adb, &request, &mut progress, &cancelled);
        let job = match result {
            Err(AdbError::Cancelled) => JobState::Cancelled,
            Err(e) => JobState::Failed { error: e.to_string() },
            Ok(d) => match worker.save_run(&d) {
                Ok(_) => JobState::Done { diagnosis_id: d.id },
                Err(e) => JobState::Failed { error: e.to_string() },
            },
        };
        // Launch tests open and close apps; what the device reports may have changed.
        worker.invalidate();
        lock(&worker.state).job = job;
    });
    json_reply(json!({ "started": true }))
}

/// Platform, capabilities and companion state from one batched read.
fn doctor(app: &App) -> Reply {
    app.ensure_idle()?;
    let _guard = lock(&app.device);
    let adb = app.device()?;
    let snap = app.snapshot(&adb)?;
    let report = crate::capabilities::assess(&snap);
    let companion = crate::companion::status(&snap, app.companion_apk().as_deref());
    let mut report = serde_json::to_value(&report).unwrap_or_default();
    report["platform_label"] = json!(crate::capabilities::assess(&snap).platform.platform.label());
    json_reply(json!({ "report": report, "companion": companion }))
}

fn load_diagnosis(app: &App, id: &str) -> Result<Diagnosis, ApiError> {
    if let Some(d) = lock(&app.state).unsaved_runs.get(id) {
        return Ok(d.clone());
    }
    app.store().load(Kind::Run, id).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => ApiError::new(404, "no such diagnosis"),
        std::io::ErrorKind::InvalidInput => ApiError::new(400, e.to_string()),
        _ => ApiError::new(500, e.to_string()),
    })
}

fn diagnosis_summary(d: &Diagnosis, saved: bool) -> Value {
    json!({
        "id": d.id, "created": d.created, "model": d.device_model, "measurements": d.results.len(),
        "device_key": d.device_key, "saved": saved, "scan": d.scan.is_some(),
    })
}

fn list_diagnoses(app: &App, url: &str) -> Reply {
    let store = app.store();
    let device = query_param(url, "device");
    let mut items: Vec<Value> = lock(&app.state).unsaved_runs.values().map(|d| diagnosis_summary(d, false)).collect();
    for id in store.list(Kind::Run)?.into_iter().take(200) {
        // A single unreadable file should not hide the others.
        match store.load::<Diagnosis>(Kind::Run, &id) {
            Ok(d) => items.push(diagnosis_summary(&d, true)),
            Err(e) => items.push(json!({ "id": id, "error": e.to_string() })),
        }
    }
    if let Some(dev) = device {
        items.retain(|i| i["device_key"] == dev);
    }
    items.sort_by(|a, b| b["id"].as_str().cmp(&a["id"].as_str()));
    items.truncate(50);
    json_reply(json!({ "diagnoses": items, "keep_history": app.keep_history() }))
}

fn delete_record(app: &App, kind: Kind, id: &str) -> Reply {
    if matches!(kind, Kind::Run) && lock(&app.state).unsaved_runs.remove(id).is_some() {
        return json_reply(json!({ "deleted": id }));
    }
    app.store().delete(kind, id).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => ApiError::new(404, "no such record"),
        _ => ApiError::new(400, e.to_string()),
    })?;
    json_reply(json!({ "deleted": id }))
}

/// A journal may only be deleted when nothing in it is left to undo;
/// otherwise the user would lose the only record of how to undo it.
fn delete_journal(app: &App, id: &str) -> Reply {
    let j: Journal = app.store().load(Kind::Journal, id).map_err(|e| ApiError::new(404, e.to_string()))?;
    if !j.restorable().is_empty() {
        return Err(ApiError::new(
            409,
            "This journal still has changes that can be undone. Undo them first, or keep the journal.",
        ));
    }
    delete_record(app, Kind::Journal, id)
}

#[derive(Deserialize)]
struct PreferencesReq {
    keep_history: bool,
}

fn preferences(app: &App, req: &mut Request) -> Reply {
    let r: PreferencesReq = parse_json(req)?;
    let mut st = lock(&app.state);
    st.config.keep_history = r.keep_history;
    st.store.save_config(&st.config)?;
    json_reply(json!({ "keep_history": r.keep_history }))
}

#[derive(Deserialize)]
struct DeleteDataReq {
    /// "history" (measurements, scans, reports) or "everything" (also
    /// imported profiles, the device list and journals with nothing to undo).
    what: String,
}

fn delete_data(app: &App, req: &mut Request) -> Reply {
    let r: DeleteDataReq = parse_json(req)?;
    app.ensure_idle()?;
    let store = app.store();
    let mut removed = 0;
    lock(&app.state).unsaved_runs.clear();
    for kind in [Kind::Run, Kind::Scan, Kind::Report] {
        removed += store.delete_all(kind)?;
    }
    let mut kept_journals = 0;
    match r.what.as_str() {
        "history" => {}
        "everything" => {
            removed += store.delete_all(Kind::Profile)?;
            store.save_devices(&[])?;
            for id in store.list(Kind::Journal)? {
                match store.load::<Journal>(Kind::Journal, &id) {
                    Ok(j) if j.restorable().is_empty() => {
                        store.delete(Kind::Journal, &id)?;
                        removed += 1;
                    }
                    _ => kept_journals += 1,
                }
            }
        }
        _ => return Err(ApiError::new(400, "what must be \"history\" or \"everything\"")),
    }
    json_reply(json!({ "removed": removed, "kept_journals": kept_journals }))
}

/// TVs seen by Couchlab, newest first, with whether each is connected now.
fn registry(app: &App) -> Reply {
    let store = app.store();
    let mut devices = store.load_devices()?;
    devices.sort_by(|a, b| b.last_seen.cmp(&a.last_seen));
    let connected = lock(&app.state).connected_key.clone();
    let journals: Vec<Journal> =
        store.list(Kind::Journal)?.iter().filter_map(|id| store.load::<Journal>(Kind::Journal, id).ok()).collect();
    let items: Vec<Value> = devices
        .iter()
        .map(|d| {
            let mine = journals.iter().filter(|j| j.device_key.as_deref() == Some(d.key.as_str()));
            let open = mine.clone().filter(|j| !j.restorable().is_empty()).count();
            json!({
                "key": d.key, "name": d.name, "model": d.model, "platform": d.platform,
                "first_seen": d.first_seen, "last_seen": d.last_seen,
                "connected": connected.as_deref() == Some(d.key.as_str()),
                "journals": mine.count(), "journals_with_changes": open,
            })
        })
        .collect();
    json_reply(json!({ "devices": items }))
}

#[derive(Deserialize)]
struct RenameReq {
    name: String,
}

fn rename_device(app: &App, key: &str, req: &mut Request) -> Reply {
    let r: RenameReq = parse_json(req)?;
    let name: String = r.name.trim().chars().filter(|c| !c.is_control()).take(60).collect();
    if name.is_empty() {
        return Err(ApiError::new(400, "Enter a name."));
    }
    let store = app.store();
    let mut devices = store.load_devices()?;
    let d = devices.iter_mut().find(|d| d.key == key).ok_or_else(|| ApiError::new(404, "unknown device"))?;
    d.name = name;
    store.save_devices(&devices)?;
    json_reply(json!({ "ok": true }))
}

/// Built-in or imported profile by id, as title, description and changes.
fn any_profile(app: &App, id: &str) -> Result<(String, String, Vec<Change>), ApiError> {
    if let Some(p) = optimizer::find_profile(id) {
        return Ok((p.title.into(), p.description.into(), p.changes));
    }
    let p: optimizer::UserProfile = app.store().load(Kind::Profile, id).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound | std::io::ErrorKind::InvalidInput => ApiError::new(404, "unknown profile"),
        _ => ApiError::new(500, e.to_string()),
    })?;
    Ok((p.title, p.description, p.changes))
}

fn import_profile(app: &App, req: &mut Request) -> Reply {
    let body = read_body(req)?;
    let f = optimizer::parse_profile_file(&body).map_err(|e| ApiError::new(400, e))?;
    let p = optimizer::UserProfile {
        id: crate::store::new_id("profile"),
        title: f.title,
        description: f.description,
        changes: f.changes,
        imported_at: crate::store::iso8601(crate::store::unix_now()),
    };
    app.store().save(Kind::Profile, &p.id, &p)?;
    json_reply(serde_json::to_value(p).unwrap_or_default())
}

fn export_profile(app: &App, id: &str) -> Reply {
    let (title, description, changes) = any_profile(app, id)?;
    let file = optimizer::export_profile(&title, &description, changes);
    let name: String = title.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').take(40).collect();
    Ok(Response::from_data(serde_json::to_vec_pretty(&file).unwrap_or_default())
        .with_header(header("Content-Type", "application/json; charset=utf-8"))
        .with_header(header("Content-Disposition", &format!("attachment; filename=\"couchlab-profile-{name}.json\""))))
}

fn get_diagnosis(app: &App, id: &str) -> Reply {
    let d = load_diagnosis(app, id)?;
    let findings = diagnosis::findings(&d);
    let fields: Vec<Value> = diagnosis::observed_fields(&d.inventory)
        .into_iter()
        .map(|(k, v, note)| json!({ "key": k, "value": v, "note": note }))
        .collect();
    json_reply(json!({ "diagnosis": d, "findings": findings, "fields": fields }))
}

fn report_opts(url: &str) -> ReportOptions {
    ReportOptions { include_identifiers: query_param(url, "identifiers") == Some("1") }
}

/// (body, content type, file extension) of a report in the requested format.
fn render_report(
    d: &Diagnosis,
    format: &str,
    opts: ReportOptions,
) -> Result<(String, &'static str, &'static str), ApiError> {
    Ok(match format {
        "md" => (report::markdown(d, opts), "text/markdown; charset=utf-8", "md"),
        "html" => (report::html(d, opts), "text/html; charset=utf-8", "html"),
        "json" => (report::json(d, opts), "application/json; charset=utf-8", "json"),
        _ => return Err(ApiError::new(400, "format must be md, html or json")),
    })
}

fn get_report(app: &App, id: &str, url: &str) -> Reply {
    let d = load_diagnosis(app, id)?;
    let (body, ctype, ext) = render_report(&d, query_param(url, "format").unwrap_or("md"), report_opts(url))?;
    Ok(Response::from_data(body.into_bytes())
        .with_header(header("Content-Type", ctype))
        // Downloaded, never rendered inside the Couchlab page.
        .with_header(header("Content-Disposition", &format!("attachment; filename=\"couchlab-{id}.{ext}\""))))
}

#[derive(Deserialize)]
struct ExportReq {
    #[serde(default)]
    identifiers: bool,
    #[serde(default)]
    format: Option<String>,
}

/// Write the report to the local reports folder.
fn export_report(app: &App, id: &str, req: &mut Request) -> Reply {
    let r: ExportReq = parse_json(req)?;
    let d = load_diagnosis(app, id)?;
    let opts = ReportOptions { include_identifiers: r.identifiers };
    let (body, _, ext) = render_report(&d, r.format.as_deref().unwrap_or("md"), opts)?;
    let path = app.store().path(Kind::Report, id)?.with_extension(ext);
    std::fs::write(&path, body)?;
    json_reply(json!({ "path": path.display().to_string() }))
}

fn compare(app: &App, url: &str) -> Reply {
    let (Some(b), Some(a)) = (query_param(url, "before"), query_param(url, "after")) else {
        return Err(ApiError::new(400, "before and after are required"));
    };
    let before = load_diagnosis(app, b)?;
    let after = load_diagnosis(app, a)?;
    // Different TVs: compare them side by side instead of as before/after.
    let devices = query_param(url, "mode") == Some("devices")
        || (before.device_key.is_some() && after.device_key.is_some() && before.device_key != after.device_key);
    let md = if devices {
        report::compare_devices_markdown(&before, &after)
    } else {
        report::compare_markdown(&before, &after)
    };
    text_reply(md, "text/markdown; charset=utf-8")
}

/// Installed, enabled packages that could be offered for disabling, with
/// the reason when Couchlab refuses.
fn packages(app: &App) -> Reply {
    app.ensure_idle()?;
    let _guard = lock(&app.device);
    let adb = app.device()?;
    let snap = app.snapshot(&adb)?;
    let items: Vec<Value> = snap
        .installed
        .iter()
        .map(|p| {
            json!({
                "package": p.as_str(),
                "system": snap.system.contains(p),
                "disabled": snap.disabled.contains(p),
                "protected": protect::static_reason(p),
            })
        })
        .collect();
    json_reply(json!({ "packages": items }))
}

#[derive(Deserialize)]
struct PlanReq {
    profile: Option<String>,
    #[serde(default)]
    disable: Vec<String>,
    #[serde(default)]
    enable: Vec<String>,
}

fn requested_changes(app: &App, r: PlanReq) -> Result<Vec<Change>, ApiError> {
    let mut changes = Vec::new();
    if let Some(id) = r.profile {
        changes.extend(any_profile(app, &id)?.2);
    }
    for pkg in r.disable {
        let package = PackageName::parse(&pkg).map_err(|e| ApiError::new(400, e.to_string()))?;
        changes.push(Change::DisablePackage { package });
    }
    for pkg in r.enable {
        let package = PackageName::parse(&pkg).map_err(|e| ApiError::new(400, e.to_string()))?;
        changes.push(Change::EnablePackage { package });
    }
    if changes.is_empty() {
        return Err(ApiError::new(400, "nothing selected"));
    }
    if changes.len() > 50 {
        return Err(ApiError::new(400, "select at most 50 changes at once"));
    }
    Ok(changes)
}

fn plan(app: &App, req: &mut Request) -> Reply {
    let r: PlanReq = parse_json(req)?;
    let changes = requested_changes(app, r)?;
    app.ensure_idle()?;
    let _guard = lock(&app.device);
    let adb = app.device()?;
    let snap = app.snapshot(&adb)?;
    let items = optimizer::plan_with(&adb, &snap, changes)?;
    json_reply(json!({ "items": items }))
}

#[derive(Deserialize)]
struct ApplyReq {
    changes: Vec<Change>,
    /// The UI must send this explicitly; it is the user's confirmation.
    confirmed: bool,
}

fn apply(app: &App, req: &mut Request) -> Reply {
    let r: ApplyReq = parse_json(req)?;
    if !r.confirmed {
        return Err(ApiError::new(400, "changes must be confirmed"));
    }
    if r.changes.is_empty() || r.changes.len() > 50 {
        return Err(ApiError::new(400, "select between 1 and 50 changes"));
    }
    app.ensure_idle()?;
    let _guard = lock(&app.device);
    let adb = app.device()?;
    let inv = crate::inventory::collect(&adb)?;
    let model = inv.model.value().cloned().unwrap_or_default();
    let fp = inv.build_fingerprint.value().cloned().unwrap_or_default();
    // Re-plan against a fresh read of the live device, never the cache, before touching anything.
    app.invalidate();
    let items = optimizer::plan(&adb, r.changes)?;
    let outcome = optimizer::apply(&adb, &app.store(), &items, &model, &fp);
    app.invalidate();
    json_reply(json!({ "journal": outcome?.journal }))
}

fn list_journals(app: &App, url: &str) -> Reply {
    let store = app.store();
    let device = query_param(url, "device");
    let mut items = Vec::new();
    for id in store.list(Kind::Journal)? {
        match store.load::<Journal>(Kind::Journal, &id) {
            Ok(j) if device.is_some_and(|d| j.device_key.as_deref() != Some(d)) => {}
            Ok(j) => items.push(json!({
                "id": j.id, "created": j.created, "model": j.device_model,
                "entries": j.entries.len(), "restored_at": j.restored_at,
                "restorable": j.restorable().len(), "device_key": j.device_key,
            })),
            Err(e) => items.push(json!({ "id": id, "error": e.to_string() })),
        }
        if items.len() >= 100 {
            break;
        }
    }
    json_reply(json!({ "journals": items }))
}

fn get_journal(app: &App, id: &str) -> Reply {
    let j: Journal = app.store().load(Kind::Journal, id).map_err(|e| ApiError::new(404, e.to_string()))?;
    json_reply(serde_json::to_value(j).unwrap_or_default())
}

#[derive(Deserialize, Default)]
struct RestoreReq {
    /// Entry indexes to undo; all when absent.
    entries: Option<Vec<usize>>,
}

fn restore(app: &App, id: &str, req: &mut Request) -> Reply {
    let body = read_body(req)?;
    let r: RestoreReq = if body.is_empty() {
        RestoreReq::default()
    } else {
        serde_json::from_slice(&body).map_err(|e| ApiError::new(400, format!("invalid request: {e}")))?
    };
    app.ensure_idle()?;
    let _guard = lock(&app.device);
    let adb = app.device()?;
    let journal: Journal = app.store().load(Kind::Journal, id).map_err(|e| ApiError::new(404, e.to_string()))?;
    let snap = crate::snapshot::Snapshot::read(&adb)?;
    let other_build = snap.fingerprint() != journal.device_fingerprint;
    // Two TVs of the same model share a build fingerprint; the device key tells them apart.
    let other_unit = journal.device_key.as_ref().is_some_and(|k| *k != snap.device_key());
    if other_build || other_unit {
        return Err(ApiError::new(
            409,
            "The connected TV is not the one these changes were made on. Connect that TV to undo them.",
        ));
    }
    let j = optimizer::restore_entries(&adb, &app.store(), id, r.entries.as_deref());
    app.invalidate();
    json_reply(serde_json::to_value(j?).unwrap_or_default())
}

/// Accepts a raw image body and pushes it to the Couchlab TV app's wallpaper
/// folder. Only PNG, JPEG and WebP are accepted, identified by content.
fn wallpaper(app: &App, req: &mut Request, url: &str) -> Reply {
    let name = percent_decode(query_param(url, "name").unwrap_or("wallpaper"));
    let name = name.as_str();
    let stem: String = name
        .rsplit_once('.')
        .map_or(name, |(s, _)| s)
        .chars()
        .map(|c| if c == ' ' { '-' } else { c })
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(40)
        .collect();
    let stem = if stem.is_empty() { "wallpaper".to_string() } else { stem };
    let body = read_body(req)?;
    let ext = image_kind(&body).ok_or_else(|| ApiError::new(415, "Only PNG, JPEG or WebP images are accepted."))?;
    app.ensure_idle()?;
    let _guard = lock(&app.device);
    let adb = app.device()?;
    let sdk = app.snapshot(&adb)?.sdk();
    let tmp = std::env::temp_dir().join(format!("couchlab-upload-{}.{ext}", crate::store::new_id("w")));
    std::fs::write(&tmp, &body)?;
    let sent = crate::companion::send_wallpaper(&adb, sdk, &tmp, &stem, ext);
    let _ = std::fs::remove_file(&tmp);
    json_reply(json!({ "remote": sent? }))
}

/// Decode `%XX` escapes from a query value; invalid escapes are kept as they are.
pub fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = |c: u8| (c as char).to_digit(16);
        if b[i] == b'%' && i + 2 < b.len() {
            if let (Some(h), Some(l)) = (hex(b[i + 1]), hex(b[i + 2])) {
                out.push((h * 16 + l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(if b[i] == b'+' { b' ' } else { b[i] });
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn image_kind(b: &[u8]) -> Option<&'static str> {
    if b.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        Some("png")
    } else if b.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("jpg")
    } else if b.len() > 12 && &b[0..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        Some("webp")
    } else {
        None
    }
}

#[derive(Deserialize)]
struct OpenReq {
    target: String,
}

fn tv_open(app: &App, req: &mut Request) -> Reply {
    let r: OpenReq = parse_json(req)?;
    let activity = match r.target.as_str() {
        "home" => "HomeActivity",
        "ambient" => "AmbientActivity",
        "settings" => "SettingsActivity",
        _ => return Err(ApiError::new(400, "unknown target")),
    };
    app.ensure_idle()?;
    let _guard = lock(&app.device);
    let adb = app.device()?;
    let out = adb.shell(&format!("am start -n {COUCHLAB_TV_PACKAGE}/.{activity}"))?;
    if out.contains("Error") {
        return Err(ApiError::new(502, format!("The TV could not open Couchlab: {}", out.trim())));
    }
    json_reply(json!({ "ok": true }))
}

/// Open the URL in the default browser. Failure is not fatal: the URL is
/// also printed to the terminal.
pub fn open_browser(url: &str) -> std::io::Result<()> {
    let mut cmd = if cfg!(windows) {
        let mut c = std::process::Command::new("rundll32");
        c.args(["url.dll,FileProtocolHandler", url]);
        c
    } else if cfg!(target_os = "macos") {
        let mut c = std::process::Command::new("open");
        c.arg(url);
        c
    } else {
        let mut c = std::process::Command::new("xdg-open");
        c.arg(url);
        c
    };
    cmd.stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().map(|_| ())
}
