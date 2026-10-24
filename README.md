# Couchlab

**Telemetry-driven optimization, state-journaled configuration, and a zero-dependency ambient launcher for Android TV & Google TV.**

[![License: Apache-2.0](https://img.shields.io/badge/License-Apache_2.0-blue.svg)](LICENSE)
[![Desktop: Rust 1.85+](https://img.shields.io/badge/Desktop-Rust_1.85%2B-orange.svg)](desktop/)
[![TV: Android API 23–34+](https://img.shields.io/badge/TV-Android_API_23%E2%80%9334%2B-green.svg)](tv/)
[![Version: 0.3.0](https://img.shields.io/badge/Version-0.3.0-green.svg)](docs/changelog-0.3.0.md)

Couchlab connects to Android TV and Google TV devices over ADB to measure real-world system performance, apply strictly reversible system modifications, and verify with statistical confidence whether those changes actually helped. Alongside the desktop analyzer, it ships a lightweight, D-pad-friendly custom home screen and procedural ambient screensaver built directly against the raw Android framework.

![Desktop app, Measure view](docs/screenshots/desktop-measure.png)

---

## Core Engineering Principles

Most system tweaking scripts execute blind ADB commands without establishing a performance baseline or guaranteeing a clean rollback path. Couchlab is built around two fundamental engineering questions: **Did the modification measurably improve system latency or resource pressure?** and **Can the device be restored to its exact prior state without side effects?**

### 1. Empirical Benchmarking Over Placebo
Before applying any modification, Couchlab captures a quantitative baseline of the device:
* **Cold-Launch Latency:** Automates `am force-stop` followed by `am start -W` across multiple iterations. The initial warm-up run is discarded, and results are reported using **median and interquartile range (IQR)** to filter out background OS jitter.
* **System Pressure & Link Metrics:** Captures per-process memory footprints, `/data` partition storage pressure, ADB round-trip latency, and frame pacing statistics from its own rendering loop.
* **Conservative Diffing:** When comparing `before` and `after` snapshots, Couchlab applies a strict statistical rule. If the delta falls within normal system variance, the report explicitly states **"no clear difference"** rather than claiming a false speedup.

### 2. Transactional State Journaling & Safe Rollbacks
Couchlab never executes unverified write commands:
* **Read-Only Planning:** Every optimization profile or package state change starts as a dry-run execution plan.
* **Write-Ahead Journaling:** Before any mutation occurs over ADB, the exact prior state of the setting or package is committed to a local disk journal.
* **Read-Back Verification:** Immediately after applying a change, Couchlab queries the device to confirm the new state took effect and marks the journal entry as `verified` or `unverified`.
* **Conflict-Aware Restore:** Rollbacks execute in reverse chronological order. Before reverting a setting, Couchlab inspects its current value on the TV—if you or another process modified that value *after* Couchlab did, the restore engine flags the conflict and refuses to overwrite it.

### 3. Hardcoded System Guardrails
Couchlab does not ship unverified, crowd-sourced "bloatware lists." Instead, it enforces a **hardcoded protected-package registry** in Rust, actively refusing to disable critical system components:
* Google Play Services, core system settings, and ADB/shell daemons.
* Active input methods (keyboards), Bluetooth remote services, and hardware TV input HALs.
* SoC vendor daemons (MediaTek, Amlogic, Realtek).
* The currently active home launcher.
* Google TV's provisioning and setup packages (which, if disabled, can silently wipe saved Wi-Fi credentials on several OEM builds).

### 4. Local-First Privacy
All telemetry, journals, and benchmark histories remain on your local machine. When exporting diagnostic reports (`md`, `html`, or `json`), Couchlab automatically redacts hardware serial numbers, MAC/IP addresses, and user-installed package names unless you explicitly pass `--include-identifiers`.

---

## The TV Companion App

Alongside the desktop binary, Couchlab includes an optional Android TV application (`app.couchlab.tv`). Installing the APK is completely passive—it changes nothing on the device until you explicitly enable the home screen or screensaver.

![TV home screen preview](docs/screenshots/tv-preview-home-1080p.png)

* **Zero Bloat by Design:** Written in pure Java against the standard Android SDK without **AndroidX**, Jetpack, or third-party UI libraries. Core layout and rendering logic live in a platform-independent module (`tv/src/main/java/app/couchlab/tv/core`), keeping the APK footprint minimal and allowing fast JVM unit testing and Java2D frame rendering without booting an emulator.
* **Ambient Screensaver:** Includes original procedural scenes (*Low Tide*, *Strata*, *Night Embers*), custom user image slideshows, a burn-in-safe shifting clock, and a configurable software brightness cap.

| | |
|---|---|
| ![Low tide](docs/screenshots/tv-preview-ambient-low_tide.png) | ![Strata](docs/screenshots/tv-preview-ambient-strata.png) |
| ![Night embers](docs/screenshots/tv-preview-ambient-embers.png) | ![Settings](docs/screenshots/tv-preview-settings.png) |

---

## Architecture & Repository Layout

```text
desktop/   Rust: Single-binary CLI + local HTTP/Web UI server. Handles ADB protocol orchestration,
           device inventory, statistical benchmarking, report generation, transactional change 
           planning/journaling, and the deterministic ADB test simulator (couchlab-fake-adb).
tv/        Java (Android framework only, zero AndroidX): D-pad home launcher, procedural ambient 
           screensaver, and settings UI. Platform-independent core in tv/src/main/java/app/couchlab/tv/core.
docs/      Architecture deep-dives, security threat model, compatibility notes, and test reports.
```

See [docs/architecture.md](docs/architecture.md) for a detailed breakdown of the internal design and technology choices.

### Platform Compatibility

| Component | Target Environment | Build & Verification Status |
|---|---|---|
| **Desktop (`couchlab`)** | Windows 10/11 (`x86_64-pc-windows-gnu`) | Native standalone executable & user-space installer. Verified against 121 automated tests (unit, simulator, HTTP, ADB bootstrap). |
| **Desktop (`couchlab`)** | Linux & macOS (`x86_64` / `aarch64`) | Compiles cleanly from source via `cargo build --release` (123 automated Unix tests). |
| **TV App (`couchlab-tv.apk`)** | Android TV / Google TV (API 23–34+) | Signed APK. Verified against 53 JVM core tests and Android TV 11 system environments. |
| **Fire TV** | Fire OS | Automatically fingerprinted as a distinct platform; unsupported OS-level hooks (such as custom home launchers and Fire OS 8.1+ custom screensavers) are safely gated off. |

*Note: Samsung Tizen, LG webOS, Roku, and tvOS do not expose standard ADB interfaces and are out of scope. See [docs/platforms.md](docs/platforms.md) and [docs/compatibility.md](docs/compatibility.md) for details.*

---

## Installation

### Desktop Application

* **Windows Installer:** Run `dist/couchlab-setup-0.3.0.exe`. Installs in user space (no UAC admin prompt required) and registers a Start menu shortcut. Launching Couchlab starts the local server and opens the interface in your default browser.
* **Windows Portable:** Use `dist/couchlab-windows-x86_64.exe` (with console output) or `dist/couchlab-app-windows-x86_64.exe` (headless background process).
* **Build from Source (Linux, macOS, Windows — requires Rust 1.85+):**
  ```sh
  cd desktop
  cargo build --release
  ./target/release/couchlab          # Launches local Web UI
  ./target/release/couchlab --help   # Prints CLI reference
  ```

#### ADB Resolution
Couchlab requires Google's [Android SDK Platform-Tools](https://developer.android.com/tools/releases/platform-tools). If `adb` is not present on your system, the built-in setup assistant features a **Get adb** workflow (or `couchlab get-adb` via CLI) that displays Google's terms, fetches the official archive directly from Google's servers, and verifies its integrity.

When resolving an existing `adb` binary, Couchlab searches in the following order:
1. Explicit path configured in the UI or passed via `--adb <PATH>`
2. `ADB` environment variable
3. System `PATH`
4. `ANDROID_HOME` / `ANDROID_SDK_ROOT`
5. Standard SDK locations (`%LOCALAPPDATA%\Android\Sdk` on Windows, `~/Android/Sdk` on Unix)

### TV Companion APK

Install directly from the desktop UI (**TV app → Install on the TV**), via the CLI (`couchlab companion install`), or manually over ADB:

```sh
adb install couchlab-tv.apk
```

*To build the APK from source or sign it with your own production keystore, follow the instructions in [tv/README.md](tv/README.md).*

---

## Workflow & Usage

### Initial Setup (Web UI)
On first launch, the **Setup Assistant** walks you through establishing a device connection:
1. **ADB Bootstrap:** Locates your existing `adb` binary or downloads Platform-Tools from Google.
2. **Developer Options:** Displays the exact menu navigation path to enable ADB debugging on Google TV, Android TV, or Fire TV.
3. **Device Discovery & Pairing:** Uses mDNS (**Look for TVs**) to automatically discover Android 11+ devices broadcasting wireless debugging (pairing via 6-digit PIN), or connects directly via IPv4 (`:5555`) or USB.
4. **Capability Check:** Fingerprints the connected OS and displays supported features once you accept the RSA debugging prompt on the TV screen.
5. **Companion Deployment:** Optionally pushes and installs the Couchlab TV APK.

> **Security Tip:** Disable ADB debugging on your TV once you finish configuring or benchmarking. Standard network ADB on TCP port 5555 is unencrypted and unauthenticated beyond the initial RSA key trust prompt.

### Core Operations
* **Measure:** Run a **Quick scan** to inspect `/data` storage pressure, memory allocation, and boot-time packages in seconds. Run a **Full measurement** to benchmark cold application launches, or a **Deep scan** to include UI navigation frame-pacing tests.
* **Changes & Optimization:** Select a profile under **Optimize** to run a baseline measurement, review the proposed read-only execution plan, apply changes with write-ahead journaling, and automatically run a post-change benchmark with side-by-side diffing. Use **Apps on this TV** to inspect individual package footprints and toggle packages on or off.
* **History & Restore Center:** Export diagnostic runs (`HTML`, `Markdown`, `JSON`), run cross-snapshot or cross-device comparisons, and roll back single mutations or entire journals from the **Restore Center**.

---

## Command-Line Interface (CLI)

Every feature in the Web UI is accessible via the standalone CLI for headless workflows and scripting:

```text
# Environment & Device Discovery
couchlab get-adb [--accept-license]       Download & verify official Android Platform-Tools
couchlab devices                          List connected devices and diagnose auth/offline states
couchlab discover                         Scan local network for Wireless Debugging mDNS broadcasts
couchlab pair 192.168.1.20:37123 123456   Pair with an Android 11+ device using a 6-digit PIN
couchlab connect 192.168.1.20             Connect to a device over TCP/IP (port 5555)
couchlab doctor                           Fingerprint target OS and report supported capabilities
couchlab companion [install|repair]       Push or update the Couchlab TV APK on the target device

# Telemetry, Auditing & Reporting
couchlab inventory [--json]               Dump hardware, build, and package inventory
couchlab scan [--json]                    Audit storage/memory per package and boot-start receivers
couchlab diagnose --launch com.google.android.youtube.tv --runs 7 [--ambient] [--deep]
couchlab report <id> [--format md|html|json] [-o FILE] [--include-identifiers]
couchlab compare <before-id> <after-id>   Statistically compare two diagnostic snapshots

# State Modification & Journaling
couchlab profiles                         List available optimization profiles
couchlab plan --profile fast-ui           Generate a read-only dry-run plan for a profile
couchlab apply --disable com.example.vendor.promo --yes
couchlab optimize --profile low-memory --disable org.example.unused --measure com.google.android.youtube.tv
couchlab journals                         List local state journals recorded from prior runs
couchlab restore <journal-id>             Verify current device state and roll back a journal
```

### Sample Diagnostic Output

Below is an excerpt from a redacted diagnostic report ([view full example](docs/examples/diagnosis-simulated.md)):

```markdown
### Cold launch: third-party app #1
Method: `am force-stop`, 1.5 s pause, `am start -W`; one warm-up launch discarded. Evidence: OS-reported.
- Result: median 3010 ms (IQR 2980–3020, range 2950–3060, n = 5)

## Findings
- **Little free storage** (Warning, confidence High)
  Evidence: 0.62 GB free of 5.04 GB (12%) on /data (df).
  Suggested action: Android slows down and app updates fail when /data is nearly full. ...
```

---

## Disaster Recovery & Manual Rollback

Couchlab is designed so you are never locked into the tool to undo its changes:

1. **Via Couchlab (Recommended):** Open **History → Restore center → Undo all** (or select individual entries), or run `couchlab restore <journal-id>`. Couchlab verifies each setting against the journal and safely reverts unmodified keys.
2. **Manual ADB Recovery (Without Couchlab):**
   * **Re-enable a disabled package:**
     ```sh
     adb shell pm enable <package.name>
     ```
   * **Restore default system animation scales:**
     ```sh
     adb shell settings put global window_animation_scale 1.0
     adb shell settings put global transition_animation_scale 1.0
     adb shell settings put global animator_duration_scale 1.0
     ```
   * **Restore the stock Google TV screensaver (Backdrop):**
     ```sh
     adb shell settings put secure screensaver_components com.google.android.apps.tv.dreamx/.service.Backdrop
     ```
3. **Launcher Reset:** Disable *Offer Couchlab as home screen* inside Couchlab's TV settings, or select your stock launcher under the TV's **Settings → Apps → Default apps**.

---

## Testing & Verification

The repository includes an automated test suite covering unit logic, HTTP endpoints, ADB protocol parsing, and deterministic device simulation:

```sh
# Run desktop suite (unit, simulated ADB device, HTTP server, ADB bootstrap)
cd desktop && cargo test

# Run TV core suite (53 platform-independent JVM tests)
cd tv && ./build.sh test
```

On Windows, running `scripts/build-windows.ps1` executes both test suites, compiles the release binaries and APK, packages the installer, and generates `dist/SHA256SUMS`. Detailed verification logs are maintained in [docs/test-report.md](docs/test-report.md).

### Technical Notes & OS Constraints
* **Desktop Architecture:** The desktop UI runs as a lightweight local web server bound strictly to loopback (`127.0.0.1`), rendered inside your system browser rather than bundling a heavy Chromium/Electron runtime.
* **Disk Stats Caching:** Per-app storage figures in Quick Scan rely on Android's `dumpsys diskstats` service, which the OS computes via a periodic background job (typically once every 24 hours). Newly installed or cleared apps will reflect updated sizes after the next OS pass.
* **OS-Level Telemetry Scope:** Cold-launch benchmarks and memory samples reflect kernel and ActivityManager reporting. Because standard non-root ADB cannot read hardware thermal sensors or control background vendor daemons, Couchlab uses multi-run medians and IQR filtering to mitigate background noise.

---

## Security Architecture

Couchlab treats the local network and ADB bridge as security boundaries:
* **Loopback-Only Web Server:** Binds exclusively to `127.0.0.1` using a per-launch cryptographic session token and strict `Host` / `Origin` header validation to prevent DNS rebinding and CSRF attacks.
* **Zero Shell Injection:** ADB commands and package identifiers are strictly validated and passed as discrete arguments—never concatenated into raw shell strings.
* **Schema-Validated Journals:** Both local state journals and imported profiles are strictly validated on load; only explicitly allowlisted Android settings keys can ever be written.
* **Offline by Default:** Makes zero outbound network connections, except when you explicitly invoke `Get adb` to fetch Platform-Tools from Google.

For the full threat model, see [docs/security.md](docs/security.md).

---

## License

Licensed under the **Apache License, Version 2.0**. See [LICENSE](LICENSE) for full text. Third-party dependencies and the bundled Atkinson Hyperlegible font (SIL OFL 1.1) are documented in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
