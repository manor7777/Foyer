# Plan: Twitch and YouTube in Foyer

Status: planning only, nothing built yet. Branch: `beta`.

## Scope

- Only the channels you subscribe to or follow. No browsing or recommendations.
- A nav button each for Twitch and YouTube, opening a Foyer-style page with rows you can reorder and hide.
  - Twitch: Live now, Recent VODs, Continue watching, Offline channels.
  - YouTube: New videos, Live now, Continue watching, pinned channels (Shorts hidden).
- Playback in Foyer's own player. Twitch chat on screen.
- Alerts for Twitch going live and for YouTube uploads and live streams, per channel, on Manage alerts.
  Android checks at most every 15 minutes.
- Sign-in by entering a code in a web browser, without registering developer apps (to be proven).

## Two builds, one codebase

| | GitHub build (Windows, Linux, Android) | Play build (Android) |
|---|---|---|
| Twitch and YouTube | Full | Not compiled in |
| Updates | Self-update as now | Google Play only |
| Package id | `app.foyer.player` (unchanged) | `app.foyer.player.play` (proposed, installs beside it) |
| Format | APK | AAB |

### How the split works

- Twitch and YouTube live in their own crate, behind a Cargo feature (`streaming`) that the GitHub
  workflows turn on. It is off by default, so a build that forgets the flag leaves them out.
- Their screens are in a separate `.slint` file. `build.rs` swaps in an empty stub when the feature is off,
  so no buttons, settings, alerts or text are left behind.
- A `play` feature removes the update check and download.
- CI builds both variants on every push, and fails if the Play bundle contains Twitch or YouTube endpoints.

### Play build work

- AAB packaging: `cargo-apk` only makes APKs, so this needs a Gradle or `bundletool` step.
- Set the target SDK (now 34) to whatever Play requires at upload time, and check native libraries for 16 KB
  page support.
- Privacy policy, store listing, TV banner and screenshots.
- Personal developer accounts need a closed test (12 testers, 14 days) before going public.

### Automated Play upload

- A GitHub Actions job builds the signed AAB and uploads it to the internal testing track.
- Needs a Play Console app, a service account key and an upload key stored as repository secrets.
- The first upload is done by hand in Play Console.
- Version codes must go up with every upload.

## Android 14 minimum

- All Android builds (Play and GitHub, phone, tablet and TV) need Android 14 or later: `min_sdk_version`
  goes from 26 to 34.
- Devices on Android 8 to 13 stay on the last release that supports them. Before raising the minimum, the
  GitHub build's update check must stop offering them an APK they cannot install.
- Release notes and `CHANGELOG.md` must say that support for older Android is ending.

## Order

1. Proof test: sign in and play one video on each, on a home connection.
2. Feature split (empty `streaming` crate, both builds green in CI).
3. Twitch: playback, chat, rows, alerts.
4. YouTube: playback, rows, alerts.
5. TV remote, phone layouts, accessibility, `0.37.0-beta.1`.
6. Play build and upload automation (independent of 3 and 4, can start after 2).

## Open

- Twitch chat: read only, or typing too.
- Followed channels, paid subscriptions, or both.
- `AGENTS.md` needs to record the two exceptions: `beta` as a long-lived branch, and features left out of
  the Play build.
- `release-beta.yml` must also be on `main` to appear in Actions.
