//! Notification centre (the log of everything Foyer has announced), "notify me of new episodes"
//! for followed series, and the system tray icon.

use super::*;
use chrono::{Local, TimeZone};

/// One logged notification.
#[derive(Serialize, Deserialize, Clone)]
pub struct NoteRec {
    pub id: u64,
    pub title: String,
    pub body: String,
    /// Library item id, or "issue:N"; empty when there is nowhere to go.
    pub item: String,
    /// Unix seconds.
    pub time: i64,
    pub read: bool,
    /// Poster to show beside it (a URL on the media server), and the item the Play button starts.
    #[serde(default)]
    pub image: String,
    #[serde(default)]
    pub play: String,
}

pub use foyer_core::Follow;

const MAX_NOTES: usize = 200;

/// One round of checks at a time, whoever asks: the in-app timers or Android's background job.
pub static CHECKING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Ids of followed series, so cards (built without access to the config) can show a filled bell.
static FOLLOWED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

pub fn sync_followed(list: &[Follow]) {
    *FOLLOWED.lock().unwrap() = list.iter().map(|f| f.id.clone()).collect();
}

pub fn is_followed_id(id: &str) -> bool {
    FOLLOWED.lock().unwrap().iter().any(|x| x == id)
}

fn notes_path() -> PathBuf {
    data_dir().join("notifications.json")
}

pub fn load_notes() -> Vec<NoteRec> {
    std::fs::read_to_string(notes_path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

fn save_notes(n: &[NoteRec]) {
    let _ = std::fs::create_dir_all(data_dir());
    if let Ok(t) = serde_json::to_string(n) {
        let _ = std::fs::write(notes_path(), t);
    }
}

fn when_label(secs: i64) -> String {
    let Some(t) = Local.timestamp_opt(secs, 0).single() else { return String::new() };
    if t.date_naive() == Local::now().date_naive() {
        format!("Today {}", t.format("%H:%M"))
    } else {
        t.format("%d %b %H:%M").to_string()
    }
}

impl Ctx {
    /// Adds to the log (newest first). Safe from any thread; the UI refreshes itself.
    pub fn record_note(&self, title: &str, body: &str, item: &str) -> u64 {
        let id = {
            let mut s = self.st.lock().unwrap();
            let now = Local::now();
            let mut id = now.timestamp_millis() as u64;
            while s.notes.iter().any(|n| n.id == id) {
                id += 1;
            }
            s.notes.insert(0, NoteRec { id, title: title.into(), body: body.into(), item: item.into(), time: now.timestamp(), read: false, image: String::new(), play: String::new() });
            s.notes.truncate(MAX_NOTES);
            save_notes(&s.notes);
            id
        };
        self.refresh_notes();
        id
    }

    /// Fills in the picture and Play target once they have been looked up.
    pub fn note_set_rich(&self, id: u64, image: String, play: String) {
        {
            let mut s = self.st.lock().unwrap();
            if let Some(n) = s.notes.iter_mut().find(|n| n.id == id) {
                n.image = image;
                n.play = play;
            }
            save_notes(&s.notes);
        }
        self.refresh_notes();
    }

    pub fn refresh_notes(&self) {
        let ctx = self.clone();
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(ui) = ctx.ui.upgrade() {
                ctx.apply_notes(&ui);
            }
        });
    }

    pub fn apply_notes(&self, ui: &AppWindow) {
        let (rows, pics): (Vec<NoteRow>, Vec<(u64, String)>) = {
            let s = self.st.lock().unwrap();
            let rows = s
                .notes
                .iter()
                .map(|n| NoteRow {
                    id: n.id.to_string().into(),
                    title: n.title.clone().into(),
                    body: n.body.clone().into(),
                    when: when_label(n.time).into(),
                    item: n.item.clone().into(),
                    read: n.read,
                    image: Image::default(),
                    play: n.play.clone().into(),
                })
                .collect();
            ui.set_unread_count(s.notes.iter().filter(|n| !n.read).count() as i32);
            (rows, s.notes.iter().filter(|n| !n.image.is_empty()).take(30).map(|n| (n.id, n.image.clone())).collect())
        };
        ui.set_notes(ModelRc::new(VecModel::from(rows)));
        // Posters arrive a moment later (they are cached on disk after the first time).
        if let Some((client, _)) = self.session() {
            for (id, url) in pics {
                let (ctx, client) = (self.clone(), client.clone());
                self.rt.spawn(async move {
                    let Ok(bytes) = cached_image(&client, &url).await else { return };
                    let decoded = tokio::task::spawn_blocking(move || {
                        let rgba = image::load_from_memory(&bytes).ok()?.to_rgba8();
                        let (w, h) = rgba.dimensions();
                        Some(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(rgba.as_raw(), w, h))
                    })
                    .await
                    .ok()
                    .flatten();
                    let Some(buf) = decoded else { return };
                    let _ = slint::invoke_from_event_loop(move || {
                        let Some(ui) = ctx.ui.upgrade() else { return };
                        let m = ui.get_notes();
                        for i in 0..m.row_count() {
                            if let Some(mut r) = m.row_data(i) {
                                if r.id.as_str() == id.to_string() {
                                    r.image = Image::from_rgba8(buf.clone());
                                    m.set_row_data(i, r);
                                    break;
                                }
                            }
                        }
                    });
                });
            }
        }
    }

    /// Mutates the log on the UI thread, saves it and redraws.
    fn edit_notes(&self, f: impl FnOnce(&mut Vec<NoteRec>)) {
        {
            let mut s = self.st.lock().unwrap();
            f(&mut s.notes);
            save_notes(&s.notes);
        }
        if let Some(ui) = self.ui.upgrade() {
            self.apply_notes(&ui);
        }
    }

    pub fn show_notifications(&self) {
        self.begin();
        if let Some(ui) = self.ui.upgrade() {
            ui.set_busy(false);
            self.apply_notes(&ui);
            ui.set_page("notifications".into());
        }
    }

    pub fn note_mark_read(&self, id: &str) {
        self.edit_notes(|n| n.iter_mut().filter(|x| x.id.to_string() == id).for_each(|x| x.read = true));
    }

    pub fn notes_mark_all_read(&self) {
        self.edit_notes(|n| n.iter_mut().for_each(|x| x.read = true));
    }

    pub fn note_delete(&self, id: &str) {
        self.edit_notes(|n| n.retain(|x| x.id.to_string() != id));
    }

    pub fn notes_clear(&self) {
        self.edit_notes(|n| n.clear());
    }

    /// Click on a logged notification (or the in-app toast): mark it read and go to its target.
    pub fn open_note_item(&self, item: &str) {
        if !item.is_empty() {
            self.edit_notes(|n| n.iter_mut().filter(|x| x.item == item).for_each(|x| x.read = true));
        }
        if item == "settings" {
            self.navigate(Page::Settings, true);
        } else if let Some(issue) = item.strip_prefix("issue:") {
            if let Ok(n) = issue.parse::<i64>() {
                self.navigate(Page::SeerrIssue { id: n }, true);
            }
        } else if !item.is_empty() {
            self.navigate(Page::Detail { id: item.to_string() }, true);
        }
    }

    /// A notification was clicked, or one of its buttons ("open:ID", "play:ID", "settings"): bring the
    /// window forward and do it. May be called from any thread.
    pub fn note_action(&self, args: String) {
        let ctx = self.clone();
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(ui) = ctx.ui.upgrade() {
                show_window(&ui);
            }
            match args.split_once(':') {
                Some(("open", item)) => ctx.open_note_item(item),
                Some(("play", id)) => ctx.play(id.to_string(), false, false),
                _ if args == "settings" => ctx.open_note_item("settings"),
                // Anything else (a bare target, e.g. the toast body) is a place to go.
                _ => ctx.open_note_item(&args),
            }
        });
    }

    // ---------------------------------------------------------------- follow a series

    pub fn is_following(&self, series_id: &str) -> bool {
        self.st.lock().unwrap().cfg.followed.iter().any(|f| f.id == series_id)
    }

    /// Starts or stops following a series; returns whether it is now followed.
    fn flip_follow(&self, id: &str, name: &str) -> bool {
        let (id, name) = (id.to_string(), name.to_string());
        if self.is_following(&id) {
            self.update_cfg(|c| c.followed.retain(|f| f.id != id));
            return false;
        }
        // Remember what is already there so only genuinely new episodes are announced.
        self.update_cfg(|c| c.followed.push(Follow { id: id.clone(), name, known: Vec::new() }));
        if let Some((client, uid)) = self.session() {
            let ctx = self.clone();
            self.rt.spawn(async move {
                let ids: Vec<String> = client.series_episodes(&uid, &id).await.unwrap_or_default().into_iter().map(|e| e.id).collect();
                ctx.update_cfg(|c| {
                    if let Some(f) = c.followed.iter_mut().find(|f| f.id == id) {
                        f.known = ids;
                    }
                });
            });
        }
        true
    }

    /// Settings > Alerts: the series being followed.
    pub fn sync_followed_rows(&self, ui: &AppWindow) {
        let rows: Vec<HideRow> = self.st.lock().unwrap().cfg.followed.iter().map(|f| HideRow { id: f.id.clone().into(), name: f.name.clone().into(), cw: false }).collect();
        ui.set_followed_rows(ModelRc::new(VecModel::from(rows)));
    }

    /// Stops following a series from the manage list (and clears its bell elsewhere).
    pub fn unfollow(&self, id: &str) {
        if self.is_following(id) {
            self.flip_follow(id, "");
        }
        let Some(ui) = self.ui.upgrade() else { return };
        let m = ui.get_cards();
        for i in 0..m.row_count() {
            if let Some(mut c) = m.row_data(i) {
                if c.id.as_str() == id {
                    c.followed = false;
                    m.set_row_data(i, c);
                }
            }
        }
        if ui.get_detail().id.as_str() == id {
            ui.set_following(false);
        }
        self.sync_followed_rows(&ui);
    }

    /// "Manage alerts": the Alerts tab of Settings.
    pub fn open_alert_settings(&self) {
        if let Some(ui) = self.ui.upgrade() {
            ui.global::<SettingsUi>().set_tab(4);
            ui.global::<SettingsUi>().set_query("".into());
        }
        self.navigate(Page::Settings, true);
    }

    /// The bell on a series page: start or stop being told about its new episodes.
    pub fn toggle_follow(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let d = ui.get_detail();
        if d.kind.as_str() != "Series" {
            return;
        }
        let on = self.flip_follow(d.id.as_str(), d.title.as_str());
        ui.set_following(on);
    }

    /// The bell on a series card in a library or search grid.
    pub fn follow_card(&self, id: String, name: String) {
        let on = self.flip_follow(&id, &name);
        let Some(ui) = self.ui.upgrade() else { return };
        let m = ui.get_cards();
        for i in 0..m.row_count() {
            if let Some(mut c) = m.row_data(i) {
                if c.id.as_str() == id {
                    c.followed = on;
                    m.set_row_data(i, c);
                }
            }
        }
    }

    pub fn start_follow_checker(&self) {
        sync_followed(&self.st.lock().unwrap().cfg.followed);
        let ctx = self.clone();
        self.rt.spawn(async move {
            tokio::time::sleep(Duration::from_secs(60)).await;
            loop {
                if let Some((client, uid)) = ctx.session() {
                    let _one = CHECKING.lock().await;
                    ctx.check_followed(&client, &uid).await;
                    ctx.check_new(&client, &uid).await;
                    ctx.check_server_update(&client).await;
                }
                tokio::time::sleep(Duration::from_secs(15 * 60)).await;
            }
        });
    }

    /// Everything Foyer watches for, once, returning when the notifications it raised have been shown.
    #[cfg(target_os = "android")]
    pub async fn check_now(&self) {
        let _one = CHECKING.lock().await;
        if let Some((client, uid)) = self.session() {
            self.check_followed(&client, &uid).await;
            self.check_new(&client, &uid).await;
            self.check_server_update(&client).await;
        }
        let seerr_on = self.st.lock().unwrap().cfg.seerr_enabled;
        if seerr_on {
            self.sr_check_available().await;
        }
        for _ in 0..90 {
            if seerr::pending_notes() == 0 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
    }

    /// Settings > Alerts > "Anything new on the server". Turning it on starts from what is there now.
    pub fn set_notify_anything(&self, on: bool) {
        self.update_cfg(|c| {
            c.notify_anything = on;
            c.new_mark.clear();
        });
        if let (true, Some((client, uid))) = (on, self.session()) {
            let ctx = self.clone();
            self.rt.spawn(async move {
                let _one = CHECKING.lock().await;
                ctx.check_new(&client, &uid).await;
            });
        }
    }

    /// Announces movies and episodes added since the last look (followed series announce themselves).
    async fn check_new(&self, client: &Client, uid: &str) {
        let cfg = self.st.lock().unwrap().cfg.clone();
        if !cfg.notify_enabled || !cfg.notify_anything {
            return;
        }
        let Ok(items) = client.recently_added(uid).await else { return };
        let (new, mark) = added_since(&items, &cfg.new_mark, uid);
        if mark != cfg.new_mark {
            self.update_cfg(|c| c.new_mark = mark);
        }
        // One notification per movie, and one per series however many episodes arrived. Specials are left out.
        let mut groups: Vec<Vec<&Item>> = Vec::new();
        for i in new {
            let special = i.kind == "Episode" && i.parent_index_number == Some(0);
            let followed = cfg.followed.iter().any(|f| Some(&f.id) == i.series_id.as_ref());
            if special || followed || hide::hidden(&cfg, i, false) {
                continue;
            }
            match groups.iter_mut().find(|g| i.series_id.is_some() && g[0].series_id == i.series_id) {
                Some(g) => g.push(i),
                None => groups.push(vec![i]),
            }
        }
        for g in groups.iter_mut().take(4) {
            g.sort_by_key(|e| (e.parent_index_number, e.index_number));
            let first = g[0];
            let (title, body) = if first.kind == "Episode" {
                let name = first.series_name.as_deref().unwrap_or(&first.name);
                (format!("New episode{} of {name}", if g.len() == 1 { "" } else { "s" }), seerr::describe_eps(g))
            } else {
                (format!("New movie: {}", first.name), "Now on your server.".to_string())
            };
            self.notify_user(title, body, Some(first.id.clone()));
        }
        if groups.len() > 4 {
            self.notify_user(format!("{} more new titles", groups.len() - 4), "They are on your server now.".into(), None);
        }
    }

    /// Tell an admin once per server version when Emby reports a newer release.
    async fn check_server_update(&self, client: &Client) {
        let (admin, on, seen) = {
            let s = self.st.lock().unwrap();
            (s.user.as_ref().is_some_and(|u| u.is_admin()), s.cfg.notify_enabled, s.cfg.server_update_seen.clone())
        };
        if !admin || !on {
            return;
        }
        let Ok(info) = client.system_info().await else { return };
        if info.has_update_available && info.version != seen {
            self.update_cfg(|c| c.server_update_seen = info.version.clone());
            self.notify_user(format!("{} Server update available", client.kind().label()), format!("{} is on {}. A newer version is available.", info.server_name, info.version), None);
        }
    }

    async fn check_followed(&self, client: &Client, uid: &str) {
        let (list, on) = {
            let s = self.st.lock().unwrap();
            (s.cfg.followed.clone(), s.cfg.notify_enabled)
        };
        for f in list {
            let Ok(eps) = client.series_episodes(uid, &f.id).await else { continue };
            // A follow that hasn't finished taking its first snapshot is left alone.
            if f.known.is_empty() {
                if !eps.is_empty() {
                    self.update_cfg(|c| {
                        if let Some(x) = c.followed.iter_mut().find(|x| x.id == f.id) {
                            x.known = eps.iter().map(|e| e.id.clone()).collect();
                        }
                    });
                }
                continue;
            }
            let mut new: Vec<&Item> = eps.iter().filter(|e| e.parent_index_number != Some(0) && !f.known.contains(&e.id)).collect();
            if new.is_empty() {
                continue;
            }
            new.sort_by_key(|e| (e.parent_index_number.unwrap_or(0), e.index_number.unwrap_or(0)));
            let first = new[0].id.clone();
            let title = if new.len() == 1 { format!("New episode of {}", f.name) } else { format!("New episodes of {}", f.name) };
            let body = seerr::describe_eps(&new);
            let ids: Vec<String> = new.iter().map(|e| e.id.clone()).collect();
            self.update_cfg(|c| {
                if let Some(x) = c.followed.iter_mut().find(|x| x.id == f.id) {
                    x.known.extend(ids);
                }
            });
            if on {
                self.notify_user(title, body, Some(first));
            }
        }
    }
}

/// The items added after `mark`, and the mark to keep. A missing mark, or another user's (server
/// switched), reports nothing and starts from the newest item there.
// shortcut: goes by the server's "date added"; a server set to use file dates hides files older than the mark.
fn added_since<'a>(items: &'a [Item], mark: &str, uid: &str) -> (Vec<&'a Item>, String) {
    let since = mark.split_once('|').filter(|(u, _)| *u == uid).map(|(_, d)| d);
    let new = match since {
        Some(s) => items.iter().filter(|i| i.date_created.as_deref().is_some_and(|d| d > s)).collect(),
        None => Vec::new(),
    };
    // Never move the mark back (the newest item may have been deleted).
    let newest = items.iter().filter_map(|i| i.date_created.as_deref()).max().max(since);
    (new, newest.map(|d| format!("{uid}|{d}")).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_only_what_was_added_after_the_mark() {
        let item = |d: &str| Item { date_created: Some(d.into()), ..Default::default() };
        let items = [item("2026-03"), item("2026-02")];
        // First look, and another user's mark: silent.
        for mark in ["", "other|2026-01"] {
            let (new, keep) = added_since(&items, mark, "u");
            assert!(new.is_empty());
            assert_eq!(keep, "u|2026-03");
        }
        let (new, keep) = added_since(&items, "u|2026-02", "u");
        assert_eq!((new.len(), keep.as_str()), (1, "u|2026-03"));
        let (new, keep) = added_since(&items[1..], "u|2026-03", "u");
        assert_eq!((new.len(), keep.as_str()), (0, "u|2026-03"));
    }
}

// ---------------------------------------------------------------- tray icon

#[cfg(windows)]
thread_local! {
    static TRAY: std::cell::RefCell<Option<tray_icon::TrayIcon>> = const { std::cell::RefCell::new(None) };
}

/// Brings the window back from the tray (or from minimised).
pub fn show_window(ui: &AppWindow) {
    let _ = ui.show();
    platform::bring_to_front(ui.window());
}

#[cfg(windows)]
/// Wires the tray's click / menu events to the window. Called once at startup.
pub fn init_tray_events(weak: Weak<AppWindow>) {
    let open = {
        let weak = weak.clone();
        move || {
            let weak = weak.clone();
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(ui) = weak.upgrade() {
                    show_window(&ui);
                }
            });
        }
    };
    let open2 = open.clone();
    tray_icon::TrayIconEvent::set_event_handler(Some(move |e: tray_icon::TrayIconEvent| {
        if let tray_icon::TrayIconEvent::Click { button: tray_icon::MouseButton::Left, button_state: tray_icon::MouseButtonState::Up, .. } = e {
            open2();
        }
    }));
    tray_icon::menu::MenuEvent::set_event_handler(Some(move |e: tray_icon::menu::MenuEvent| match e.id.0.as_str() {
        "open" => open(),
        "quit" => {
            let _ = slint::invoke_from_event_loop(|| {
                let _ = slint::quit_event_loop();
            });
        }
        _ => {}
    }));
}

const INSTANCE_ADDR: &str = "127.0.0.1:47836";

/// Only one Foyer runs at a time (it owns the tray icon). Returns the lock to keep for the life
/// of the process, or None when another copy is already running, which has been told to show
/// its window. After an update restart (`wait`) the old copy is given time to finish closing.
pub fn single_instance(wait: bool) -> Option<std::net::TcpListener> {
    use std::io::Write;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(if wait { 30 } else { 0 });
    loop {
        match std::net::TcpListener::bind(INSTANCE_ADDR) {
            Ok(l) => return Some(l),
            Err(_) if wait && std::time::Instant::now() < deadline => std::thread::sleep(std::time::Duration::from_millis(200)),
            Err(_) => {
                return match std::net::TcpStream::connect_timeout(&INSTANCE_ADDR.parse().unwrap(), std::time::Duration::from_secs(1)) {
                    Ok(mut s) => {
                        let _ = s.write_all(b"show");
                        None
                    }
                    // Something else holds the port: don't block startup over it.
                    Err(_) => std::net::TcpListener::bind("127.0.0.1:0").ok(),
                };
            }
        }
    }
}

/// Raises the window whenever a second launch knocks.
pub fn serve_instance(listener: std::net::TcpListener, weak: Weak<AppWindow>) {
    let Ok(listener) = listener.try_clone() else { return };
    std::thread::spawn(move || {
        for _ in listener.incoming().flatten() {
            let weak = weak.clone();
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(ui) = weak.upgrade() {
                    show_window(&ui);
                }
            });
        }
    });
}

/// Shows or removes the tray icon. Must run on the UI thread.
#[cfg(windows)]
pub fn set_tray(on: bool) {
    TRAY.with(|t| {
        let mut t = t.borrow_mut();
        if !on {
            *t = None;
            return;
        }
        if t.is_some() {
            return;
        }
        use tray_icon::menu::{Menu, MenuItem, PredefinedMenuItem};
        let menu = Menu::new();
        let _ = menu.append_items(&[&MenuItem::with_id("open", "Open Foyer", true, None), &PredefinedMenuItem::separator(), &MenuItem::with_id("quit", "Quit", true, None)]);
        let icon = image::load_from_memory(include_bytes!("../assets/app.png")).ok().and_then(|img| {
            let rgba = img.resize(64, 64, image::imageops::FilterType::Lanczos3).to_rgba8();
            let (w, h) = rgba.dimensions();
            tray_icon::Icon::from_rgba(rgba.into_raw(), w, h).ok()
        });
        let mut b = tray_icon::TrayIconBuilder::new().with_menu(Box::new(menu)).with_menu_on_left_click(false).with_tooltip("Foyer");
        if let Some(i) = icon {
            b = b.with_icon(i);
        }
        match b.build() {
            Ok(icon) => *t = Some(icon),
            Err(e) => applog(&format!("tray icon failed: {e}")),
        }
    });
}

/// No tray icon outside Windows (Android has its own notification area).
#[cfg(not(windows))]
pub fn init_tray_events(_weak: Weak<AppWindow>) {}

#[cfg(not(windows))]
pub fn set_tray(_on: bool) {}
