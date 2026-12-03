# Prebuilt files (0.3.0, unreleased)

Built on Windows 11 from this source tree with `scripts/build-windows.ps1`; see `../docs/test-report.md`.

- `couchlab-setup-0.3.0.exe`: Windows installer (per user, no administrator prompt). Not code-signed.
- `couchlab-app-windows-x86_64.exe`: desktop app without a console window, portable.
- `couchlab-windows-x86_64.exe`: desktop app and CLI with a console window, portable.
- `couchlab-tv-0.3.0-debug-signed.apk`: TV app, signed with a throwaway debug key (not included). Tested on the Android TV 11 emulator, not on a TV. Couchlab finds it when it sits next to the executable as `couchlab-tv.apk` or under this name.

No Linux build of 0.3.0 is included yet; build from source with `cargo build --release`.

Verify with `sha256sum -c SHA256SUMS`, or in PowerShell: `Get-FileHash <file>`.
