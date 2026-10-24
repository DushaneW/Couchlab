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

### Added in 0.3.0
- `tests/get_adb.rs` (4): Get adb against a local `file://` copy of the repository layout, through the real OS `curl`: licence acceptance required and checked, install and replace, tampered archive, zip-slip, archive without adb.
- `tests/device_sim.rs` (+9): quick scan in one round trip, scan on old Android, deep scan with navigation, cancellation, re-enabling, profile assessment (incl. Fire OS 8.1), aliases, partial restore, unreviewed settings refused.
- `tests/server_http.rs` (+15): setup state, ping, licence required, discovery, TV app update, snapshot cache, one-click optimize (confirm and cancel), app manager, HTML/JSON export, history off and deletion, partial undo and device registry, profile import/export, two-TV comparison, single instance.
- Unit tests: ZIP reader, manifest parser, mDNS parser, scan parsers, package details, HTML escaping, settings review, profile files.
- TV: `PlaylistAndQualityTest` (6), settings round trip and migration, scrolling settings list, parallax (off is identical, nearer layers move more, ridges stay above water), every clock layout inside the title-safe area.

## What is covered

### Desktop — unit tests (`src/**`, 31)
- Identifier validation and shell quoting (package names, components, serials, host:port, settings keys).
- Parsers for `adb devices -l`, `getprop`, `/proc/meminfo`, `wm size/density`, `df` (including wrapped lines), `pm list`, `cmd package resolve-activity`, `am start -W` (old and new formats, errors, non-cold), `dumpsys gfxinfo`, `dumpsys meminfo`.
- Statistics and the comparison rule.
- Storage: atomic writes, corrupt config detection, id validation, ISO dates.
- Process runner: a background child holding the pipe open does not hang collection.
- Redaction of addresses; protected-package rules.

### Desktop — simulated device (`tests/device_sim.rs`, 19)
`couchlab-fake-adb` is a stateful simulator. Each test links it into its own directory with its own state file, so tests run in parallel.
- No device / unauthorised / several devices → actionable errors.
- Inventory values and sources; failing commands become `unavailable` fields.
- A hung command times out within the limit; a missing adb executable is reported.
- Cold-launch benchmark discards the warm-up run and issues the expected force-stops.
- Full diagnosis → findings → redacted and unredacted reports.
- Before/after comparison detects a simulated improvement.
- Plan blocks protected, home, keyboard, vendor and missing packages and never writes.
- Apply + restore round trip returns packages and settings to the original state, including deleting keys that did not exist.
- Restore leaves values that were changed afterwards by someone else.
- A device refusing `disable-user` is recorded as failed and not "restored".
- A `pending` entry from a simulated crash is restored.
- `set-home-activity` requires the capability and a HOME candidate; apply and restore work.
- Tampered journals are rejected and no command is sent.
- Network connect and pairing (wrong code, non-numeric code, refused connection).

### Desktop — HTTP (`tests/server_http.rs`, 6)
Session token, Host header (DNS rebinding), cross-origin POST, malformed JSON, static assets, image sniffing.

### TV core — JVM (`tv/src/test`, 38)
- `FocusGridTest`: edges, clamping, remembered columns, empty rows, shrinking rows, reset.
- `HomeModelTest`: row composition, sorting, hidden missing pins, pin limit, move mode reorder/unpin, utility tiles not pinnable, focus survives refresh, recent cap.
- `CodecTest`, `AmbientSettingsTest`: corrupt preferences fall back safely; brightness clamp; low-power frame cap.
- `SettingsModelTest`: value cycling, focus bounds, home toggle.
- `RenderingTest`: every scene at 720p/1080p/2160p and several times without non-finite coordinates and within a draw-call budget; deterministic; animated; resolution-independent; ridges above the waterline; clock drift bounds; dimming.
- `HomeRendererTest`: columns by aspect ratio, title-safe margins including focus growth, scrolling keeps the focused row visible, focused tile larger and lit, empty state, ellipsis, palette contrast (WCAG).

## What is not covered

- No test runs on Android (no emulator or device was available): activity lifecycle, key event delivery, focus on real remotes, `CanvasPainter`, DreamService behaviour, package-change broadcasts, wallpaper permissions, rendering performance.
- No test runs against a real TV; simulator output is synthetic.
- 0.3.0 was built and tested on real Windows 11, inside an app container; a clean user account has not been tried.
- The browser UI has no automated assertions. Its API is covered by `server_http.rs`; the pages were exercised by hand in a browser against the simulator (see test-report.md).

The results of the last full run are in [test-report.md](test-report.md).
