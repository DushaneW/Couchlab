//! The only place where Couchlab starts processes. Every call has an explicit
//! timeout, captures exit status and output, and passes arguments as a vector
//! (never through a host shell).

use crate::ident::{HostPort, PackageName, Serial};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use std::{fmt, thread};

pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(20);
/// Output beyond this is truncated; protects against a misbehaving device.
const MAX_OUTPUT: usize = 16 * 1024 * 1024;

#[derive(Debug)]
pub enum AdbError {
    NotFound(String),
    Spawn(std::io::Error),
    Timeout {
        args: String,
        after: Duration,
    },
    Failed {
        args: String,
        code: Option<i32>,
        stderr: String,
    },
    /// The command ran, but the output did not have the expected form.
    Unexpected {
        what: String,
        output: String,
    },
    Invalid(crate::ident::InvalidIdent),
    /// No usable device; the message tells the user what to do.
    Device(String),
    /// The user stopped the operation.
    Cancelled,
}

impl fmt::Display for AdbError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AdbError::NotFound(why) => write!(f, "adb executable not found: {why}"),
            AdbError::Spawn(e) => write!(f, "could not start adb: {e}"),
            AdbError::Timeout { args, after } => {
                write!(f, "adb {args} did not finish within {} s", after.as_secs())
            }
            AdbError::Failed { args, code, stderr } => {
                let code = code.map_or("signal".to_string(), |c| c.to_string());
                write!(f, "adb {args} failed (exit {code}): {}", stderr.trim())
            }
            AdbError::Unexpected { what, output } => {
                let shown: String = output.chars().take(300).collect();
                write!(f, "unexpected output for {what}: {shown:?}")
            }
            AdbError::Invalid(e) => write!(f, "{e}"),
            AdbError::Device(msg) => f.write_str(msg),
            AdbError::Cancelled => f.write_str("cancelled"),
        }
    }
}

impl std::error::Error for AdbError {}

impl From<crate::ident::InvalidIdent> for AdbError {
    fn from(e: crate::ident::InvalidIdent) -> Self {
        AdbError::Invalid(e)
    }
}

#[derive(Debug, Clone)]
pub struct Output {
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub elapsed: Duration,
}

impl Output {
    pub fn success(&self) -> bool {
        self.code == Some(0)
    }
}

/// Run `program args...` with a hard timeout. Output is read on separate
/// threads so a full pipe can never deadlock the wait loop.
pub fn run(program: &Path, args: &[String], timeout: Duration) -> Result<Output, AdbError> {
    let start = Instant::now();
    let mut cmd = Command::new(program);
    cmd.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    // The windowless app would otherwise flash a console window for every adb call.
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = cmd.spawn().map_err(AdbError::Spawn)?;

    let out_reader = spawn_reader(child.stdout.take());
    let err_reader = spawn_reader(child.stderr.take());

    let status = loop {
        match child.try_wait().map_err(AdbError::Spawn)? {
            Some(status) => break status,
            None if start.elapsed() >= timeout => {
                // kill() can fail if the process exited in between; wait() reaps it either way.
                let _ = child.kill();
                let _ = child.wait();
                return Err(AdbError::Timeout { args: args.join(" "), after: timeout });
            }
            None => thread::sleep(Duration::from_millis(5)),
        }
    };
    // `adb devices` may start the adb server as a background process. If that
    // process inherited our pipes they never close, so output collection is
    // bounded instead of joining the reader threads unconditionally.
    let grace = Duration::from_secs(2);
    let stdout = out_reader.collect(grace);
    let stderr = err_reader.collect(grace);
    Ok(Output { code: status.code(), stdout, stderr, elapsed: start.elapsed() })
}

/// Collects a pipe on its own thread. Data is appended as it arrives, so
/// whatever was read is available even if the pipe never reaches EOF.
struct Reader {
    buf: std::sync::Arc<std::sync::Mutex<Vec<u8>>>,
    done: std::sync::mpsc::Receiver<()>,
}

impl Reader {
    fn collect(self, grace: Duration) -> String {
        // Timing out only means the pipe is still open; use what arrived.
        let _ = self.done.recv_timeout(grace);
        let bytes = self.buf.lock().map(|b| b.clone()).unwrap_or_default();
        // Device output is untrusted and occasionally not UTF-8.
        String::from_utf8_lossy(&bytes).replace("\r\n", "\n")
    }
}

fn spawn_reader<R: Read + Send + 'static>(pipe: Option<R>) -> Reader {
    let buf = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let (tx, done) = std::sync::mpsc::channel();
    let shared = std::sync::Arc::clone(&buf);
    thread::spawn(move || {
        if let Some(mut pipe) = pipe {
            let mut chunk = [0u8; 8192];
            loop {
                match pipe.read(&mut chunk) {
                    Ok(0) => break,
                    Ok(n) => {
                        let Ok(mut b) = shared.lock() else { break };
                        // Keep reading past the cap: a full pipe would block the
                        // process until it hit the timeout.
                        let room = MAX_OUTPUT.saturating_sub(b.len());
                        b.extend_from_slice(&chunk[..n.min(room)]);
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                    // A read error ends collection; the exit code still reports failure.
                    Err(_) => break,
                }
            }
        }
        let _ = tx.send(());
    });
    Reader { buf, done }
}

/// Output of one command in a [`Adb::shell_batch`].
#[derive(Debug, Clone, PartialEq)]
pub struct BatchResult {
    /// `None` if the batch was cut off before this command finished.
    pub code: Option<i32>,
    pub output: String,
}

impl BatchResult {
    pub fn ok(&self) -> Option<&str> {
        (self.code == Some(0)).then_some(self.output.as_str())
    }

    /// The output if the command succeeded, otherwise an error naming it.
    pub fn require(&self, what: &str) -> Result<&str, AdbError> {
        self.ok().ok_or_else(|| AdbError::Failed {
            args: format!("shell {what}"),
            code: self.code,
            stderr: self.output.clone(),
        })
    }
}

fn batch_nonce() -> String {
    let mut b = [0u8; 6];
    // Without OS randomness a fixed nonce still works; it only weakens spoof resistance.
    let _ = getrandom::getrandom(&mut b);
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub(crate) fn batch_script(commands: &[&str], nonce: &str) -> String {
    commands
        .iter()
        .enumerate()
        .map(|(i, c)| format!("{{ {c}; }} 2>&1; printf '\\n__CL_{nonce}_{i}_%d__\\n' $?"))
        .collect::<Vec<_>>()
        .join("; ")
}

/// Split batched output at the markers. Commands after the last marker
/// (batch interrupted) are reported with `code: None`.
pub(crate) fn parse_batch(out: &str, nonce: &str, n: usize) -> Vec<BatchResult> {
    let mut results = Vec::with_capacity(n);
    let mut rest = out;
    for i in 0..n {
        let marker = format!("__CL_{nonce}_{i}_");
        let Some(pos) = rest.find(&marker) else { break };
        let mut output = &rest[..pos];
        // printf added one newline before the marker.
        output = output.strip_suffix('\n').unwrap_or(output);
        let after = &rest[pos + marker.len()..];
        let end = after.find("__").unwrap_or(after.len());
        let code = after[..end].trim().parse::<i32>().ok();
        results.push(BatchResult { code, output: output.to_string() });
        rest = after.get(end + 2..).unwrap_or("");
        rest = rest.strip_prefix('\n').unwrap_or(rest);
    }
    if !results.is_empty() {
        while results.len() < n {
            results.push(BatchResult { code: None, output: String::new() });
        }
    }
    results
}

/// Where the adb executable was found, so the UI can explain it.
#[derive(Debug, Clone, serde::Serialize)]
pub struct AdbLocation {
    pub path: PathBuf,
    pub source: &'static str,
}

/// Locate adb: explicit configuration, `ADB` env var, `PATH`, then the
/// standard Android SDK locations.
pub fn locate(configured: Option<&Path>) -> Result<AdbLocation, AdbError> {
    if let Some(p) = configured {
        return if p.is_file() {
            Ok(AdbLocation { path: p.to_path_buf(), source: "configured path" })
        } else {
            Err(AdbError::NotFound(format!("configured path {} is not a file", p.display())))
        };
    }
    if let Some(p) = std::env::var_os("ADB").map(PathBuf::from) {
        if p.is_file() {
            return Ok(AdbLocation { path: p, source: "ADB environment variable" });
        }
    }
    let exe = if cfg!(windows) { "adb.exe" } else { "adb" };
    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths) {
            let p = dir.join(exe);
            if p.is_file() {
                return Ok(AdbLocation { path: p, source: "PATH" });
            }
        }
    }
    let mut sdk_roots: Vec<PathBuf> =
        ["ANDROID_HOME", "ANDROID_SDK_ROOT"].iter().filter_map(|v| std::env::var_os(v).map(PathBuf::from)).collect();
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        sdk_roots.push(PathBuf::from(local).join("Android").join("Sdk"));
    }
    if let Some(home) = std::env::var_os("HOME") {
        sdk_roots.push(PathBuf::from(&home).join("Android").join("Sdk"));
        sdk_roots.push(PathBuf::from(&home).join("Library/Android/sdk"));
    }
    for root in sdk_roots {
        let p = root.join("platform-tools").join(exe);
        if p.is_file() {
            return Ok(AdbLocation { path: p, source: "Android SDK platform-tools" });
        }
    }
    Err(AdbError::NotFound(
        "install Android SDK Platform-Tools and add it to PATH, or set the adb path in settings".into(),
    ))
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct DeviceEntry {
    pub serial: Serial,
    /// `device`, `unauthorized`, `offline`, `recovery`, ...
    pub state: String,
    pub model: Option<String>,
    pub product: Option<String>,
}

impl DeviceEntry {
    pub fn usable(&self) -> bool {
        self.state == "device"
    }

    /// Plain-language explanation of non-usable states.
    pub fn state_help(&self) -> Option<&'static str> {
        match self.state.as_str() {
            "device" => None,
            "unauthorized" => Some(
                "The TV has not accepted this computer yet. Look at the TV and confirm the \
                 'Allow USB debugging' prompt (tick 'Always allow' to avoid repeats).",
            ),
            "offline" => Some(
                "The connection exists but the TV is not responding. Disconnect, wake the TV, \
                 and connect again.",
            ),
            "authorizing" => Some("Waiting for the TV to finish authorization."),
            "no permissions" => Some(
                "adb is not allowed to open this USB device. On Linux, install the Android udev rules \
                 (package android-sdk-platform-tools-common on Debian and Ubuntu), add your user to the \
                 plugdev group, log in again and reconnect the cable.",
            ),
            _ => Some("This connection state cannot be used for diagnostics."),
        }
    }
}

/// Parse `adb devices -l`. Lines that do not look like device entries
/// (daemon start banners, blank lines) are ignored; malformed serials are
/// skipped rather than trusted.
pub fn parse_devices(out: &str) -> Vec<DeviceEntry> {
    out.lines()
        .filter(|l| !l.starts_with("List of devices") && !l.starts_with('*'))
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let serial = Serial::parse(fields.next()?).ok()?;
            let mut state = fields.next()?.to_string();
            // `no permissions (...); see [...]` spans several fields.
            if state == "no" {
                state = format!("no {}", fields.next()?);
            }
            let mut model = None;
            let mut product = None;
            for f in fields {
                if let Some(v) = f.strip_prefix("model:") {
                    model = Some(v.replace('_', " "));
                } else if let Some(v) = f.strip_prefix("product:") {
                    product = Some(v.to_string());
                }
            }
            Some(DeviceEntry { serial, state, model, product })
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MdnsKind {
    /// Android 11+ "Pair device with pairing code" dialog is open.
    Pairing,
    /// Android 11+ wireless debugging, ready to connect (after pairing).
    Connect,
    /// Older network debugging that advertises itself (`_adb._tcp`).
    Legacy,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct MdnsService {
    pub name: String,
    pub kind: MdnsKind,
    pub address: HostPort,
}

/// Parse `adb mdns services`: `name<TAB>type<TAB>host:port` per line.
/// Unknown service types and malformed addresses are skipped.
pub fn parse_mdns_services(out: &str) -> Vec<MdnsService> {
    out.lines()
        .filter(|l| !l.starts_with("List of") && !l.starts_with('*'))
        .filter_map(|line| {
            // adb separates the fields with tabs; instance names may contain spaces.
            let f: Vec<&str> = if line.contains('\t') {
                line.split('\t').map(str::trim).filter(|f| !f.is_empty()).collect()
            } else {
                line.split_whitespace().collect()
            };
            let [name, kind, addr] = f.as_slice() else { return None };
            let kind = match kind.trim_end_matches('.') {
                "_adb-tls-pairing._tcp" => MdnsKind::Pairing,
                "_adb-tls-connect._tcp" => MdnsKind::Connect,
                "_adb._tcp" => MdnsKind::Legacy,
                _ => return None,
            };
            let address = HostPort::parse(addr, None).ok()?;
            let name: String = name.chars().filter(|c| !c.is_control()).take(80).collect();
            Some(MdnsService { name, kind, address })
        })
        .collect()
}

/// A handle on the adb executable, optionally bound to one device.
#[derive(Debug, Clone)]
pub struct Adb {
    pub path: PathBuf,
    pub serial: Option<Serial>,
    pub timeout: Duration,
}

impl Adb {
    pub fn new(path: PathBuf) -> Self {
        Self { path, serial: None, timeout: DEFAULT_TIMEOUT }
    }

    pub fn with_serial(&self, serial: Serial) -> Self {
        Self { serial: Some(serial), ..self.clone() }
    }

    fn base_args(&self) -> Vec<String> {
        match &self.serial {
            Some(s) => vec!["-s".into(), s.as_str().into()],
            None => vec![],
        }
    }

    /// Run an adb host command (no shell on the device).
    pub fn host(&self, args: &[&str], timeout: Duration) -> Result<Output, AdbError> {
        let mut all = self.base_args();
        all.extend(args.iter().map(|s| s.to_string()));
        run(&self.path, &all, timeout)
    }

    /// Run a command on the device shell and require exit status 0.
    ///
    /// `command` is passed as ONE argument and interpreted by the device's
    /// `sh`. Callers must build it only from validated identifiers and
    /// [`crate::ident::sh_quote`]d values.
    pub fn shell(&self, command: &str) -> Result<String, AdbError> {
        let out = self.shell_raw(command, self.timeout)?;
        if out.success() {
            Ok(out.stdout)
        } else {
            Err(AdbError::Failed {
                args: format!("shell {command}"),
                code: out.code,
                stderr: if out.stderr.trim().is_empty() { out.stdout } else { out.stderr },
            })
        }
    }

    pub fn shell_raw(&self, command: &str, timeout: Duration) -> Result<Output, AdbError> {
        let mut all = self.base_args();
        all.push("shell".into());
        all.push(command.into());
        run(&self.path, &all, timeout)
    }

    /// Run several read-only commands in ONE adb invocation. Over Wi-Fi each
    /// adb round trip costs tens of milliseconds, so the inventory and scans
    /// batch their reads. Each command's output (stdout and stderr merged)
    /// and exit status are separated by a marker containing a random nonce,
    /// so device output cannot forge a boundary.
    ///
    /// Same rule as [`Adb::shell`]: commands are built only from validated
    /// identifiers.
    pub fn shell_batch(&self, commands: &[&str], timeout: Duration) -> Result<Vec<BatchResult>, AdbError> {
        if commands.is_empty() {
            return Ok(Vec::new());
        }
        let nonce = batch_nonce();
        let script = batch_script(commands, &nonce);
        let out = self.shell_raw(&script, timeout)?;
        // A missing adb transport (device gone) shows up as a non-zero exit with no markers.
        let results = parse_batch(&out.stdout, &nonce, commands.len());
        if results.is_empty() && !out.success() {
            return Err(AdbError::Failed {
                args: "shell (batch)".into(),
                code: out.code,
                stderr: if out.stderr.trim().is_empty() { out.stdout } else { out.stderr },
            });
        }
        Ok(results)
    }

    pub fn version(&self) -> Result<String, AdbError> {
        let out = run(&self.path, &["version".into()], Duration::from_secs(10))?;
        if !out.success() {
            return Err(AdbError::Failed { args: "version".into(), code: out.code, stderr: out.stderr });
        }
        out.stdout
            .lines()
            .next()
            .map(|l| l.trim().to_string())
            .ok_or(AdbError::Unexpected { what: "adb version".into(), output: out.stdout })
    }

    pub fn devices(&self) -> Result<Vec<DeviceEntry>, AdbError> {
        // `adb devices` starts the adb server on first use, which can take a few seconds.
        let out = run(&self.path, &["devices".into(), "-l".into()], Duration::from_secs(30))?;
        if !out.success() {
            return Err(AdbError::Failed { args: "devices -l".into(), code: out.code, stderr: out.stderr });
        }
        Ok(parse_devices(&out.stdout))
    }

    /// TVs advertising wireless debugging on the local network, found by adb's
    /// own mDNS client. Couchlab does no network scanning of its own.
    /// `Err` means adb's discovery is unavailable on this computer.
    pub fn mdns_services(&self) -> Result<Vec<MdnsService>, AdbError> {
        let check = run(&self.path, &["mdns".into(), "check".into()], Duration::from_secs(15))?;
        let text = format!("{}{}", check.stdout, check.stderr);
        if !check.success() || text.contains("ERROR") || text.contains("unknown command") {
            return Err(AdbError::Failed { args: "mdns check".into(), code: check.code, stderr: text.trim().into() });
        }
        let out = run(&self.path, &["mdns".into(), "services".into()], Duration::from_secs(15))?;
        if !out.success() {
            return Err(AdbError::Failed { args: "mdns services".into(), code: out.code, stderr: out.stderr });
        }
        Ok(parse_mdns_services(&out.stdout))
    }

    /// `adb connect host:port`. adb reports most failures on stdout with exit 0,
    /// so the text is checked as well.
    pub fn connect(&self, target: &HostPort) -> Result<String, AdbError> {
        let t = target.to_string();
        let out = run(&self.path, &["connect".into(), t.clone()], Duration::from_secs(20))?;
        let text = format!("{}{}", out.stdout, out.stderr).trim().to_string();
        if out.success() && (text.starts_with("connected to") || text.starts_with("already connected")) {
            Ok(text)
        } else {
            Err(AdbError::Failed { args: format!("connect {t}"), code: out.code, stderr: text })
        }
    }

    /// Wireless-debugging pairing (Android 11+). The pairing code is used once
    /// and never stored.
    pub fn pair(&self, target: &HostPort, code: &str) -> Result<String, AdbError> {
        if code.len() != 6 || !code.chars().all(|c| c.is_ascii_digit()) {
            return Err(AdbError::Unexpected {
                what: "pairing code".into(),
                output: "expected the 6-digit code shown on the TV".into(),
            });
        }
        let t = target.to_string();
        let out = run(&self.path, &["pair".into(), t.clone(), code.into()], Duration::from_secs(30))?;
        let text = format!("{}{}", out.stdout, out.stderr).trim().to_string();
        if out.success() && text.contains("Successfully paired") {
            Ok(text)
        } else {
            Err(AdbError::Failed { args: format!("pair {t}"), code: out.code, stderr: text })
        }
    }

    pub fn disconnect(&self, serial: &Serial) -> Result<String, AdbError> {
        let out = run(&self.path, &["disconnect".into(), serial.as_str().into()], Duration::from_secs(10))?;
        let text = format!("{}{}", out.stdout, out.stderr).trim().to_string();
        if out.success() {
            Ok(text)
        } else {
            Err(AdbError::Failed { args: "disconnect".into(), code: out.code, stderr: text })
        }
    }

    /// Push a local file to the device. Used for wallpapers only: into the TV
    /// app's folder (Android 9 and older) or staged for its provider.
    pub fn push(&self, local: &Path, remote: &str) -> Result<(), AdbError> {
        let ok_remote = (remote.starts_with("/sdcard/Android/data/")
            || remote.starts_with("/data/local/tmp/couchlab-"))
            && !remote.contains("..")
            && remote.chars().all(|c| c.is_ascii_alphanumeric() || "/._-".contains(c));
        if !ok_remote {
            return Err(AdbError::Unexpected { what: "push destination".into(), output: remote.into() });
        }
        let mut all = self.base_args();
        all.extend(["push".into(), local.display().to_string(), remote.into()]);
        let out = run(&self.path, &all, Duration::from_secs(120))?;
        if out.success() {
            Ok(())
        } else {
            Err(AdbError::Failed { args: "push".into(), code: out.code, stderr: out.stderr })
        }
    }

    /// `adb install -r <apk>`. Returns the installer output; failure text
    /// (`Failure [INSTALL_FAILED_...]`) is in the error.
    pub fn install(&self, apk: &Path) -> Result<String, AdbError> {
        let mut all = self.base_args();
        all.extend(["install".into(), "-r".into(), apk.display().to_string()]);
        let out = run(&self.path, &all, Duration::from_secs(180))?;
        let text = format!("{}{}", out.stdout, out.stderr);
        if out.success() && text.lines().any(|l| l.trim() == "Success") {
            Ok(text.trim().to_string())
        } else {
            Err(AdbError::Failed { args: "install".into(), code: out.code, stderr: text.trim().to_string() })
        }
    }

    pub fn uninstall(&self, pkg: &PackageName) -> Result<String, AdbError> {
        let mut all = self.base_args();
        all.extend(["uninstall".into(), pkg.as_str().into()]);
        let out = run(&self.path, &all, Duration::from_secs(60))?;
        let text = format!("{}{}", out.stdout, out.stderr);
        if out.success() && text.contains("Success") {
            Ok(text.trim().to_string())
        } else {
            Err(AdbError::Failed { args: "uninstall".into(), code: out.code, stderr: text.trim().to_string() })
        }
    }

    pub fn force_stop(&self, pkg: &PackageName) -> Result<(), AdbError> {
        self.shell(&format!("am force-stop {pkg}")).map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn batch_round_trip_through_a_real_shell() {
        // /bin/sh stands in for the device shell; the script must be valid POSIX sh.
        let cmds =
            ["echo one", "echo two >&2; false", "printf 'no newline'", "exit_code_7() { return 7; }; exit_code_7"];
        let script = batch_script(&cmds, "abc123");
        let out = run(Path::new("/bin/sh"), &["-c".into(), script], DEFAULT_TIMEOUT).unwrap();
        let r = parse_batch(&out.stdout, "abc123", cmds.len());
        assert_eq!(r.len(), 4);
        assert_eq!((r[0].code, r[0].output.as_str()), (Some(0), "one\n"));
        assert_eq!((r[1].code, r[1].output.as_str()), (Some(1), "two\n"));
        assert_eq!((r[2].code, r[2].output.as_str()), (Some(0), "no newline"));
        assert_eq!(r[3].code, Some(7));
    }

    #[test]
    fn batch_markers_cannot_be_forged_without_the_nonce() {
        let out = "evil __CL_000000_0_0__\nreal\n\n__CL_abc_0_0__\n";
        let r = parse_batch(out, "abc", 1);
        assert_eq!(r[0].output, "evil __CL_000000_0_0__\nreal\n");
    }

    #[test]
    fn truncated_batch_marks_missing_commands() {
        let r = parse_batch("a\n\n__CL_n_0_0__\nb\n", "n", 3);
        assert_eq!(r.len(), 3);
        assert_eq!(r[0].code, Some(0));
        assert_eq!(r[1].code, None);
        assert!(parse_batch("garbage", "n", 2).is_empty());
    }

    #[test]
    fn parses_device_list() {
        let out = "* daemon not running; starting now at tcp:5037\n\
                   * daemon started successfully\n\
                   List of devices attached\n\
                   emulator-5554          device product:sdk_google_atv_x86 model:sdk_google_atv_x86 device:generic_x86 transport_id:1\n\
                   192.168.1.20:5555      unauthorized transport_id:2\n\
                   0123456789ABCDEF       no permissions (missing udev rules? user is in the plugdev group); see [http://developer.android.com/tools/device.html]\n\
                   bad;serial             device\n\
                   \n";
        let devs = parse_devices(out);
        assert_eq!(devs.len(), 3);
        assert_eq!(devs[0].serial.as_str(), "emulator-5554");
        assert!(devs[0].usable());
        assert_eq!(devs[0].model.as_deref(), Some("sdk google atv x86"));
        assert_eq!(devs[1].state, "unauthorized");
        assert!(devs[1].state_help().unwrap().contains("Allow USB debugging"));
        assert_eq!(devs[2].state, "no permissions");
        assert!(devs[2].state_help().unwrap().contains("udev"));
    }

    #[cfg(unix)]
    #[test]
    fn background_child_holding_the_pipe_does_not_hang() {
        // Like `adb devices` starting the adb server, the background sleep inherits stdout.
        let start = std::time::Instant::now();
        let out =
            run(Path::new("/bin/sh"), &["-c".into(), "echo started; sleep 30 &".into()], DEFAULT_TIMEOUT).unwrap();
        assert!(out.success());
        assert_eq!(out.stdout.trim(), "started");
        assert!(start.elapsed() < Duration::from_secs(6));
    }

    #[cfg(unix)]
    #[test]
    fn output_over_the_cap_is_truncated_not_stalled() {
        let script = format!("head -c {} /dev/zero", MAX_OUTPUT + 1024 * 1024);
        let out = run(Path::new("/bin/sh"), &["-c".into(), script], DEFAULT_TIMEOUT).unwrap();
        assert!(out.success());
        assert_eq!(out.stdout.len(), MAX_OUTPUT);
    }

    #[test]
    fn parses_mdns_services() {
        // Header as printed by platform-tools 37; service lines as documented for adb mdns.
        let out = "* daemon started successfully\n\
                   List of discovered mdns services\n\
                   adb-SIM123-AbCd\t_adb-tls-pairing._tcp\t192.168.1.30:37123\n\
                   adb-SIM123-AbCd\t_adb-tls-connect._tcp.\t192.168.1.30:41000\n\
                   Living Room TV\t_adb._tcp\t192.168.1.31:5555\n\
                   printer\t_ipp._tcp\t192.168.1.40:631\n\
                   evil\t_adb-tls-connect._tcp\t1.2.3.4:5555;rm\n\
                   \n";
        let s = parse_mdns_services(out);
        assert_eq!(s.len(), 3);
        assert_eq!(s[0].kind, MdnsKind::Pairing);
        assert_eq!(s[1].kind, MdnsKind::Connect);
        assert_eq!(s[1].address.to_string(), "192.168.1.30:41000");
        assert_eq!(s[2].kind, MdnsKind::Legacy);
        assert_eq!(s[2].name, "Living Room TV");
        assert_eq!(serde_json::to_value(&s[0]).unwrap()["address"], "192.168.1.30:37123");
    }

    #[test]
    fn missing_configured_adb_is_reported() {
        let err = locate(Some(Path::new("/definitely/not/here/adb"))).unwrap_err();
        assert!(matches!(err, AdbError::NotFound(_)));
    }

    #[test]
    fn push_refuses_paths_outside_app_storage() {
        let adb = Adb::new(PathBuf::from("/bin/true"));
        for bad in ["/system/bin/x", "/sdcard/Android/data/../../x", "/sdcard/Android/data/a b"] {
            assert!(adb.push(Path::new("x"), bad).is_err(), "{bad}");
        }
    }
}
