//! Packages Couchlab refuses to disable, enforced in code rather than left to
//! a list the user (or an AI agent) might edit. The goal is that no change
//! offered by Couchlab can take away input, display, networking, the shell
//! used to undo changes, or the ability to install updates.

use crate::ident::PackageName;

pub struct Rule {
    pub pattern: &'static str,
    /// Matches every package that starts with the pattern.
    pub prefix: bool,
    pub reason: &'static str,
}

const fn exact(pattern: &'static str, reason: &'static str) -> Rule {
    Rule { pattern, prefix: false, reason }
}
const fn prefix(pattern: &'static str, reason: &'static str) -> Rule {
    Rule { pattern, prefix: true, reason }
}

pub const RULES: &[Rule] = &[
    exact("android", "Android framework"),
    exact("com.android.systemui", "System UI: notifications, volume, dialogs"),
    exact("com.android.settings", "System settings"),
    exact("com.android.tv.settings", "TV settings app; needed to turn developer options back off"),
    exact("com.android.shell", "Runs adb shell commands; Couchlab needs it to undo changes"),
    exact("com.google.android.gms", "Google Play services; many apps stop working without it"),
    exact("com.google.android.gsf", "Google Services Framework"),
    exact("com.android.vending", "Play Store: app updates and licence checks"),
    exact("com.android.packageinstaller", "Installs and updates apps"),
    exact("com.google.android.packageinstaller", "Installs and updates apps"),
    exact("com.android.permissioncontroller", "Permission prompts"),
    exact("com.google.android.permissioncontroller", "Permission prompts"),
    exact("com.android.bluetooth", "Bluetooth; most TV remotes pair over Bluetooth"),
    exact("com.google.android.tv.remote.service", "Remote control service"),
    exact("com.android.tv", "TV input framework / Live TV (tuner and HDMI inputs on many sets)"),
    exact("com.google.android.tv", "Live Channels / TV inputs"),
    exact("com.android.webview", "WebView: sign-in pages and in-app web content"),
    exact("com.google.android.webview", "WebView: sign-in pages and in-app web content"),
    exact("com.android.externalstorage", "Storage access"),
    exact("com.android.documentsui", "File picker used by other apps"),
    exact("com.android.keychain", "Certificate storage"),
    exact("com.android.certinstaller", "Certificate installation"),
    exact("com.android.location.fused", "Location provider"),
    exact("com.google.android.leanback.ime", "On-screen keyboard"),
    exact(
        "com.google.android.tungsten.setupwraith",
        "Google TV setup; disabling it has been reported to delete Wi-Fi networks saved during setup",
    ),
    exact("app.couchlab.tv", "Couchlab itself; uninstall it from TV settings instead"),
    prefix("com.android.providers.", "Content provider (settings, media, downloads, contacts)"),
    prefix("com.android.networkstack", "Network stack"),
    prefix("com.google.android.networkstack", "Network stack"),
    prefix("com.android.wifi", "Wi-Fi"),
    prefix("com.google.android.wifi", "Wi-Fi"),
    prefix("com.android.inputmethod", "Keyboard"),
    prefix("com.google.android.inputmethod", "Keyboard"),
    prefix("com.android.server.", "System server component"),
    prefix("com.android.hdmi", "HDMI-CEC / inputs"),
    prefix("com.mediatek.", "SoC vendor component (picture, audio, HDMI); not reviewable per model"),
    prefix("com.droidlogic.", "SoC vendor component (picture, audio, HDMI); not reviewable per model"),
    prefix("com.amlogic.", "SoC vendor component; not reviewable per model"),
    prefix("com.realtek.", "SoC vendor component; not reviewable per model"),
    prefix("com.mstar.", "SoC vendor component; not reviewable per model"),
];

/// Why a package is protected, or `None` if it may be offered.
pub fn static_reason(pkg: &PackageName) -> Option<&'static str> {
    let p = pkg.as_str();
    RULES.iter().find(|r| if r.prefix { p.starts_with(r.pattern) } else { p == r.pattern }).map(|r| r.reason)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pkg(s: &str) -> PackageName {
        PackageName::parse(s).unwrap()
    }

    #[test]
    fn protects_critical_packages() {
        for p in [
            "com.android.systemui",
            "com.google.android.gms",
            "com.android.providers.settings",
            "com.android.shell",
            "com.mediatek.tvinput",
            "com.google.android.tungsten.setupwraith",
        ] {
            assert!(static_reason(&pkg(p)).is_some(), "{p}");
        }
    }

    #[test]
    fn exact_rules_do_not_match_prefixes() {
        assert!(static_reason(&pkg("com.android.settingsx.demo")).is_none());
        assert!(static_reason(&pkg("com.google.android.youtube.tvmusic")).is_none());
        assert!(static_reason(&pkg("com.example.android.tv")).is_none());
    }

    #[test]
    fn rules_are_valid_and_unique() {
        let mut seen = std::collections::BTreeSet::new();
        for r in RULES {
            assert!(seen.insert(r.pattern), "duplicate {}", r.pattern);
            assert!(!r.reason.is_empty());
            let probe = if r.prefix { format!("{}x.y", r.pattern) } else { r.pattern.to_string() };
            let probe = probe.replace("..", ".");
            if !r.prefix {
                assert!(PackageName::parse(&probe).is_ok(), "{probe}");
            }
        }
    }
}
