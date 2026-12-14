//! Self-update from this project's GitHub releases.
//!
//! Windows replaces `Foyer.exe`; an installed Linux package hands the new `.deb`/`.rpm` to the package manager
//! (the desktop asks for the password); Android opens the APK in the browser.
//!
//! A release carries three files per download, for example `Foyer.exe`, `Foyer.exe.sha256` (its SHA-256 plus a
//! `version=` line) and `Foyer.exe.sha256.sig`, an ECDSA P-256 signature of that checksum file made
//! in CI with a key only the repository's secrets hold. The download is installed only if the
//! signature verifies against the public key built in below and the exe matches the signed hash,
//! so a tampered release (or a hijacked download) can't pass.

use crate::{applog, Ctx};
use p256::ecdsa::{signature::Verifier, Signature, VerifyingKey};
use serde::Deserialize;
use slint::ComponentHandle;
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

const LATEST: &str = "https://api.github.com/repos/manor7777/Foyer/releases/latest";
/// Windows replaces itself and an installed Linux package upgrades itself. Android, and a Linux copy that wasn't
/// installed from a package, download in the browser instead.
fn browser_updates() -> bool {
    !cfg!(windows) && !crate::platform::can_install_package()
}

/// The release file this copy updates from.
fn asset() -> &'static str {
    if cfg!(target_os = "android") {
        if cfg!(target_arch = "x86_64") { "Foyer-x86.apk" } else { "Foyer.apk" }
    } else if cfg!(target_os = "linux") {
        linux_asset(std::path::Path::new("/etc/debian_version").exists(), cfg!(target_arch = "aarch64"))
    } else {
        "Foyer.exe"
    }
}

fn linux_asset(debian: bool, arm: bool) -> &'static str {
    match (debian, arm) {
        (true, false) => "Foyer.deb",
        (true, true) => "Foyer-arm64.deb",
        (false, false) => "Foyer.rpm",
        (false, true) => "Foyer-arm64.rpm",
    }
}

/// Public half of the release signing key (uncompressed P-256 point). The private half is the
/// repository secret `UPDATE_SIGNING_KEY`.
const SIGNING_KEY: [u8; 65] = [
    0x04, 0xac, 0x52, 0x3e, 0xfa, 0x96, 0xc9, 0xc1, 0xcf, 0xc7, 0xd4, 0x8a, 0x5c, 0x45, 0xd4, 0x4a, 0x7e, 0x45, 0xc7, 0x2a, 0x45, 0x0d, 0xc3, 0x3b, 0x1d, 0x4a, 0xc7, 0x56, 0x9b, 0xe1, 0x7f, 0x71,
    0x7f, 0xdd, 0xe1, 0x7e, 0xb2, 0x9e, 0xbe, 0x73, 0xd2, 0xd1, 0xcc, 0x51, 0x9f, 0xd5, 0x77, 0xc3, 0x5b, 0x2d, 0x81, 0xb0, 0x18, 0xef, 0xa2, 0xe3, 0x2c, 0x92, 0x36, 0x71, 0xbe, 0x36, 0x98, 0x7a,
    0x04,
];

#[derive(Clone, Debug)]
pub struct Release {
    pub version: String,
    exe_url: String,
    exe_size: u64,
    sha_url: String,
    sig_url: String,
}

pub enum Checked {
    Latest,
    Newer(Release),
}

#[derive(Deserialize)]
struct Api {
    tag_name: String,
    #[serde(default)]
    assets: Vec<ApiAsset>,
}

#[derive(Deserialize)]
struct ApiAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
}

fn http() -> Result<reqwest::Client, String> {
    reqwest::Client::builder().user_agent(concat!("Foyer/", env!("CARGO_PKG_VERSION"))).timeout(Duration::from_secs(60)).build().map_err(|e| e.to_string())
}

pub fn current_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// `1.2.3` / `v1.2.3` as numbers; anything unparseable counts as 0.
fn version_parts(v: &str) -> [u64; 3] {
    let mut out = [0u64; 3];
    for (i, part) in v.trim_start_matches('v').split('.').take(3).enumerate() {
        out[i] = part.split(|c: char| !c.is_ascii_digit()).next().and_then(|p| p.parse().ok()).unwrap_or(0);
    }
    out
}

fn is_newer(candidate: &str, running: &str) -> bool {
    version_parts(candidate) > version_parts(running)
}

/// A beta build (version like `0.36.0-beta.1`) installs beside the released Foyer under its own package name,
/// so it must never offer the released APK as an "update".
pub fn is_beta() -> bool {
    current_version().contains('-')
}

pub async fn check() -> Result<Checked, String> {
    if is_beta() {
        return Ok(Checked::Latest);
    }
    let http = http()?;
    let resp = http.get(LATEST).header("Accept", "application/vnd.github+json").send().await.map_err(|e| e.without_url().to_string())?;
    if resp.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(Checked::Latest); // no release published yet
    }
    let api: Api = resp.error_for_status().map_err(|e| e.without_url().to_string())?.json().await.map_err(|e| e.without_url().to_string())?;
    if !is_newer(&api.tag_name, current_version()) {
        return Ok(Checked::Latest);
    }
    let asset = asset();
    let find = |suffix: &str| api.assets.iter().find(|a| a.name == format!("{asset}{suffix}"));
    let (Some(exe), Some(sha), Some(sig)) = (find(""), find(".sha256"), find(".sha256.sig")) else {
        // Still being uploaded, or an incomplete release: nothing to offer yet.
        return Ok(Checked::Latest);
    };
    Ok(Checked::Newer(Release {
        version: api.tag_name.trim_start_matches('v').to_string(),
        exe_url: exe.browser_download_url.clone(),
        exe_size: exe.size,
        sha_url: sha.browser_download_url.clone(),
        sig_url: sig.browser_download_url.clone(),
    }))
}

fn bad_signature() -> String {
    "The release's signature is not valid. Nothing was installed.".to_string()
}

/// `signed` must carry a valid ECDSA P-256 (SHA-256) signature, DER encoded as `openssl dgst -sign` writes it.
fn check_signature(key: &[u8], signed: &[u8], sig: &[u8]) -> Result<(), String> {
    let key = VerifyingKey::from_sec1_bytes(key).map_err(|_| bad_signature())?;
    let sig = Signature::from_der(sig).map_err(|_| bad_signature())?;
    key.verify(signed, &sig).map_err(|_| bad_signature())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// (hash, version) from the signed checksum file.
fn parse_checksum(text: &str) -> Result<(String, String), String> {
    let hash = text.split_whitespace().next().unwrap_or("").to_ascii_lowercase();
    if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("The published checksum file is not a SHA-256 hash.".into());
    }
    let version = text.lines().find_map(|l| l.trim().strip_prefix("version=")).unwrap_or("").to_string();
    Ok((hash, version))
}

async fn fetch(http: &reqwest::Client, url: &str) -> Result<Vec<u8>, String> {
    let r = http.get(url).send().await.and_then(|r| r.error_for_status()).map_err(|e| e.without_url().to_string())?;
    r.bytes().await.map(|b| b.to_vec()).map_err(|e| e.without_url().to_string())
}

/// Whether `data` is the kind of file this copy installs.
fn right_kind(asset: &str, data: &[u8]) -> bool {
    let magic: &[u8] = match asset.rsplit('.').next() {
        Some("exe") => b"MZ",
        Some("deb") => b"!<arch>\n",
        Some("rpm") => &[0xed, 0xab, 0xee, 0xdb],
        _ => b"PK",
    };
    data.starts_with(magic)
}

/// Downloads, verifies and installs the new version, which the next start picks up.
pub async fn install(rel: &Release, progress: impl Fn(u32)) -> Result<(), String> {
    let http = http()?;
    let sha = fetch(&http, &rel.sha_url).await?;
    let sig = fetch(&http, &rel.sig_url).await?;
    check_signature(&SIGNING_KEY, &sha, &sig)?;
    let (wanted, signed_version) = parse_checksum(&String::from_utf8_lossy(&sha))?;
    if signed_version != rel.version {
        return Err("The release's signed version does not match its name. Nothing was installed.".into());
    }

    let mut resp = http.get(&rel.exe_url).timeout(Duration::from_secs(900)).send().await.and_then(|r| r.error_for_status()).map_err(|e| e.without_url().to_string())?;
    let total = resp.content_length().unwrap_or(rel.exe_size);
    let mut data = Vec::with_capacity(total as usize);
    let mut last = 101;
    while let Some(chunk) = resp.chunk().await.map_err(|e| e.without_url().to_string())? {
        data.extend_from_slice(&chunk);
        if total > 0 {
            let pct = (data.len() as u64 * 100 / total).min(100) as u32;
            if pct != last {
                last = pct;
                progress(pct);
            }
        }
    }
    if !right_kind(asset(), &data) {
        return Err("The download is not a Foyer package for this system. Nothing was installed.".into());
    }
    if hex(&Sha256::digest(&data)) != wanted {
        return Err("The download doesn't match its signed checksum. Nothing was installed.".into());
    }
    apply(data).await
}

/// The running exe is renamed to `.old` (Windows allows that, not deleting) and the new one takes its name.
#[cfg(windows)]
async fn apply(data: Vec<u8>) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let new = exe.with_extension("exe.new");
    let old = exe.with_extension("exe.old");
    let _ = std::fs::remove_file(&new);
    std::fs::write(&new, &data).map_err(|e| format!("Couldn't save the update ({e})."))?;

    if old.exists() && std::fs::remove_file(&old).is_err() {
        let aside = exe.with_extension(format!("exe.old{}", chrono::Utc::now().timestamp()));
        std::fs::rename(&old, &aside).map_err(|e| format!("Couldn't move the previous update aside ({e})."))?;
    }
    std::fs::rename(&exe, &old).map_err(|e| format!("Couldn't replace the running program ({e}). If Foyer is in a protected folder, move it somewhere you can write to."))?;
    if let Err(e) = std::fs::rename(&new, &exe) {
        let _ = std::fs::rename(&old, &exe);
        let _ = std::fs::remove_file(&new);
        return Err(format!("Couldn't put the new version in place ({e})."));
    }
    Ok(())
}

/// Saves the package and has the system's package manager install it.
#[cfg(not(windows))]
async fn apply(data: Vec<u8>) -> Result<(), String> {
    let dir = crate::platform::data_base().join("Foyer").join("update");
    std::fs::create_dir_all(&dir).map_err(|e| format!("Couldn't save the update ({e})."))?;
    let file = dir.join(asset());
    std::fs::write(&file, &data).map_err(|e| format!("Couldn't save the update ({e})."))?;
    let package = file.clone();
    let result = tokio::task::spawn_blocking(move || crate::platform::install_package(&package)).await.map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&file);
    result
}

/// Android, and Linux without a package install: opens the release package's link in the browser. Nothing is downloaded or installed by Foyer
/// itself there. On Android it has no install permission (which Google Play Protect blocks) and the installer refuses
/// anything not signed with Foyer's key; on Linux installing a package needs the system's tools.
#[cfg(not(windows))]
fn open_download(url: &str) -> Result<(), String> {
    crate::platform::update_open(url)
}
#[cfg(windows)]
fn open_download(_url: &str) -> Result<(), String> {
    Err("Updates download inside the app on this platform.".into())
}

/// What to tell someone whose browser is fetching the new package.
fn downloading_message(version: &str) -> String {
    let asset = asset();
    if cfg!(target_os = "android") {
        format!("Version {version} is downloading in your browser. When it finishes, open the file and tap Install.")
    } else {
        format!("Version {version} is downloading in your browser. Open the file to install it, or run: {}", crate::platform::manual_install_hint(asset))
    }
}

/// Removes files an earlier update left behind.
pub fn cleanup() {
    if !cfg!(windows) {
        return;
    }
    let Ok(exe) = std::env::current_exe() else { return };
    let _ = std::fs::remove_file(exe.with_extension("exe.new"));
    let (Some(dir), Some(name)) = (exe.parent(), exe.file_stem().and_then(|s| s.to_str())) else { return };
    let prefix = format!("{name}.exe.old");
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if e.file_name().to_string_lossy().starts_with(&prefix) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

fn exe_path() -> Option<PathBuf> {
    // After a package upgrade Linux reports the running file as deleted; the new one is at the installed path.
    if cfg!(target_os = "linux") {
        return Some(PathBuf::from("/usr/bin/foyer"));
    }
    std::env::current_exe().ok()
}

/// What the last check found, for the Install button.
static FOUND: Mutex<Option<Release>> = Mutex::new(None);

impl Ctx {
    fn update_ui(&self, f: impl FnOnce(&crate::AppWindow) + Send + 'static) {
        let weak = self.ui.clone();
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(ui) = weak.upgrade() {
                f(&ui);
            }
        });
    }

    /// Looks for a newer release a few seconds after start (when switched on), and installs it
    /// right away when automatic installation is on and nothing is playing.
    pub fn update_startup(&self) {
        cleanup();
        let in_app = !browser_updates();
        self.update_ui(move |ui| ui.set_update_in_app(in_app));
        let (check, install) = {
            let s = self.st.lock().unwrap();
            // Copies that update through the browser never install by themselves. A copy that was just started
            // by an update restart doesn't install again either, so a swap that failed can't turn into a restart loop.
            (s.cfg.update_check, s.cfg.update_install && in_app && !std::env::args().any(|a| a == "--restarted"))
        };
        if !check {
            return;
        }
        let ctx = self.clone();
        self.rt.spawn(async move {
            tokio::time::sleep(Duration::from_secs(6)).await;
            ctx.update_check_inner(false, install).await;
        });
    }

    pub fn update_check(&self) {
        let ctx = self.clone();
        self.rt.spawn(async move { ctx.update_check_inner(true, false).await });
    }

    async fn update_check_inner(&self, manual: bool, auto_install: bool) {
        self.update_ui(|ui| {
            ui.set_update_checking(true);
            ui.set_update_status("Checking for updates…".into());
        });
        match check().await {
            Ok(Checked::Latest) => {
                *FOUND.lock().unwrap() = None;
                self.update_ui(|ui| {
                    ui.set_update_checking(false);
                    ui.set_update_available(false);
                    ui.set_update_status(format!("You're up to date (version {}).", current_version()).into());
                });
            }
            Ok(Checked::Newer(rel)) => {
                applog(&format!("update available: {}", rel.version));
                let v = rel.version.clone();
                *FOUND.lock().unwrap() = Some(rel);
                let playing = self.st.lock().unwrap().playing;
                let v2 = v.clone();
                self.update_ui(move |ui| {
                    ui.set_update_checking(false);
                    ui.set_update_available(true);
                    ui.set_update_status(format!("Version {v2} is available.").into());
                });
                if auto_install && !playing {
                    self.update_install_inner(true).await;
                } else if !manual {
                    self.notify_user("Update available".into(), if browser_updates() { format!("Foyer {v} is ready to download (Settings → About).") } else { format!("Foyer {v} is ready to install (Settings → About).") }, Some("settings".into()));
                }
            }
            Err(e) => {
                applog(&format!("update check failed: {e}"));
                self.update_ui(move |ui| {
                    ui.set_update_checking(false);
                    ui.set_update_status(format!("Couldn't check for updates: {e}").into());
                });
            }
        }
    }

    pub fn update_install(&self) {
        let ctx = self.clone();
        self.rt.spawn(async move { ctx.update_install_inner(false).await });
    }

    /// `auto`: installed by the automatic setting rather than the button, so Foyer also restarts itself once idle.
    async fn update_install_inner(&self, auto: bool) {
        let Some(rel) = FOUND.lock().unwrap().clone() else { return };
        if browser_updates() {
            let (v, url) = (rel.version.clone(), rel.exe_url.clone());
            let result = open_download(&url);
            applog(&format!("update download opened: {v} ({})", if result.is_ok() { "ok" } else { "failed" }));
            self.update_ui(move |ui| {
                ui.set_update_installing(false);
                ui.set_update_status(match result {
                    Ok(()) => downloading_message(&v),
                    Err(e) => format!("{e} Download it from {url}"),
                }.into());
            });
            return;
        }
        self.update_ui(|ui| {
            ui.set_update_installing(true);
            ui.set_update_status("Downloading the update…".into());
        });
        let ctx = self.clone();
        let result = install(&rel, |pct| {
            let msg = if pct == 100 && cfg!(target_os = "linux") { "Installing… enter your password if asked.".to_string() } else { format!("Downloading the update… {pct}%") };
            ctx.update_ui(move |ui| ui.set_update_status(msg.into()));
        })
        .await;
        match result {
            Ok(()) => {
                applog(&format!("update installed: {}", rel.version));
                *FOUND.lock().unwrap() = None;
                let v = rel.version.clone();
                self.update_ui(move |ui| {
                    ui.set_update_installing(false);
                    ui.set_update_available(false);
                    ui.set_update_ready(true);
                    let msg = if auto { format!("Version {v} is installed. Foyer restarts by itself once nothing is playing or downloading.") } else { format!("Version {v} is installed. Restart Foyer to finish.") };
                    ui.set_update_status(msg.into());
                });
                if auto {
                    applog("update: restarting once idle");
                    self.restart_when_idle();
                } else {
                    self.notify_user("Foyer updated".into(), format!("Version {} is installed. Restart Foyer to use it.", rel.version), None);
                }
            }
            Err(e) => {
                applog(&format!("update failed: {e}"));
                if auto {
                    self.notify_user("Update not installed".into(), format!("Foyer {} can be installed from Settings → About.", rel.version), Some("settings".into()));
                }
                self.update_ui(move |ui| {
                    ui.set_update_installing(false);
                    ui.set_update_status(format!("Update failed: {e}").into());
                });
            }
        }
    }

    /// Starts the new exe and closes this one. Not while something is playing.
    pub fn update_restart(&self) {
        if self.st.lock().unwrap().playing {
            self.update_ui(|ui| ui.set_update_status("Stop playback first, then restart.".into()));
            return;
        }
        if !relaunch(false) {
            self.update_ui(|ui| ui.set_update_status("Couldn't start the new version. Close Foyer and open it again.".into()));
        }
    }

    /// After an automatic update: restarts into the new version as soon as nothing is playing or downloading. A copy
    /// that was hidden in the tray comes back hidden; one with its window open comes back open.
    fn restart_when_idle(&self) {
        let ctx = self.clone();
        self.rt.spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(20)).await;
                if ctx.st.lock().unwrap().playing || crate::downloads::any_active() {
                    continue;
                }
                let weak = ctx.ui.clone();
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(ui) = weak.upgrade() {
                        let hidden = !ui.window().is_visible() || ui.window().is_minimized();
                        relaunch(hidden);
                    }
                });
                break;
            }
        });
    }
}

/// Starts the new copy (it waits for this one to exit, so there's never two) and closes this one. `hidden`: the new
/// copy stays in the tray instead of opening its window. Returns false if it couldn't be started.
fn relaunch(hidden: bool) -> bool {
    let Some(exe) = exe_path() else { return false };
    let mut cmd = std::process::Command::new(exe);
    cmd.arg("--restarted");
    if hidden {
        cmd.arg("--hidden");
    }
    match cmd.spawn() {
        Ok(_) => {
            applog(&format!("update: restarting (hidden: {hidden})"));
            let _ = slint::quit_event_loop();
            true
        }
        Err(e) => {
            applog(&format!("update: couldn't start the new copy: {e}"));
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use p256::ecdsa::{signature::Signer, SigningKey};

    #[test]
    fn compares_versions() {
        assert!(is_newer("v0.13.0", "0.12.0"));
        assert!(is_newer("1.0.0", "0.99.9"));
        assert!(!is_newer("0.12.0", "0.12.0"));
        assert!(!is_newer("0.11.9", "0.12.0"));
        assert!(is_newer("0.12.10", "0.12.9"));
    }

    /// Installed copies look for these exact names, and the release workflow publishes them.
    #[test]
    fn linux_asset_names() {
        assert_eq!(linux_asset(true, false), "Foyer.deb");
        assert_eq!(linux_asset(true, true), "Foyer-arm64.deb");
        assert_eq!(linux_asset(false, false), "Foyer.rpm");
        assert_eq!(linux_asset(false, true), "Foyer-arm64.rpm");
    }

    #[test]
    fn checks_the_file_kind() {
        assert!(right_kind("Foyer.exe", b"MZ.."));
        assert!(right_kind("Foyer-arm64.deb", b"!<arch>\ndebian-binary"));
        assert!(right_kind("Foyer.rpm", &[0xed, 0xab, 0xee, 0xdb, 3]));
        assert!(!right_kind("Foyer.deb", b"<html>"));
    }

    #[test]
    fn parses_checksum_file() {
        let h = "a".repeat(64);
        let (hash, ver) = parse_checksum(&format!("{h}\nversion=0.13.0\n")).unwrap();
        assert_eq!((hash.as_str(), ver.as_str()), (h.as_str(), "0.13.0"));
        assert!(parse_checksum("nothex\n").is_err());
    }

    #[test]
    fn accepts_only_a_valid_signature() {
        let sk = SigningKey::from_slice(&[7u8; 32]).unwrap();
        let pk = sk.verifying_key().to_encoded_point(false);
        let sig: Signature = sk.sign(b"hash\nversion=1.0.0\n");
        let der = sig.to_der();
        assert!(check_signature(pk.as_bytes(), b"hash\nversion=1.0.0\n", der.as_bytes()).is_ok());
        assert!(check_signature(pk.as_bytes(), b"hash\nversion=9.9.9\n", der.as_bytes()).is_err());
        assert!(check_signature(&SIGNING_KEY, b"hash\nversion=1.0.0\n", der.as_bytes()).is_err());
    }

    #[test]
    fn embedded_key_is_a_valid_point() {
        assert!(VerifyingKey::from_sec1_bytes(&SIGNING_KEY).is_ok());
    }

    /// Checks a real published release against the embedded key, the way the updater does. Skipped unless
    /// FOYER_TEST_RELEASE_DIR points at a folder holding `<name>`, `<name>.sha256` and `<name>.sha256.sig`
    /// downloaded from a GitHub release (for example Foyer.apk from v0.26.0).
    #[test]
    fn real_release_verifies() {
        let Some(dir) = std::env::var_os("FOYER_TEST_RELEASE_DIR") else { return };
        let dir = std::path::PathBuf::from(dir);
        let name = std::env::var("FOYER_TEST_RELEASE_FILE").unwrap_or_else(|_| "Foyer.apk".into());
        let sha = std::fs::read(dir.join(format!("{name}.sha256"))).unwrap();
        let sig = std::fs::read(dir.join(format!("{name}.sha256.sig"))).unwrap();
        check_signature(&SIGNING_KEY, &sha, &sig).expect("the published signature must verify against the embedded key");
        let (wanted, version) = parse_checksum(&String::from_utf8_lossy(&sha)).unwrap();
        assert!(!version.is_empty(), "the signed checksum names its version");
        let file = dir.join(&name);
        if file.exists() {
            let data = std::fs::read(file).unwrap();
            assert_eq!(hex(&Sha256::digest(&data)), wanted, "the file matches its signed checksum");
        }
    }
}
