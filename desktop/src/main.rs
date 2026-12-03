#![allow(clippy::collapsible_if)] // let-chains need Rust 1.88; MSRV is 1.85.

use couchlab::adb::{self, Adb, AdbError};
use couchlab::bench::BenchOptions;
use couchlab::diagnosis::{self, Diagnosis, DiagnosisRequest};
use couchlab::ident::{HostPort, PackageName, Serial};
use couchlab::optimizer::{self, Change, EntryStatus, Journal};
use couchlab::report::{self, ReportOptions};
use couchlab::store::{self, Kind, Store};
use std::path::PathBuf;
use std::process::ExitCode;

const USAGE: &str = "\
Couchlab: diagnose, measure and safely tune Android TV / Google TV devices.

USAGE: couchlab [--adb PATH] [--data-dir DIR] [-s SERIAL] <command> [args]

Commands:
  ui [--port N] [--no-browser]      Open the desktop UI in your browser (default)
  get-adb [--accept-license]        Show Google's licence, then download Android platform-tools
  devices                           List adb devices and their state
  discover                          List TVs announcing wireless debugging (adb mDNS)
  doctor                            Show the platform and which features work on this TV, and why
  companion [install|repair] [--uninstall-first]
                                    Show, install or update the Couchlab TV app
  connect HOST[:PORT]               Connect over network debugging (port 5555 default)
  pair HOST:PORT CODE               Pair using Android 11+ wireless debugging
  disconnect SERIAL                 Disconnect a network device
  inventory [--json]                Show device information
  scan [--json]                     Quick scan: storage and memory per app, apps starting with the TV
  diagnose [--launch PKG]... [--runs N] [--ambient] [--deep]
                                    Measure and save a diagnosis (--deep adds the quick scan
                                    and the navigation test on the Couchlab home screen)
  report ID [--format md|html|json] [--include-identifiers] [-o FILE]
                                    Write a report (redacted by default)
  compare BEFORE_ID AFTER_ID        Compare two diagnoses of the same TV
  history                           List saved diagnoses
  profiles                          List reviewed change profiles
  plan (--profile ID | --disable PKG...)
                                    Show what a change would do (read-only)
  apply (--profile ID | --disable PKG...) --yes
                                    Apply changes; a restorable journal is saved first
                                    (plan and apply also take --enable PKG)
  optimize --profile ID [--disable PKG]... [--measure PKG]... [--runs N] [--yes]
                                    Measure, show the plan, ask, apply, measure again, compare
  journals [JOURNAL_ID]             List change journals, or the entries of one
  restore JOURNAL_ID [--entry N]... Undo the changes in a journal, or only entries N
";

struct Global {
    adb_path: Option<PathBuf>,
    data_dir: PathBuf,
    serial: Option<Serial>,
}

type CliResult = Result<(), String>;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            if let Some(h) = couchlab::repair::explain(&e) {
                eprintln!("\n{}\n{}", h.title, h.explanation);
                for step in h.steps {
                    eprintln!("  - {step}");
                }
            }
            ExitCode::FAILURE
        }
    }
}

fn take_value(args: &mut Vec<String>, flag: &str) -> Result<Option<String>, String> {
    match args.iter().position(|a| a == flag) {
        Some(i) if i + 1 < args.len() => {
            let v = args.remove(i + 1);
            args.remove(i);
            Ok(Some(v))
        }
        Some(_) => Err(format!("{flag} needs a value")),
        None => Ok(None),
    }
}

fn take_number<T: std::str::FromStr>(args: &mut Vec<String>, flag: &str) -> Result<Option<T>, String> {
    take_value(args, flag)?
        .map(|v| v.parse::<T>().map_err(|_| format!("{flag} needs a whole number, got {v:?}")))
        .transpose()
}

/// `--runs N` for cold-launch timing: 5 by default, 3 to 50.
fn launch_runs(args: &mut Vec<String>) -> Result<usize, String> {
    match take_number::<usize>(args, "--runs")? {
        None => Ok(5),
        Some(n @ 3..=50) => Ok(n),
        Some(n) => Err(format!("--runs must be between 3 and 50, got {n}")),
    }
}

fn take_all(args: &mut Vec<String>, flag: &str) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    while let Some(v) = take_value(args, flag)? {
        out.push(v);
    }
    Ok(out)
}

fn take_flag(args: &mut Vec<String>, flag: &str) -> bool {
    match args.iter().position(|a| a == flag) {
        Some(i) => {
            args.remove(i);
            true
        }
        None => false,
    }
}

fn run(mut args: Vec<String>) -> CliResult {
    if take_flag(&mut args, "-h") || take_flag(&mut args, "--help") || args.first().is_some_and(|a| a == "help") {
        print!("{USAGE}");
        return Ok(());
    }
    if take_flag(&mut args, "--version") {
        println!("couchlab {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    let g = Global {
        adb_path: take_value(&mut args, "--adb")?.map(PathBuf::from),
        data_dir: take_value(&mut args, "--data-dir")?.map(PathBuf::from).unwrap_or_else(store::default_data_dir),
        serial: take_value(&mut args, "-s")?.map(|s| Serial::parse(&s)).transpose().map_err(|e| e.to_string())?,
    };
    let store = Store::open(g.data_dir.clone()).map_err(|e| format!("data directory {}: {e}", g.data_dir.display()))?;
    let cmd = if args.is_empty() { "ui".to_string() } else { args.remove(0) };

    match cmd.as_str() {
        "ui" => {
            let port = take_number::<u16>(&mut args, "--port")?;
            let no_browser = take_flag(&mut args, "--no-browser");
            no_extra(&args)?;
            let opts = couchlab::server::UiOptions {
                port: port.unwrap_or(0),
                adb_override: g.adb_path.clone(),
                open_browser: !no_browser,
            };
            let outcome = couchlab::server::run_ui(store, opts, |url| {
                println!(
                    "Couchlab is running at:\n  {url}\nKeep this window open; press Ctrl+C or Quit in the page to stop."
                )
            })
            .map_err(|e| e.to_string())?;
            match outcome {
                couchlab::server::UiOutcome::AlreadyRunning(url) => {
                    println!("Couchlab is already running at:\n  {url}");
                    Ok(())
                }
            }
        }
        "get-adb" => {
            let accept = take_flag(&mut args, "--accept-license");
            no_extra(&args)?;
            let offer = couchlab::platform_tools::fetch_offer(store.root()).map_err(fmt)?;
            if !accept {
                println!("{}\n", offer.license_text);
                println!(
                    "Couchlab will download Android SDK Platform-Tools {} ({:.1} MB) from\n  {}\n\
                     and unpack it into {}.\n\
                     The licence above is Google's ({}). If you accept it, run:\n  couchlab get-adb --accept-license",
                    offer.revision,
                    offer.size as f64 / 1_048_576.0,
                    offer.source,
                    store.root().join(couchlab::platform_tools::INSTALL_DIR).display(),
                    offer.license_id
                );
                return Ok(());
            }
            let (offer, adb_path) =
                couchlab::platform_tools::install(store.root(), &offer.license_sha1).map_err(fmt)?;
            let mut config = store.load_config().map_err(|e| e.to_string())?;
            config.accepted_licenses.retain(|l| l.id != offer.license_id);
            config.accepted_licenses.push(couchlab::store::AcceptedLicense {
                id: offer.license_id.clone(),
                sha1: offer.license_sha1.clone(),
                accepted_at: couchlab::store::iso8601(couchlab::store::unix_now()),
            });
            config.adb_path = Some(adb_path.clone());
            store.save_config(&config).map_err(|e| e.to_string())?;
            println!("Installed platform-tools {} at {}", offer.revision, adb_path.display());
            Ok(())
        }
        "discover" => {
            no_extra(&args)?;
            let services = base_adb(&g, &store)?.mdns_services().map_err(fmt)?;
            if services.is_empty() {
                println!(
                    "No TV announces wireless debugging. Open Developer options > Wireless debugging on the TV (Android 11+)."
                );
            }
            for s in services {
                let what = match s.kind {
                    couchlab::adb::MdnsKind::Pairing => "pair with `couchlab pair` and the code on the TV",
                    couchlab::adb::MdnsKind::Connect => "connect with `couchlab connect`",
                    couchlab::adb::MdnsKind::Legacy => "connect with `couchlab connect`",
                };
                println!("{:<24} {:<30} {what}", s.address, s.name);
            }
            Ok(())
        }
        "devices" => {
            no_extra(&args)?;
            let adb = base_adb(&g, &store)?;
            let devices = adb.devices().map_err(fmt)?;
            if devices.is_empty() {
                println!(
                    "No devices. Enable developer options and USB or network debugging on the TV, then run `couchlab connect <tv-ip>`."
                );
            }
            for d in devices {
                println!("{:<28} {:<13} {}", d.serial, d.state, d.model.as_deref().unwrap_or_default());
                if let Some(h) = d.state_help() {
                    println!("    {h}");
                }
            }
            Ok(())
        }
        "connect" => {
            let target = one_arg(&args, "HOST[:PORT]")?;
            let hp = HostPort::parse(&target, Some(5555)).map_err(|e| e.to_string())?;
            println!("{}", base_adb(&g, &store)?.connect(&hp).map_err(fmt)?);
            Ok(())
        }
        "pair" => {
            if args.len() != 2 {
                return Err("usage: couchlab pair HOST:PORT CODE".into());
            }
            let hp = HostPort::parse(&args[0], None).map_err(|e| e.to_string())?;
            println!("{}", base_adb(&g, &store)?.pair(&hp, &args[1]).map_err(fmt)?);
            Ok(())
        }
        "disconnect" => {
            let s = Serial::parse(&one_arg(&args, "SERIAL")?).map_err(|e| e.to_string())?;
            println!("{}", base_adb(&g, &store)?.disconnect(&s).map_err(fmt)?);
            Ok(())
        }
        "inventory" => {
            let json = take_flag(&mut args, "--json");
            no_extra(&args)?;
            let adb = device(&g, &store)?;
            let inv = couchlab::inventory::collect(&adb).map_err(fmt)?;
            let v = serde_json::to_value(&inv).map_err(|e| e.to_string())?;
            if json {
                println!("{}", serde_json::to_string_pretty(&v).map_err(|e| e.to_string())?);
            } else {
                for (k, val, note) in diagnosis::observed_fields(&v) {
                    match val {
                        Some(val) => println!("{:<22} {val}", k),
                        None => println!("{:<22} unavailable: {note}", k),
                    }
                }
            }
            Ok(())
        }
        "diagnose" => {
            let launch = take_all(&mut args, "--launch")?
                .iter()
                .map(|p| PackageName::parse(p))
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| e.to_string())?;
            let runs = launch_runs(&mut args)?;
            let ambient = take_flag(&mut args, "--ambient");
            let deep = take_flag(&mut args, "--deep");
            no_extra(&args)?;
            let adb = device(&g, &store)?;
            let req = DiagnosisRequest {
                launch_packages: launch,
                launch_opts: BenchOptions { runs, ..BenchOptions::default() },
                shell_runs: 10,
                ambient_seconds: ambient.then_some(10),
                quick_scan: deep,
                navigation: deep,
            };
            let d = diagnosis::run(&adb, &req, &mut |s| eprintln!("... {s}")).map_err(fmt)?;
            store.save(Kind::Run, &d.id, &d).map_err(|e| e.to_string())?;
            for f in diagnosis::findings(&d) {
                println!("[{:?}] {}: {}", f.severity, f.title, f.evidence);
            }
            for e in &d.errors {
                println!("[not measured] {e}");
            }
            println!("Saved diagnosis {}. Write a report with `couchlab report {}`.", d.id, d.id);
            Ok(())
        }
        "scan" => {
            let json = take_flag(&mut args, "--json");
            no_extra(&args)?;
            let adb = device(&g, &store)?;
            let snap = couchlab::snapshot::Snapshot::read(&adb).map_err(fmt)?;
            let scan = couchlab::scan::run(&adb, &snap).map_err(fmt)?;
            store.save(Kind::Scan, &scan.id, &scan).map_err(|e| e.to_string())?;
            if json {
                println!("{}", serde_json::to_string_pretty(&scan).map_err(|e| e.to_string())?);
                return Ok(());
            }
            let mut md = String::new();
            couchlab::report::scan_markdown(&mut md, &scan);
            print!("{md}");
            for f in couchlab::scan::findings(&scan) {
                println!("[{:?}] {}: {}", f.severity, f.title, f.evidence);
            }
            println!("Saved scan {}.", scan.id);
            Ok(())
        }
        "report" => {
            let out = take_value(&mut args, "-o")?;
            let include = take_flag(&mut args, "--include-identifiers");
            let format = take_value(&mut args, "--format")?.unwrap_or_else(|| "md".into());
            let id = one_arg(&args, "ID")?;
            let d: Diagnosis = store.load(Kind::Run, &id).map_err(|e| e.to_string())?;
            let opts = ReportOptions { include_identifiers: include };
            let md = match format.as_str() {
                "md" => report::markdown(&d, opts),
                "html" => report::html(&d, opts),
                "json" => report::json(&d, opts),
                other => return Err(format!("unknown format {other}; use md, html or json")),
            };
            match out {
                Some(path) => {
                    std::fs::write(&path, md).map_err(|e| e.to_string())?;
                    println!("Wrote {path}");
                }
                None => print!("{md}"),
            }
            Ok(())
        }
        "compare" => {
            if args.len() != 2 {
                return Err("usage: couchlab compare BEFORE_ID AFTER_ID".into());
            }
            let b: Diagnosis = store.load(Kind::Run, &args[0]).map_err(|e| e.to_string())?;
            let a: Diagnosis = store.load(Kind::Run, &args[1]).map_err(|e| e.to_string())?;
            print!("{}", report::compare_markdown(&b, &a));
            Ok(())
        }
        "history" => {
            no_extra(&args)?;
            for id in store.list(Kind::Run).map_err(|e| e.to_string())? {
                match store.load::<Diagnosis>(Kind::Run, &id) {
                    Ok(d) => {
                        println!("{}  {}  {}  {} measurement(s)", d.id, d.created, d.device_model, d.results.len())
                    }
                    Err(e) => println!("{id}  unreadable: {e}"),
                }
            }
            Ok(())
        }
        "doctor" => {
            no_extra(&args)?;
            let adb = device(&g, &store)?;
            let snap = couchlab::snapshot::Snapshot::read(&adb).map_err(fmt)?;
            let r = couchlab::capabilities::assess(&snap);
            let p = &r.platform;
            println!(
                "{}, Android {} (API {}){}",
                p.platform.label(),
                p.android_release.as_deref().unwrap_or("?"),
                p.sdk.map_or("?".into(), |v| v.to_string()),
                p.fire_os.as_ref().map_or(String::new(), |v| format!(
                    ", Fire OS {v}{}",
                    if p.fire_os_inferred { " (inferred)" } else { "" }
                ))
            );
            println!("Detected from: {}\n", p.evidence.join(", "));
            for c in &r.capabilities {
                let mark = match c.status {
                    couchlab::capabilities::Status::Available => "yes    ",
                    couchlab::capabilities::Status::Limited => "limited",
                    couchlab::capabilities::Status::Unavailable => "no     ",
                    couchlab::capabilities::Status::Unknown => "unknown",
                };
                println!("[{mark}] {}\n          {}", c.title, c.reason);
                if let Some(req) = &c.requires {
                    if c.status == couchlab::capabilities::Status::Unavailable {
                        println!("          Needs: {req}");
                    }
                }
            }
            Ok(())
        }
        "companion" => {
            let reinstall = take_flag(&mut args, "--uninstall-first");
            let action = args.first().cloned();
            no_extra(args.get(1..).unwrap_or_default())?;
            let adb = device(&g, &store)?;
            let snap = couchlab::snapshot::Snapshot::read(&adb).map_err(fmt)?;
            let configured = store.load_config().map_err(|e| e.to_string())?.companion_apk;
            let apk = couchlab::companion::locate_apk(configured.as_deref());
            let st = couchlab::companion::status(&snap, apk.as_deref());
            println!("{}", st.reason);
            match action.as_deref() {
                None => Ok(()),
                Some("install") | Some("repair") => {
                    if st.state == couchlab::companion::State::Incompatible {
                        return Err(st.reason);
                    }
                    let apk =
                        apk.ok_or("couchlab-tv.apk not found next to couchlab; set COUCHLAB_TV_APK to its path")?;
                    let out = couchlab::companion::install(&adb, &apk, reinstall).map_err(fmt)?;
                    match out.installed {
                        Some(v) => {
                            println!("Installed Couchlab TV {} (version code {}).", v.version_name, v.version_code)
                        }
                        None => return Err("installer reported success but the app is not listed on the TV".into()),
                    }
                    Ok(())
                }
                Some(other) => Err(format!("unknown companion action {other}")),
            }
        }
        "profiles" => {
            no_extra(&args)?;
            for p in optimizer::profiles() {
                let mut tag = if p.experimental { " (experimental)" } else { "" }.to_string();
                if p.accepts_packages {
                    tag.push_str(" [add apps with --disable PKG]");
                }
                println!("{}{tag}\n    {}\n    {}", p.id, p.title, p.description);
                for c in &p.changes {
                    println!("    - {}", c.describe());
                }
            }
            Ok(())
        }
        "plan" | "apply" => {
            let yes = take_flag(&mut args, "--yes");
            let changes = changes_from_args(&mut args)?;
            no_extra(&args)?;
            let adb = device(&g, &store)?;
            let items = optimizer::plan(&adb, changes).map_err(fmt)?;
            for i in &items {
                let state = match (&i.blocked, i.no_op) {
                    (Some(b), _) => format!("BLOCKED: {b}"),
                    (None, true) => "already done".into(),
                    (None, false) => format!("risk {:?}", i.risk),
                };
                println!("- {} [{state}]\n    {}\n    Undo: {}", i.summary, i.explanation, i.restore);
            }
            if cmd == "plan" {
                println!("\nNothing was changed. Run the same command with `apply ... --yes` to apply.");
                return Ok(());
            }
            if !yes {
                return Err("refusing to apply without --yes".into());
            }
            let outcome = optimizer::apply(&adb, &store, &items).map_err(fmt)?;
            print_journal(&outcome.journal);
            println!("Journal {} saved. Undo with `couchlab restore {}`.", outcome.journal.id, outcome.journal.id);
            Ok(())
        }
        "optimize" => {
            let yes = take_flag(&mut args, "--yes");
            let measure = take_all(&mut args, "--measure")?
                .iter()
                .map(|p| PackageName::parse(p))
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| e.to_string())?;
            let runs = launch_runs(&mut args)?;
            let changes = changes_from_args(&mut args)?;
            no_extra(&args)?;
            let adb = device(&g, &store)?;
            let companion = couchlab::snapshot::Snapshot::read(&adb).map_err(fmt)?.companion.is_some();
            let req = DiagnosisRequest {
                launch_packages: measure,
                launch_opts: BenchOptions { runs, ..BenchOptions::default() },
                shell_runs: 10,
                navigation: companion,
                ..Default::default()
            };
            let before = diagnosis::run(&adb, &req, &mut |s| eprintln!("... before: {s}")).map_err(fmt)?;
            store.save(Kind::Run, &before.id, &before).map_err(|e| e.to_string())?;
            let items = optimizer::plan(&adb, changes).map_err(fmt)?;
            for i in &items {
                let state = match (&i.blocked, i.no_op) {
                    (Some(b), _) => format!("BLOCKED: {b}"),
                    (None, true) => "already done".into(),
                    (None, false) => format!("risk {:?}{}", i.risk, if i.reversible { "" } else { ", one-time" }),
                };
                println!("- {} [{state}]\n    Undo: {}", i.summary, i.restore);
            }
            if !yes {
                use std::io::Write;
                print!("Apply these changes? Type yes to continue: ");
                let _ = std::io::stdout().flush();
                let mut answer = String::new();
                let _ = std::io::stdin().read_line(&mut answer);
                if answer.trim() != "yes" {
                    println!("Nothing was changed. The measurement was saved as {}.", before.id);
                    return Ok(());
                }
            }
            let outcome = optimizer::apply(&adb, &store, &items).map_err(fmt)?;
            print_journal(&outcome.journal);
            std::thread::sleep(std::time::Duration::from_secs(3));
            let after = diagnosis::run(&adb, &req, &mut |s| eprintln!("... after: {s}")).map_err(fmt)?;
            store.save(Kind::Run, &after.id, &after).map_err(|e| e.to_string())?;
            print!("{}", report::compare_markdown(&before, &after));
            println!("Undo with `couchlab restore {}`.", outcome.journal.id);
            Ok(())
        }
        "journals" => {
            if let Some(id) = args.first() {
                no_extra(&args[1..])?;
                let j: Journal = store.load(Kind::Journal, id).map_err(|e| e.to_string())?;
                print_journal(&j);
                return Ok(());
            }
            for id in store.list(Kind::Journal).map_err(|e| e.to_string())? {
                match store.load::<Journal>(Kind::Journal, &id) {
                    Ok(j) => {
                        let state = match (j.restorable().len(), &j.restored_at) {
                            (0, Some(t)) => format!("undone {t}"),
                            (0, None) => "nothing to undo".into(),
                            (n, _) => format!("{n} can be undone"),
                        };
                        println!("{}  {}  {}  {} change(s), {state}", j.id, j.created, j.device_model, j.entries.len())
                    }
                    Err(e) => println!("{id}  unreadable: {e}"),
                }
            }
            Ok(())
        }
        "restore" => {
            let entries = take_all(&mut args, "--entry")?
                .iter()
                .map(|n| n.parse::<usize>().ok().filter(|n| *n >= 1).map(|n| n - 1))
                .collect::<Option<Vec<_>>>()
                .ok_or("--entry needs an entry number from `couchlab journals JOURNAL_ID`, starting at 1")?;
            let id = one_arg(&args, "JOURNAL_ID")?;
            let adb = device(&g, &store)?;
            let journal: Journal = store.load(Kind::Journal, &id).map_err(|e| e.to_string())?;
            let snap = couchlab::snapshot::Snapshot::read(&adb).map_err(fmt)?;
            let other_build = snap.fingerprint() != journal.device_fingerprint;
            let other_unit = journal.device_key.as_ref().is_some_and(|k| *k != snap.device_key());
            if other_build || other_unit {
                return Err("the connected TV is not the one these changes were made on".into());
            }
            let only = (!entries.is_empty()).then_some(entries.as_slice());
            let j = optimizer::restore_entries(&adb, &store, &id, only).map_err(fmt)?;
            print_journal(&j);
            Ok(())
        }
        other => Err(format!("unknown command {other:?}\n\n{USAGE}")),
    }
}

fn changes_from_args(args: &mut Vec<String>) -> Result<Vec<Change>, String> {
    let mut changes = Vec::new();
    if let Some(id) = take_value(args, "--profile")? {
        let p = optimizer::find_profile(&id).ok_or_else(|| format!("unknown profile {id}; see `couchlab profiles`"))?;
        changes.extend(p.changes);
    }
    for pkg in take_all(args, "--disable")? {
        changes.push(Change::DisablePackage { package: PackageName::parse(&pkg).map_err(|e| e.to_string())? });
    }
    for pkg in take_all(args, "--enable")? {
        changes.push(Change::EnablePackage { package: PackageName::parse(&pkg).map_err(|e| e.to_string())? });
    }
    if changes.is_empty() {
        return Err("choose --profile ID or --disable PKG".into());
    }
    Ok(changes)
}

fn print_journal(j: &Journal) {
    for (n, e) in j.entries.iter().enumerate() {
        let mark = match e.status {
            EntryStatus::Applied | EntryStatus::Restored if e.verified => "ok",
            EntryStatus::Skipped | EntryStatus::RestoreSkipped => "skipped",
            _ => "CHECK",
        };
        println!("{:>3}. [{mark}] {}: {:?}. {}", n + 1, e.change.describe(), e.status, e.message);
    }
}

fn fmt(e: AdbError) -> String {
    e.to_string()
}

fn no_extra(args: &[String]) -> CliResult {
    if args.is_empty() { Ok(()) } else { Err(format!("unexpected arguments: {}", args.join(" "))) }
}

fn one_arg(args: &[String], name: &str) -> Result<String, String> {
    match args {
        [one] => Ok(one.clone()),
        _ => Err(format!("expected exactly one argument: {name}")),
    }
}

fn base_adb(g: &Global, store: &Store) -> Result<Adb, String> {
    let configured = match &g.adb_path {
        Some(p) => Some(p.clone()),
        None => store.load_config().map_err(|e| e.to_string())?.adb_path,
    };
    let loc = adb::locate(configured.as_deref()).map_err(fmt)?;
    Ok(Adb::new(loc.path))
}

fn device(g: &Global, store: &Store) -> Result<Adb, String> {
    couchlab::select_device(&base_adb(g, store)?, g.serial.as_ref()).map_err(fmt)
}
