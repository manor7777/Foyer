//! First-run download of libmpv (an LGPL x86_64 build from zhongfly/mpv-winbuild), so the app can be
//! shipped as a single exe. Skipped when a DLL is already next to the app.
//!
//! The build is pinned: one named archive with its SHA-256 built in here, because the DLL runs inside
//! Foyer. To move to a newer engine, change the constants below and upload the archive to the
//! `ENGINE_TAG` release of Foyer's repository (upstream deletes old releases after a few weeks).

use sha2::{Digest, Sha256};
use std::path::PathBuf;

const UPSTREAM_TAG: &str = "2026-11-12-bcde6b93cc";
const ARCHIVE: &str = "mpv-dev-lgpl-x86_64-20261112-git-bcde6b93cc.7z";
const SHA256: &str = "ee60b7d2da51e3d0fc761154b484338665b9be9fceb3c351f107040d40d7f828";
/// Foyer's own copy: a pre-release, so the app updater (which reads the latest release) never sees it.
const ENGINE_TAG: &str = "engine-20261112";

/// Where the pinned archive can be fetched, best first. Both are checked against the same hash.
fn sources() -> [String; 2] {
    [
        format!("https://github.com/manor7777/Foyer/releases/download/{ENGINE_TAG}/{ARCHIVE}"),
        format!("https://github.com/zhongfly/mpv-winbuild/releases/download/{UPSTREAM_TAG}/{ARCHIVE}"),
    ]
}

fn verify(data: &[u8]) -> Result<(), String> {
    let got: String = Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect();
    if got == SHA256 {
        Ok(())
    } else {
        Err("The video engine download doesn't match its expected checksum. Nothing was installed.".into())
    }
}

async fn download(http: &reqwest::Client, url: &str, progress: &impl Fn(String)) -> Result<Vec<u8>, String> {
    let mut resp = http.get(url).send().await.and_then(|r| r.error_for_status()).map_err(|e| e.to_string())?;
    let total = resp.content_length().unwrap_or(0);
    let mut data = Vec::with_capacity(total as usize);
    let mut last_pct = 101;
    while let Some(chunk) = resp.chunk().await.map_err(|e| e.to_string())? {
        data.extend_from_slice(&chunk);
        if total > 0 {
            let pct = data.len() as u64 * 100 / total;
            if pct != last_pct {
                last_pct = pct;
                progress(format!("Downloading the video engine… {pct}%"));
            }
        }
    }
    verify(&data)?;
    Ok(data)
}

/// Downloads and installs libmpv-2.dll into the app's data folder. `progress` gets a short status.
pub async fn install(progress: impl Fn(String)) -> Result<PathBuf, String> {
    let http = reqwest::Client::builder().user_agent("Foyer").build().map_err(|e| e.to_string())?;
    progress("Downloading the video engine…".into());
    let mut fetched = Err(String::new());
    for url in sources() {
        fetched = download(&http, &url, &progress).await;
        if fetched.is_ok() {
            break;
        }
    }
    let data = fetched?;

    let dir = player::engine_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let archive = dir.join("download.7z");
    std::fs::write(&archive, &data).map_err(|e| e.to_string())?;

    progress("Installing the video engine…".into());
    let out = dir.join("unpack");
    let _ = std::fs::remove_dir_all(&out);
    let (a2, o2) = (archive.clone(), out.clone());
    tokio::task::spawn_blocking(move || sevenz_rust2::decompress_file(&a2, &o2).map_err(|e| e.to_string())).await.map_err(|e| e.to_string())??;
    let found = find_dll(&out).ok_or("The download didn't contain libmpv-2.dll.")?;
    let dest = dir.join("libmpv-2.dll");
    std::fs::copy(&found, &dest).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_dir_all(&out);
    let _ = std::fs::remove_file(&archive);
    Ok(dest)
}

fn find_dll(dir: &std::path::Path) -> Option<PathBuf> {
    for e in std::fs::read_dir(dir).ok()?.flatten() {
        let p = e.path();
        if p.is_dir() {
            if let Some(f) = find_dll(&p) {
                return Some(f);
            }
        } else if matches!(p.file_name().and_then(|n| n.to_str()), Some("libmpv-2.dll" | "mpv-2.dll")) {
            return Some(p);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_anything_but_the_pinned_archive() {
        assert!(verify(b"not the engine").is_err());
        assert!(sources().iter().all(|u| u.starts_with("https://github.com/") && u.ends_with(ARCHIVE)));
    }

    /// Checks a downloaded copy of the pinned archive. Skipped unless FOYER_TEST_ENGINE names the file.
    #[test]
    fn real_archive_verifies() {
        let Some(path) = std::env::var_os("FOYER_TEST_ENGINE") else { return };
        verify(&std::fs::read(path).unwrap()).unwrap();
    }
}
