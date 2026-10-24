//! A stateful stand-in for `adb`, used by the integration tests and for
//! trying the UI without a TV. It simulates one or more devices described by
//! a JSON file: `$FAKE_ADB_STATE`, or `fake-adb-state.json` next to the path
//! it was invoked as (tests link the binary into a per-test directory, which
//! keeps parallel tests isolated). Package and settings changes are written
//! back to that file. Every shell command is appended to `<file>.log`, and
//! every adb invocation to `<file>.calls` (used to measure round trips).
//!
//! It implements only the commands Couchlab issues. Output formats follow
//! the documented formats of the corresponding Android tools; they are not
//! recordings from real hardware.

use serde_json::{Map, Value, json};
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

struct Sim {
    path: PathBuf,
    state: Value,
    dirty: bool,
}

impl Sim {
    fn dev(&mut self) -> &mut Map<String, Value> {
        self.state.as_object_mut().expect("state is an object")
    }
    fn get(&self, key: &str) -> &Value {
        self.state.get(key).unwrap_or(&Value::Null)
    }
    fn str(&self, key: &str) -> String {
        self.get(key).as_str().unwrap_or("").to_string()
    }
    fn set(&mut self, key: &str, v: Value) {
        self.dev().insert(key.to_string(), v);
        self.dirty = true;
    }
}

/// Captured output of one simulated command.
#[derive(Default)]
struct Out {
    out: String,
    err: String,
    code: u8,
}

impl Out {
    fn line(&mut self, s: impl AsRef<str>) {
        self.out.push_str(s.as_ref());
        self.out.push('\n');
    }
    fn raw(&mut self, s: impl AsRef<str>) {
        self.out.push_str(s.as_ref());
    }
    fn fail(mut self, code: u8, msg: impl AsRef<str>) -> Out {
        self.err.push_str(msg.as_ref());
        self.err.push('\n');
        self.code = code;
        self
    }
}

fn main() -> ExitCode {
    let argv0 = std::env::args().next().map(PathBuf::from);
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let beside = argv0.as_ref().and_then(|p| p.parent()).map(|d| d.join("fake-adb-state.json")).filter(|p| p.is_file());
    let Some(path) = std::env::var_os("FAKE_ADB_STATE").map(PathBuf::from).or(beside) else {
        if args.first().map(String::as_str) == Some("version") {
            println!("Android Debug Bridge version 1.0.41 (couchlab-fake-adb)");
            return ExitCode::SUCCESS;
        }
        println!("List of devices attached\n");
        return ExitCode::SUCCESS;
    };
    let state: Value = match fs::read(&path).map(|b| serde_json::from_slice(&b)) {
        Ok(Ok(v)) => v,
        _ => {
            eprintln!("fake-adb: cannot read state file {}", path.display());
            return ExitCode::from(2);
        }
    };
    let mut sim = Sim { path, state, dirty: false };
    append(&sim, "calls", &args.join(" "));

    let mut serial = None;
    if args.first().map(String::as_str) == Some("-s") && args.len() > 1 {
        serial = Some(args.remove(1));
        args.remove(0);
    }
    let o = dispatch(&mut sim, serial.as_deref(), &args);
    print!("{}", o.out);
    eprint!("{}", o.err);
    if sim.dirty {
        let bytes = serde_json::to_vec_pretty(&sim.state).expect("serialize");
        fs::write(&sim.path, bytes).expect("write state");
    }
    ExitCode::from(o.code)
}

fn append(sim: &Sim, ext: &str, line: &str) {
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(sim.path.with_extension(ext)) {
        let _ = writeln!(f, "{line}");
    }
}

fn usable_devices(sim: &Sim) -> Vec<Value> {
    sim.get("devices").as_array().cloned().unwrap_or_default()
}

fn dispatch(sim: &mut Sim, serial: Option<&str>, args: &[String]) -> Out {
    let mut o = Out::default();
    let devices = usable_devices(sim);
    let a: Vec<&str> = args.iter().map(String::as_str).collect();
    match a.as_slice() {
        ["version"] => o.line("Android Debug Bridge version 1.0.41 (couchlab-fake-adb)"),
        ["devices", ..] => {
            o.line("List of devices attached");
            for d in &devices {
                let model = d["model"]
                    .as_str()
                    .map(|m| format!(" product:sim model:{} device:sim transport_id:1", m.replace(' ', "_")));
                o.line(format!(
                    "{}\t{}{}",
                    d["serial"].as_str().unwrap_or("?"),
                    d["state"].as_str().unwrap_or("device"),
                    model.unwrap_or_default()
                ));
            }
            o.line("");
        }
        ["connect", target] => {
            if sim.get("connect_ok").as_bool().unwrap_or(false) {
                o.line(format!("connected to {target}"));
            } else {
                o.line(format!("failed to connect to '{target}': Connection refused"));
            }
        }
        ["pair", target, code] => {
            if Some(*code) == sim.get("pair_code").as_str() {
                o.line(format!("Successfully paired to {target} [guid=adb-sim]"));
            } else {
                return o.fail(1, "Failed: Wrong password or connection was dropped.");
            }
        }
        ["disconnect", s] => o.line(format!("disconnected {s}")),
        ["mdns", "check"] => {
            if sim.get("mdns").is_null() {
                o.line("ERROR: mdns daemon unavailable");
            } else {
                o.line("mdns daemon version [Openscreen discovery 0.0.0]");
            }
        }
        ["mdns", "services"] => {
            o.line("List of discovered mdns services");
            for svc in sim.get("mdns").as_array().cloned().unwrap_or_default() {
                o.line(format!(
                    "{}\t{}\t{}",
                    svc["name"].as_str().unwrap_or(""),
                    svc["type"].as_str().unwrap_or(""),
                    svc["address"].as_str().unwrap_or("")
                ));
            }
        }
        _ => {
            // Everything below needs exactly one target device.
            let target = match serial {
                Some(s) => devices.iter().find(|d| d["serial"] == s).cloned(),
                None if devices.len() == 1 => devices.first().cloned(),
                None if devices.is_empty() => return o.fail(1, "adb: no devices/emulators found"),
                None => return o.fail(1, "adb: more than one device/emulator"),
            };
            let Some(d) = target else {
                return o.fail(1, format!("adb: device '{}' not found", serial.unwrap_or("")));
            };
            if d["state"] != "device" {
                return o.fail(1, format!("adb: device {}", d["state"].as_str().unwrap_or("offline")));
            }
            // Simulated disconnect: the device vanishes after N device commands.
            if let Some(left) = sim.get("drop_after_calls").as_u64() {
                if left == 0 {
                    sim.set("devices", json!([]));
                    return o.fail(1, "adb: device offline");
                }
                sim.set("drop_after_calls", json!(left - 1));
            }
            return device_command(sim, &a);
        }
    }
    o
}

fn device_command(sim: &mut Sim, a: &[&str]) -> Out {
    match a {
        ["shell", rest @ ..] => {
            let cmd = rest.join(" ");
            if cmd.starts_with("{ ") && cmd.contains("__CL_") {
                run_batch(sim, &cmd)
            } else {
                append(sim, "log", &cmd);
                shell(sim, &cmd)
            }
        }
        ["push", local, remote] => {
            let pushed = sim.dev().entry("pushed").or_insert(json!([]));
            pushed.as_array_mut().expect("array").push(json!(remote));
            sim.dirty = true;
            let mut o = Out::default();
            o.line(format!("{local}: 1 file pushed, 0 skipped."));
            o
        }
        ["install", rest @ ..] => install(sim, rest),
        ["uninstall", pkg] => {
            let mut o = Out::default();
            let removed = sim.dev().get_mut("packages").and_then(|p| p.as_object_mut()).and_then(|p| p.remove(*pkg));
            sim.dirty = true;
            if removed.is_some() {
                o.line("Success");
            } else {
                o.line("Failure [DELETE_FAILED_INTERNAL_ERROR]");
                o.code = 1;
            }
            o
        }
        _ => Out::default().fail(1, format!("fake-adb: unsupported command {a:?}")),
    }
}

/// Executes Couchlab's batch scripts: `{ CMD; } 2>&1; printf '\n__CL_<nonce>_<i>_%d__\n' $?; ...`
fn run_batch(sim: &mut Sim, script: &str) -> Out {
    let mut o = Out::default();
    let mut rest = script;
    while let Some(start) = rest.find("{ ") {
        let body = &rest[start + 2..];
        let Some(end) = body.find("; } 2>&1; printf '\\n") else { break };
        let cmd = &body[..end];
        let after = &body[end + "; } 2>&1; printf '\\n".len()..];
        let Some(fmt_end) = after.find("%d__\\n' $?") else { break };
        let marker_prefix = &after[..fmt_end];
        append(sim, "log", cmd);
        let r = shell(sim, cmd);
        o.raw(&r.out);
        o.raw(&r.err);
        o.raw(format!("\n{marker_prefix}{}__\n", r.code));
        rest = &after[fmt_end..];
    }
    o
}

fn install(sim: &mut Sim, args: &[&str]) -> Out {
    let mut o = Out::default();
    let result = sim.get("install_result").as_str().unwrap_or("Success").to_string();
    o.line("Performing Streamed Install");
    if result != "Success" {
        o.line(format!("adb: failed to install {}: {result}", args.last().unwrap_or(&"")));
        o.code = 1;
        return o;
    }
    let version = sim.get("apk_version_code").as_u64().unwrap_or(3);
    let installed = sim.get("packages").get("app.couchlab.tv").and_then(|p| p["version_code"].as_u64());
    if let Some(v) = installed {
        if v > version && !args.contains(&"-d") {
            o.line("adb: failed to install couchlab-tv.apk: Failure [INSTALL_FAILED_VERSION_DOWNGRADE]");
            o.code = 1;
            return o;
        }
    }
    let pkgs = sim.dev().entry("packages").or_insert(json!({}));
    pkgs["app.couchlab.tv"] = json!({"system": false, "enabled": true, "leanback": ".HomeActivity", "version_code": version, "version_name": format!("0.{version}.0")});
    sim.dirty = true;
    o.line("Success");
    o
}

fn shell(sim: &mut Sim, cmd: &str) -> Out {
    let mut o = Out::default();
    if let Some(ms) = sim.get("delay_ms").get(cmd).and_then(Value::as_u64) {
        std::thread::sleep(Duration::from_millis(ms));
    }
    if let Some(msg) = sim.get("fail").get(cmd).and_then(Value::as_str) {
        return o.fail(1, msg);
    }
    let w = words(cmd);
    let w: Vec<&str> = w.iter().map(String::as_str).collect();
    let packages = sim.get("packages").as_object().cloned().unwrap_or_default();
    let list = |o: &mut Out, filter: &dyn Fn(&Value) -> bool| {
        for (name, p) in &packages {
            if filter(p) {
                o.line(format!("package:{name}"));
            }
        }
    };
    match w.as_slice() {
        ["true"] => {}
        ["getprop"] => {
            for (k, v) in sim.get("props").as_object().cloned().unwrap_or_default() {
                o.line(format!("[{k}]: [{}]", v.as_str().unwrap_or("")));
            }
        }
        ["cat", "/proc/meminfo"] => o.raw(sim.str("meminfo")),
        ["wm", "size"] => o.raw(sim.str("wm_size")),
        ["wm", "density"] => o.raw(sim.str("wm_density")),
        ["df", "-k", "/data"] => o.raw(sim.str("df")),
        ["ps", "-A"] => {
            o.line("USER PID PPID VSZ RSS WCHAN ADDR S NAME");
            for i in 0..sim.get("process_count").as_u64().unwrap_or(0) {
                o.line(format!("u0_a1 {i} 1 0 0 0 0 S proc{i}"));
            }
        }
        ["pm", "list", "packages"] => list(&mut o, &|_| true),
        ["pm", "list", "packages", "-s"] => list(&mut o, &|p| p["system"].as_bool().unwrap_or(false)),
        ["pm", "list", "packages", "-d"] => list(&mut o, &|p| !p["enabled"].as_bool().unwrap_or(true)),
        ["pm", "list", "packages", "-e"] => list(&mut o, &|p| p["enabled"].as_bool().unwrap_or(true)),
        ["pm", "list", "features"] => {
            for f in sim.get("features").as_array().cloned().unwrap_or_default() {
                o.line(format!("feature:{}", f.as_str().unwrap_or("")));
            }
        }
        ["pm", "help"] => {
            o.line("Package manager (package) commands:");
            if sim.get("supports_set_home").as_bool().unwrap_or(false) {
                o.line("  set-home-activity [--user USER_ID] TARGET-COMPONENT");
            }
        }
        ["pm", "disable-user", "--user", "0", pkg] => return set_enabled(sim, pkg, false),
        ["pm", "enable", pkg] => return set_enabled(sim, pkg, true),
        ["pm", "set-home-activity", "--user", "0", comp] => {
            if !sim.get("supports_set_home").as_bool().unwrap_or(false) {
                return o.fail(255, "Unknown command: set-home-activity");
            }
            sim.set("home", json!(comp));
            o.line("Success");
        }
        ["cmd", "package", "resolve-activity", "--brief", "-a", "android.intent.action.MAIN", "-c", cat, rest @ ..] => {
            let comp = if *cat == "android.intent.category.HOME" && rest.is_empty() {
                sim.get("home").as_str().map(str::to_string)
            } else {
                let pkg = rest.first().copied().unwrap_or("");
                let enabled = packages.get(pkg).is_some_and(|p| p["enabled"].as_bool().unwrap_or(true));
                let key = if cat.ends_with("LEANBACK_LAUNCHER") { "leanback" } else { "launcher" };
                packages.get(pkg).filter(|_| enabled).and_then(|p| p[key].as_str()).map(|c| format!("{pkg}/{c}"))
            };
            match comp {
                Some(c) => {
                    o.line("priority=0 preferredOrder=0 match=0x108000 specificIndex=-1 isDefault=true");
                    o.line(c);
                }
                None => o.line("No activity found"),
            }
        }
        ["cmd", "package", "query-activities", "--brief", "-a", "android.intent.action.MAIN", "-c", cat] => {
            if *cat == "android.intent.category.HOME" {
                for c in sim.get("home_candidates").as_array().cloned().unwrap_or_default() {
                    o.line("priority=0 preferredOrder=0 match=0x108000 specificIndex=-1 isDefault=false");
                    o.line(c.as_str().unwrap_or(""));
                }
            } else {
                for (name, p) in &packages {
                    if let (Some(c), true) = (p["leanback"].as_str(), p["enabled"].as_bool().unwrap_or(true)) {
                        o.line("priority=0 preferredOrder=0 match=0x108000 specificIndex=-1 isDefault=false");
                        o.line(format!("{name}/{c}"));
                    }
                }
            }
        }
        ["cmd", "package", "query-receivers", "--brief", "-a", "android.intent.action.BOOT_COMPLETED"] => {
            if sim.get("no_query_receivers").as_bool().unwrap_or(false) {
                return o.fail(255, "Unknown command: query-receivers");
            }
            for (name, p) in &packages {
                if p["boot"].as_bool().unwrap_or(false) && p["enabled"].as_bool().unwrap_or(true) {
                    o.line("priority=0 preferredOrder=0 match=0x108000 specificIndex=-1 isDefault=false");
                    o.line(format!("{name}/.BootReceiver"));
                }
            }
        }
        ["dumpsys", "package", pkg] => match packages.get(*pkg) {
            Some(p) => {
                o.line(format!("Packages:\n  Package [{pkg}] (1a2b3c):"));
                o.line(format!("    versionCode={} minSdk=23 targetSdk=34", p["version_code"].as_u64().unwrap_or(1)));
                o.line(format!("    versionName={}", p["version_name"].as_str().unwrap_or("1.0")));
                o.line("    firstInstallTime=2026-01-02 10:00:00");
                o.line("    lastUpdateTime=2026-09-01 12:30:00");
                o.line(format!(
                    "    User 0: ceDataInode=1 installed=true hidden=false suspended=false enabled={}",
                    if p["enabled"].as_bool().unwrap_or(true) { 0 } else { 3 }
                ));
            }
            None => o.line(format!("Unable to find package: {pkg}")),
        },
        ["dumpsys", "diskstats"] => o.raw(diskstats(sim, &packages)),
        ["dumpsys", "meminfo"] => o.raw(meminfo_all(sim, &packages)),
        ["settings", "get", ns, key] => {
            let v =
                sim.get("settings").get(format!("{ns}/{key}")).and_then(Value::as_str).unwrap_or("null").to_string();
            o.line(v);
        }
        ["settings", "put", ns, key, value] => {
            let k = format!("{ns}/{key}");
            let v = value.to_string();
            sim.dev().entry("settings").or_insert(json!({})).as_object_mut().expect("obj").insert(k, json!(v));
            sim.dirty = true;
        }
        ["settings", "delete", ns, key] => {
            let k = format!("{ns}/{key}");
            if let Some(m) = sim.dev().get_mut("settings").and_then(Value::as_object_mut) {
                m.remove(&k);
            }
            sim.dirty = true;
            o.line("Deleted 1 rows");
        }
        ["am", "force-stop", _] | ["input", "keyevent", ..] | ["mkdir", "-p", _] | ["rm", "-f", _] => {}
        // Android 10+: the TV app's wallpaper provider (needs Couchlab TV 0.3.0, version code 3).
        ["content", "write", "--uri", uri, "<", staged] => {
            let tv = packages.get("app.couchlab.tv").and_then(|p| p["version_code"].as_u64()).unwrap_or(0);
            if tv < 3 {
                o.line(format!("Error while accessing provider:{uri}"));
                o.line(format!("java.lang.IllegalArgumentException: Unknown URI {uri}"));
            } else if !uri
                .rsplit('/')
                .next()
                .is_some_and(|n| n.ends_with(".png") || n.ends_with(".jpg") || n.ends_with(".webp"))
            {
                o.line("java.io.FileNotFoundException: invalid wallpaper name");
            } else {
                let received = sim.dev().entry("wallpapers").or_insert(json!([]));
                received.as_array_mut().expect("array").push(json!({ "uri": uri, "from": staged }));
                sim.dirty = true;
            }
        }
        ["am", "kill-all"] => {
            let n = sim.get("process_count").as_u64().unwrap_or(0);
            sim.set("process_count", json!(n.saturating_sub(n / 4)));
        }
        ["cat", path] if path.starts_with("/sdcard/Android/data/app.couchlab.tv/files/") => {
            match sim.get("tv_files").get(*path).and_then(Value::as_str) {
                Some(content) => o.raw(content),
                None => return o.fail(1, format!("cat: {path}: No such file or directory")),
            }
        }
        ["am", "start", "-W", "-n", comp, ..] => {
            let pkg = comp.split('/').next().unwrap_or("").to_string();
            let seq = sim.get("launch_ms").get(&pkg).and_then(Value::as_array).cloned().unwrap_or_default();
            if seq.is_empty() {
                o.line(format!("Starting: Intent {{ cmp={comp} }}"));
                o.line(format!("Error: Activity class {{{comp}}} does not exist."));
                o.code = 1;
                return o;
            }
            let counter_key = format!("launch_counter/{pkg}");
            let n = sim.get(&counter_key).as_u64().unwrap_or(0);
            sim.set(&counter_key, json!(n + 1));
            let ms = seq[n as usize % seq.len()].as_u64().unwrap_or(0);
            o.line(format!(
                "Starting: Intent {{ cmp={comp} }}\nStatus: ok\nLaunchState: COLD\nActivity: {comp}\nTotalTime: {ms}\nWaitTime: {}\nComplete",
                ms + 4
            ));
        }
        ["am", "start", "-n", comp, ..] => o.line(format!("Starting: Intent {{ cmp={comp} }}")),
        ["dumpsys", "gfxinfo", _, "reset"] => {}
        ["dumpsys", "gfxinfo", _] => o.raw(sim.str("gfxinfo")),
        ["dumpsys", "meminfo", _] => o.raw(sim.str("app_meminfo")),
        _ => return o.fail(127, format!("/system/bin/sh: {cmd}: not supported by couchlab-fake-adb")),
    }
    o
}

/// `dumpsys diskstats` (Android 8+): free space line plus parallel arrays of package sizes.
fn diskstats(sim: &Sim, packages: &Map<String, Value>) -> String {
    let names: Vec<&String> = packages.keys().collect();
    let size = |k: &str| -> Vec<String> {
        names.iter().map(|n| packages[n.as_str()][k].as_u64().unwrap_or(1_000_000).to_string()).collect()
    };
    let mut s = String::from("Latency: 2ms [512B Data Write]\n");
    s.push_str(&sim.str("diskstats_free"));
    s.push_str("System Size: 3000000000\n");
    s.push_str(&format!(
        "Package Names: [{}]\n",
        names.iter().map(|n| format!("\"{n}\"")).collect::<Vec<_>>().join(",")
    ));
    s.push_str(&format!("App Sizes: [{}]\n", size("apk_bytes").join(",")));
    s.push_str(&format!("App Data Sizes: [{}]\n", size("data_bytes").join(",")));
    s.push_str(&format!("Cache Sizes: [{}]\n", size("cache_bytes").join(",")));
    s
}

/// `dumpsys meminfo` summary: per-process PSS for running packages.
fn meminfo_all(sim: &Sim, packages: &Map<String, Value>) -> String {
    let mut rows: Vec<(u64, &String)> =
        packages.iter().filter_map(|(n, p)| p["pss_kb"].as_u64().map(|k| (k, n))).collect();
    rows.sort_by_key(|r| std::cmp::Reverse(r.0));
    let mut s = String::from(
        "Applications Memory Usage (in Kilobytes):\nUptime: 1000 Realtime: 1000\n\nTotal PSS by process:\n",
    );
    for (i, (kb, name)) in rows.iter().enumerate() {
        s.push_str(&format!("    {}K: {name} (pid {} / activities)\n", group(*kb), 1000 + i));
    }
    s.push_str(&format!("\nTotal RAM: {}K (status normal)\n", group(1_983_000)));
    let _ = sim;
    s
}

fn group(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// Minimal POSIX-shell word splitting with single quotes, which is all
/// Couchlab's `sh_quote` produces.
fn words(cmd: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_word = false;
    let mut quoted = false;
    for c in cmd.chars() {
        match c {
            '\'' => {
                quoted = !quoted;
                in_word = true;
            }
            c if c.is_whitespace() && !quoted => {
                if in_word {
                    out.push(std::mem::take(&mut cur));
                    in_word = false;
                }
            }
            c => {
                cur.push(c);
                in_word = true;
            }
        }
    }
    if in_word {
        out.push(cur);
    }
    out
}

fn set_enabled(sim: &mut Sim, pkg: &str, enabled: bool) -> Out {
    let o = Out::default();
    let refuse = sim.get("refuse_disable").as_array().is_some_and(|a| a.iter().any(|p| p == pkg));
    if refuse && !enabled {
        return o.fail(
            255,
            format!(
                "Exception occurred while executing 'disable-user':\njava.lang.IllegalArgumentException: Cannot disable a protected package: {pkg}"
            ),
        );
    }
    let Some(p) = sim.dev().get_mut("packages").and_then(|p| p.get_mut(pkg)) else {
        return o.fail(255, format!("Exception occurred while executing: Unknown package: {pkg}"));
    };
    p["enabled"] = json!(enabled);
    sim.dirty = true;
    let mut o = o;
    o.line(format!("Package {pkg} new state: {}", if enabled { "enabled" } else { "disabled-user" }));
    o
}
