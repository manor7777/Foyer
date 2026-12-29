//! Downloads: "download for offline play" (kept inside Foyer, playable with no server) and
//! "download as file" (saved to the Downloads folder). A series or season downloads every episode.
//! Needs the server's "Allow media downloading" permission for the user.

use super::*;
use std::sync::atomic::AtomicUsize;

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct Entry {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    /// Kept for offline play (true) or saved as a plain file (false).
    pub offline: bool,
    pub file: String,
    pub total: u64,
    pub done: u64,
    /// 0 waiting, 1 downloading, 2 finished, 3 failed
    pub state: u8,
    pub error: String,
    /// The server it comes from; empty in lists saved by older versions.
    #[serde(default)]
    pub server: String,
}

const INTERRUPTED: &str = "Interrupted";

/// Keeps where playback stopped with a downloaded copy, so it resumes there with no server.
pub fn save_position(id: &str, ticks: i64) {
    let path = dir().join(format!("{}.json", file_part(id)));
    let Some(mut item) = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok()) else { return };
    let runtime = item["RunTimeTicks"].as_i64().unwrap_or(0);
    let done = runtime > 0 && ticks >= runtime / 10 * 9;
    if !item["UserData"].is_object() {
        item["UserData"] = serde_json::json!({});
    }
    item["UserData"]["PlaybackPositionTicks"] = serde_json::json!(if done { 0 } else { ticks });
    let _ = foyer_core::write_atomic(&path, item.to_string().as_bytes());
}

static LIST: Mutex<Vec<Entry>> = Mutex::new(Vec::new());
/// "id:offline" keys whose download should stop.
static CANCEL: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// Files downloading right now, across every queue (see `Config::downloads_at_once`).
static ACTIVE: AtomicUsize = AtomicUsize::new(0);

/// The queue is paused: nothing new starts until resumed.
static PAUSED: AtomicBool = AtomicBool::new(false);

/// Bytes the offline copies on this device take.
fn offline_bytes() -> u64 {
    LIST.lock().unwrap().iter().filter(|e| e.offline).map(|e| if e.state == 2 { e.total.max(e.done) } else { e.done }).sum()
}

/// "3.2 GB of 10 GB" (or just the size when there is no limit); empty when there are no offline copies.
fn usage_text(limit_gb: u64) -> String {
    let used = offline_bytes();
    if used == 0 && limit_gb == 0 {
        return String::new();
    }
    if limit_gb == 0 {
        format!("Offline downloads use {}", fmt_size(used as i64))
    } else {
        format!("Offline downloads use {} of {limit_gb} GB", fmt_size(used as i64))
    }
}

/// Frees a download slot when the download ends, however it ends.
struct SlotGuard;
impl Drop for SlotGuard {
    fn drop(&mut self) {
        ACTIVE.fetch_sub(1, Ordering::SeqCst);
    }
}

fn key(id: &str, offline: bool) -> String {
    format!("{id}:{offline}")
}

fn dir() -> PathBuf {
    data_dir().join("downloads")
}

fn persist() {
    let list = LIST.lock().unwrap().clone();
    let _ = std::fs::create_dir_all(dir());
    if let Ok(j) = serde_json::to_vec(&list) {
        let _ = foyer_core::write_atomic(&dir().join("index.json"), &j);
    }
}

/// Reads the saved list. Anything that was mid-download when Foyer closed is marked failed.
pub fn load() {
    let mut list: Vec<Entry> = std::fs::read(dir().join("index.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    for e in list.iter_mut().filter(|e| e.state < 2) {
        e.state = 3;
        e.error = INTERRUPTED.into();
    }
    *LIST.lock().unwrap() = list;
}

/// The downloaded file for offline play, if there is one.
pub fn offline_path(id: &str) -> Option<PathBuf> {
    let l = LIST.lock().unwrap();
    l.iter().find(|e| e.id == id && e.offline && e.state == 2).map(|e| PathBuf::from(&e.file)).filter(|p| p.exists())
}

/// The item's details saved with an offline copy (so it can play with no server).
pub fn offline_item(id: &str) -> Option<Item> {
    serde_json::from_slice(&std::fs::read(dir().join(format!("{}.json", file_part(id)))).ok()?).ok()
}

/// Something is waiting or downloading right now (not a good moment to restart Foyer).
pub fn any_active() -> bool {
    LIST.lock().unwrap().iter().any(|e| e.state <= 1)
}

pub fn any_offline() -> bool {
    LIST.lock().unwrap().iter().any(|e| e.state == 2 && e.offline)
}

fn update(id: &str, offline: bool, f: impl FnOnce(&mut Entry)) {
    if let Some(e) = LIST.lock().unwrap().iter_mut().find(|e| e.id == id && e.offline == offline) {
        f(e);
    }
}

fn safe_name(s: &str) -> String {
    let s: String = s.chars().map(|c| if r#"\/:*?"<>|"#.contains(c) || c.is_control() { '_' } else { c }).collect();
    // Windows rejects trailing dots/spaces and device names such as CON or NUL.
    let s = s.trim_end_matches(['.', ' ']).trim_start().to_string();
    if s.is_empty() {
        return "download".into();
    }
    let stem = s.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") || (stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")) && stem.as_bytes()[3].is_ascii_digit());
    if reserved { format!("_{s}") } else { s }
}

/// Server ids and container names become file names: keep only characters that can't leave the folder.
fn file_part(s: &str) -> String {
    s.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect()
}

/// Deletes what Foyer keeps for one download, including partial files: an offline copy (video, details,
/// poster), or the half-fetched file of a "save as file". The two are separate, so removing one leaves
/// the other running.
fn remove_files(id: &str, offline: bool) {
    let prefix = format!("{}.", file_part(id));
    let d = if offline { dir() } else { dir().join("tmp") };
    for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
        if e.file_name().to_string_lossy().starts_with(&prefix) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// The item itself, or every episode of a series / season, or the playable items of a folder.
async fn expand(client: &Client, uid: &str, id: &str) -> Result<Vec<Item>, emby_api::Error> {
    let item = client.item(uid, id).await?;
    Ok(match item.kind.as_str() {
        // Episodes the server lists but doesn't have ("display missing episodes") can't be downloaded.
        "Series" => client.series_episodes(uid, &item.id).await?.into_iter().filter(|i| !i.is_missing()).collect(),
        "Season" => client.episodes(uid, item.series_id.as_deref().unwrap_or(""), &item.id).await?.into_iter().filter(|i| !i.is_missing()).collect(),
        _ if item.is_folder => client.children(uid, &item.id, 300).await?.into_iter().filter(|i| i.is_playable()).collect(),
        _ => vec![item],
    })
}

fn title_of(i: &Item) -> String {
    match i.kind.as_str() {
        "Episode" => format!("{} {} {}", i.series_name.clone().unwrap_or_default(), episode_tag(i), i.name),
        _ => i.name.clone(),
    }
}

async fn fetch_one(client: &Client, uid: &str, id: &str, offline: bool, ctx: &Ctx) -> Result<(), String> {
    let raw = client.item_raw(uid, id).await.map_err(|e| e.to_string())?;
    let item: Item = serde_json::from_value(raw.clone()).map_err(|e| e.to_string())?;
    let d = dir();
    std::fs::create_dir_all(d.join("tmp")).map_err(|e| e.to_string())?;
    let ext = item.media_sources.first().and_then(|m| m.container.clone()).and_then(|c| c.split(',').next().map(str::to_string)).filter(|c| !c.is_empty()).map(|c| file_part(&c)).unwrap_or_else(|| "mkv".into());
    let stem = file_part(id);
    if offline {
        // Keep where an earlier copy was stopped (the server may not know it yet), and write atomically.
        let json = d.join(format!("{stem}.json"));
        let mut raw = raw.clone();
        let kept = std::fs::read(&json).ok().and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok()).and_then(|v| v["UserData"]["PlaybackPositionTicks"].as_i64()).filter(|t| *t > 0);
        if let Some(t) = kept {
            if raw["UserData"]["PlaybackPositionTicks"].as_i64().unwrap_or(0) == 0 {
                if !raw["UserData"].is_object() {
                    raw["UserData"] = serde_json::json!({});
                }
                raw["UserData"]["PlaybackPositionTicks"] = serde_json::json!(t);
            }
        }
        let _ = foyer_core::write_atomic(&json, raw.to_string().as_bytes());
        if let Some(u) = client.image_url(&item, ImageKind::Primary, 300) {
            if let Ok(b) = client.fetch_bytes(&u).await {
                let _ = foyer_core::write_atomic(&d.join(format!("{stem}.jpg")), &b);
            }
        }
    }
    let url = client.download_url(id).ok_or("This server doesn't allow downloads")?;
    let path = if offline { d.join(format!("{stem}.{ext}")) } else { d.join("tmp").join(format!("{stem}.{ext}")) };
    let k = key(id, offline);
    let last = Mutex::new(Instant::now());
    let (idc, c2) = (id.to_string(), ctx.clone());
    // What the server says the file should weigh. A server that streams from a remote mount (rclone,
    // a NAS) can answer "200 OK" with an empty or short body while it is still fetching the file.
    let expected = item.media_sources.first().and_then(|m| m.size).filter(|s| *s > 0).unwrap_or(0) as u64;
    let mut attempt = 0;
    loop {
        let finished = client
            .download_to(
                &url,
                &path,
                |done, total| {
                    update(&idc, offline, |e| {
                        e.done = done;
                        e.total = if total > 0 { total } else { expected };
                    });
                    let mut l = last.lock().unwrap();
                    if l.elapsed() > Duration::from_millis(400) {
                        *l = Instant::now();
                        let c = c2.clone();
                        let _ = slint::invoke_from_event_loop(move || c.dl_sync_ui());
                    }
                },
                || CANCEL.lock().unwrap().contains(&k),
            )
            .await
            .map_err(|e| e.to_string());
        let finished = match finished {
            Ok(f) => f,
            Err(e) if attempt < 3 => {
                applog(&format!("download {id}: {e}; retrying"));
                attempt += 1;
                tokio::time::sleep(Duration::from_secs(5 * attempt as u64)).await;
                continue;
            }
            Err(e) => {
                let _ = std::fs::remove_file(&path);
                return Err(e);
            }
        };
        if !finished {
            return Err("Cancelled".into());
        }
        let len = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        // Allow a little slack in case the server's size is only approximate.
        if len > 0 && (expected == 0 || len + 1024 >= expected) {
            break;
        }
        let _ = std::fs::remove_file(&path);
        applog(&format!("download {id}: server sent {len} of {expected} bytes (attempt {})", attempt + 1));
        if attempt >= 3 {
            return Err(if len == 0 { "The server sent an empty file (it may still be fetching it from storage). Try again in a minute.".into() } else { format!("The server stopped early ({} of {})", fmt_size(len as i64), fmt_size(expected as i64)) });
        }
        attempt += 1;
        // Give the server (e.g. an rclone-backed NAS) time to pull the file before asking again.
        tokio::time::sleep(Duration::from_secs(10 * attempt as u64)).await;
        if CANCEL.lock().unwrap().contains(&k) {
            return Err("Cancelled".into());
        }
    }
    let dest = ctx.st.lock().unwrap().cfg.download_dir.clone();
    let final_path = if offline {
        path.to_string_lossy().into_owned()
    } else {
        platform::save_to_downloads(&path, &format!("{}.{ext}", safe_name(&title_of(&item))), &dest)?
    };
    update(id, offline, |e| {
        e.file = final_path;
        e.state = 2;
        e.done = e.total.max(e.done);
    });
    Ok(())
}

/// A TV or streaming stick has a few GB for everything: nothing is downloaded there. A computer in TV mode still can.
pub fn no_downloads() -> bool {
    platform::form_factor() == platform::FormFactor::Tv
}

impl Ctx {
    /// Queues `id` (an item, season or series). Called from the menus and the detail page.
    pub fn dl_start(&self, id: String, offline: bool) {
        if no_downloads() {
            return;
        }
        // The server answers a blank id with something that isn't a title, which then fails with a 404.
        if id.is_empty() {
            return self.dl_toast("Couldn't start the download: no title was chosen.".into());
        }
        let Some((client, uid)) = self.session() else { return };
        let ctx = self.clone();
        self.rt.spawn(async move {
            let items = match expand(&client, &uid, &id).await {
                Ok(i) if !i.is_empty() => i,
                Ok(_) => return ctx.dl_toast("Nothing to download there.".into()),
                Err(e) => return ctx.dl_toast(format!("Couldn't start the download: {e}")),
            };
            if offline {
                let gb = foyer_core::STORAGE_LIMITS_GB[ctx.st.lock().unwrap().cfg.storage_limit.min(foyer_core::STORAGE_LIMITS_GB.len() - 1)];
                if gb > 0 && offline_bytes() >= gb * 1_000_000_000 {
                    return ctx.dl_toast(format!("The offline storage limit ({gb} GB) is reached. Delete a download or raise the limit in Settings."));
                }
            }
            let mut queued: Vec<(String, String)> = Vec::new();
            {
                let mut l = LIST.lock().unwrap();
                for i in &items {
                    // Already waiting, downloading or finished: leave it. A failed one tries again.
                    if l.iter().any(|e| e.id == i.id && e.offline == offline && (e.state < 2 || (e.state == 2 && (!offline || std::path::Path::new(&e.file).exists())))) {
                        continue;
                    }
                    l.retain(|e| !(e.id == i.id && e.offline == offline));
                    CANCEL.lock().unwrap().retain(|k| *k != key(&i.id, offline));
                    l.push(Entry { id: i.id.clone(), title: title_of(i), subtitle: i.kind.clone(), offline, server: client.base().to_string(), ..Default::default() });
                    queued.push((i.id.clone(), title_of(i)));
                }
            }
            persist();
            let c = ctx.clone();
            let _ = slint::invoke_from_event_loop(move || c.dl_sync_ui());
            if queued.is_empty() {
                return ctx.dl_toast("Already downloaded or downloading.".into());
            }
            ctx.dl_toast(format!("Downloading {}…", if queued.len() == 1 { queued[0].1.clone() } else { format!("{} items", queued.len()) }));
            ctx.dl_run(client, uid, queued, offline).await;
        });
    }

    /// Picks up downloads that were under way when Foyer last closed; the part already fetched is kept.
    pub fn dl_resume(&self) {
        if no_downloads() {
            return;
        }
        let Some((client, uid)) = self.session() else { return };
        let mut queued: [Vec<(String, String)>; 2] = Default::default();
        for e in LIST.lock().unwrap().iter_mut().filter(|e| e.state == 3 && e.error == INTERRUPTED && (e.server.is_empty() || e.server == client.base())) {
            e.state = 0;
            e.error.clear();
            queued[usize::from(e.offline)].push((e.id.clone(), e.title.clone()));
        }
        for (offline, queued) in [false, true].into_iter().zip(queued) {
            if !queued.is_empty() {
                let (ctx, client, uid) = (self.clone(), client.clone(), uid.clone());
                self.rt.spawn(async move { ctx.dl_run(client, uid, queued, offline).await });
            }
        }
    }

    async fn dl_run(&self, client: Client, uid: String, queued: Vec<(String, String)>, offline: bool) {
        let ctx = self.clone();
        let mut running = Vec::new();
        for (qid, title) in queued.iter().cloned() {
            // Wait for a free slot: as many files download together as the setting allows (read each time, so a
            // change applies to what is still waiting).
            let permit = loop {
                let limit = ctx.st.lock().unwrap().cfg.downloads_at_once.clamp(1, 4);
                let n = ACTIVE.load(Ordering::SeqCst);
                if !PAUSED.load(Ordering::SeqCst) && n < limit && ACTIVE.compare_exchange(n, n + 1, Ordering::SeqCst, Ordering::SeqCst).is_ok() {
                    break SlotGuard;
                }
                tokio::time::sleep(Duration::from_millis(400)).await;
            };
            // "Wi-Fi only": wait here while the connection is metered.
            while ctx.st.lock().unwrap().cfg.wifi_only_downloads && platform::metered() && LIST.lock().unwrap().iter().any(|e| e.id == qid && e.offline == offline) {
                tokio::time::sleep(Duration::from_secs(20)).await;
            }
            // Cancelled or removed while it waited.
            if !LIST.lock().unwrap().iter().any(|e| e.id == qid && e.offline == offline && e.state == 0) {
                continue;
            }
            update(&qid, offline, |e| e.state = 1);
            let c = ctx.clone();
            let _ = slint::invoke_from_event_loop(move || c.dl_sync_ui());
            let (c, client, uid, single) = (ctx.clone(), client.clone(), uid.clone(), queued.len() == 1);
            running.push(tokio::spawn(async move {
                let _permit = permit;
                let ok = match fetch_one(&client, &uid, &qid, offline, &c).await {
                    Ok(()) => {
                        if single {
                            c.dl_done("Download complete", &title);
                        }
                        Some(true)
                    }
                    Err(m) if m == "Cancelled" => {
                        LIST.lock().unwrap().retain(|e| !(e.id == qid && e.offline == offline));
                        None
                    }
                    Err(m) => {
                        applog(&format!("download {qid} failed: {m}"));
                        update(&qid, offline, |e| {
                            e.state = 3;
                            e.error = m.clone();
                        });
                        if single {
                            c.dl_done("Download failed", &format!("{title}: {m}"));
                        }
                        Some(false)
                    }
                };
                CANCEL.lock().unwrap().retain(|k| *k != key(&qid, offline));
                persist();
                let c2 = c.clone();
                let _ = slint::invoke_from_event_loop(move || c2.dl_sync_ui());
                ok
            }));
        }
        let (mut ok, mut failed) = (0, 0);
        for h in running {
            match h.await {
                Ok(Some(true)) => ok += 1,
                Ok(Some(false)) | Err(_) => failed += 1,
                Ok(None) => {}
            }
        }
        if queued.len() > 1 {
            let body = if failed == 0 { format!("{ok} items finished downloading.") } else { format!("{ok} finished, {failed} failed.") };
            ctx.dl_done("Downloads complete", &body);
        }
    }

    fn dl_done(&self, title: &str, body: &str) {
        platform::system_notify(title, body);
        self.dl_toast(format!("{title}: {body}"));
    }

    fn dl_toast(&self, msg: String) {
        let c = self.clone();
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(ui) = c.ui.upgrade() {
                c.show_toast(&ui, msg);
            }
        });
    }

    /// Pushes the list to the page. Must run on the UI thread.
    pub fn dl_sync_ui(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let list = LIST.lock().unwrap().clone();
        let rows: Vec<DownloadRow> = list
            .iter()
            .rev()
            .map(|e| {
                let pct = if e.total > 0 { (e.done as f64 / e.total as f64) as f32 } else { 0.0 };
                let status = match e.state {
                    0 => "Waiting…".to_string(),
                    1 if e.total > 0 => format!("{:.0}% · {} of {}", pct * 100.0, fmt_size(e.done as i64), fmt_size(e.total as i64)),
                    1 => "Starting…".to_string(),
                    2 if e.offline => format!("Ready to watch offline · {}", fmt_size(e.total as i64)),
                    2 => format!("Saved to {}", e.file),
                    _ => format!("Failed: {}", e.error),
                };
                DownloadRow { id: e.id.clone().into(), title: e.title.clone().into(), status: status.into(), progress: pct, state: e.state as i32, offline: e.offline }
            })
            .collect();
        let g = ui.global::<DownloadsUi>();
        g.set_rows(ModelRc::new(VecModel::from(rows)));
        g.set_any(!list.is_empty());
        g.set_active(list.iter().filter(|e| e.state < 2).count() as i32);
        g.set_paused(PAUSED.load(Ordering::SeqCst));
        let gb = foyer_core::STORAGE_LIMITS_GB[self.st.lock().unwrap().cfg.storage_limit.min(foyer_core::STORAGE_LIMITS_GB.len() - 1)];
        g.set_usage(usage_text(gb).into());
    }

    pub fn show_downloads(&self) {
        self.begin();
        if let Some(ui) = self.ui.upgrade() {
            ui.set_busy(false);
            self.dl_sync_ui();
            ui.set_page("downloads".into());
        }
    }

    pub fn dl_cancel(&self, id: String, offline: bool) {
        let state = LIST.lock().unwrap().iter().find(|e| e.id == id && e.offline == offline).map(|e| e.state);
        match state {
            Some(1) => CANCEL.lock().unwrap().push(key(&id, offline)),
            Some(_) => {
                LIST.lock().unwrap().retain(|e| !(e.id == id && e.offline == offline));
                persist();
            }
            None => {}
        }
        self.dl_sync_ui();
    }

    /// Removes the entry and, for offline copies, the files Foyer keeps.
    pub fn dl_remove(&self, id: String, offline: bool) {
        if LIST.lock().unwrap().iter().any(|e| e.id == id && e.offline == offline && e.state == 1) {
            return self.dl_cancel(id, offline);
        }
        let gone = {
            let mut l = LIST.lock().unwrap();
            let before = l.len();
            let file = l.iter().find(|e| e.id == id && e.offline == offline).map(|e| e.file.clone());
            l.retain(|e| !(e.id == id && e.offline == offline));
            (l.len() < before).then_some(file)
        };
        if let Some(file) = gone {
            remove_files(&id, offline);
            // A saved file belongs to the user: only offline copies are deleted with their entry.
            if let Some(f) = file.filter(|f| offline && !f.is_empty()) {
                let _ = std::fs::remove_file(f);
            }
            persist();
        }
        self.dl_sync_ui();
    }

    /// Settings on a TV: everything downloaded before Foyer stopped downloading there.
    pub fn dl_remove_all(&self) {
        let all: Vec<(String, bool)> = LIST.lock().unwrap().iter().map(|e| (e.id.clone(), e.offline)).collect();
        for (id, offline) in all {
            self.dl_remove(id, offline);
        }
    }

    pub fn dl_set_paused(&self, on: bool) {
        PAUSED.store(on, Ordering::SeqCst);
        self.dl_sync_ui();
    }

    /// Tries a failed download again.
    pub fn dl_retry(&self, id: String, offline: bool) {
        self.dl_start(id, offline);
    }

    /// Smart downloads: for each series you keep offline copies of, keeps the next unwatched episodes on
    /// this device (up to the chosen count), and deletes watched copies if asked. Runs at start and after
    /// each playback. Needs the server; with no connection it does nothing.
    pub fn dl_smart_sync(&self) {
        if no_downloads() {
            return;
        }
        let (n, remove) = {
            let s = self.st.lock().unwrap();
            (foyer_core::SMART_EPISODES[s.cfg.smart_downloads.min(foyer_core::SMART_EPISODES.len() - 1)], s.cfg.smart_remove_watched)
        };
        if n == 0 && !remove {
            return;
        }
        let Some((client, uid)) = self.session() else { return };
        // Series that have an offline episode, with those episodes.
        let mut series: Vec<(String, Vec<String>)> = Vec::new();
        for e in LIST.lock().unwrap().iter().filter(|e| e.offline && e.state == 2 && e.subtitle == "Episode") {
            if let Some(sid) = offline_item(&e.id).and_then(|i| i.series_id) {
                match series.iter_mut().find(|(s, _)| *s == sid) {
                    Some((_, v)) => v.push(e.id.clone()),
                    None => series.push((sid, vec![e.id.clone()])),
                }
            }
        }
        let ctx = self.clone();
        self.rt.spawn(async move {
            for (sid, mine) in series {
                let Ok(eps) = client.series_episodes(&uid, &sid).await else { continue };
                let eps: Vec<&Item> = eps.iter().filter(|i| !i.is_missing()).collect();
                let played = |i: &Item| i.user_data.as_ref().is_some_and(|u| u.played);
                if remove {
                    let gone: Vec<String> = eps.iter().filter(|i| played(i) && mine.contains(&i.id)).map(|i| i.id.clone()).collect();
                    if !gone.is_empty() {
                        let c = ctx.clone();
                        let _ = slint::invoke_from_event_loop(move || {
                            for id in gone {
                                c.dl_remove(id, true);
                            }
                        });
                    }
                }
                if n > 0 {
                    for ep in eps.iter().filter(|i| !played(i)).take(n) {
                        if offline_path(&ep.id).is_none() && !LIST.lock().unwrap().iter().any(|e| e.id == ep.id && e.offline && e.state < 2) {
                            ctx.dl_start(ep.id.clone(), true);
                        }
                    }
                }
            }
        });
    }

    pub fn dl_open_folder(&self, id: String) {
        let file = LIST.lock().unwrap().iter().find(|e| e.id == id && !e.offline).map(|e| e.file.clone());
        if let Some(p) = file.and_then(|f| PathBuf::from(f).parent().map(|p| p.to_path_buf())) {
            platform::open_folder(&p);
        }
    }

    /// Whether a finished offline copy of this item exists (for the card menu).
    pub fn dl_has(&self, id: &str) -> bool {
        offline_path(id).is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn server_values_cannot_leave_the_folder() {
        assert_eq!(file_part("a1b2-C_3"), "a1b2-C_3");
        for bad in ["../../evil", "..\\..\\evil", "C:evil", "x/y"] {
            let safe = file_part(bad);
            assert!(!safe.contains(['.', '/', '\\', ':']), "{safe}");
        }
    }
}
