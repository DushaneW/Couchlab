# Couchlab TV app

Home screen, ambient screensaver and settings for Android TV / Google TV. Java, Android framework only (no AndroidX), `minSdk` 23, `targetSdk` 34.

## Build

Requirements: JDK 17+ (javac `--release 8`), and from the Android SDK: an API 23+ `android.jar`, `aapt`, `zipalign`, `apksigner`, and `d8` (or `dx`). On Ubuntu 24.04 all of these come from apt:

```sh
sudo apt install android-sdk-platform-23 aapt dalvik-exchange zipalign apksigner junit4
./build.sh            # tests + build/couchlab-tv.apk
./build.sh test       # JVM unit tests only (needs junit4, no Android SDK)
./build.sh preview    # renders build/previews/*.png from the real drawing code via Java2D
./build.sh art        # regenerates res/drawable-xhdpi/{banner,icon}.png
```

With a regular Android SDK instead:

```sh
ANDROID_JAR=$ANDROID_HOME/platforms/android-34/android.jar \
AAPT=$ANDROID_HOME/build-tools/34.0.0/aapt D8=$ANDROID_HOME/build-tools/34.0.0/d8 \
ZIPALIGN=$ANDROID_HOME/build-tools/34.0.0/zipalign APKSIGNER=$ANDROID_HOME/build-tools/34.0.0/apksigner \
./build.sh apk
```

Compiling against a newer `android.jar` disables the check that no API above 23 is used; keep API 23 for release builds.

Signing: without `KEYSTORE`/`KEYSTORE_PASS`/`KEY_ALIAS` a debug key is generated in `build/`. Updates to an installed APK require the same key.

## Using it

- Home screen: rows *Pinned*, *Recently opened* (apps opened from Couchlab), *All apps*, and *Couchlab* (ambient, settings, TV settings). D-pad moves, OK opens. Hold OK on an app to pin it; hold OK on a pinned app to move it (Left/Right), Down unpins, OK finishes.
- As the Home app: off by default. Settings → *Offer Couchlab as home screen* enables the HOME intent filter; then press Home and choose Couchlab, or use the desktop profile *Clean Home* (experimental; on the Android TV 11 emulator Home still opened the system launcher). Turning the option off removes Couchlab as a home candidate.
- Screensaver: Android TV: Settings → Device preferences → Screen saver → *Couchlab ambient*. Google TV: use the desktop profile *Ambient*.
- Your images: send images from the desktop app (TV app → Send a wallpaper), then choose Scene → *Your images*.

## Code layout

```
src/main/java/app/couchlab/tv/core/   no Android imports; unit-tested on the JVM
  FocusGrid       directional focus over rows of different lengths
  HomeModel       rows, pins, recent apps, move mode
  HomeRenderer    home screen layout and drawing
  Scenes          procedural scenes: Low tide, Strata, Night embers, Plain; image pan/zoom
  AmbientOverlay  clock with burn-in drift, brightness cap
  SettingsModel   settings list
  Codec           tolerant preference encoding
  Painter         drawing interface
src/main/java/app/couchlab/tv/        Android layer: activities, views, CanvasPainter, prefs
src/tools/java/                       Java2D painter and renderer for previews/artwork (not in the APK)
src/test/java/                        JUnit 4 tests
```

## Not verified

The app has run on the Android TV 11 emulator but not on a physical TV. See `../docs/compatibility.md`.
