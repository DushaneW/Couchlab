//! Repair assistant: turns the text of an actual error from adb, the package
//! manager or the installer into an explanation and concrete next steps.
//!
//! Matching is on known message fragments only. If nothing matches, no help
//! is offered rather than a guess.

use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Help {
    pub title: &'static str,
    pub explanation: &'static str,
    pub steps: &'static [&'static str],
    /// The fragment of the error that matched, so the user can see why.
    pub matched: &'static str,
}

struct Rule {
    needles: &'static [&'static str],
    help: Help,
}

macro_rules! rule {
    ($needles:expr, $title:expr, $expl:expr, $steps:expr) => {
        Rule { needles: $needles, help: Help { title: $title, explanation: $expl, steps: $steps, matched: "" } }
    };
}

/// Ordered: the first matching rule wins, so specific rules come first.
const RULES: &[Rule] = &[
    rule!(
        &["INSTALL_FAILED_OLDER_SDK"],
        "This TV's Android is too old for Couchlab TV",
        "The TV app needs Android 6.0 (API 23) or later.",
        &["Couchlab's desktop measurements still work on this TV without the TV app."]
    ),
    rule!(
        &["INSTALL_FAILED_UPDATE_INCOMPATIBLE", "signatures do not match", "INSTALL_FAILED_SHARED_USER_INCOMPATIBLE"],
        "A Couchlab TV app signed with a different key is installed",
        "Android only updates an app with one signed by the same key. This happens when switching between a self-built and a downloaded APK.",
        &[
            "Use Repair → 'Uninstall and reinstall'. This removes the TV app's settings and pinned apps on the TV.",
            "Or keep the installed version.",
        ]
    ),
    rule!(
        &["INSTALL_FAILED_VERSION_DOWNGRADE"],
        "A newer Couchlab TV app is already installed",
        "Android does not install an older version over a newer one.",
        &["Keep the installed version, or uninstall it first (this removes its settings on the TV)."]
    ),
    rule!(
        &["INSTALL_FAILED_INSUFFICIENT_STORAGE", "not enough space"],
        "The TV has no room for the app",
        "Android refused the installation because internal storage is full.",
        &[
            "Clear the cache of large apps in the TV's Settings → Apps, or uninstall apps you do not use, then try again."
        ]
    ),
    rule!(
        &["INSTALL_FAILED_NO_MATCHING_ABIS"],
        "The app does not match this TV's processor",
        "Couchlab TV contains no native code, so this should not happen with the APK built from this project.",
        &["Check that you are installing couchlab-tv.apk from this release and not a different file."]
    ),
    rule!(
        &["INSTALL_FAILED_USER_RESTRICTED", "INSTALL_FAILED_VERIFICATION_FAILURE", "INSTALL_FAILED_ABORTED"],
        "The TV blocked the installation",
        "Some TVs ask for confirmation on screen, or block installs over USB/adb until a setting is enabled.",
        &[
            "Look at the TV for a confirmation prompt and accept it.",
            "Check Developer options for 'Install via USB' or 'Verify apps over USB' and allow installation.",
            "Then use Install again.",
        ]
    ),
    rule!(
        &["INSTALL_PARSE_FAILED", "INSTALL_FAILED_INVALID_APK"],
        "The APK file is damaged",
        "Android could not read the package.",
        &["Re-download or rebuild couchlab-tv.apk and check it against SHA256SUMS."]
    ),
    rule!(
        &["Cannot disable a protected package", "Shell cannot change component state"],
        "The TV does not allow disabling this app",
        "The manufacturer protects this package. Nothing was changed.",
        &["Leave it enabled. Couchlab records the refusal in the change journal."]
    ),
    rule!(
        &["Unknown command: set-home-activity"],
        "This TV cannot select a home app from the computer",
        "Its package manager lacks the set-home-activity command.",
        &[
            "On the TV: Couchlab → Settings → 'Offer Couchlab as home screen', then press Home and choose Couchlab if the TV asks."
        ]
    ),
    rule!(
        &["Wrong password", "pairing code"],
        "Pairing was refused",
        "The 6-digit code was wrong or had expired. A code is only valid while the pairing dialog is open on the TV.",
        &[
            "On the TV, open Developer options → Wireless debugging → 'Pair device with pairing code' again.",
            "Enter the new code and the address shown in that dialog.",
        ]
    ),
    rule!(
        &["unauthorized", "failed to authenticate"],
        "The TV has not accepted this computer yet",
        "Android asks once per computer before allowing debugging.",
        &[
            "Look at the TV: a dialog 'Allow USB debugging?' or 'Allow network debugging?' should be open.",
            "Tick 'Always allow from this computer' and choose Allow.",
            "If no dialog appears: turn debugging off and on again in Developer options, then reconnect.",
        ]
    ),
    rule!(
        &["Connection refused"],
        "The TV refused the connection",
        "Debugging over the network is off, or the port is wrong. On Android 11+ the wireless-debugging port changes every time it is turned on.",
        &[
            "Check that Network debugging or Wireless debugging is on in Developer options.",
            "For Wireless debugging, use the address and port on the Wireless debugging screen (not the pairing dialog).",
            "Use Discover to find the current address automatically.",
        ]
    ),
    rule!(
        &["No route to host", "Network is unreachable", "Host is unreachable", "timed out", "did not finish within"],
        "The TV did not respond",
        "The computer could not reach the TV over the network, or the TV is busy or asleep.",
        &[
            "Wake the TV and make sure it is on the same network as this computer (not a guest network).",
            "Check the TV's IP address in its network settings.",
            "Try again. A USB cable is more reliable where the TV has a suitable port.",
        ]
    ),
    rule!(
        &["device offline", "device 'offline'", "adb: device offline"],
        "The connection to the TV dropped",
        "adb still lists the TV but it stopped answering. This often happens when the TV goes to standby.",
        &["Wake the TV, disconnect it in Couchlab, and connect again."]
    ),
    rule!(
        &["more than one device", "Several devices are connected"],
        "Several devices are connected",
        "Couchlab needs to know which one to use.",
        &["Choose the TV in the device list. Couchlab never applies changes to a device you did not select."]
    ),
    rule!(
        &["no devices/emulators found", "No TV is connected", "is not connected"],
        "No TV is connected",
        "adb does not currently see any device.",
        &[
            "Follow the setup steps: enable Developer options and debugging on the TV, then connect over the network or USB."
        ]
    ),
    rule!(
        &["adb executable not found", "could not start adb"],
        "Android platform-tools are missing",
        "Couchlab talks to the TV through Google's adb program, which is not part of Couchlab.",
        &[
            "Open Setup and use 'Get adb' (or run `couchlab get-adb`): Couchlab shows Google's licence and downloads platform-tools from Google.",
            "Or install Android SDK Platform-Tools yourself and enter the path to adb under Connect.",
        ]
    ),
    rule!(
        &["Permission denial", "SecurityException", "Permission denied"],
        "The TV did not give permission",
        "This build of Android restricts what the adb shell may read or change.",
        &[
            "Couchlab cannot work around this. The rest of its features keep working; the affected item is marked unavailable."
        ]
    ),
    rule!(
        &["does not exist", "No activity found"],
        "That app can no longer be opened",
        "The app was updated, disabled or removed since Couchlab last looked.",
        &["Refresh the app list and choose again."]
    ),
];

pub fn explain(error: &str) -> Option<Help> {
    let lower = error.to_ascii_lowercase();
    RULES.iter().find_map(|r| {
        r.needles
            .iter()
            .find(|n| lower.contains(&n.to_ascii_lowercase()))
            .map(|n| Help { matched: n, ..r.help.clone() })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_real_error_shapes() {
        let cases = [
            (
                "adb: failed to install couchlab-tv.apk: Failure [INSTALL_FAILED_UPDATE_INCOMPATIBLE: Package app.couchlab.tv signatures do not match previously installed version; ignoring!]",
                "signed with a different key",
            ),
            (
                "adb: failed to install x.apk: Failure [INSTALL_FAILED_OLDER_SDK: Requires newer sdk version #23 (current version is #22)]",
                "too old",
            ),
            ("failed to connect to '192.168.1.20:5555': Connection refused", "refused the connection"),
            ("failed to connect to '192.168.1.20:5555': No route to host", "did not respond"),
            ("adb shell true did not finish within 20 s", "did not respond"),
            ("adb: device unauthorized.\nThis adb server's $ADB_VENDOR_KEYS is not set", "not accepted"),
            ("Failed: Wrong password or connection was dropped.", "Pairing was refused"),
            (
                "java.lang.IllegalArgumentException: Cannot disable a protected package: com.x",
                "does not allow disabling",
            ),
            ("adb executable not found: install Android SDK Platform-Tools", "platform-tools are missing"),
        ];
        for (err, expect) in cases {
            let h = explain(err).unwrap_or_else(|| panic!("no help for {err}"));
            assert!(h.title.contains(expect), "{err} -> {}", h.title);
            assert!(!h.steps.is_empty());
        }
    }

    #[test]
    fn unknown_errors_get_no_invented_help() {
        assert!(explain("something entirely different happened").is_none());
    }

    #[test]
    fn specific_rules_win_over_generic_ones() {
        // "signatures do not match" also contains no generic needle, but OLDER_SDK messages contain "version".
        let h = explain("Failure [INSTALL_FAILED_VERSION_DOWNGRADE] Permission denied").unwrap();
        assert_eq!(h.matched, "INSTALL_FAILED_VERSION_DOWNGRADE");
    }
}
