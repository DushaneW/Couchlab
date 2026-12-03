# Changelog

## 0.3.0 (unreleased)

Completes the non-hardware part of the 0.2.0 plan: installation for non-developers, diagnostics, optimization, restore/export/history and the TV ambient expansion. Developed and tested on Windows 11 (previously only under Wine) and on the Android TV 11 emulator; no physical TV yet.

### Installation for non-developers
- Windows installer (`installer/couchlab.nsi`, NSIS 3): per-user install to `%LOCALAPPDATA%\Programs\Couchlab` (no administrator prompt), Start-menu entry, entry in Settings → Apps. The uninstaller asks whether to delete Couchlab's data; keeping it is the default and what a silent uninstall does, because the change journals are the only record of how to undo changes on a TV. Install and uninstall stop with a message while Couchlab is running instead of killing it.
- Windowless app `couchlab-app.exe` (Windows GUI subsystem): no console window; errors appear in a message box; adb and curl are started without console windows. A Quit button in the page stops it (refused while a measurement or change is running).
- Single instance: a second start opens the browser on the running instance (`instance.json` with port and token, verified by a token-authenticated ping; stale records are ignored).
- Get adb: reads Google's SDK repository manifest, shows Google's licence text from it, and only after explicit acceptance downloads platform-tools with the operating system's `curl`, checks size and SHA-1 against the manifest, and unpacks it (with a ZIP reader that refuses paths leaving the target folder) into Couchlab's data folder. The acceptance is recorded with the licence's hash; a changed licence must be accepted again. CLI: `couchlab get-adb [--accept-license]`. This is the only internet access Couchlab makes.
- Setup assistant (first start, and under Setup): adb → per-platform steps (Google TV, Android TV, Fire TV, unsure) → find and connect → what works on this TV → optional TV app.
- Discovery with `adb mdns services` (Android 11+ wireless debugging; no network scanning). Pairing and connecting from the list. CLI: `couchlab discover`.
- Install / Update / Repair Couchlab TV from the UI, with the repair assistant on failure and an explicit "uninstall and reinstall" confirmation for signature mismatches.

### Diagnostics
- Quick scan (`scan.rs`, one adb round trip): storage per app (`dumpsys diskstats`, Android 8+), memory per running app (PSS from `dumpsys meminfo`), apps started at boot (`query-receivers`, Android 11+). Missing columns are explained from the capability report, never guessed. Findings: large caches, memory-heavy apps you installed, many start-up apps. CLI: `couchlab scan`.
- Deep scan: quick scan + cold launches + ambient frames + a navigation test (D-pad events on the Couchlab home screen with `gfxinfo`), labelled as a proxy for menu smoothness.
- Cancellation of running measurements at safe points; the app being timed is left force-stopped; nothing partial is saved.
- Snapshot cache: device reads are reused across screens for up to 60 s and discarded after any change, connection or measurement.

### Optimization
- Profiles Balanced (75% transitions), Fast UI (50% animations), Low Memory (close background apps once + apps you choose), Clean Home (experimental), Ambient (screensaver), Custom (apps you choose). Each is checked against the connected TV: available / already in place / unavailable with the reason, plus reversible / one-time / experimental. 0.2.0 profile ids still work.
- One-click optimize: measure → plan → wait for confirmation (cancel changes nothing) → apply with read-back → measure again → comparison with an Undo button. CLI: `couchlab optimize`.
- App manager: every app with storage, memory now, start-up, version details, search and sort, open on the TV, select apps to disable or re-enable, and the reason when an action is not offered.
- New change type EnablePackage, journaled and reversible like disabling.
- Only reviewed settings are written (animation scales 0–10, the Couchlab screensaver). Any other key, from any source including the API and imported profiles, is refused, for example `adb_enabled`, which would cut Couchlab off.

### Restore, export, history
- Restore center: each journal entry with its state before and after, time and status; undo all or only selected entries. A journal is marked undone only when nothing is left to undo; failed undos can be retried.
- Restore refuses a different unit of the same model: journals now carry a device key derived from the hardware serial (`ro.serialno`) and build fingerprint.
- Export as standalone HTML (escaped, no scripts, restrictive CSP), Markdown or JSON; redacted by default (also user-installed app names in the scan table).
- Two-TV comparison side by side, with a warning when the runs did not measure the same things.
- History controls: keep measurements or not (when off they stay in memory for the session), delete single measurements, delete history or everything. Journals with changes that can still be undone are never deleted.
- Profile import/export as typed JSON (`couchlab-profile`, version 1); validated with the same types as the journal plus the settings review; never commands.
- Device registry: TVs seen, user-chosen names, last seen, connected now, journals per TV; History can be filtered to one TV.

### TV app (0.3.0, versionCode 3)
- Scene playlist: off / all scenes / scenes and your images, changing every 5, 10, 30 or 60 minutes on wall-clock slots (a restart continues the rotation). Scene categories shown in settings.
- Clock: size, position (every combination stays in the title-safe area), optional soft backdrop; the settings preview shows the clock.
- Rendering: Automatic / Full / Low power. Automatic watches the 90th-percentile draw time over 90 frames (after 30 warm-up frames) against 75% of the frame interval and switches to low power once per session. 0.2.0's low-power switch migrates. The desktop rendering test forces Full so results stay comparable.
- Depth movement (parallax) only for scenes with real layers: Low tide's four ridges follow a slow camera in proportion to depth and never cross the waterline. Off is pixel-identical to 0.2.0.
- The settings list scrolls (13 options, 9 visible).

### Fixes found on real Windows
- The hung-command test assumed Linux process start-up times; on Windows each test's freshly copied simulator is scanned by the antivirus on first launch.
- `tv/build.sh` now runs under Git Bash (classpath separator, no MSYS path rewriting, no `zip` needed, `d8 --lib android.jar` for correct desugaring).
- UI: results printed a stray "null" when there were no errors; a pasted link from a restarted Couchlab kept using the old session token.
- The "Get adb" help text pointed to a feature that did not exist yet.

### Review fixes
- adb output past the 16 MB cap is now drained instead of stalling the command until its timeout.
- mDNS services with spaces in their name ("Living Room TV") are no longer dropped, and wirelessly paired TVs count as network devices.
- USB devices that adb has no permission to open are reported with udev help instead of as unknown.
- A change skipped for lack of prior state is saved to the journal like the others.
- An unreadable `devices.json` is kept as `devices.json.corrupt` instead of being overwritten.
- Redacted JSON exports leave out the device key.
- A failed timed launch force-stops the app and returns to the home screen.
- On TVs before Android 8 the quick scan takes free space from `df` when `dumpsys diskstats` has none.
- Sizes under 1 MB are shown in KB instead of "0 MB".
- CLI: `couchlab journals [ID]` and `couchlab restore ID [--entry N]...` undo selected entries; history and journals show dates and undo state; `optimize --runs N`; stray arguments and bad numbers are refused with a message; `couchlab help`.
- The installer installs the licence texts that the notices refer to.
- Dependencies: getrandom 0.4 and lockfile updates within semver. CI also runs on macOS.

### Found on the Android TV 11 emulator
- The settings screen was not exported, so "Open settings" from the computer was refused.
- Images to the TV: from Android 11 the adb shell may not write into another app's `Android/data` folder. The TV app now has a write-only provider that only adb's shell can use (it requires WRITE_SECURE_SETTINGS); Couchlab sends images with `content write` on Android 10+ and keeps `adb push` for older TVs. Image names from the browser are URL-decoded.
- `dumpsys diskstats` lists per-app sizes only after a background job has run; the quick scan said "0 MB" and now says the sizes are not computed yet.
- The navigation and ambient tests now stop the TV app first; the singleTask home screen was only brought to the front.
- The ambient finding compared frames with 60 Hz although the scene draws every 33 ms; it now uses the scene's budget, and the test forces Motion "Normal".
- The connection finding now subtracts the time to start `adb.exe` on the computer (about 45 ms on Windows).
- The ambient scene now draws on display refreshes (`Choreographer`): 30 instead of 20 frames per second with Motion "Normal".
- Automatic quality now judges the frame period actually achieved; time spent in `onDraw` did not show GPU-bound TVs.
- "Couchlab as home screen" was accepted but had no effect; undo now also hands the home selection back.

## 0.2.0 (unreleased)

### Fewer adb round trips
- `Adb::shell_batch` runs several read-only commands in one `adb shell` invocation. Output and exit status of each command are separated by markers containing a random nonce, so device output cannot forge a boundary. Tested through a real `/bin/sh`.
- `snapshot.rs`: one batched read of 16 commands that feeds the inventory, platform detection, capability assessment and change planning.
- Measured against the simulator (adb invocations, `couchlab-fake-adb` call log):

| Operation | 0.1.0 | 0.2.0 |
|---|---|---|
| `couchlab inventory` | 12 | 2 |
| `couchlab plan --profile shorter-animations` | 12 | 3 |
| `couchlab diagnose` (no apps) | 24 | 14 |

  Each invocation costs one USB/Wi-Fi round trip on a real TV; the wall-clock effect on real hardware has not been measured.

### Platform detection and capabilities (Compatibility Doctor)
- `capabilities.rs` detects Google TV, Android TV, Android TV with a manufacturer launcher, Fire TV (manufacturer/feature, Fire OS version from `ro.build.mktg.fireos` or inferred from the API level), and non-TV Android.
- 14 capabilities, each with a status (available / limited / unavailable) and a plain-language reason derived from what the device reports: launch timing (API 24+), cold-start detection (API 29+), per-app storage (API 26+), boot apps (API 30+), frame stats (needs the TV app), package disabling (limited on Fire TV), screensaver (blocked on Fire OS 8.1+), home screen (unavailable on Fire TV and phones; experimental elsewhere), companion install (API 23+), wireless pairing (API 30+), wallpapers.
- The planner is now capability-aware: e.g. the screensaver profile is blocked on Fire OS 8.1+ with the reason, the home profile is blocked on Fire TV.
- `couchlab doctor` (CLI) and a "What works on this TV" section in the Connect screen.

### Repair assistant
- `repair.rs` maps real error text (installer `INSTALL_FAILED_*` codes, connection refused/timeouts, unauthorized, wrong pairing code, protected packages, missing adb, permission denials) to an explanation and steps. Unknown errors get no invented help.
- Shown under every error in the UI and the CLI.

### Companion install / update / repair
- `companion.rs` compares the installed Couchlab TV version (`dumpsys package`) with the bundled one, locates the APK (next to the executable, `COUCHLAB_TV_APK`), installs with `adb install -r`, optionally uninstalls first after a signature mismatch, and reads back what is installed.
- `couchlab companion [install|repair] [--uninstall-first]`.
- A test checks that `tv/AndroidManifest.xml` and the desktop constant carry the same version.

### One-time actions
- New change type `CloseBackgroundApps` (`am kill-all`), recorded in the journal as one-time / not restorable. Not yet exposed in any profile.

### Simulator
- `couchlab-fake-adb` rewritten to buffer output, run batch scripts, simulate `install`/`uninstall` (success, signature mismatch, downgrade), `mdns check/services`, `dumpsys diskstats/meminfo/package`, `query-receivers`, disconnects after N calls, and log every adb invocation for call counting.

## 0.1.0 (unreleased)

First version. No physical TV has been tested.

### Desktop
- Connect over USB, network debugging or Android 11+ wireless pairing.
- Device inventory with the source of every value and the reason for every missing one.
- Cold-launch benchmark (`am start -W`, warm-up discarded, median/IQR), adb link latency, memory snapshot, and frame statistics of the Couchlab ambient renderer.
- Findings with evidence and confidence; Markdown reports redacted by default.
- Before/after comparison.
- Reversible changes: shorter animations, Couchlab screensaver, experimental Couchlab home selection, disabling user-selected packages. Journal before every write, read-back verification, verified undo. Protected-package list.
- Single executable for Linux and Windows (Windows tested under Wine only).

### TV
- Home screen with pinned, recent and all apps; long-press to pin and reorder; off until enabled.
- Ambient screensaver with four original procedural scenes and user images, burn-in-safe clock, brightness cap, low-power mode.
- Not yet run on an emulator or TV.

### Artifacts
- `couchlab.exe` (Windows x86-64), `couchlab` (Linux x86-64), `couchlab-tv.apk` (debug-signed).
