# Roadmap

Ordered by what most limits the project today.

1. Run on real hardware. Install the APK on at least two physical devices (one Google TV, one Android TV 9–11). Check focus behaviour, rendering cost (`couchlab diagnose --ambient`), screensaver selection, wallpaper push permissions, and `pm set-home-activity`. Record results in `compatibility.md`.
2. Clean Windows accounts. 0.3.0 ran on Windows 11, but the installer and the windowless app have not been tried on a fresh Windows 10 or 11 user account.
3. Capture real tool output as fixtures. Replace or supplement the synthetic simulator data with redacted output from real devices so parser tests reflect actual variation between vendors.
4. Instrumented TV tests. Add an `androidTest` suite (focus traversal, launch failure, configuration change) once a Gradle + emulator CI runner is available; keep `build.sh` as the minimal path.
5. Repeatability guidance. Measure run-to-run variance on real TVs and set the default number of runs and the comparison threshold from data instead of the current 5 runs / 5%.
6. Reviewed device profiles. Only with hardware access: per-model notes stating which pre-installed packages were disabled, what broke, and measured effect.
7. Native desktop window. Wrap the existing UI in a Tauri shell once 1–6 are done, if users ask for it.

Not planned: rooting, firmware changes, ad blocking, cloud accounts, Tizen/webOS.
