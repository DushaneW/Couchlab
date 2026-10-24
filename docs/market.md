# Market notes (October 2026)

Sources were read on 2026-10-23. Popularity figures are as reported by the sources, not verified.

## Existing tools

- **CleanYourTV** (github.com/Gathin23/cleanyourtv, MIT). Debloats Android/Google TV with `pm disable-user` using per-model lists, plus a small Java launcher (RecyclerView, ~300 KB), themes, a clock screensaver, and a `PROMPT.md` for driving the process with an AI coding agent. Lists 80 models across 28 brands. Open issues include launcher bugs (grid scroll not reset when pressing Home, bidi label rendering), requests for a standalone APK, minSdk 24 excluding Android TV 7, and firmware that rejects third-party launchers. Its README notes most lists disable the update service, and that disabling Google TV's setup app can delete saved Wi-Fi.
- **TV Detox** (YouTube creator Ansub Khan). Same approach with Claude Code; changes reportedly tested on emulators only (Android Authority, 2026-10-20).
- Coverage of this "vibe hacking" trend (Android Authority, BestForAndroid, 2026-10-20) reports users bricking TVs, warranty concerns, and maintenance risk.
- **Launchers**: Projectivy, FLauncher and others replace the home screen; none measure anything.
- **Aerial Views**: open-source screensaver; documents setting third-party screensavers on Google TV via `settings put secure screensaver_components`.

## Gap

All of these change the TV; none tell the user whether the change helped, and restore relies on re-running a list. The agent-driven approach also puts safety decisions into a prompt rather than code.

## Couchlab's position

- Measure first, change little, measure again, and report "no clear difference" when that is the honest answer.
- Safety rules (protected packages, prior-state journal, read-back verification, refusing to overwrite later changes) are code with tests, not instructions to an agent.
- No shipped per-model removal lists. This makes Couchlab less immediately useful than CleanYourTV for someone who just wants clutter gone; it is the right trade-off until lists can be backed by hardware tests.
- Can be used alongside CleanYourTV: run Couchlab's measurement before and after applying any other tool's changes.

## Name

"TVBench" collides with an existing video-language benchmark of the same name and with furniture search results. "Couchlab" had no conflicting software result in a web search on 2026-10-23 (a different F-Droid app is called "Couchy Launcher"). No trademark search was done.
