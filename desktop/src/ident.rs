//! Validated identifiers that are passed to `adb` and, through `adb shell`,
//! to the device's `/system/bin/sh`.
//!
//! `adb shell a b c` joins its arguments with spaces and hands the result to
//! the remote shell, so argument-vector invocation on the host does **not**
//! prevent injection on the device. Every value that reaches a shell command
//! therefore has to be one of these types (strict character sets) or be
//! quoted with [`sh_quote`].

use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidIdent {
    pub kind: &'static str,
    pub value: String,
}

impl fmt::Display for InvalidIdent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid {}: {:?}", self.kind, truncate(&self.value, 80))
    }
}

impl std::error::Error for InvalidIdent {}

fn truncate(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

fn invalid(kind: &'static str, value: &str) -> InvalidIdent {
    InvalidIdent { kind, value: truncate(value, 200) }
}

/// Android application package name, e.g. `com.google.android.youtube.tv`.
/// Rules follow `PackageParser`: at least two dot-separated segments, each
/// starting with a letter and containing only `[A-Za-z0-9_]`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct PackageName(String);

impl PackageName {
    pub fn parse(s: &str) -> Result<Self, InvalidIdent> {
        if s.is_empty() || s.len() > 255 {
            return Err(invalid("package name", s));
        }
        let mut segments = 0;
        for seg in s.split('.') {
            let mut chars = seg.chars();
            match chars.next() {
                Some(c) if c.is_ascii_alphabetic() => {}
                _ => return Err(invalid("package name", s)),
            }
            if !chars.all(|c| c.is_ascii_alphanumeric() || c == '_') {
                return Err(invalid("package name", s));
            }
            segments += 1;
        }
        // The framework package is literally named "android".
        if segments < 2 && s != "android" {
            return Err(invalid("package name", s));
        }
        Ok(Self(s.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for PackageName {
    type Error = InvalidIdent;
    fn try_from(s: String) -> Result<Self, Self::Error> {
        Self::parse(&s)
    }
}

impl From<PackageName> for String {
    fn from(p: PackageName) -> String {
        p.0
    }
}

impl fmt::Display for PackageName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Activity component `package/class` as printed by `cmd package
/// resolve-activity --brief` (class may be relative: `pkg/.Main`).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Component {
    package: PackageName,
    class: String,
}

impl Component {
    pub fn parse(s: &str) -> Result<Self, InvalidIdent> {
        let (pkg, class) = s.split_once('/').ok_or_else(|| invalid("component", s))?;
        let package = PackageName::parse(pkg).map_err(|_| invalid("component", s))?;
        let class_ok = !class.is_empty()
            && class.len() <= 255
            && class.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '$');
        if !class_ok {
            return Err(invalid("component", s));
        }
        Ok(Self { package, class: class.to_owned() })
    }

    pub fn package(&self) -> &PackageName {
        &self.package
    }
}

impl TryFrom<String> for Component {
    type Error = InvalidIdent;
    fn try_from(s: String) -> Result<Self, Self::Error> {
        Self::parse(&s)
    }
}

impl From<Component> for String {
    fn from(c: Component) -> String {
        c.to_string()
    }
}

impl fmt::Display for Component {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.package, self.class)
    }
}

/// ADB device serial as listed by `adb devices` (USB serial, `host:port`
/// for network devices, or `emulator-5554`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Serial(String);

impl Serial {
    pub fn parse(s: &str) -> Result<Self, InvalidIdent> {
        let ok = !s.is_empty()
            && s.len() <= 128
            && !s.starts_with('-')
            && s.chars().all(|c| c.is_ascii_alphanumeric() || "._:-[]%".contains(c));
        if ok { Ok(Self(s.to_owned())) } else { Err(invalid("device serial", s)) }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Network connections: `192.168.1.20:5555`, or the mDNS service name adb
    /// uses after wireless pairing (`adb-SERIAL-xyz._adb-tls-connect._tcp`).
    pub fn is_network(&self) -> bool {
        let mdns = self.0.contains("._adb-tls-connect._tcp") || self.0.contains("._adb._tcp");
        mdns || (self.0.contains(':') && !self.0.starts_with("emulator-"))
    }
}

impl TryFrom<String> for Serial {
    type Error = InvalidIdent;
    fn try_from(s: String) -> Result<Self, Self::Error> {
        Self::parse(&s)
    }
}

impl From<Serial> for String {
    fn from(s: Serial) -> String {
        s.0
    }
}

impl fmt::Display for Serial {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// `host:port` target for `adb connect` / `adb pair`. Hostnames are limited to
/// DNS characters; IPv6 must be bracketed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostPort {
    host: String,
    port: u16,
}

impl HostPort {
    pub fn parse(s: &str, default_port: Option<u16>) -> Result<Self, InvalidIdent> {
        let s = s.trim();
        let (host, port) = if let Some(rest) = s.strip_prefix('[') {
            let (h, after) = rest.split_once(']').ok_or_else(|| invalid("address", s))?;
            if h.is_empty() || !h.chars().all(|c| c.is_ascii_hexdigit() || c == ':' || c == '.') {
                return Err(invalid("address", s));
            }
            let port = match after.strip_prefix(':') {
                Some(p) => Some(p),
                None if after.is_empty() => None,
                None => return Err(invalid("address", s)),
            };
            (format!("[{h}]"), port)
        } else {
            let (h, p) = match s.rsplit_once(':') {
                Some((h, p)) => (h, Some(p)),
                None => (s, None),
            };
            let host_ok = !h.is_empty()
                && h.len() <= 253
                && !h.starts_with('-')
                && h.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-');
            if !host_ok {
                return Err(invalid("address", s));
            }
            (h.to_owned(), p)
        };
        let port = match port {
            Some(p) => p.parse::<u16>().ok().filter(|p| *p != 0).ok_or_else(|| invalid("port", s))?,
            None => default_port.ok_or_else(|| invalid("address (missing port)", s))?,
        };
        Ok(Self { host, port })
    }
}

impl fmt::Display for HostPort {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.host, self.port)
    }
}

impl serde::Serialize for HostPort {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

/// Settings provider namespace for `settings get/put/delete`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Namespace {
    System,
    Secure,
    Global,
}

impl Namespace {
    pub fn as_str(self) -> &'static str {
        match self {
            Namespace::System => "system",
            Namespace::Secure => "secure",
            Namespace::Global => "global",
        }
    }
}

/// Settings key such as `window_animation_scale`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct SettingKey(String);

impl SettingKey {
    pub fn parse(s: &str) -> Result<Self, InvalidIdent> {
        let ok =
            !s.is_empty() && s.len() <= 128 && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.');
        if ok { Ok(Self(s.to_owned())) } else { Err(invalid("setting key", s)) }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for SettingKey {
    type Error = InvalidIdent;
    fn try_from(s: String) -> Result<Self, Self::Error> {
        Self::parse(&s)
    }
}

impl From<SettingKey> for String {
    fn from(k: SettingKey) -> String {
        k.0
    }
}

/// Quote a string for POSIX `sh` (the device shell). Used for values whose
/// character set cannot be restricted, e.g. settings values.
pub fn sh_quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('\'');
    for c in s.chars() {
        if c == '\'' {
            out.push_str("'\\''");
        } else {
            out.push(c);
        }
    }
    out.push('\'');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn package_names() {
        for ok in ["android", "com.example", "com.google.android.youtube.tv", "a.b_c.D9"] {
            assert!(PackageName::parse(ok).is_ok(), "{ok}");
        }
        for bad in [
            "",
            "com",
            "com.",
            ".com",
            "com..x",
            "1com.x",
            "com.9x",
            "com.ex ample",
            "com.x;reboot",
            "com.x$(id)",
            "com.x\nreboot",
            "com.x'",
            "-com.x",
        ] {
            assert!(PackageName::parse(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn components() {
        let c = Component::parse("com.google.android.apps.tv.launcherx/.home.HomeActivity").unwrap();
        assert_eq!(c.package().as_str(), "com.google.android.apps.tv.launcherx");
        assert_eq!(c.to_string(), "com.google.android.apps.tv.launcherx/.home.HomeActivity");
        for bad in ["com.x", "com.x/", "/A", "com.x/A B", "com.x/A;id", "x/A"] {
            assert!(Component::parse(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn serials() {
        for ok in ["emulator-5554", "192.168.1.20:5555", "R58M12ABCDE", "adb-XYZ-abc._adb-tls-connect._tcp"] {
            assert!(Serial::parse(ok).is_ok(), "{ok}");
        }
        for bad in ["", "-s", "a b", "x;y", "x$(id)"] {
            assert!(Serial::parse(bad).is_err(), "{bad:?}");
        }
        assert!(Serial::parse("192.168.1.20:5555").unwrap().is_network());
        assert!(!Serial::parse("emulator-5554").unwrap().is_network());
        assert!(Serial::parse("adb-XYZ-abc._adb-tls-connect._tcp").unwrap().is_network());
        assert!(!Serial::parse("R58M12ABCDE").unwrap().is_network());
    }

    #[test]
    fn host_ports() {
        assert_eq!(HostPort::parse("192.168.1.20", Some(5555)).unwrap().to_string(), "192.168.1.20:5555");
        assert_eq!(HostPort::parse(" tv.local:37099 ", None).unwrap().to_string(), "tv.local:37099");
        assert_eq!(HostPort::parse("[fe80::1]:5555", None).unwrap().to_string(), "[fe80::1]:5555");
        for bad in ["", ":5555", "1.2.3.4:0", "1.2.3.4:99999", "a b:1", "x;id:1", "-x:1", "[zz]:1"] {
            assert!(HostPort::parse(bad, Some(5555)).is_err(), "{bad:?}");
        }
        assert!(HostPort::parse("1.2.3.4", None).is_err());
    }

    #[test]
    fn quoting() {
        assert_eq!(sh_quote("abc"), "'abc'");
        assert_eq!(sh_quote("a'b"), "'a'\\''b'");
        assert_eq!(sh_quote("$(reboot)"), "'$(reboot)'");
    }
}
