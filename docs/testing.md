# Testing

## Commands

```sh
# Desktop (Rust 1.85+)
cd desktop
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test

# TV app core (JDK + JUnit 4)
cd tv
./build.sh test
./build.sh apk          # compile with -Werror against API 23, dex, sign, verify

# Windows binaries under Wine (from Ubuntu, see the script header)
scripts/build-windows-cross.sh --test
```

On Windows, `tv/build.sh` runs in Git Bash (set `ANDROID_JAR`, `JUNIT_JAR`, `HAMCREST_JAR` with forward slashes, `D8=d8.bat`, `APKSIGNER=apksigner.bat`), and `scripts/build-windows.ps1` runs everything above plus the installer.

CI runs the desktop checks on Linux, Windows and macOS, the MSRV build on Linux, and the TV tests and APK build on Linux.

## What is covered

### Desktop unit tests (`src/**`)
- Identifier validation and shell quoting (package names, components, serials, host:port, settings keys).
- Parsers for `adb devices -l`, `adb mdns services`, `getprop`, `/proc/meminfo`, `wm size/density`, `df` (including wrapped lines), `pm list`, `cmd package resolve-activity`, `am start -W` (old and new formats, errors, non-cold), `dumpsys gfxinfo`, `dumpsys meminfo`, `dumpsys diskstats`, `dumpsys package`.
- Statistics and the comparison rule.
- Storage: atomic writes, corrupt config detection, id validation, ISO dates.
- Process runner: a background child holding the pipe open does not hang collection (Unix only, uses `/bin/sh`).
- Redaction of addresses; protected-package rules; settings review; profile files.
- ZIP reader and SDK manifest parser used by Get adb.

### Simulated device (`tests/device_sim.rs`)
`couchlab-fake-adb` is a stateful simulator. Each test links it into its own directory with its own state file, so tests run in parallel.
- No device / unauthorised / several devices: actionable errors.
- Inventory values and sources; failing commands become `unavailable` fields.
- A hung command times out within the limit; a missing adb executable is reported.
- Cold-launch benchmark discards the warm-up run and issues the expected force-stops.
- Full diagnosis, findings, redacted and unredacted reports; quick and deep scans; cancellation.
- Before/after comparison detects a simulated improvement.
- Plan blocks protected, home, keyboard, vendor and missing packages and never writes.
- Apply + restore round trip returns packages and settings to the original state, including deleting keys that did not exist; partial restore.
- Restore leaves values that were changed afterwards by someone else.
- A device refusing `disable-user` is recorded as failed and not "restored".
- A `pending` entry from a simulated crash is restored.
- `set-home-activity` requires the capability and a HOME candidate; apply and restore work.
- Tampered journals are rejected and no command is sent; unreviewed settings are refused.
- Network connect and pairing (wrong code, non-numeric code, refused connection).

### Get adb (`tests/get_adb.rs`)
Runs against a local `file://` copy of Google's repository layout through the real OS `curl`: licence acceptance, install and replace, tampered archive, zip-slip, archive without adb.

### HTTP (`tests/server_http.rs`)
Session token, Host header (DNS rebinding), cross-origin POST, malformed JSON, static assets, image sniffing, setup state, discovery, TV app update, snapshot cache, one-click optimize, app manager, exports, history settings, partial undo, device registry, profile import/export, two-TV comparison, single instance.

### TV core on the JVM (`tv/src/test`)
- `FocusGridTest`: edges, clamping, remembered columns, empty rows, shrinking rows, reset.
- `HomeModelTest`: row composition, sorting, hidden missing pins, pin limit, move mode, utility tiles not pinnable, focus survives refresh, recent cap.
- `CodecTest`, `AmbientSettingsTest`: corrupt preferences fall back safely; brightness clamp; low-power frame cap; settings migration.
- `SettingsModelTest`: value cycling, focus bounds, scrolling list, home toggle.
- `PlaylistAndQualityTest`: playlist slots and the automatic low-power switch.
- `RenderingTest`: every scene at 720p/1080p/2160p without non-finite coordinates and within a draw-call budget; deterministic; resolution-independent; parallax; clock inside the title-safe area; dimming.
- `HomeRendererTest`: columns by aspect ratio, title-safe margins, scrolling, focused tile, empty state, ellipsis, palette contrast (WCAG).

## What is not covered

- No automated test runs on Android: activity lifecycle, key event delivery, focus on real remotes, `CanvasPainter`, DreamService behaviour, package-change broadcasts and rendering performance were only checked by hand on the Android TV 11 emulator (see test-report.md).
- No test runs against a real TV; simulator output is synthetic.
- The browser UI has no automated assertions. Its API is covered by `server_http.rs`; the pages were exercised by hand against the simulator.

The results of the last full manual run are in [test-report.md](test-report.md).
