# Other TV platforms

Research notes (2026-10-23). Nothing here has been tested on hardware. The Android APK runs only on Android-based devices.

| Platform | What a third-party app can do | Install route | Value for Couchlab | Decision |
|---|---|---|---|---|
| **Fire TV** (Android-based) | adb works after enabling Developer options (on Fire OS 7/8 by clicking the device name in About several times, then ADB debugging). Third-party home screens are not allowed. Per Aerial Views, setting a third-party screensaver via `settings` does not work on Fire OS 8.1+. Some Amazon packages refuse `disable-user`. | `adb install` | Measurement, package management, possibly screensaver before 8.1 | **Supported as a platform with limits** (detected, capability-gated). Not verified on hardware. |
| **Samsung Tizen** | Web/.NET apps in a sandbox; no shell, no package management, no access to other apps' performance. | Developer mode on the TV, Tizen Studio, a Samsung certificate profile that lists each TV's DUID, `tizen install`. A TV accepts one developer PC. | At most an ambient/clock app. No diagnostics or optimization possible. | **Not implemented.** The install route is too heavy for non-developers and the app could not do what Couchlab is for. |
| **LG webOS** | Web apps in a sandbox; no shell into the system. | Free LG developer account, Developer Mode app on the TV, `ares-cli` or webOS Dev Manager. Dev Mode expires after 1000 hours (apps are removed) unless renewed; one TV per account. | Ambient/clock app only. | **Not implemented**, same reasoning. |
| **Roku** | BrightScript channel in a sandbox. | Developer mode via remote key sequence; upload a zip through the device's web page; only one sideloaded channel at a time. | Ambient channel only. | **Not implemented.** |
| **Apple TV** | tvOS app; distribution through Xcode (developer account) or the App Store. | Requires a Mac and an Apple developer account. | Ambient app only. | **Not implemented.** |

## Recommendation for users of these TVs

Couchlab cannot inspect or optimize Tizen, webOS, Roku or tvOS. If the goal is a faster home screen, an external Android TV / Google TV box connected over HDMI can be measured and managed with Couchlab — but that changes the box, not the TV's own operating system.

## Sources

- Fire TV screensaver limits: Aerial Views README, https://github.com/mouthofadesert/aerialviews
- webOS Developer Mode: https://www.webosbrew.org/devmode/
- Roku developer setup: https://developer.roku.com/dev/docs/developer-setup
- Tizen custom app install (example procedure): https://ott.dolby.com/spott_releases/samsung_tizen_installation.html
