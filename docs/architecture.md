# Architecture

Two programs, no server component:

```
 computer                                              TV
┌──────────────────────────────────────────┐        ┌───────────────────────────────┐
│ couchlab (one Rust executable)           │  adb   │ app.couchlab.tv (Java, APK)   │
│  CLI ─┐                                  │ ─────► │  HomeActivity  (optional Home)│
│  UI  ─┤ browser ⇄ 127.0.0.1 HTTP server  │        │  AmbientDream  (screensaver)  │
│       ▼                                  │        │  AmbientActivity, Settings    │
│  adb.rs        process runner + timeouts │        │  core/  pure Java: focus grid,│
│  inventory.rs  device facts + provenance │        │         layout, scenes, prefs │
│  bench.rs      launch / link / frames    │        └───────────────────────────────┘
│  diagnosis.rs  run + findings            │
│  optimizer.rs  plan / journal / restore  │
│  protect.rs    packages never offered    │
│  report.rs     Markdown + redaction      │
│  store.rs      local JSON files          │
└──────────────────────────────────────────┘
```

The desktop app talks to the TV only through the `adb` executable. The TV app does not talk to the desktop app; the desktop app starts its activities (`am start`), pushes wallpapers into its files directory, reads its renderer statistics (`dumpsys gfxinfo`), and selects it as screensaver or home through Android settings.

## Decisions

### Desktop: Rust executable with a local web UI (not Tauri)

- One self-contained binary with a handful of small dependencies (serde, serde_json, tiny_http, getrandom, sha1_smol, miniz_oxide). It runs on Windows, Linux and macOS without an installer or WebView runtime.
- The browser renders the UI; the executable serves it on 127.0.0.1 only. Tauri would give a native window, but adds a JavaScript build, a WebView2 dependency on Windows and a much larger toolchain. The UI is plain HTML/CSS/JS with no build step, so moving it into a Tauri shell later is a packaging change, not a rewrite.
- The CLI and UI call the same library functions; the HTTP layer contains no device logic.

### TV: Android framework views, Java, scripted build (not Compose)

The app is built with `build.sh` against `android.jar` only: no Gradle, no AndroidX, no Compose. The build needs a JDK, the API 23 platform and the SDK build tools, nothing from Maven. The cost is writing UI by hand:

- One custom-drawn `View` per screen. Focus, rows, scrolling and pin/move logic live in `core/` as plain Java with no Android imports, so they are unit-tested on the JVM.
- Drawing goes through a small `Painter` interface. On Android it is backed by `Canvas` (`CanvasPainter`); in tests and for generated artwork it is backed by Java2D (`tools/Java2DPainter`). The same scene and layout code runs in both.
- `build.sh` compiles against the API 23 `android.jar` with `-Werror`, so any call to a newer API fails the build. `minSdk` 23, `targetSdk` 34.
- Lambdas are not used in Android code: the API 23 boot classpath has no `java.lang.invoke`.

Moving to Compose later is possible; the `core/` logic would carry over unchanged.

### Measurement before modification

The optimizer is small on purpose. Its value is the journal and the before/after comparison, not a long list of changes:

- `plan` only reads.
- `apply` re-plans against the live device, writes the journal (with prior state) before each write, performs the change, reads the state back, and records `verified`.
- `restore` processes entries in reverse, skips entries changed by someone else since, and records the outcome of each undo.
- Profiles contain only changes whose effect Android documents (animation scales, screensaver component, home activity). Per-model package lists are not shipped because they cannot be reviewed without the hardware. Users may still select packages; Couchlab classifies the risk from what the device reports (user app / pre-installed with a home-screen entry / pre-installed background component) and refuses protected ones.

### Evidence labels

Every inventory field is `Observed { value, source }` or `Unavailable { reason }`. Every benchmark result carries an evidence kind: `os_reported` (`am start -W`, `/proc/meminfo`), `host_timed` (includes transport), or `renderer_counters` (`dumpsys gfxinfo`). Findings state the measurement they are based on and a confidence level.

### Comparison rule

Two runs are reported as different only if their interquartile ranges do not overlap and the median moved by more than 5%. With 5 runs per side this is conservative; it is documented as a heuristic, not a significance test.

## Module boundaries

| Concern | Desktop | TV |
|---|---|---|
| Device connectivity | `adb.rs` (only place that starts processes) | |
| Capability discovery | `snapshot.rs`, `capabilities.rs` (`pm help`, HOME candidates, platform) | |
| Diagnostics | `inventory.rs`, `diagnosis.rs` | |
| Benchmarking | `bench.rs`, `stats.rs` | renders frames measured by `bench::ambient_render` |
| Compatibility profiles | `optimizer::profiles`, `protect.rs` | |
| Change planning / restore | `optimizer.rs` | `Prefs.setHomeOffered` (HOME alias) |
| Ambient content | wallpaper upload (`companion.rs`) | `core/Scenes`, `SceneSource`, `Wallpapers` |
| TV home | | `core/HomeModel`, `core/HomeRenderer`, `HomeView`, `HomeActivity` |
| Reporting | `report.rs` | |
| Preferences | `store.rs` (config, runs, journals) | `Prefs` + `core/Codec` |

## Storage

Desktop data directory: `%LOCALAPPDATA%\Couchlab` (Windows), `$XDG_DATA_HOME/couchlab` or `~/.local/share/couchlab`; override with `--data-dir` or `COUCHLAB_DATA_DIR`.

```
config.json            adb path, accepted licences, history setting
devices.json           TVs seen: names, models, serials, last seen
instance.json          port and session token of the running UI (removed on quit)
runs/<id>.json         diagnoses (inventory + results)
scans/<id>.json        quick scans
journals/<id>.json     change journals
profiles/<id>.json     imported profiles
reports/<id>.md        exported reports
platform-tools/        adb downloaded by Get adb
```

Writes are atomic (temp file + rename). Journal JSON is re-validated on load through the same typed identifiers used everywhere else, so a modified journal cannot inject shell input.

## Resource use on the TV

- Home screen: background scene rendered once per resume into a half-resolution bitmap; idle redraw once a minute for the clock. Banners are the package manager's drawables (no bitmap copies).
- Ambient: frame interval 66 ms (Gentle) or 33 ms (Normal); Still draws once a minute. Low-power mode renders at half resolution and caps at ~15 fps. Per-frame work is bounded (tested): at most ~100 draw operations.
- User images are decoded off the main thread with power-of-two subsampling to screen size; at most two bitmaps are held (current and fading out). Files over 100 MP are refused before decoding.

Only the ambient frame rate has been measured, on the Android TV 11 emulator (see `test-report.md`); `couchlab diagnose --ambient` measures it on a real TV.
