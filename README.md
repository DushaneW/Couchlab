# Couchlab

Couchlab measures an Android TV or Google TV over adb, makes only reversible changes it can verify, and tells you with numbers whether a change helped. It also ships a remote-friendly home screen and ambient screensaver for the TV.

![Desktop app, Measure view, running against the simulated device](docs/screenshots/desktop-measure.png)

*The desktop app connected to `couchlab-fake-adb`, the simulated device used by the test suite. No physical TV was used for any screenshot in this repository.*

## Why it exists

Projects such as [CleanYourTV](https://github.com/Gathin23/cleanyourtv) showed that many people want to remove manufacturer clutter from their TVs. They work by applying per-model package lists, often through an AI coding agent, and users report both good results and broken TVs. None of them answer two questions: *did it actually get faster?* and *can I get back exactly to where I was?*

Couchlab is built around those two questions:

| | Couchlab |
|---|---|
| Measuring | Cold-launch time of the apps you use (`am start -W`, repeated, warm-up discarded, median and interquartile range), memory, storage, adb link latency, and frame statistics of its own ambient renderer. Before/after comparison with a conservative rule that says "no clear difference" when the data does not support a claim. |
| Changing | Read-only planning first. A journal with the prior state is written to disk before every device write; each change is read back and marked verified or not. Restore runs in reverse order and refuses to overwrite values someone else changed later. |
| Refusing | A protected-package list enforced in code (Play services, settings, shell, keyboards, Bluetooth remotes, TV inputs, SoC vendor components, the current home app and keyboard, Google TV's setup app that can delete saved Wi-Fi). No per-model "bloat lists" are shipped, because they cannot be reviewed without the hardware. |
| Privacy | Everything stays on your computer. Reports redact serial numbers, IP/MAC addresses and the names of apps you installed unless you opt in. |
| On the TV | An optional home screen and a screensaver with original procedural scenes, user images, a burn-in-safe clock and a brightness cap. Installing it changes nothing until you turn it on. |

## The TV side

![TV home screen preview](docs/screenshots/tv-preview-home-1080p.png)

*Rendered on the JVM from the TV app's own drawing code via Java2D; not an Android screenshot (see [docs/screenshots](docs/screenshots/README.md)). Sample apps are invented.*

| | |
|---|---|
| ![Low tide](docs/screenshots/tv-preview-ambient-low_tide.png) | ![Strata](docs/screenshots/tv-preview-ambient-strata.png) |
| ![Night embers](docs/screenshots/tv-preview-ambient-embers.png) | ![Settings](docs/screenshots/tv-preview-settings.png) |

## Components

```
desktop/   Rust: CLI + local web UI (one executable). adb access, inventory, benchmarks,
           reports, change planner/journal/restore, simulated device for tests.
tv/        Java (Android framework only, no AndroidX): home screen, ambient screensaver,
           settings. Platform-independent logic in tv/src/main/java/app/couchlab/tv/core.
docs/      Architecture, security, testing, compatibility, roadmap, market notes.
```

See [docs/architecture.md](docs/architecture.md) for the design and the reasons behind the technology choices.

## Supported platforms

| Component | Built | Tested |
|---|---|---|
| Desktop on Windows 10/11 x86-64 | yes, natively (`x86_64-pc-windows-gnu`), with an installer | 115 automated tests on **Windows 11** (unit, simulated device, Get adb, HTTP); UI exercised in a browser against the simulator; Get adb run against Google's real server; installer install/uninstall smoke test |
| Desktop on Linux x86-64 | should build with `cargo build` (0.2.0 was built and tested on Ubuntu) | 0.3.0 not built on Linux yet |
| Desktop on macOS | should build with `cargo build` | not built or tested |
| TV app on Android TV / Google TV (API 23–34+) | yes, signed APK (debug key) | 53 JVM unit tests; run on the **Android TV 11 emulator** (home, settings with D-pad, ambient, screensaver, images); never on a physical TV |

Fire TV is detected as its own platform and features are limited accordingly (no home screen; screensaver blocked on Fire OS 8.1+); not tested on hardware. Samsung Tizen, LG webOS, Roku and Apple TV are not supported — see [docs/platforms.md](docs/platforms.md) for why. See also [docs/compatibility.md](docs/compatibility.md).

**Version 0.3.0 is unreleased**: see [docs/changelog-0.3.0.md](docs/changelog-0.3.0.md) for what changed and [docs/TODO.md](docs/TODO.md) for what is left — above all, testing on real TVs.

## Install

### Desktop

- **Windows:** run `dist/couchlab-setup-0.3.0.exe`. It installs for your user only (no administrator prompt) and adds Couchlab to the Start menu. Starting Couchlab opens it in your browser; a second start opens the same window again; **Quit Couchlab** in the page stops it. The installer is not code-signed yet, so Windows SmartScreen may warn about an unknown publisher.
- **adb:** Couchlab needs Google's free [Android SDK Platform-Tools](https://developer.android.com/tools/releases/platform-tools). It cannot ship them, but the setup assistant offers **Get adb**: it shows Google's licence and, if you accept, downloads the official package from Google and checks it. You can also install them yourself.
- Portable use without installing: `dist/couchlab-windows-x86_64.exe` (console) or `dist/couchlab-app-windows-x86_64.exe` (no console window).
- From source (any OS with Rust 1.85+):

```sh
cd desktop
cargo build --release
./target/release/couchlab          # opens the UI
./target/release/couchlab --help   # CLI
```

Couchlab finds adb in this order: the path saved in the UI or `--adb PATH`, the `ADB` environment variable, `PATH`, `ANDROID_HOME`/`ANDROID_SDK_ROOT`, `%LOCALAPPDATA%\Android\Sdk`, `~/Android/Sdk`.

### TV app

```sh
adb install couchlab-tv.apk
```

or, easier, from Couchlab: **TV app → Install on the TV** (or Setup, step 5). To build it yourself see [tv/README.md](tv/README.md). `dist/couchlab-tv-0.3.0-debug-signed.apk` is signed with a throwaway debug key whose private key is not included; sign your own release build before publishing, because future updates must use the same key.

## First run

The **setup assistant** opens on first start and walks through these steps:

1. Get adb (see above).
2. On the TV, enable Developer options and debugging; the assistant shows the menu path for Google TV, Android TV and Fire TV.
3. Find and connect the TV: **Look for TVs** lists TVs announcing Android 11+ wireless debugging (pair with the 6-digit code, then connect). Older TVs and Fire TV: enter the address under **Connect**; USB also works.
4. Accept the "Allow debugging?" prompt on the TV. The assistant then shows what works on this TV.
5. Optionally install the Couchlab TV app.

Then:

- **Measure** → **Quick scan** shows storage, memory and start-up apps in a few seconds. A full measurement times cold app starts; **Deep scan** adds the quick scan and a navigation test. Running measurements can be cancelled.
- **Changes** → **Optimize** on a profile measures first, shows the plan, waits for your confirmation, applies, measures again and shows the comparison with an Undo button. **Apps on this TV** lists every app with its size and memory and lets you disable or re-enable apps.
- **History** has your TVs, measurements (export as web page, text or JSON; compare two runs or two TVs), the restore center (undo all or single changes) and data controls (keep history or not, delete).

Turn debugging off on the TV when you are done; network adb on port 5555 is unauthenticated apart from the RSA key prompt.

## Example: what a diagnosis says

This is the redacted report generated by the test suite from the simulated device ([full file](docs/examples/diagnosis-simulated.md)). The values are invented by the simulator; they are shown so you can see the format, not as a measurement of any real TV.

```text
### Cold launch: third-party app #1
Method: `am force-stop`, 1.5 s pause, `am start -W`; one warm-up launch discarded. Evidence: OS-reported.
- Result: median 3010 ms (IQR 2980–3020, range 2950–3060, n = 5)

## Findings
- **Little free storage** (Warning, confidence High)
  Evidence: 0.62 GB free of 5.04 GB (12%) on /data (df).
  Suggested action: Android slows down and app updates fail when /data is nearly full. ...
```

## CLI

```text
couchlab get-adb [--accept-license]     show Google's licence, then download platform-tools from Google
couchlab devices                        list devices and what to do about unauthorised ones
couchlab discover                       TVs announcing wireless debugging (adb mDNS)
couchlab doctor                         platform (Google TV / Android TV / Fire TV / …) and which features work, with reasons
couchlab companion [install|repair]     install or update the Couchlab TV app from dist/ or next to the executable
couchlab connect 192.168.1.20           network debugging
couchlab pair 192.168.1.20:37123 123456 wireless debugging pairing
couchlab inventory [--json]
couchlab scan [--json]                  storage and memory per app, apps starting with the TV
couchlab diagnose --launch com.google.android.youtube.tv --runs 7 [--ambient] [--deep]
couchlab report <id> [--format md|html|json] [-o FILE] [--include-identifiers]
couchlab compare <before-id> <after-id>
couchlab profiles
couchlab plan --profile fast-ui
couchlab apply --disable com.example.vendor.promo --yes
couchlab optimize --profile low-memory --disable org.example.unused --measure com.google.android.youtube.tv
couchlab journals
couchlab restore <journal-id>
```

## Undoing changes

- Couchlab: History → Restore center → **Undo all** or select single entries, or `couchlab restore <journal-id>`. Undo reads each value back; entries changed by something else since are reported and left alone. Undo only works on the TV the changes were made on.
- Without Couchlab: `adb shell pm enable <package>` re-enables a disabled package; `adb shell settings put global window_animation_scale 1` (and `transition_animation_scale`, `animator_duration_scale`) resets animations; on Google TV the original screensaver is `adb shell settings put secure screensaver_components com.google.android.apps.tv.dreamx/.service.Backdrop`.
- Home screen: turn off *Offer Couchlab as home screen* in Couchlab's TV settings, or choose another home app in the TV's Settings → Apps → Default apps (where the TV offers that menu).
- A factory reset restores everything Couchlab can change.

## Tests

```sh
cd desktop && cargo test            # 121 tests on Windows (123 on Unix): unit, simulated device, Get adb, HTTP
cd tv && ./build.sh test            # 53 JVM tests of the TV core
```

On Windows, `scripts/build-windows.ps1` runs both test suites and builds the executables, the APK, the installer and `dist/SHA256SUMS`.

The latest run is recorded in [docs/test-report.md](docs/test-report.md).

## Known limitations

- No physical TV has been tested. Couchlab and the TV app were tested on Google's **Android TV 11 emulator** (see [docs/test-report.md](docs/test-report.md)) and against a simulator of the documented tool output. Real TVs, other Android versions, Google TV and Fire TV will differ in places.
- "Couchlab as home screen" (experimental) had no effect on the Android TV 11 emulator: Android accepted the selection, but Home still opened the system launcher. Couchlab reports the change as not verified, and undo restores the previous selection.
- Per-app sizes appear only after Android has computed them (a background job, usually daily); until then the quick scan says so.
- The desktop UI is a local web page served by the Couchlab executable, not a native window.
- The quick scan's per-app sizes are what Android last computed (`dumpsys diskstats`); they can lag behind recent changes. Memory per app is a single sample.
- The navigation test measures Couchlab's own home screen as a proxy for how smoothly the TV draws menus, not other apps.
- Benchmarks measure what Android reports. They cannot see CPU temperature, throttling, or what the TV's own background services are doing at that moment.

## Security

See [docs/security.md](docs/security.md). In short: loopback-only server with a per-launch token, Host/Origin checks, no shell string built from unvalidated input, journals and imported profiles validated on load, only reviewed settings are ever written, and no internet access except the optional Get adb download from Google after you accept its licence.

## License

Apache-2.0, see [LICENSE](LICENSE). Third-party components and the Atkinson Hyperlegible font (SIL OFL 1.1) are listed in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
