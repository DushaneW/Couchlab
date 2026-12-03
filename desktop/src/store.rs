//! Local persistence: configuration, benchmark runs, and change journals.
//! Everything lives in one directory on this computer; nothing is uploaded.

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Default data directory: `%LOCALAPPDATA%\Couchlab` on Windows,
/// `$XDG_DATA_HOME/couchlab` or `~/.local/share/couchlab` elsewhere.
/// `COUCHLAB_DATA_DIR` overrides it (used by tests).
pub fn default_data_dir() -> PathBuf {
    if let Some(p) = std::env::var_os("COUCHLAB_DATA_DIR") {
        return PathBuf::from(p);
    }
    if cfg!(windows) {
        if let Some(p) = std::env::var_os("LOCALAPPDATA") {
            return PathBuf::from(p).join("Couchlab");
        }
    }
    if let Some(p) = std::env::var_os("XDG_DATA_HOME") {
        return PathBuf::from(p).join("couchlab");
    }
    match std::env::var_os("HOME") {
        Some(h) => PathBuf::from(h).join(".local").join("share").join("couchlab"),
        None => PathBuf::from("couchlab-data"),
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Config {
    /// Explicit adb path; `None` means auto-detect.
    pub adb_path: Option<PathBuf>,
    /// The first-run assistant was finished or dismissed.
    pub setup_done: bool,
    /// Licences the user accepted in Couchlab (for "Get adb").
    pub accepted_licenses: Vec<AcceptedLicense>,
    /// Explicit location of couchlab-tv.apk; normally found next to Couchlab.
    pub companion_apk: Option<PathBuf>,
    /// Keep measurements and scans on disk. Change journals are always kept
    /// while they contain changes that can be undone.
    #[serde(default = "yes")]
    pub keep_history: bool,
}

fn yes() -> bool {
    true
}

impl Default for Config {
    fn default() -> Self {
        Config {
            adb_path: None,
            setup_done: false,
            accepted_licenses: Vec::new(),
            companion_apk: None,
            keep_history: true,
        }
    }
}

/// A TV Couchlab has talked to. Kept on this computer only.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DeviceRecord {
    /// Stable id derived from serial and build fingerprint; safe to put in URLs.
    pub key: String,
    /// Name chosen by the user; defaults to the model.
    pub name: String,
    pub model: String,
    pub serial: String,
    pub fingerprint: String,
    pub platform: String,
    pub first_seen: String,
    pub last_seen: String,
}

pub fn device_key(serial: &str, fingerprint: &str) -> String {
    let d = sha1_smol::Sha1::from(format!("{serial}\n{fingerprint}")).digest().to_string();
    format!("tv-{}", &d[..12])
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AcceptedLicense {
    pub id: String,
    pub sha1: String,
    pub accepted_at: String,
}

#[derive(Debug, Clone)]
pub struct Store {
    root: PathBuf,
}

impl Store {
    pub fn open(root: PathBuf) -> io::Result<Self> {
        for sub in ["runs", "journals", "reports", "scans", "profiles"] {
            fs::create_dir_all(root.join(sub))?;
        }
        Ok(Self { root })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Reads the config. A corrupt file is reported, not silently replaced,
    /// so the user does not lose a configured adb path without notice.
    pub fn load_config(&self) -> io::Result<Config> {
        let p = self.root.join("config.json");
        match fs::read(&p) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, format!("{} is not valid: {e}", p.display()))),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Config::default()),
            Err(e) => Err(e),
        }
    }

    pub fn save_config(&self, c: &Config) -> io::Result<()> {
        write_json_atomic(&self.root.join("config.json"), c)
    }

    pub fn path(&self, kind: Kind, id: &str) -> io::Result<PathBuf> {
        if !valid_id(id) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("invalid record id {id:?}")));
        }
        Ok(self.root.join(kind.dir()).join(format!("{id}.json")))
    }

    pub fn save<T: Serialize>(&self, kind: Kind, id: &str, value: &T) -> io::Result<PathBuf> {
        let p = self.path(kind, id)?;
        write_json_atomic(&p, value)?;
        Ok(p)
    }

    pub fn load<T: DeserializeOwned>(&self, kind: Kind, id: &str) -> io::Result<T> {
        let p = self.path(kind, id)?;
        let bytes = fs::read(&p)?;
        serde_json::from_slice(&bytes)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, format!("{}: {e}", p.display())))
    }

    pub fn delete(&self, kind: Kind, id: &str) -> io::Result<()> {
        fs::remove_file(self.path(kind, id)?)
    }

    /// Delete every record of one kind; returns how many were removed.
    pub fn delete_all(&self, kind: Kind) -> io::Result<usize> {
        let mut n = 0;
        for entry in fs::read_dir(self.root.join(kind.dir()))? {
            let p = entry?.path();
            if p.is_file() {
                fs::remove_file(&p)?;
                n += 1;
            }
        }
        Ok(n)
    }

    pub fn load_devices(&self) -> io::Result<Vec<DeviceRecord>> {
        match fs::read(self.root.join("devices.json")) {
            Ok(b) => serde_json::from_slice(&b).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string())),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(e) => Err(e),
        }
    }

    pub fn save_devices(&self, devices: &[DeviceRecord]) -> io::Result<()> {
        write_json_atomic(&self.root.join("devices.json"), &devices)
    }

    /// Record that a device was seen; returns its record.
    pub fn touch_device(
        &self,
        serial: &str,
        model: &str,
        fingerprint: &str,
        platform: &str,
    ) -> io::Result<DeviceRecord> {
        let key = device_key(serial, fingerprint);
        let mut all = match self.load_devices() {
            Ok(all) => all,
            // Start a new registry, but keep the unreadable one so the names
            // the user gave their TVs can still be recovered by hand.
            Err(e) if e.kind() == io::ErrorKind::InvalidData => {
                let p = self.root.join("devices.json");
                fs::rename(&p, p.with_extension("json.corrupt"))?;
                Vec::new()
            }
            Err(e) => return Err(e),
        };
        let now = iso8601(unix_now());
        let rec = match all.iter_mut().find(|d| d.key == key) {
            Some(d) => {
                d.last_seen = now;
                d.model = model.to_string();
                d.platform = platform.to_string();
                d.clone()
            }
            None => {
                let d = DeviceRecord {
                    key,
                    name: model.to_string(),
                    model: model.to_string(),
                    serial: serial.to_string(),
                    fingerprint: fingerprint.to_string(),
                    platform: platform.to_string(),
                    first_seen: now.clone(),
                    last_seen: now,
                };
                all.push(d.clone());
                d
            }
        };
        self.save_devices(&all)?;
        Ok(rec)
    }

    /// Record ids, newest first (ids start with a sortable timestamp).
    pub fn list(&self, kind: Kind) -> io::Result<Vec<String>> {
        let mut ids: Vec<String> = fs::read_dir(self.root.join(kind.dir()))?
            .filter_map(|e| e.ok())
            .filter_map(|e| e.file_name().to_str()?.strip_suffix(".json").map(str::to_string))
            .filter(|id| valid_id(id))
            .collect();
        ids.sort_unstable_by(|a, b| b.cmp(a));
        Ok(ids)
    }
}

#[derive(Debug, Clone, Copy)]
pub enum Kind {
    Run,
    Journal,
    Report,
    Scan,
    /// Profiles the user imported.
    Profile,
}

impl Kind {
    fn dir(self) -> &'static str {
        match self {
            Kind::Run => "runs",
            Kind::Journal => "journals",
            Kind::Report => "reports",
            Kind::Scan => "scans",
            Kind::Profile => "profiles",
        }
    }
}

fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 100 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Write to a temporary file in the same directory, flush, then rename, so a
/// crash never leaves a half-written journal behind.
pub fn write_json_atomic<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    let bytes = serde_json::to_vec_pretty(value).map_err(io::Error::other)?;
    let tmp = path.with_extension("json.tmp");
    {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(&bytes)?;
        f.sync_all()?;
    }
    fs::rename(&tmp, path)
}

pub fn unix_now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Format a Unix timestamp as `YYYY-MM-DDTHH:MM:SSZ` (UTC).
pub fn iso8601(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    // Civil-from-days (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", rem / 3600, rem % 3600 / 60, rem % 60)
}

/// Sortable, filesystem-safe record id: `20261023T175900Z-<suffix>`.
pub fn new_id(suffix: &str) -> String {
    let ts: String = iso8601(unix_now()).chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    let mut rnd = [0u8; 3];
    // If the OS RNG fails, the timestamp alone still yields a usable id.
    let _ = getrandom::getrandom(&mut rnd);
    let suffix: String = suffix.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').take(40).collect();
    format!("{ts}-{suffix}-{:02x}{:02x}{:02x}", rnd[0], rnd[1], rnd[2])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso_dates() {
        assert_eq!(iso8601(0), "1970-01-01T00:00:00Z");
        assert_eq!(iso8601(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(iso8601(1_792_778_340), "2026-10-23T17:59:00Z");
    }

    #[test]
    fn ids_are_safe_and_sortable() {
        let id = new_id("app launch/../x");
        assert!(valid_id(&id), "{id}");
        assert!(id.starts_with("20"));
        assert!(!valid_id("../etc"));
    }

    #[test]
    fn roundtrip_and_corrupt_config() {
        let dir = std::env::temp_dir().join(format!("couchlab-store-{}", new_id("t")));
        let store = Store::open(dir.clone()).unwrap();
        assert_eq!(store.load_config().unwrap(), Config::default());
        let c = Config { adb_path: Some(PathBuf::from("/x/adb")), setup_done: true, ..Config::default() };
        store.save_config(&c).unwrap();
        assert_eq!(store.load_config().unwrap(), c);
        fs::write(dir.join("config.json"), b"{not json").unwrap();
        assert_eq!(store.load_config().unwrap_err().kind(), io::ErrorKind::InvalidData);
        store.save(Kind::Run, "20260101T000000Z-a-000000", &serde_json::json!({"x": 1})).unwrap();
        store.save(Kind::Run, "20270101T000000Z-b-000000", &serde_json::json!({"x": 2})).unwrap();
        assert_eq!(store.list(Kind::Run).unwrap()[0], "20270101T000000Z-b-000000");
        assert!(store.path(Kind::Run, "../../x").is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn corrupt_device_registry_is_kept_aside() {
        let dir = std::env::temp_dir().join(format!("couchlab-store-{}", new_id("reg")));
        let store = Store::open(dir.clone()).unwrap();
        fs::write(dir.join("devices.json"), b"[{\"key\": ").unwrap();
        let rec = store.touch_device("SER1", "Model", "fp", "Google TV").unwrap();
        assert_eq!(store.load_devices().unwrap(), vec![rec]);
        assert_eq!(fs::read(dir.join("devices.json.corrupt")).unwrap(), b"[{\"key\": ");
        fs::remove_dir_all(dir).unwrap();
    }
}
