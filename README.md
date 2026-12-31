<div align="center">

<img src="crates/app/assets/app.png" width="112" alt="Foyer logo" />

# Foyer

**A fast, native media client for your Emby server. Glassy WinUI-style interface, mpv playback, no web view.**

[![Release](https://img.shields.io/github/v/release/manor7777/Foyer?style=flat-square&color=2bb3ff)](https://github.com/manor7777/Foyer/releases/latest)
[![Platform](https://img.shields.io/badge/platform-Windows%20%7C%20Android%20%7C%20Android%20TV%20%7C%20Linux-0a84ff?style=flat-square)](#install)
[![Built with Rust](https://img.shields.io/badge/built%20with-Rust-b7410e?style=flat-square)](https://www.rust-lang.org/)
[![UI: Slint](https://img.shields.io/badge/UI-Slint-35a7ff?style=flat-square)](https://slint.dev/)
[![License: MIT](https://img.shields.io/badge/license-MIT-green?style=flat-square)](LICENSE)

</div>

Foyer is a from-scratch replacement for the old Windows desktop theatre apps: one small `.exe`, a modern Fluent look with Mica/Acrylic glass, and playback by [mpv](https://mpv.io/) that handles just about any file you throw at it. It talks to your Emby server's REST API directly (Jellyfin and Plex servers work too). There is no embedded browser and no hosted web page involved.

> Foyer is an independent, unofficial client. It is not made by, or affiliated with, Emby or Emby LLC. "Emby" is a trademark of its owner.

## Highlights

- **Playback that just works.** libmpv with hardware decoding, a big read-ahead cache, direct play by default, and optional transcoding presets (Auto, 20 Mbps … 720p). Audio/subtitle menus, subtitle search through your Emby server, audio-delay nudge, always-on-top.
- **Skip intro, play next.** A *Skip intro* button appears when your Emby server has marked an intro (press **Space**), with an optional auto-skip. Near the end of an episode: *Keep watching* or *Play next* (**Space** = next).
- **Looks like it belongs on Windows 11.** Fluent controls, Mica / Acrylic / solid backdrops, a floating glass sidebar that collapses smoothly, and an accent colour that follows Windows or your own pick.
- **Home that you control.** Continue Watching, Next Up (the episode *after* the one you're on), My Media, Latest, and your requests. Hide any row, reorder them.
- **Live TV guide and recording.** A time-grid guide with now-playing highlights; with the server's permission, record programmes and series and manage recordings.
- **Couch friendly.** A layout made for the remote on TVs (and on a computer with **Settings > Appearance > TV mode**), TV remotes, game controllers, HDMI-CEC on Windows (Pulse-Eight adapter) and optional refresh-rate matching.
- **Requests built in.** Native [Overseerr / Jellyseerr](https://docs.overseerr.dev/) screens: discover, search, request (with season picking), request status at a glance, issues, an admin view with user limits and permissions. No API key, just sign in. Hidden until you switch it on.
- **Notifications.** New episodes the moment the *first one or two* are available (Seerr only tells you about whole seasons), new issues, replies, and system notifications, also while Foyer is closed (Android) or in the tray (Windows).
- **Remote control.** Shows up in your Emby server's dashboard as a controllable player: pause, stop, send messages.
- **Self-updating, safely.** Updates are checked on start and installed automatically (Foyer then restarts itself once nothing is playing or downloading, back to the tray if it was hidden there). Every release is signed (ECDSA P-256); an unsigned or tampered download is refused.
- **Private by design.** Debug logging is off by default and never records passwords, tokens or cookies. On Windows the saved sign-in is encrypted for your account.

## Install

### Windows

1. From the [latest release](https://github.com/manor7777/Foyer/releases/latest), download **`Foyer.msi`** (installs for your account, no administrator prompt) or the portable **`Foyer.exe`**.
2. Run the installer, or put the exe anywhere you can write to (not Program Files) and run it.
3. First launch downloads the mpv video engine once (about 30 MB): a fixed LGPL build from [zhongfly/mpv-winbuild](https://github.com/zhongfly/mpv-winbuild), checked against a SHA-256 built into Foyer. If you'd rather bring your own, drop `libmpv-2.dll` (or `mpv-1.dll`) next to `Foyer.exe`.
4. Sign in to your Emby, Jellyfin or Plex server, or with Emby Connect. **Find servers** discovers one on your network.

Requires Windows 10 or 11 and a working GPU driver.

### Android phone, tablet and Android TV

1. Download **`Foyer.apk`** (Chromebooks and x86 emulators: **`Foyer-x86.apk`**) from the [latest release](https://github.com/manor7777/Foyer/releases/latest) on the device (or sideload it to a TV with a tool such as Downloader or `adb install`).
2. Allow your browser or file manager to install apps when Android asks.
3. `Foyer.apk` covers phones, tablets, and Android TV / Google TV / Chromecast with Google TV (64- and 32-bit ARM). The video engine is bundled, with hardware decoding through MediaCodec. On a TV, use the remote's arrows to move, **Select** to activate and **Back** to go back.
4. Updates: *Settings → About → Check for updates*, then *Download update*, opens the new APK in your browser; open the downloaded file to install it. Updates only install over a copy signed with the same key, so use the APK from this project's releases.

Android support is new and has had limited testing on real devices. Please report problems with the device model and Android version.

### Linux

1. From the [latest release](https://github.com/manor7777/Foyer/releases/latest), download **`Foyer.deb`** (Ubuntu 22.04 or newer, Debian 12 or newer, Linux Mint and the like) or **`Foyer.rpm`** (Fedora). On 64-bit ARM, such as a Raspberry Pi 4 or 5, take **`Foyer-arm64.deb`** or **`Foyer-arm64.rpm`**.
2. Install it from the folder you downloaded it to: `sudo apt install ./Foyer.deb` or `sudo dnf install ./Foyer.rpm`. The mpv library comes in with it.
3. Updates: Foyer checks on start and installs the new package itself; your desktop asks for your password. Turn that off, or update by hand, under *Settings → About*.

Linux support is new and has had limited testing. There is no tray icon, start at sign-in, window backdrop, refresh-rate matching, game controller or HDMI-CEC support there. Your own mpv options go in `~/.local/share/Foyer/mpv.conf`.

## Keys

| Key | Action |
|---|---|
| **Space** | Pause, or press the on-screen *Skip intro* / *Play next* when it shows |
| **←** / **→** | Back 10 s / forward 30 s |
| **↑** / **↓** | Volume |
| **M** | Mute |
| **A** / **J** | Cycle audio / subtitles |
| **F11**, double-click | Full screen |
| **Esc**, **Backspace** | Back / stop |

## Settings worth knowing

- **Playback → Decoding method.** *Automatic* picks a method that draws cleanly on your graphics hardware. If a particular GPU gives a noisy picture, try another entry in the list.
- **Playback → Skip intros automatically.** Uses the intro markers your Emby server already has.
- **Advanced → Advanced logging.** Off by default. Also shows how the remote control connection to your server is doing. Writes `%APPDATA%\Foyer\logs` (Linux: `~/.local/share/Foyer/logs`); tokens and passwords are redacted.
- **About → Updates.** Check now, or turn automatic checks and installs off.

## Build from source

```powershell
git clone https://github.com/manor7777/Foyer.git
cd Foyer
cargo build --release -p foyer
```

You need a recent stable Rust toolchain. The binary is `target/release/foyer.exe` on Windows and `target/release/foyer` on Linux, where building needs `libfontconfig1-dev` and `libxkbcommon-dev` and running needs libmpv. The workspace has four crates:

| Crate | What it is |
|---|---|
| `crates/app` | The application and the [Slint](https://slint.dev/) UI |
| `crates/emby-api` | Typed client for the Emby server's REST API and remote-control websocket |
| `crates/seerr-api` | Typed client for Overseerr / Jellyseerr |
| `crates/player` | libmpv integration (render API into the window's OpenGL surface) |

## Releasing (maintainers)

Releases are cut by hand: bump `version` in `Cargo.toml`, add a `## Foyer X.Y.Z` section to `CHANGELOG.md`, push, then run **Actions → Release → Run workflow**. One run builds `Foyer.exe` and `Foyer.msi` (Windows), `Foyer.apk` (Android and Android TV), `Foyer-x86.apk` and the Linux `.deb` and `.rpm` packages; if any build or install test fails, nothing is published. It tests, signs each checksum with the repository secret `UPDATE_SIGNING_KEY` (an ECDSA P-256 private key in PEM form) and publishes them, with `.sha256` / `.sha256.sig` files for the exe, both APKs and the Linux packages. The matching public key is built into the app.

The APK is signed with an Android keystore kept in the repository secrets `ANDROID_KEYSTORE_BASE64` (the `.jks` file, base64-encoded) and `ANDROID_KEYSTORE_PASSWORD`. **Back that keystore up**: Android refuses to update an app signed with a different key.

The Android video engine (an LGPL build of libmpv and FFmpeg for arm64, 32-bit ARM and x86_64) comes from the **libmpv for Android** workflow, which runs on its own and keeps the result as a build artifact. Re-run it to pick up newer engine versions; `SOURCES.txt` inside its output lists the exact source revisions.

## Licence

[MIT](LICENSE). Playback is by [mpv](https://mpv.io/) (LGPL build). On Windows it is downloaded at runtime: an unmodified build by [zhongfly/mpv-winbuild](https://github.com/zhongfly/mpv-winbuild), with a copy attached to this repository's `engine-20261112` pre-release (mpv source: [commit `bcde6b93cc`](https://github.com/mpv-player/mpv/commit/bcde6b93cc)). The Linux packages use the distribution's own libmpv. The Android APK bundles LGPL builds of libmpv and FFmpeg as separate shared libraries; the exact source revisions are listed in `SOURCES.txt` in the *libmpv for Android* workflow output, and the build recipe is `.github/workflows/libmpv-android.yml`.
