# Feature inventory

Audit of the codebase. "Verified" here means verified by automated tests against the simulated device (`couchlab-fake-adb`) or on the JVM; no real TV or Android emulator has been available for either version.

Status: **IV** implemented and verified (simulator/JVM) · **IU** implemented, not adequately tested · **P** partial · **M** missing · **B** blocked by OS/device restrictions.

## Baseline: 0.1.0 (audited 2026-10-23, before the 0.2.0 work)

Build: desktop `cargo test` 56 passed; TV `build.sh all` 38 passed, APK built.

| Area | Feature | Status | Notes |
|---|---|---|---|
| Connection | adb discovery (config/env/PATH/SDK) | IV | |
| | USB / network connect / Android 11 pairing | IV | IP address must be typed; no discovery |
| | Multiple devices | P | `-s` / select; no registry, no per-device identity |
| Inventory | getprop, display, memory, storage, packages, home, screensaver | IV | Every field carries source or reason |
| | Platform detection | P | Android TV vs Google TV only; Fire TV and non-TV not distinguished beyond "not a TV" |
| | Capability discovery | P | Only `pm set-home-activity` probed |
| Measurement | Cold launch, link latency, memory, ambient frames | IV | ~23 separate adb calls per basic diagnosis |
| | Storage per app, memory per app, boot-time apps | M | |
| | Quick vs deep scan | M | |
| Changes | Plan/journal/verify/restore | IV | |
| | Profiles | P | 3 fixed profiles, not capability-aware beyond set-home |
| | One-click measure → apply → re-measure | M | Manual sequence through 3 screens |
| Apps | Package list with protected flag | IV | No sizes, versions, search beyond filter, launch, or re-enable |
| Companion | Install / update / repair from desktop | M | User had to run `adb install` |
| Reports | Markdown, redacted | IV | No HTML/JSON export |
| | Before/after comparison | IV | Same device only; no device-vs-device |
| History | Saved runs and journals | IV | Always on; no delete; no opt-out |
| Repair | Error explanations | P | Device-state help only (unauthorized/offline) |
| Setup | Guided first run | M | |
| Windows | Portable exe | IV (Wine) | Console window; no installer; adb must be installed manually |
| TV home | Rows, pins, move, recent, launch failure | IU | Logic IV on JVM; Android layer never run |
| TV ambient | 4 scenes, user images, clock drift, brightness, low power | IU | Same caveat |
| | Playlists, categories, clock size/position, adaptive quality | M | |
| | Settings import/export | M | |
| Other platforms | Fire TV | P | Not detected; untested |
| | Tizen, webOS, Roku, Apple TV | M | Not applicable to an APK; see `platforms.md` |

## 0.2.0

See the table at the end of `changelog-0.2.0.md` for the state after this release and `TODO.md` for what remains.
