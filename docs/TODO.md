# Remaining work

Ordered by value. Items marked **needs hardware** cannot be finished without a real device or emulator. What 0.3.0 completed is in [changelog-0.3.0.md](changelog-0.3.0.md).

## 1. Validation (blocks any "verified" claim) — needs hardware
- [x] Run the APK on the Android TV 11 emulator: home, settings with D-pad (13 options, scrolling), ambient, screensaver as a real dream, images, gfxinfo frame stats, navigation key events. Found and fixed nine bugs (see test-report.md).
- [ ] On the emulator, still: playlist rotation over a real hour, the automatic low-power switch on a slower configuration, launch-failure handling on the home screen, Android TV 9 and 12+ images, a Google TV image.
- [ ] Settings screen: refresh the image count when images arrive while it is open (it updates on the next visit).
- [ ] One Google TV device and one Android TV 9–11 device: full `couchlab diagnose --deep`, quick scan columns against what the TV's own storage screen shows, apply + restore of each profile, one-click optimize, `couchlab companion install` and the UI button, images via the provider, mDNS discovery and pairing, whether "Couchlab as home screen" can take effect anywhere (it did not on the emulator).
- [ ] One Fire TV (Fire OS 7 and 8): check detection, `ro.build.mktg.fireos` value, which packages refuse disable, screensaver behaviour.
- [x] Run `couchlab.exe` on real Windows 11 (0.3.0 was developed and tested on Windows 11).
- [ ] Run the installer, the windowless app and single-instance handover on a clean Windows 10 and 11 user account (only exercised inside the build machine's app container so far; see test-report.md).
- [ ] Record results in `compatibility.md` using the statuses Verified / Verified with limitations / Emulator-tested / Expected compatible / Unsupported / Unknown.
- [ ] Capture real (redacted) command output from those devices as additional fixtures, in particular `dumpsys diskstats`, `dumpsys meminfo` and `adb mdns services` with devices present.

## 2. Before publishing
- [ ] Release signing key for the APK (kept outside the repository). The APK in `dist/` is signed with a throwaway debug key; future updates must use the release key, so users of the debug build will need "uninstall and reinstall" once.
- [ ] Code-signing certificate for the Windows executables and installer (unsigned files trigger SmartScreen warnings).
- [ ] Trademark check of the name "Couchlab".
- [ ] CI: add a `windows-latest` job running `scripts/build-windows.ps1` (replaces the planned Wine job), and rebuild the Linux binary for 0.3.0 (`dist/` currently has no Linux build of 0.3.0).
- [ ] Independent review of the security model (`security.md`), especially the Get adb download path and the profile import.

## 3. Smaller follow-ups
- [ ] Settings export/import between the desktop and the TV app (the TV stores its settings in its own preferences; the desktop cannot read them without a TV-side endpoint).
- [ ] Crossfade between scenes in the playlist (currently a cut at the slot boundary; images already crossfade).
- [ ] Windows on ARM: Google's manifest offers x86-64 platform-tools only; check whether they run under emulation.
- [ ] Translate the UI (currently English only).

## 4. Engineering
- [ ] Rebuild the TV app with Gradle + Kotlin/Compose for TV only if there is a concrete benefit; the core logic would carry over.
- [ ] Instrumented Android tests once an emulator is available.
