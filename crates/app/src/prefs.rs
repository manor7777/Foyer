//! Playback speed, "Play next" timing, subtitle look and the download network choice.

use super::*;
use foyer_core::{NEXT_PROMPT_SECS, PRELOAD_SECS, SPEEDS};
use std::cell::Cell;
use std::sync::atomic::AtomicUsize;

/// The audio menu's speed row.
pub const SPEED_ROW: i32 = -30;
/// Index into SPEEDS. Kept while Foyer runs, so the next episode plays at the same speed.
static SPEED: AtomicUsize = AtomicUsize::new(0);
/// What the player thread needs from the settings, refreshed on every change.
static CHOSEN: Mutex<(Vec<(&'static str, String)>, usize, usize)> = Mutex::new((Vec::new(), 0, 0));

fn speed() -> f64 {
    SPEEDS[SPEED.load(Ordering::Relaxed) % SPEEDS.len()]
}

/// A time of day the way the clock setting shows it, such as "9:42pm" or "21:42".
pub fn time_of_day(t: chrono::DateTime<chrono::Local>, h24: bool) -> String {
    t.format(if h24 { "%H:%M" } else { "%-I:%M%P" }).to_string()
}

thread_local! {
    /// The end time on screen, in seconds since 1970.
    static ENDS: Cell<Option<f64>> = const { Cell::new(None) };
    /// Seconds left of the film or episode whose page is open.
    static DETAIL_LEFT: Cell<Option<i64>> = const { Cell::new(None) };
}

/// Shows when the video will end. Called with every report from the player and by the clock, which goes on while paused.
pub fn refresh_ends(ui: &AppWindow) {
    let now = chrono::Local::now();
    let dur = if ui.get_playing() && !ui.get_player_live() { ui.get_player_dur() } else { 0.0 };
    let end = foyer_core::ends_at(now.timestamp_millis() as f64 / 1000.0, ui.get_player_pos() as f64, dur as f64, speed(), ENDS.get());
    ENDS.set(end);
    let text = end
        .and_then(|e| chrono::DateTime::from_timestamp(e as i64, 0))
        .map_or(String::new(), |e| format!("Ends at {}", time_of_day(e.with_timezone(&chrono::Local), ui.get_clock_24h())));
    if ui.get_player_ends().as_str() != text {
        ui.set_player_ends(text.into());
    }
}

/// On a film's or episode's page: when it would end if started now, `left` seconds before its end.
pub fn show_detail_ends(ui: &AppWindow, left: Option<i64>) {
    DETAIL_LEFT.set(left);
    refresh_detail_ends(ui);
}

/// Called by the clock, so the time stays right while the page is open.
pub fn refresh_detail_ends(ui: &AppWindow) {
    let text = DETAIL_LEFT.get().map_or(String::new(), |left| {
        format!("Ends at {}", time_of_day(chrono::Local::now() + chrono::Duration::seconds(left), ui.get_clock_24h()))
    });
    if ui.get_detail_ends().as_str() != text {
        ui.set_detail_ends(text.into());
    }
}

pub fn speed_row() -> TrackRow {
    TrackRow { id: SPEED_ROW, label: format!("Speed: {}×  (press to change)", speed()).into(), selected: speed() != 1.0 }
}

pub fn player_options(live: bool) -> Vec<(&'static str, String)> {
    let mut out = CHOSEN.lock().unwrap().0.clone();
    if !live && speed() != 1.0 {
        out.push(("speed", speed().to_string()));
    }
    out
}

/// Seconds before the end at which "Play next" appears when no credits are marked; 0 = at the end.
pub fn next_lead() -> f64 {
    NEXT_PROMPT_SECS[CHOSEN.lock().unwrap().1.min(NEXT_PROMPT_SECS.len() - 1)]
}

/// Seconds before the end at which the next episode starts loading.
pub fn preload_lead() -> f64 {
    PRELOAD_SECS[CHOSEN.lock().unwrap().2.min(PRELOAD_SECS.len() - 1)]
}

fn remember(cfg: &Config) {
    *CHOSEN.lock().unwrap() = (cfg.subtitle_options(), cfg.next_prompt, cfg.preload_lead);
}

/// A PIN is a courtesy lock for a shared screen, not protection from someone with the files.
fn pin_hash(profile: &SavedServer, pin: &str) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(format!("{}|{}|{pin}", profile.url, profile.user_id)).iter().map(|b| format!("{b:02x}")).collect()
}

/// Ids behind the names in the "Add to playlist" dialog.
static PLAYLISTS: Mutex<Vec<String>> = Mutex::new(Vec::new());

pub fn init(ui: &AppWindow, ctx: &Ctx) {
    let g = ui.global::<Prefs>();
    let c = ctx.clone();
    g.on_request_4k(move || c.sr_request_4k());
    let c = ctx.clone();
    g.on_playlist_open(move |id| c.playlist_open(id.to_string()));
    let c = ctx.clone();
    g.on_playlist_add(move |i| c.playlist_put(Some(i), String::new()));
    let c = ctx.clone();
    g.on_playlist_new(move |name| c.playlist_put(None, name.trim().to_string()));
    let c = ctx.clone();
    g.on_pin_enter(move |pin| {
        let Some(ui) = c.ui.upgrade() else { return };
        let g = ui.global::<Prefs>();
        let i = g.get_pin_for();
        let right = c.st.lock().unwrap().cfg.servers.get(i.max(0) as usize).is_some_and(|s| s.pin == pin_hash(s, &pin));
        if right {
            g.set_pin_for(-1);
            c.switch_now(i);
        } else {
            g.set_pin_error("That PIN isn't right.".into());
        }
    });
    let c = ctx.clone();
    g.on_pw_change(move |current, new, again| c.change_password(current.to_string(), new.to_string(), again.to_string()));
    let c = ctx.clone();
    g.on_pw_plex(move || {
        if let Err(e) = crate::platform::open_link("https://app.plex.tv/desktop/#!/settings/account") {
            if let Some(ui) = c.ui.upgrade() {
                c.show_toast(&ui, e);
            }
        }
    });
    let c = ctx.clone();
    g.on_pin_set(move |pin| {
        let pin = pin.trim().to_string();
        c.update_cfg(|cfg| {
            let (url, user) = (cfg.server.clone(), cfg.user_id.clone());
            if let Some(s) = cfg.servers.iter_mut().find(|s| s.url == url && s.user_id == user) {
                s.pin = if pin.is_empty() { String::new() } else { pin_hash(s, &pin) };
            }
        });
        if let Some(ui) = c.ui.upgrade() {
            c.show_toast(&ui, if pin.is_empty() { "PIN removed.".into() } else { "PIN set for this profile.".into() });
        }
    });
    {
        let s = ctx.st.lock().unwrap();
        remember(&s.cfg);
        g.set_wifi_only(s.cfg.wifi_only_downloads);
        g.set_downloads_index(s.cfg.downloads_at_once.clamp(1, 4) as i32 - 1);
        g.set_smart_index(s.cfg.smart_downloads as i32);
        g.set_smart_remove(s.cfg.smart_remove_watched);
        g.set_storage_index(s.cfg.storage_limit as i32);
        g.set_next_index(s.cfg.next_prompt as i32);
        g.set_preload_index(s.cfg.preload_lead.min(PRELOAD_SECS.len() - 1) as i32);
        g.set_sub_size(s.cfg.sub_size as i32);
        g.set_sub_colour(s.cfg.sub_colour as i32);
        g.set_sub_box(s.cfg.sub_box);
    }
    let c = ctx.clone();
    g.on_changed(move || {
        let Some(ui) = c.ui.upgrade() else { return };
        let g = ui.global::<Prefs>();
        c.update_cfg(|cfg| {
            cfg.wifi_only_downloads = g.get_wifi_only();
            cfg.downloads_at_once = (g.get_downloads_index().clamp(0, 3) + 1) as usize;
            cfg.smart_downloads = (g.get_smart_index().max(0) as usize).min(foyer_core::SMART_EPISODES.len() - 1);
            cfg.smart_remove_watched = g.get_smart_remove();
            cfg.storage_limit = (g.get_storage_index().max(0) as usize).min(foyer_core::STORAGE_LIMITS_GB.len() - 1);
            cfg.next_prompt = g.get_next_index().max(0) as usize;
            cfg.preload_lead = (g.get_preload_index().max(0) as usize).min(PRELOAD_SECS.len() - 1);
            cfg.sub_size = g.get_sub_size().max(0) as usize;
            cfg.sub_colour = g.get_sub_colour().max(0) as usize;
            cfg.sub_box = g.get_sub_box();
        });
        remember(&c.st.lock().unwrap().cfg);
    });
}

impl Ctx {
    /// Settings > Account > Password: changes the media server password (Emby and Jellyfin).
    fn change_password(&self, current: String, new: String, again: String) {
        let Some(ui) = self.ui.upgrade() else { return };
        let g = ui.global::<Prefs>();
        if new.is_empty() {
            g.set_pw_error("Type a new password.".into());
            return;
        }
        if new != again {
            g.set_pw_error("The new passwords don't match.".into());
            return;
        }
        let Some((client, uid)) = self.session() else { return };
        g.set_pw_busy(true);
        g.set_pw_error("".into());
        let ctx = self.clone();
        self.rt.spawn(async move {
            let res = client.change_password(&uid, &current, &new).await;
            let _ = slint::invoke_from_event_loop(move || {
                let Some(ui) = ctx.ui.upgrade() else { return };
                let g = ui.global::<Prefs>();
                g.set_pw_busy(false);
                match res {
                    Ok(()) => {
                        g.set_pw_open(false);
                        ctx.show_toast(&ui, "Password changed.".into());
                    }
                    Err(e) => g.set_pw_error(e.to_string().into()),
                }
            });
        });
    }

    fn playlist_open(&self, item: String) {
        let (Some((client, uid)), Some(ui)) = (self.session(), self.ui.upgrade()) else { return };
        let g = ui.global::<Prefs>();
        g.set_playlists(ModelRc::new(VecModel::default()));
        PLAYLISTS.lock().unwrap().clear();
        g.set_playlist_for(item.into());
        let ctx = self.clone();
        self.rt.spawn(async move {
            let list = client.playlists(&uid).await;
            let _ = slint::invoke_from_event_loop(move || {
                let Some(ui) = ctx.ui.upgrade() else { return };
                match list {
                    Ok(list) => {
                        *PLAYLISTS.lock().unwrap() = list.iter().map(|p| p.id.clone()).collect();
                        let names: Vec<SharedString> = list.iter().map(|p| p.name.as_str().into()).collect();
                        ui.global::<Prefs>().set_playlists(ModelRc::new(VecModel::from(names)));
                    }
                    Err(e) => ctx.show_toast(&ui, format!("Couldn't load playlists: {e}")),
                }
            });
        });
    }

    /// Adds the chosen item to playlist number `index`, or to a new one called `name`.
    fn playlist_put(&self, index: Option<i32>, name: String) {
        let (Some((client, uid)), Some(ui)) = (self.session(), self.ui.upgrade()) else { return };
        let g = ui.global::<Prefs>();
        let item = g.get_playlist_for().to_string();
        let playlist = index.and_then(|i| PLAYLISTS.lock().unwrap().get(i.max(0) as usize).cloned());
        if playlist.is_none() && name.is_empty() {
            return;
        }
        g.set_playlist_for("".into());
        let ctx = self.clone();
        self.rt.spawn(async move {
            let done = match &playlist {
                Some(p) => client.playlist_add(&uid, p, &item).await,
                None => client.playlist_new(&uid, &name, &item).await,
            };
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(ui) = ctx.ui.upgrade() {
                    ctx.show_toast(&ui, match done {
                        Ok(()) => "Added to the playlist.".into(),
                        Err(e) => format!("Couldn't add it: {e}"),
                    });
                }
            });
        });
    }

    /// Steps to the next speed and updates the menu row.
    pub fn next_speed(&self) {
        SPEED.fetch_add(1, Ordering::Relaxed);
        self.send_control(player::Control::SetSpeed(speed()));
        if let Some(ui) = self.ui.upgrade() {
            let rows: Vec<TrackRow> = ui.get_audio_tracks().iter().map(|r| if r.id == SPEED_ROW { speed_row() } else { r }).collect();
            ui.set_audio_tracks(ModelRc::new(VecModel::from(rows)));
            refresh_ends(&ui);
        }
    }
}
