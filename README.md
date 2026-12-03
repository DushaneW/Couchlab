# Couchlab

Couchlab measures an Android TV or Google TV over adb, makes only changes it can undo, and then measures again to tell you whether they helped. It also has an optional TV app with a D-pad home screen and an ambient screensaver.

![Desktop app, Measure view](docs/screenshots/desktop-measure.png)

Status: 0.3.0, unreleased. Tested against a simulated device, on the Android TV 11 emulator and on Windows 11. No physical TV has been tested yet; see [docs/compatibility.md](docs/compatibility.md).

## What it does

Measure. Cold app launches are timed with `am start -W` after `am force-stop`, with one warm-up run discarded and the result reported as median and interquartile range. Couchlab also reads memory, `/data` storage, the adb round trip, per-app storage and memory, apps started at boot, and frame statistics from its own TV app. Each value says where it came from (`getprop`, `dumpsys`, host timing) or why it could not be read.

Compare. Two runs are called different only when their interquartile ranges do not overlap and the median moved by more than 5%. Otherwise the report says "no clear difference". This is a heuristic, not a significance test.

Change and undo. Changes are planned read-only first. Before each write the previous state goes into a journal on disk; after the write Couchlab reads the state back and records whether it took. Undo runs in reverse order and leaves alone anything that something else changed in the meantime.

Couchlab only writes the three animation scales and its own screensaver component; other settings keys are refused, wherever they come from. It refuses to disable a fixed list of packages (Play services, settings, the shell, keyboards, Bluetooth, TV inputs, SoC vendor packages, Google TV setup) as well as the current launcher and the active keyboard. It does not ship per-model "debloat" lists; you pick the apps.

## Install

### Desktop

Windows: run `dist/couchlab-setup-0.3.0.exe` (per-user install, no administrator prompt), or use the portable `dist/couchlab-windows-x86_64.exe` (console) or `dist/couchlab-app-windows-x86_64.exe` (no console window). The files are not code-signed. See [dist/README.md](dist/README.md).

From source, on Linux, macOS or Windows with Rust 1.85 or newer:

```sh
cd desktop
cargo build --release
./target/release/couchlab          # opens the UI in your browser
./target/release/couchlab --help
```

Couchlab needs Google's [Android SDK Platform-Tools](https://developer.android.com/tools/releases/platform-tools). If `adb` is not installed, the UI's setup assistant (or `couchlab get-adb`) shows Google's licence and, once you accept it, downloads platform-tools from `dl.google.com` and checks the size and SHA-1 against Google's manifest.

adb is looked up in this order: `--adb PATH` or the path set in the UI, the `ADB` environment variable, `PATH`, `ANDROID_HOME` / `ANDROID_SDK_ROOT`, then the default SDK locations (`%LOCALAPPDATA%\Android\Sdk`, `~/Android/Sdk`, `~/Library/Android/sdk`).

### TV app

Install it from the desktop UI (TV app, Install on the TV), with `couchlab companion install`, or with `adb install couchlab-tv.apk`. Installing it changes nothing until you turn on the home screen or the screensaver. Building and signing it yourself is described in [tv/README.md](tv/README.md).

![TV home screen preview](docs/screenshots/tv-preview-home-1080p.png)

The app uses only the Android framework (no AndroidX), `minSdk` 23. Layout, focus and scene code is plain Java under `tv/src/main/java/app/couchlab/tv/core` and is tested on the JVM. The previews in `docs/screenshots/tv-preview-*.png` are rendered from that code with Java2D, not captured on a TV.

| | |
|---|---|
| ![Low tide](docs/screenshots/tv-preview-ambient-low_tide.png) | ![Strata](docs/screenshots/tv-preview-ambient-strata.png) |
| ![Night embers](docs/screenshots/tv-preview-ambient-embers.png) | ![Settings](docs/screenshots/tv-preview-settings.png) |

## Using it

The first start opens a setup assistant: find or download adb, turn on developer options on the TV (steps for Google TV, Android TV and Fire TV), find the TV (`adb mdns` discovery and Android 11+ pairing, or an IP address), accept the debugging prompt on the TV, and optionally install the TV app.

Turn ADB debugging off on the TV when you are done. Network debugging on port 5555 is not encrypted.

The same features are available from the command line:

```text
couchlab devices                          adb devices and what to do about unusable ones
couchlab discover                         TVs announcing wireless debugging (adb mdns)
couchlab pair 192.168.1.20:37123 123456   Android 11+ wireless pairing
couchlab connect 192.168.1.20             network debugging, port 5555 by default
couchlab doctor                           platform and which features work on this TV
couchlab inventory [--json]
couchlab scan [--json]                    storage and memory per app, apps started at boot
couchlab diagnose --launch com.google.android.youtube.tv --runs 7 [--ambient] [--deep]
couchlab report ID [--format md|html|json] [-o FILE] [--include-identifiers]
couchlab compare BEFORE_ID AFTER_ID
couchlab profiles
couchlab plan --profile fast-ui           read-only
couchlab apply --disable com.example.vendor.promo --yes
couchlab optimize --profile low-memory --measure com.google.android.youtube.tv
couchlab journals
couchlab restore JOURNAL_ID
```

Profiles: Balanced and Fast UI shorten animations, Low Memory closes cached background apps once (plus any apps you choose to disable), Ambient selects the Couchlab screensaver, Clean Home (experimental) selects the Couchlab home screen, Custom disables only the apps you choose. `couchlab doctor` and the UI say which of them work on the connected TV.

Reports are redacted by default: the adb serial, IP and MAC addresses and the names of apps you installed are replaced. The redaction is pattern-based, so read a report before sharing it. [docs/examples/diagnosis-simulated.md](docs/examples/diagnosis-simulated.md) is a full example from the simulator.

## Undoing changes without Couchlab

Use History, Restore center in the UI, or `couchlab restore JOURNAL_ID`. Without Couchlab:

```sh
adb shell pm enable <package>                                   # re-enable a disabled app
adb shell settings put global window_animation_scale 1.0        # default animation scales
adb shell settings put global transition_animation_scale 1.0
adb shell settings put global animator_duration_scale 1.0
adb shell settings delete secure screensaver_components         # back to the TV's default screensaver
```

The journal in the data folder (`journals/*.json`) records the exact previous value of each setting if it was not the default. To stop using the Couchlab home screen, turn off "Offer Couchlab as home screen" in the TV app's settings or pick another launcher under the TV's Settings, Apps, Default apps.

## Security and privacy

- The UI server listens on 127.0.0.1 only. API calls need a random per-launch token, and the `Host` and `Origin` headers are checked against DNS rebinding and cross-site requests.
- `adb shell` hands its arguments to the TV's shell as one string, so every value Couchlab puts into a device command is a validated type (package name, component, settings key) or shell-quoted. Journals and imported profiles are parsed through the same types.
- Couchlab makes no network connections of its own except the Get adb download, and only after you accept the licence. Measurements and journals stay in the data folder on your computer.

The threat model and known gaps are in [docs/security.md](docs/security.md).

## Development

```sh
cd desktop && cargo test        # unit tests, simulated device, HTTP API, Get adb
cd tv && ./build.sh test        # TV core tests on the JVM
```

`couchlab-fake-adb` (in `desktop/src/bin`) is a stateful adb simulator the tests and the screenshots use. On Windows, `scripts/build-windows.ps1` runs both test suites and builds the binaries, APK and installer. More in [docs/testing.md](docs/testing.md), [docs/architecture.md](docs/architecture.md) and [docs/platforms.md](docs/platforms.md) (why Tizen, webOS, Roku and tvOS are out of scope).

## License

Apache License 2.0, see [LICENSE](LICENSE). Third-party components, including the Atkinson Hyperlegible font (SIL OFL 1.1), are listed in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
