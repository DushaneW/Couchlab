# Compatibility

Since 0.2.0 Couchlab decides what it can do from the device's own reports (`couchlab doctor`), not from the brand. Statuses used for devices: **Verified**, **Verified with limitations**, **Emulator-tested**, **Expected compatible**, **Unsupported**, **Unknown**. As of 0.3.0 the highest status is *Emulator-tested* (Android TV 11); no physical device has been tested.

| Device family | Status | Basis |
|---|---|---|
| Google TV (Chromecast with Google TV, Google TV Streamer, Sony/TCL/Hisense/Philips Google TV sets) | Expected compatible | adb + documented commands; simulator only |
| Android TV 11 (Google's emulator image) | **Emulator-tested** (0.3.0) | see `test-report.md`; Clean Home does not take effect there |
| Android TV 9–11 (Sony, Philips, Xiaomi Mi Box, NVIDIA Shield) | Expected compatible | emulator result for 11; real devices untested |
| Android TV 6–8 | Expected compatible with limits | launch timing needs Android 7; per-app storage needs 8 |
| Android TV 5.x | Unsupported for the TV app (API 23 minimum); desktop inventory expected to work | |
| Fire TV (Fire OS 7/8) | Expected compatible with limits | no third-party home; screensaver blocked on 8.1+ |
| China-market TCL without GMS | Unknown | reported to reject third-party launchers (CleanYourTV #37) |
| Samsung Tizen, LG webOS, Roku, Apple TV | Unsupported | see `platforms.md` |

Status values:

- **Tested** — exercised on that platform with the stated method.
- **Simulated** — exercised against `couchlab-fake-adb`, which emits the documented output formats of the Android tools. Not a real device.
- **Unverified** — expected to work from documentation; never run.

## Desktop executable

| Platform | Status | Method |
|---|---|---|
| Linux x86-64 (Ubuntu 24.04) | Tested | `cargo test` (56 tests); CLI run against real adb 34.0.4 with no device |
| Windows 11 x86-64 | Tested (0.3.0) | Built natively; full test suite, UI in a browser, installer smoke test, CLI and UI against the Android TV 11 emulator. Windows 10: Unverified |
| macOS | Unverified | Not built |

## TV app

| Platform | Status |
|---|---|
| Android TV 11 emulator | Emulator-tested: home, settings (D-pad), ambient, screensaver (dream), images via the provider |
| Android TV / Google TV, other API levels | Unverified. Compiled against API 23 with warnings as errors; core logic tested on the JVM. |
| Fire TV | Unverified. Fire OS does not allow third-party home apps; the screensaver setting method does not work on Fire OS 8.1+ according to the Aerial Views project. |

## Device features (desktop side)

| Feature | Requires | Status |
|---|---|---|
| Inventory (getprop, wm, meminfo, df, pm) | adb shell | Simulated |
| Cold-launch benchmark | `am start -W`, `cmd package resolve-activity` (Android 7+) | Simulated |
| Launch state COLD/WARM reporting | Android 10+ | Simulated |
| Ambient frame statistics | Couchlab TV app, `dumpsys gfxinfo` (Android 6+) | Simulated |
| Wireless pairing | Android 11+ wireless debugging | Simulated |
| Disable / enable package | `pm disable-user --user 0` | Simulated |
| Settings changes | `settings get/put/delete` | Simulated |
| Couchlab as home (`pm set-home-activity`) | Offered only if `pm help` lists it | Emulator (Android TV 11): accepted but without effect; reported as not verified |
| Images to the TV | Android 10+: TV app provider via `content write`; older: `adb push` into the app folder | Emulator (Android TV 11): provider works; `adb push` into `Android/data` is refused there |

## Physical devices

No physical TV has been tested. Contributions should add rows here with: model, Android/Google TV version, build fingerprint prefix, what was tested, and the redacted Couchlab report.

| Model | OS | Tested features | Result | Reporter |
|---|---|---|---|---|
| — | — | — | — | — |

## Known platform constraints (from public sources, not verified here)

- Google TV and most Android TV 12+ devices have no menu for third-party screensavers; it can be set with `settings put secure screensaver_components` (documented by Aerial Views).
- Some China-market TCL firmware rejects third-party launchers (CleanYourTV issue #37).
- On Google TV, disabling `com.google.android.tungsten.setupwraith` has been reported to delete Wi-Fi networks saved during setup (CleanYourTV README); Couchlab protects it.
