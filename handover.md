# Handover: Android logged-out bug

## Report
- A user on an Android folding phone keeps getting logged out. It starts when playback fails with
  **"Couldn't play this: playback failed (mpv error -13)"** (buttons Back / Try transcode / Retry, and
  "Your place in Continue Watching was not changed"). They then kill and reopen the app and land on the login page.
- The server is fine.
- The user says it only started with recent updates (0.34.x or 0.35.x; we don't know which version they were on).
- **It also happens on the owner's own Android phone, but not on PC (Windows/Linux).** That makes it
  Android-specific.
- Nothing is changed in the repo yet. This file is the only new file. Nothing is committed.

## What I established (code read only, nothing reproduced)
- The only place that clears the token is the explicit Sign out: `sign_out`, `crates/app/src/lib.rs:3143`.
  No playback path touches auth.
- mpv error -13 is `MPV_ERROR_LOADING_FAILED`. The player maps it at `crates/player/src/lib.rs:1196`. The stream URL
  carries `api_key=<token>`, so a 401 on the stream shows up as -13 with no HTTP status. Hypothesis: the server had
  already stopped accepting the token when playback started, so the dialog is the first symptom, not the cause.
- Relaunch: `try_saved_login` (`lib.rs:3097`) calls `validate` (`GET /Users/{id}`). **Any** failure sends the user to
  the login page with "Couldn't sign in to that server…". A definite 401 and a timeout/5xx/no-network look the same.
  The token is kept in memory and in config, and it never retries.
- `fail()` (`lib.rs:1050`): a 401 on *any* request, even a poster fetch, shows "Your session expired" and the login page.
- Android stores the token plain in `config.json` (`platform/android.rs:249`, no sealing).
- `load_config` (`crates/core/src/config.rs:450`): a *read* error returns `Config::default()`, which makes a new
  `device_id` and **saves it over the file** (line 467-470). Only a *parse* error makes `config.bad.json`. This is
  the one path I found that could wipe the token. I haven't shown it happens.
- Android background alerts: `NotifyJob.java` calls `background_check` (`lib.rs:5072`). With no live app it runs
  its own `load_config()` plus a fresh `Ctx`. Not checked: whether anything on that path calls `save_config` with a stale config.

## Recent changes to look at (git log; `c3b159d` = 0.34.0, `bc11bab` = 0.35.0)
- **0.34.0** `write_atomic` (`config.rs:489`) replaced the single `config.json.tmp` with a per-writer unique
  temp file plus rename. This is the new config save path. Also new: offline sync (`offline_sync.rs`), per-profile PINs, seek-bar thumbnails.
- **0.35.0** live server connection that listens for library/user-data changes and reconnects when the connection goes quiet
  (`crates/emby-api/src/remote.rs`); more remote commands; parallel start-up requests on playback; gzip responses; Home refreshes by itself.
- 0.35.1 / 0.35.2: Requests (Seerr) pages and password change only. Unlikely.

## Hypotheses, ranked
1. Server or proxy revokes or rejects the token, and the new 0.35.0 connection and extra reconnects on a foldable
   (fold/unfold, Wi-Fi to mobile data) make it more likely. Confirm from server-side Devices/API keys and the log.
2. `config.json` is reset or overwritten on Android (the `load_config` read-error path, or a stale save from the background job).
   Check for `config.bad.json` in the app data folder, and whether `device_id` changed.
3. Cold-start `validate` failing on a transient network error and showing the login page, with no retry. This makes the
   symptom *look* like a logout. It would not explain playback failing first.

## How to get evidence (works even after the logout)
Debug logging survives sign-out and relaunch. `debug.log` is in the app's `logs/` folder, and the setting is saved in `config.json`.
Export logs is under Settings, which is only reachable once signed in.
1. Settings > turn on debug logging.
2. Reproduce: play the failing title, see the -13 dialog, kill and reopen, get logged out.
3. Sign in, then Settings > Export logs. On Android it saves to Downloads/Foyer with tokens blanked out.
4. Read the status of `GET /Users/<id>` on reopen. 401 means the server rejected the token. A timeout means the network. Also read
   the playback attempt before it.
   Also note the app version and which one it started on.

## Suggested work once cause is known (all safe regardless)
- `try_saved_login`: show the login page only for a definite 401. Retry with backoff for network errors and 5xx.
- `fail()`: don't treat a 401 on a non-essential request as a sign-out. Re-validate first.
- On mpv -13, call `validate` before showing the dialog, and show "session expired" if the token is rejected.
- `load_config`: never overwrite `config.json` when the read fails. Keep a copy such as `config.bad.json`, like the parse-error case.

## Repo rules that apply (AGENTS.md)
- Every change must work on Windows, Android and Linux, and land on `main`. Android is a first-class target.
- Android changes get a new patch version and a matching `## Foyer X.Y.Z` section in `CHANGELOG.md`.
- Before pushing: `cargo check --workspace --all-targets --locked` and `cargo test --workspace --locked`.
- Don't add `REQUEST_INSTALL_PACKAGES` or any installer code (Play Protect). Run `graphify update .` after code changes.
- The `graphify` CLI was not installed in the cloud container, so I used plain grep and read instead.
