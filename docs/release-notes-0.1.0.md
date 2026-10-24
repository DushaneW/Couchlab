# Couchlab 0.1.0 (draft, unpublished)

First public version. Experimental: no physical TV has been tested.

## Desktop
- Connect over USB, network debugging or Android 11+ wireless pairing.
- Device inventory with the source of every value and the reason for every missing one.
- Cold-launch benchmark (`am start -W`, warm-up discarded, median/IQR), adb link latency, memory snapshot, and frame statistics of the Couchlab ambient renderer.
- Findings with evidence and confidence; Markdown reports redacted by default.
- Before/after comparison.
- Reversible changes: shorter animations, Couchlab screensaver, experimental Couchlab home selection, disabling user-selected packages. Journal before every write, read-back verification, verified undo. Protected-package list.
- Single executable for Linux and Windows (Windows tested under Wine only).

## TV
- Home screen with pinned, recent and all apps; long-press to pin and reorder; off until enabled.
- Ambient screensaver with four original procedural scenes and user images, burn-in-safe clock, brightness cap, low-power mode.
- Not yet run on an emulator or TV.

## Artifacts
- `couchlab.exe` (Windows x86-64), `couchlab` (Linux x86-64), `couchlab-tv.apk` (debug-signed).
