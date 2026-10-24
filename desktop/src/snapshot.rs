//! One batched read of everything Couchlab needs to know about a device.
//! Inventory, capability detection and change planning all derive from a
//! snapshot, so connecting to a TV costs one adb round trip instead of ~15.

use crate::adb::{Adb, AdbError, BatchResult};
use crate::ident::{Component, PackageName};
use crate::inventory::{parse_features, parse_getprop, parse_package_list, parse_resolved_component};
use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

pub const COMMANDS: &[&str] = &[
    "getprop",
    "wm size",
    "wm density",
    "cat /proc/meminfo",
    "df -k /data",
    "pm list packages",
    "pm list packages -s",
    "pm list packages -d",
    "pm list features",
    "cmd package resolve-activity --brief -a android.intent.action.MAIN -c android.intent.category.HOME",
    "cmd package query-activities --brief -a android.intent.action.MAIN -c android.intent.category.HOME",
    "cmd package query-activities --brief -a android.intent.action.MAIN -c android.intent.category.LEANBACK_LAUNCHER",
    "settings get secure screensaver_components",
    "settings get secure default_input_method",
    "pm help",
    "dumpsys package app.couchlab.tv",
];

#[derive(Debug, Clone)]
pub struct Snapshot {
    pub serial: String,
    results: Vec<BatchResult>,
    pub props: BTreeMap<String, String>,
    pub features: BTreeSet<String>,
    pub installed: BTreeSet<PackageName>,
    pub system: BTreeSet<PackageName>,
    pub disabled: BTreeSet<PackageName>,
    pub home: Option<Component>,
    pub home_candidates: Vec<Component>,
    pub tv_launchable: BTreeSet<PackageName>,
    pub ime_package: Option<PackageName>,
    pub supports_set_home: bool,
    pub companion: Option<CompanionVersion>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CompanionVersion {
    pub version_code: u64,
    pub version_name: String,
}

fn components(out: &str) -> Vec<Component> {
    out.lines().filter_map(|l| Component::parse(l.trim()).ok()).collect()
}

/// `dumpsys package <pkg>`: `versionCode=12 minSdk=...` and `versionName=1.2`.
pub fn parse_package_version(out: &str) -> Option<CompanionVersion> {
    let mut code = None;
    let mut name = None;
    for l in out.lines() {
        let t = l.trim();
        if let Some(rest) = t.strip_prefix("versionCode=") {
            code = code.or_else(|| rest.split_whitespace().next()?.parse().ok());
        } else if let Some(rest) = t.strip_prefix("versionName=") {
            name = name.or_else(|| Some(rest.trim().to_string()));
        }
    }
    Some(CompanionVersion { version_code: code?, version_name: name.unwrap_or_default() })
}

impl Snapshot {
    pub fn read(adb: &Adb) -> Result<Snapshot, AdbError> {
        let results = adb.shell_batch(COMMANDS, Duration::from_secs(45))?;
        Self::from_results(adb.serial.as_ref().map(|s| s.to_string()).unwrap_or_default(), results)
    }

    pub fn from_results(serial: String, results: Vec<BatchResult>) -> Result<Snapshot, AdbError> {
        let get = |i: usize| results.get(i).and_then(BatchResult::ok).unwrap_or("");
        // getprop is the anchor: without it nothing can be said about the device.
        let props_out = results.first().ok_or_else(|| AdbError::Device("The TV did not answer.".into()))?;
        let props = parse_getprop(props_out.require("getprop")?);
        let installed = parse_package_list(get(5));
        Ok(Snapshot {
            serial,
            features: parse_features(get(8)),
            system: parse_package_list(get(6)),
            disabled: parse_package_list(get(7)),
            home: parse_resolved_component(get(9)),
            home_candidates: components(get(10)),
            tv_launchable: components(get(11)).into_iter().map(|c| c.package().clone()).collect(),
            ime_package: Component::parse(get(13).trim()).ok().map(|c| c.package().clone()),
            // `pm help` exits non-zero on some releases while printing the text.
            supports_set_home: results.get(14).is_some_and(|r| r.output.contains("set-home-activity")),
            companion: installed
                .iter()
                .any(|p| p.as_str() == crate::inventory::COUCHLAB_TV_PACKAGE)
                .then(|| parse_package_version(get(15)))
                .flatten(),
            installed,
            props,
            results,
        })
    }

    /// Raw result of `COMMANDS[i]`.
    pub fn result(&self, i: usize) -> Option<&BatchResult> {
        self.results.get(i)
    }

    pub fn prop(&self, k: &str) -> Option<&str> {
        self.props.get(k).map(String::as_str).filter(|v| !v.is_empty())
    }

    pub fn sdk(&self) -> Option<u32> {
        self.prop("ro.build.version.sdk")?.parse().ok()
    }

    pub fn fingerprint(&self) -> String {
        self.prop("ro.build.fingerprint").unwrap_or("").to_string()
    }

    pub fn model(&self) -> String {
        self.prop("ro.product.model").unwrap_or("unknown").to_string()
    }

    /// The device's own serial number. The adb serial is not used when the
    /// hardware one is known, because over Wi-Fi it is `ip:port` and the
    /// wireless-debugging port changes every session.
    pub fn hardware_serial(&self) -> String {
        self.prop("ro.serialno").or_else(|| self.prop("ro.boot.serialno")).unwrap_or(&self.serial).to_string()
    }

    /// Stable registry key of this TV (see [`crate::store::device_key`]).
    pub fn device_key(&self) -> String {
        crate::store::device_key(&self.hardware_serial(), &self.fingerprint())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn package_version() {
        let out = "Packages:\n  Package [app.couchlab.tv] (1a):\n    versionCode=2 minSdk=23 targetSdk=34\n    versionName=0.2.0\n";
        assert_eq!(
            parse_package_version(out),
            Some(CompanionVersion { version_code: 2, version_name: "0.2.0".into() })
        );
        assert_eq!(parse_package_version("Unable to find package: x"), None);
    }

    #[test]
    fn missing_getprop_is_an_error() {
        let r = vec![BatchResult { code: Some(1), output: "denied".into() }];
        assert!(Snapshot::from_results("x".into(), r).is_err());
    }
}
