## graphify

This project has a knowledge graph at graphify-out/ with god nodes, community structure, and cross-file relationships.

When the user types `/graphify`, use the installed graphify skill or instructions before doing anything else.

Rules:
- When graphify-out/graph.json exists, run `graphify query "<question>"` before your first grep, search or source-file read for a codebase question, and put this rule in every subagent prompt that explores code. Read raw files only for lines the graph or an earlier read already located. Use `graphify path "<A>" "<B>"` for relationships and `graphify explain "<concept>"` for focused concepts. These return a scoped subgraph, usually much smaller than GRAPH_REPORT.md or raw grep output.
- Dirty graphify-out/ files are expected after hooks or incremental updates; dirty graph files are not a reason to skip graphify. Only skip graphify if the task is about stale or incorrect graph output, or the user explicitly says not to use it.
- If graphify-out/wiki/index.md exists, use it for broad navigation instead of raw source browsing.
- Read graphify-out/GRAPH_REPORT.md only for broad architecture review or when query/path/explain do not surface enough context.
- After modifying code, run `graphify update .` to keep the graph current (AST-only, no API cost).
- A committed graphify-out/graph.json is rewritten whole on every build, so a large diff to it in a pull request is expected. Do not flag it as churn or suggest skipping the graph rebuild or its hooks.
- When you commit and push, include the graphify-out/ files (cache, hook session files, graph updates) and AGENTS.md / CLAUDE.md changes too, so they never linger as uncommitted changes.

## Accessibility

**Accessibility is a standing requirement, not a feature.** Every new or changed screen must: keep text and controls at WCAG AA contrast (4.5:1 text, 3:1 borders and icons); show a visible focus ring for D-pad and keyboard on every focusable control; keep touch targets at least 44 px; honour the system reduced-motion setting (no auto-advancing or sliding animation when it is on); respect the system text size; and give icon-only buttons an accessible label. Check this in the preview renders before release, and list accessibility changes in `CHANGELOG.md`.

## Platforms

Foyer ships from this one codebase for **Windows** (`Foyer.exe` and the `Foyer.msi` installer), **Android**: phones, tablets and TV (`Foyer.apk`, both ARM kinds) plus Chromebooks and emulators (`Foyer-x86.apk`), and **Linux** (`.deb` and `.rpm` for x86_64 and 64-bit ARM). Every release publishes all of them. **None is a side project: each is a first-class target of `main`.**

### Every feature works on every platform, and lands on `main`

- **Every feature and fix must work on Windows, Android and Linux, in the same change.** Do not add something for one platform and leave the others for later. If it genuinely cannot work on a platform (for example a tray icon), give that platform a sensible equivalent or a quiet no-op, hide any setting that would do nothing there (`Device.desktop` / `Device.windows` / `Device.linux` in the UI), and say so in `CHANGELOG.md`. A platform added later joins this rule.
- Release notes say what changes on each platform, including any a feature does not reach.
- **Work goes to `main`, and `main` is the only long-lived branch.** There are no standing `android` or `beta` branches (they were deleted once everything was merged). For a short-lived scratch branch (for example to hand someone a test build), merge it into `main` (fast-forward when possible) and delete it as soon as it is done, so `main` always contains everything. Always release from `main`. Do not keep platform code that exists only on a branch.
- Releases come from `main` and publish every artifact together; if any platform's build fails, nothing is published.

## Linux

- `.github/workflows/linux.yml` runs on every push and pull request: it builds both architectures, installs each package on clean Ubuntu, Debian and Fedora systems, starts it, and plays a clip through the app's video path (`crates/app/examples/videotest.rs`). If it fails, fix that before anything else.
- OS-specific code lives in `crates/app/src/platform/` (`desktop.rs` is Linux).
- libmpv is the system's own (`libmpv.so.2` or `.so.1`), so don't rely on mpv options newer than 0.34.
- An installed package updates itself: signed download, then `pkexec apt-get`/`dnf` (browser only as a fallback). Keep the asset names (`Foyer.deb`, `Foyer-arm64.deb`, `Foyer.rpm`, `Foyer-arm64.rpm`): installed copies look for them.
- Package contents and dependencies are in `crates/app/Cargo.toml`; check layouts with the preview's `linux` kind. The .rpm depends on library names (`libmpv.so.2()(64bit)` and so on), not Fedora package names. openSUSE is not a target.
- Sign-in tokens are kept in the Secret Service keyring (`keyring` in `platform/desktop.rs`); `FOYER_TEST_KEYRING=1 cargo test keyring` checks it against a real desktop keyring.

## Android

### Rules for keeping it compatible

- Anything specific to an operating system (file locations, registry, winit window calls, tray icon, toasts, installers, `.dll` loading, `std::process::Command` launching desktop tools) goes in `crates/app/src/platform/` (Windows, desktop and Android backends), never inline in `lib.rs`. Windows-only crates stay under `[target.'cfg(windows)'.dependencies]`. Logic that does not touch the UI or the OS belongs in `crates/core`.
- New UI must work with touch and with a TV remote's D-pad (focusable, large enough), not only with a mouse and hover. Lay pages out so they also fit a phone held upright (about 360 px wide): use `root.narrow`, `Device.touch` / `Device.tv` / `Device.desktop`, and avoid fixed widths that can push a page wider than the screen. Slint cannot size a row from wrapped text inside a layout; see `SettingRow` and the detail-page hero for the pattern that works.
- Check layouts without a device using the headless preview: `cargo run -p foyer --example preview -- <page> <width_px> <height_px> <scale> <touch|tv|desktop> out.png` (for example a phone is `900 2000 2.5 touch`). Look at both a phone-sized and a desktop-sized render of anything you change.
- Before pushing, run `cargo check --workspace --all-targets --locked` and `cargo test --workspace --locked` (Linux). The Android workflow runs on every push and pull request and builds the APK; if it fails, fix that before anything else.
- Every Android build you hand to someone to install gets a new patch version (and a matching `## Foyer X.Y.Z` section in `CHANGELOG.md`): some phones refuse to install an update with the same version number as the installed app.
- `vendor/i-slint-core` is Slint with a one-function change to drag handling (see `vendor/i-slint-core/FOYER_PATCH.md`). Do not edit it casually; when updating Slint, re-apply the patch or check whether upstream has fixed it.
- Disk in cloud sessions is limited: build with `CARGO_INCREMENTAL=0` and delete `target/debug/incremental` if the disk fills.

- The Android media-session helper (`crates/app/android/java`) is compiled to `crates/app/android/mediacb.dex` by `.github/scripts/build-mediacb.sh` (needs a JDK and the Android SDK); the Android build embeds it. The APK is built with a patched cargo-apk (`.github/scripts/patch-cargo-apk.py`) so the manifest can declare picture-in-picture and `allowBackup=false`.
- Keep the asset name `Foyer.apk`: installed copies only look for that name when checking for updates (the x86 build looks for `Foyer-x86.apk`).
- Android alerts while closed come from `NotifyJob.java` (a JobScheduler service declared through the patched cargo-apk) calling into Rust (`background_check` in `lib.rs`). It adds no permission; do not add `RECEIVE_BOOT_COMPLETED` or similar without saying so (Play Protect).
- Controller sticks and the mouse wheel on Android need the patched `vendor/i-slint-backend-android-activity` (see its `FOYER_PATCH.md`).
- The installer is `installer/Foyer.wxs` (WiX 5, per-user so self-update works); CI installs and uninstalls it with `.github/scripts/test-msi.ps1`.
- The Windows video engine is pinned (tag, file name and SHA-256 in `crates/app/src/engine.rs`). To move to a newer one, change those and attach the same archive to a new `engine-YYYYMMDD` **pre-release** here (never a normal release: the app updater reads the latest one).

### Google Play Protect: no install permission, updates download in the browser

Foyer must not declare `android.permission.REQUEST_INSTALL_PACKAGES`, and must not install packages itself (no PackageInstaller session, no view intent on a downloaded APK). Every build that had the permission was flagged "Harmful app blocked" by Play Protect's cloud scan (`JIT scan response: POTENTIALLY_UNWANTED`, threat type `generic_malware`) by 20 Nov 2026, including builds that had scanned clean the day before. Builds without it were safe every time.

Updating: Settings > About checks the latest release (on start too, with an "update available" notification, if switched on). On Android, *Download update* opens the release's APK link in the browser (`Updater.java`); the user opens the downloaded file and Android's own installer takes over. Android refuses anything not signed with Foyer's key. Windows still downloads, verifies the signed checksum and replaces `Foyer.exe` itself. Do not bring back a download or install path inside the Android app (DownloadManager was tried in 0.29.9 to 0.29.13 and worked poorly).

Rules that keep Play Protect quiet:

- Do not add `REQUEST_INSTALL_PACKAGES`, and do not add code that installs APKs (the Android workflow's first step fails the build if the permission or `PackageInstaller` appears in `crates/` or `.github/scripts/`). Be careful with any new permission or large native/library change, and say so in `CHANGELOG.md`.
- No runtime code loading (no `DexClassLoader`): helpers go in the APK's own `classes.dex`.
- Test an Android build before releasing it: install the APK from Files on a phone and read the verdict from logcat (`adb logcat | grep "JIT scan response"`; `overallScanResult` 15 or a SAFE response means safe). The dialog alone can mislead.

#### What was tested (Play Protect, 19-20 Nov 2026)

| Build | What it had | Result |
| --- | --- | --- |
| 0.28.16 | install permission, view-intent update, runtime-loaded dex | Flagged |
| 0.28.17 / 0.28.18 (scratch) | install permission removed (multicast kept in 0.28.18) | Safe |
| 0.28.19, 0.29.0 | install permission, PackageInstaller session | Not flagged on 19 Nov; **flagged on 20 Nov** when re-scanned |
| 0.29.4, 0.29.6, 0.29.8 | same | Flagged |
| 0.29.9 scratch (target SDK 36) | same, plus target SDK 36 | Flagged: the target SDK does not matter |
| 0.29.7 | no install permission, update opens the browser | Safe (stored "known safe" verdict hours later) |
| Firsthand (separate app, Kotlin) | same permission and a PackageInstaller session | Safe until 27 Nov, then **flagged** on every build, see below |

What this shows: with the install permission Foyer scores as malware, and the verdict for the same file drifted from clean to flagged over a day, so appealing one build does not help. Without it every build was safe. Comparing the native code of 0.29.0 and 0.29.6 found only ordinary UI strings. Appeals (https://support.google.com/googleplay/android-developer/contact/protectappeals) work per file hash and get no reply.

#### Firsthand, 27 Nov 2026: it is the permission, not the code, the key or the package

Firsthand (same author, Kotlin, no automatic update check at all) was blocked from 0.1.195 on. Its flagged builds differed from the last clean one (0.1.193) only by a few local strings, and removing the two things that looked suspicious (a Googlebot user-agent, an `archive.ph` fetch) changed nothing. Then:

| Build | What it had | Result |
| --- | --- | --- |
| 0.1.201 | the exact 0.1.193 source, rebuilt | Flagged |
| 0.1.203 | new signing key and a new package name | Flagged |
| 0.1.206 | new key, new package, only `REQUEST_INSTALL_PACKAGES` removed | **Safe** |
| 0.1.208 | the real key and package, no permission and no installer | Safe |

So the verdict follows the install permission (with a self-updater) and nothing else we could change: not the code, the signing key, the package name, the startup update check, or the native-code shape. The cause of the stricter scoring is on Google's side, and the same app can scan clean one day and flagged a week later. Apps like Aurora and F-Droid keep the permission, probably because Google trusts them by reputation.
