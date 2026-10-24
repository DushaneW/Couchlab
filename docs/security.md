# Security and privacy

## Threats considered

| Threat | Mitigation | Verified by |
|---|---|---|
| Shell injection on the TV. `adb shell a b c` joins arguments and runs them through the device's `sh`, so host-side argument vectors do not protect against it. | Every value placed in a shell command is a validated type (`PackageName`, `Component`, `SettingKey`, `Serial`, `HostPort`) or passed through `sh_quote`. Settings values are additionally restricted to `[A-Za-z0-9._/:-]`. | `ident.rs` unit tests; `tampered_journal_is_rejected` |
| A modified journal file used to inject commands during restore. | Journals deserialize through the same validated types; invalid entries fail to load. | `tampered_journal_is_rejected`, `journal_rejects_tampered_package_names` |
| A web page in the user's browser calling the local API (CSRF). | Every `/api/` request needs the `X-Couchlab-Token` header with a 192-bit random per-launch token. Browsers cannot add custom headers to cross-origin requests without a CORS preflight, which the server never approves. The token travels in the URL fragment, which browsers do not send to servers or in `Referer`. | `api_requires_the_session_token` |
| DNS rebinding (a hostile domain resolving to 127.0.0.1). | The `Host` header must be `127.0.0.1:<port>` or `localhost:<port>`; any `Origin` header must match. | `foreign_host_header_is_rejected`, `cross_origin_post_is_rejected` |
| Other users or machines reaching the UI. | The server binds 127.0.0.1 only. | Code review (`server::bind`) |
| Untrusted device output (parsers). | Parsers never panic on malformed input; lines that do not parse are ignored; output is capped at 16 MB per command; every command has a timeout. | Parser unit tests, `hung_device_command_times_out`, `background_child_holding_the_pipe_does_not_hang` |
| Hostile wallpaper files. | Desktop: content sniffing (PNG/JPEG/WebP only), 25 MB limit, file name sanitised, push destination fixed to the app's files folder. TV: bounds-only decode first, refuse >100 MP, subsample, catch decode failure. | `image_sniffing`; TV side not run on a device |
| Corrupt preferences on the TV. | `Codec` drops invalid entries; settings fall back to defaults. | `CodecTest`, `AmbientSettingsTest` |
| XSS in the UI from device-provided strings (model names, package names). | The UI builds DOM nodes with `textContent` only; no `innerHTML`. CSP `default-src 'self'` blocks inline scripts. | Code review (`ui/app.js`) |
| A changed setting that harms the TV or cuts Couchlab off (e.g. `adb_enabled`), sent through the API, a tampered journal or an imported profile. | Only reviewed settings are written at all: the three animation scales (0–10) and the Couchlab screensaver component. Everything else is blocked at planning, whatever its source. | `only_reviewed_settings_are_written`, `unreviewed_settings_are_refused_even_through_the_api_types` |
| A hostile profile file. | Imported profiles are typed data (`couchlab-profile` v1, unknown fields rejected, ≤ 64 KB, 1–50 changes) validated with the same types as journals plus the settings review; they are planned against the device like any change. | `profile_files_round_trip_and_reject_unsafe_content`, `profiles_can_be_exported_and_imported_safely` |
| A tampered or substituted platform-tools download. | Manifest and archive come from `https://dl.google.com` only (curl `--proto =https`, redirects HTTPS-only); archive name, size and SHA-1 come from Google's manifest, never from the browser; the archive is checked before unpacking; ZIP entries that are absolute, contain `..`, drive letters or backslashes are refused; only `platform-tools/` is unpacked, into a staging folder that replaces the old copy only on success. | `get_adb.rs` (tampered archive, zip-slip, archive without adb, licence change), `unzip.rs` tests |
| Exported HTML reports opened in a browser. | Every value is escaped; the page contains no scripts or external resources and carries `default-src 'none'`; reports are offered as downloads, not rendered inside the Couchlab page. | `html_is_escaped_and_script_free` |
| Restoring a journal on the wrong TV. | Restore requires the same build fingerprint and, for journals from 0.3.0 on, the same device key (hash of the hardware serial and fingerprint), so two TVs of the same model are told apart. | `partial_undo_and_device_registry`, code review (`server::restore`) |

## What Couchlab never does

- Root the device, flash firmware, bypass DRM or the debugging authorisation prompt.
- Scan the network for devices or try addresses the user did not enter. Discovery only asks adb which TVs announce wireless debugging over mDNS.
- Store the wireless-debugging pairing code. adb itself stores its RSA key in `~/.android/adbkey`, as with any adb use.
- Upload anything. There is no telemetry. The only internet access is **Get adb**, and only after the user has read and accepted Google's licence: two HTTPS downloads from `dl.google.com` (the SDK manifest, then the platform-tools archive). Everything else is the adb connection the user creates.
- Clear app caches or uninstall apps. Disabling is the strongest action, and it is always journaled and reversible.

## Local files

Everything lives in `%LOCALAPPDATA%\Couchlab` (Windows) or `~/.local/share/couchlab`: configuration, measurements, scans, reports, change journals, imported profiles, the device registry (`devices.json`: names, models, hardware serials, build fingerprints, last-seen times), the downloaded platform-tools, and `instance.json` (port and session token of the running UI, removed on Quit). Turning history off stops measurements and scans from being written; journals are kept while they contain changes that can be undone, because they are the only record of how to undo them.

## Reports

Exported reports redact by default:

- the adb serial (exact match replacement),
- IPv4, IPv6 and MAC addresses (pattern match; version strings like `12.1.2.3.4` are kept),
- names of apps the user installed (replaced by stable pseudonyms such as "third-party app #1"; pre-installed apps keep their names because they identify the TV model, not the person).

The redaction is pattern-based. Review a report before sharing it.

## Known gaps

- adb network debugging on port 5555 has no encryption. The README tells users to turn it off afterwards; Couchlab cannot do that for them on all devices.
- The local server uses plain HTTP on loopback. Other software running as the same user on the same computer could read the token from the process's command output, the browser or `instance.json`; such software could also run adb directly.
- The platform-tools archive is verified with SHA-1, the only checksum Google's manifest publishes, fetched over HTTPS from the same host.
- The Windows executables, the installer and the APK are not code-signed with a publisher certificate.
- No independent security review has been done.
