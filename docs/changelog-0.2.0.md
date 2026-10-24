# Couchlab 0.2.0 (unreleased, work in progress)

This release was interrupted partway through the expansion plan. Everything listed under "Done" is implemented and covered by tests; everything else is listed in [TODO.md](TODO.md).

## Done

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
- `capabilities.rs` detects Google TV, Android TV, Android TV with a manufacturer launcher, **Fire TV** (manufacturer/feature, Fire OS version from `ro.build.mktg.fireos` or inferred from the API level), and non-TV Android.
- 14 capabilities, each with a status (available / limited / unavailable) and a plain-language reason derived from what the device reports: launch timing (API 24+), cold-start detection (API 29+), per-app storage (API 26+), boot apps (API 30+), frame stats (needs the TV app), package disabling (limited on Fire TV), screensaver (blocked on Fire OS 8.1+), home screen (unavailable on Fire TV and phones; experimental elsewhere), companion install (API 23+), wireless pairing (API 30+), wallpapers.
- The planner is now capability-aware: e.g. the screensaver profile is blocked on Fire OS 8.1+ with the reason, the home profile is blocked on Fire TV.
- `couchlab doctor` (CLI) and a "What works on this TV" section in the Connect screen.

### Repair assistant
- `repair.rs` maps real error text (installer `INSTALL_FAILED_*` codes, connection refused/timeouts, unauthorized, wrong pairing code, protected packages, missing adb, permission denials) to an explanation and steps. Unknown errors get no invented help.
- Shown under every error in the UI and the CLI.

### Companion install / update / repair
- `companion.rs` compares the installed Couchlab TV version (`dumpsys package`) with the bundled one, locates the APK (next to the executable, `COUCHLAB_TV_APK`), installs with `adb install -r`, optionally uninstalls first after a signature mismatch, and reads back what is installed.
- `couchlab companion [install|repair] [--uninstall-first]`. **No UI button yet.**
- A test checks that `tv/AndroidManifest.xml` and the desktop constant carry the same version.

### One-time actions
- New change type `CloseBackgroundApps` (`am kill-all`), recorded in the journal as one-time / not restorable. Not yet exposed in any profile.

### Simulator
- `couchlab-fake-adb` rewritten to buffer output, run batch scripts, simulate `install`/`uninstall` (success, signature mismatch, downgrade), `mdns check/services`, `dumpsys diskstats/meminfo/package`, `query-receivers`, disconnects after N calls, and log every adb invocation for call counting.

### Tests
- Desktop: 73 (was 56). TV: 38 (unchanged).

## State of the feature list after 0.2.0

| Brief item | State |
|---|---|
| Capability-based compatibility | Done (detection + 14 capabilities + doctor) |
| Fire TV handling | Detection + capability limits done; untested on hardware |
| Tizen / webOS / Roku / Apple TV | Researched, documented in `platforms.md`; no client (by decision) |
| Windows installer | Not done |
| Bundled/downloaded adb | Not done |
| Setup wizard, mDNS discovery | Not done (simulator support exists) |
| Companion install | CLI done; UI not done |
| Quick/deep scan, app sizes/memory/boot apps | Not done (capabilities + simulator data exist) |
| New optimization profiles, one-click optimize | Not done |
| Restore center | Existing journal UI; no new work |
| HTML/JSON export, device comparison, profile import/export | Not done |
| Multi-device registry | Not done |
| TV ambient expansion | Not done |
| Self-performance | adb round trips reduced (measured on simulator); desktop idle 0% CPU, ~3.4 MB RSS (measured on Linux, 0.1.0) |
