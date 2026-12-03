# Screenshots

- `desktop-*.png`: real screenshots of the Couchlab desktop UI in headless Chrome, taken with `puppeteer-core`, connected to `couchlab-fake-adb` (the simulated device in `desktop/tests/fixtures/sim-google-tv.json`). Device names and values are invented by the simulator.
- `tv-preview-*.png`: not Android screenshots. They are produced by `tv/build.sh preview`, which runs the TV app's own layout and scene code (`tv/src/main/java/app/couchlab/tv/core`) through a Java2D implementation of the same `Painter` interface the app uses on Android. Text rendering, antialiasing and gradient banding differ from Android. The home screen uses invented sample apps with generated tiles instead of real app banners.

- `emulator/*.png`: the APK running on the Android TV 11 emulator (software GPU, 1920 × 1080).
