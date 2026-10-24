# Launch drafts (not published)

## GitHub repository metadata

- Description: Measure an Android TV / Google TV over adb, make only reversible verified changes, and see whether they helped. Plus a remote-friendly home screen and ambient screensaver.
- Topics: android-tv, google-tv, adb, debloat, benchmark, launcher, screensaver, rust
- Website: none

## Short post

Couchlab is an open-source desktop tool for Android TV and Google TV. It times cold app launches over adb, records every change it makes with the previous value, checks the result, and can undo it. Then it measures again and tells you whether anything actually changed — including "no clear difference". There's also an optional TV home screen and screensaver.

It is early: everything is tested against a simulated device, the Windows build only under Wine, and the TV app has not yet run on real hardware. Reports from real TVs are the most useful contribution right now.

## Call for device reports

If you try it: run `couchlab diagnose --launch <an app you use>` and attach the redacted report (`couchlab report <id>`) to an issue with your model and Android version. Do not include unredacted reports.
