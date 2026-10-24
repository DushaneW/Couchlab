# Test report — Couchlab 0.3.0 (unreleased)

Run on 2026-10-24 on Windows 11. This report records what was run and the result; it makes no claim about devices that were not used. The 0.2.0 report (Ubuntu, Wine) is in the git history.

## Environment

| Item | Version |
|---|---|
| OS | Windows 11 Home 10.0.26300, x86-64 (AMD Ryzen 7 250) |
| Rust | rustc 1.99.1, `x86_64-pc-windows-gnu` (MSRV stays 1.85) |
| Java | Eclipse Temurin 21.0.12.1, `javac --release 8` / `-source 8 -target 8` |
| Android tools | platforms;android-23, build-tools 36.1.0 (aapt, d8, zipalign, apksigner) |
| adb | platform-tools 37.0.1 (also downloaded and unpacked by Couchlab's own Get adb) |
| Shell for `tv/build.sh` | Git for Windows 2.51 (Git Bash) |
| Installer | NSIS 3.11 |
| Physical TVs | none |
| Android emulator | 37.2.12, Android TV 11 (API 30) x86 image; see below |

The tools ran inside the Claude desktop app's package container, which redirects `%LOCALAPPDATA%` writes to its own folder. The installer test below therefore exercised the installer itself but not a normal user account.

## Results

| Check | Command | Result |
|---|---|---|
| Rust formatting | `cargo fmt --check` | pass |
| Rust lints | `cargo clippy --all-targets -- -D warnings` | pass, no warnings |
| Desktop unit tests | `cargo test --locked` | 57 passed |
| Simulated-device tests | same | 33 passed |
| Get adb against a local `file://` repository | same | 4 passed (install, tampered archive, zip-slip, archive without adb) |
| HTTP / API tests | same | 21 passed |
| Two Unix-only unit tests (`/bin/sh`) | — | not compiled on Windows |
| TV core unit tests | `tv/build.sh test` | 51 passed |
| TV APK build | `tv/build.sh apk` (javac `-Werror` against API 23, d8 `--lib android.jar`, aapt, zipalign, apksigner) | built, `apksigner verify` passed |
| Get adb against Google | `couchlab --data-dir <tmp> get-adb --accept-license`, and the UI's Get adb step with adb removed from PATH | platform-tools 37.0.1 (7.7 MB) downloaded from `dl.google.com`, size and SHA-1 matched the manifest, unpacked; the unpacked `adb.exe` reports 1.0.41 / 37.0.1 |
| Windows CLI without adb | `couchlab --version`, `--help`, `devices`, `doctor`, `profiles`, `journals` | correct output; missing adb explained with the repair text |
| UI on Windows (simulated device) | browser against `couchlab ui`: setup assistant, discovery + wrong pairing code, TV app update, quick scan, deep scan, cancel, one-click optimize (Low Memory + timing) with confirm, comparison and undo, apply Fast UI and partial undo in the restore center | all completed; no console errors; three UI bugs found and fixed (see changelog) |
| Quit and single instance | Quit button; second `run_ui` in tests | process exits and removes `instance.json`; second start hands over to the running instance |
| Windowless executable | PE header of `couchlab-app.exe` | GUI subsystem (2); `couchlab.exe` console (3) |
| Installer | `couchlab-setup-0.3.0.exe /S /D=<tmp>`, `couchlab.exe --version`, `uninstall.exe /S` | files, Start-menu entry and Apps entry created; version 0.3.0; uninstall removed files, shortcut and Apps entry and kept the data folder (default) |

## Android TV 11 emulator

Image `system-images;android-30;android-tv;x86` (build `google/sdk_google_atv_x86/generic_x86:11/RTU1.221129.002/9351025:user/dev-keys`), emulator 37.2.12 with WHPX acceleration, headless, software GPU (`swiftshader_indirect`), 1920 × 1080. An emulator is not a TV: no vendor launcher, no HDMI-CEC, a software GPU; frame times below are not representative of real hardware.

| Check | Result |
|---|---|
| `couchlab doctor`, `inventory` | Android TV, API 30, all capabilities as expected |
| `couchlab companion install` | installed 0.3.0 (version code 3), read back |
| TV app: home, settings, ambient opened with `am start`; settings driven with D-pad key events (scrolling, clock size/position/backdrop, depth movement, motion) | all screens render; choices persist and are used by the ambient screen; no crashes in logcat |
| Screensaver | `apply --profile ambient` set `screensaver_components`; starting the dream ran `app.couchlab.tv/.AmbientDream` with the saved settings; undo restored `com.google.android.backdrop/.Backdrop` |
| Disable + undo | `com.google.android.tvrecommendations` disabled, verified, re-enabled by undo |
| Clean Home | `pm set-home-activity` made Couchlab the HOME role holder but Home still opened the system launcher (higher-priority intent filter); Couchlab recorded the change as not verified; undo hands the role back |
| Wallpapers | `adb push` into `Android/data/app.couchlab.tv` is refused on Android 11; images now go through the TV app's provider (`content write`); three images received, invalid names refused |
| Deep scan | quick scan: memory and start-up apps filled, per-app sizes not computed by Android yet (now reported as such); cold start of YouTube median 818 ms (n = 5); navigation 133 frames, p50 32 ms; connection 58 ms of which 45 ms is starting `adb.exe` on Windows |
| Ambient frame rate (Motion Normal, 10 s) | 203 frames before the pacing fix, 303 after (≈ 30 fps target) |

Bugs found here and fixed: non-exported settings screen, wallpapers on Android 11+, "0 MB" for sizes Android had not computed, navigation test against a running home screen, misleading ambient and connection findings, frame pacing, automatic quality blind to GPU-bound TVs, home-screen undo leaving the role assigned, URL-encoded wallpaper names.

## Artifacts produced by this run

| File | SHA-256 |
|---|---|
| `dist/couchlab-setup-0.3.0.exe` | see `dist/SHA256SUMS` |
| `dist/couchlab-app-windows-x86_64.exe` | see `dist/SHA256SUMS` |
| `dist/couchlab-windows-x86_64.exe` | see `dist/SHA256SUMS` |
| `dist/couchlab-tv-0.3.0-debug-signed.apk` | see `dist/SHA256SUMS` |

## Not tested

- Any physical TV or a Google TV image; Android 9, 10, 12+; Fire TV.
- On the emulator: playlist rotation over time, the automatic switch to low power (the emulator kept up after the pacing fix), mDNS discovery and pairing (the emulator does not advertise), per-app sizes from `dumpsys diskstats`.
- The installer and `couchlab-app.exe` started from the Start menu on a normal user account; the "Couchlab is running" check of the installer.
- Linux and macOS builds of 0.3.0.
- Performance numbers on real hardware: none are reported anywhere in this repository.
