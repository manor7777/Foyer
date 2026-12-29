//! Settings (config.json), where Foyer keeps its files, and the home-row order.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::OnceLock;

static BASE: OnceLock<PathBuf> = OnceLock::new();

/// Called once at start-up with the folder the OS keeps app data in (`%APPDATA%`, or the app's
/// files folder on Android).
pub fn set_data_base(base: PathBuf) {
    let _ = BASE.set(base);
}

/// Foyer's own data folder.
pub fn data_dir() -> PathBuf {
    let base = BASE.get().cloned().unwrap_or_else(std::env::temp_dir);
    let dir = base.join("Foyer");
    // Carry over settings and sign-in from the pre-rename folder.
    let old = base.join("EmbyRevived");
    if !dir.exists() && old.exists() {
        let _ = std::fs::rename(&old, &dir);
    }
    dir
}

/// How the picture fills the screen. `mode`: 0 original shape, 1 fill (crop the edges), 2 stretch,
/// 3 force 16:9, 4 force 4:3, 5 force 2.39:1, 6 force 1.85:1. `zoom` is a percentage (100 = none).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Picture {
    #[serde(default)]
    pub mode: u8,
    #[serde(default = "hundred")]
    pub zoom: i32,
}

fn hundred() -> i32 {
    100
}

impl Default for Picture {
    fn default() -> Self {
        Picture { mode: 0, zoom: 100 }
    }
}

impl Picture {
    pub fn is_default(&self) -> bool {
        *self == Picture::default()
    }
}

/// A series the user asked to be told about. `known` is every episode id seen so far.
#[derive(Serialize, Deserialize, Clone, Default)]
pub struct Follow {
    pub id: String,
    pub name: String,
    pub known: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct Hide {
    pub id: String,
    pub name: String,
}


fn yes() -> bool {
    true
}

/// How many upcoming episodes smart downloads keep per series (the settings list follows this order).
pub const SMART_EPISODES: [usize; 4] = [0, 1, 3, 5];
/// Offline storage limits in GB (0 = none).
pub const STORAGE_LIMITS_GB: [u64; 6] = [0, 5, 10, 25, 50, 100];

// Container-level default: any field missing from an older config.json falls back to its default,
// so adding a setting can never make an existing file unreadable.
#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Config {
    /// The active server (mirrors its entry in `servers`).
    pub server: String,
    #[serde(default)]
    pub kind: emby_api::Kind,
    /// Show the server switcher in the sidebar and keep several servers signed in.
    #[serde(default)]
    pub multi_server: bool,
    #[serde(default)]
    pub servers: Vec<SavedServer>,
    pub user_id: String,
    pub user_name: String,
    pub token: String,
    pub device_id: String,
    #[serde(default)]
    pub search_history: Vec<String>,
    /// "" = never chosen (Original/direct); "auto"; "direct"; or a preset bitrate in bps.
    #[serde(default)]
    pub quality: String,
    #[serde(default = "yes")]
    pub autoplay_next: bool,
    /// Show the time of day in the player's top-right corner.
    #[serde(default = "yes")]
    pub show_clock: bool,
    /// Decorations during UK holidays. The switch is only offered during one, but the choice is kept for all of them.
    #[serde(default = "yes")]
    pub seasonal: bool,
    /// Show the clock only while the player controls are showing (paused or hovered).
    #[serde(default)]
    pub clock_with_controls: bool,
    /// Size of the clock while the controls are hidden: 0 small (the normal size), 1 medium, 2 large, 3 extra large.
    #[serde(default)]
    pub clock_size: usize,
    /// 24-hour clock instead of 12-hour (e.g. 17:05 rather than 5:05pm).
    #[serde(default)]
    pub clock_24h: bool,
    /// Light vibration on taps and pull to refresh (Android).
    #[serde(default = "yes")]
    pub haptics: bool,
    #[serde(default)]
    pub auto_skip_intro: bool,
    /// Seconds the rewind / skip-forward buttons and arrow keys jump.
    #[serde(default = "default_rewind_secs")]
    pub rewind_secs: i32,
    #[serde(default = "default_forward_secs")]
    pub forward_secs: i32,
    #[serde(default = "yes")]
    pub hw_decode: bool,
    #[serde(default)]
    pub hw_mode: usize,
    /// Volume levelling while playing: 0 off (the default), 1 level, 2 compress. Stays as chosen.
    #[serde(default)]
    pub audio_level: usize,
    #[serde(default)]
    pub always_on_top: bool,
    /// Index into SUB_LANGS.
    #[serde(default)]
    pub sub_lang: usize,
    /// The subtitle language last picked on a detail page (3-letter code), or "off"; empty = no preference.
    #[serde(default)]
    pub sub_pref: String,
    /// Picture fit chosen in the player, per series (or per movie / video id): kept until changed.
    #[serde(default)]
    pub pictures: BTreeMap<String, Picture>,
    /// A version picked instead of the server's default, per series (or movie) id: "position:name",
    /// where name is the part of the file name that tells the versions apart (such as "3D").
    #[serde(default)]
    pub versions: BTreeMap<String, String>,
    /// 0 solid, 1 Mica, 2 Acrylic.
    #[serde(default)]
    pub material: usize,
    /// 0 = follow the Windows accent colour, 1 = the picked colour below.
    #[serde(default = "default_accent_mode")]
    pub accent_mode: usize,
    /// Picked accent colour as 0xRRGGBB.
    #[serde(default = "default_accent_rgb")]
    pub accent_rgb: u32,
    /// Use the accent colour exactly as picked instead of softening it to suit the theme.
    #[serde(default)]
    pub accent_exact: bool,
    /// Keep the sidebar expanded at any window size.
    #[serde(default)]
    pub nav_pinned: bool,
    /// The TV layout, full screen, on a computer (Windows and Linux).
    #[serde(default)]
    pub tv_mode: bool,
    /// Posters side by side in the TV layout (index into TV_ACROSS).
    #[serde(default = "default_tv_across")]
    pub tv_across: usize,
    /// Fade the background to a hovered poster's banner art.
    #[serde(default)]
    pub hover_backdrop: bool,
    /// Where "Download as file" saves to (desktop). Empty = Downloads\Foyer.
    #[serde(default)]
    pub download_dir: String,
    /// Library sort order (index into SORTS).
    #[serde(default)]
    pub library_sort: usize,
    #[serde(default)]
    pub seerr_enabled: bool,
    #[serde(default)]
    pub seerr_url: String,
    /// Seerr session cookie (the only credential kept; no password or API key).
    #[serde(default)]
    pub seerr_cookie: String,
    /// Home rows the user switched off: continue, nextup, requests, media, latest.
    #[serde(default)]
    pub hidden_rows: Vec<String>,
    #[serde(default)]
    pub row_order: Vec<String>,
    #[serde(default = "yes")]
    pub notify_enabled: bool,
    #[serde(default = "yes")]
    pub notify_movies: bool,
    #[serde(default = "yes")]
    pub notify_windows: bool,
    /// What a requested series alerts about unless it has its own setting (movies: `notify_movies`).
    pub request_alert: crate::alerts::Alert,
    /// Other people's requests are listed and alerted like your own.
    pub notify_others: bool,
    /// Titles given their own setting on the Manage alerts page.
    pub title_rules: Vec<crate::alerts::TitleRule>,
    /// Index into seerr::NOTIFY_INTERVALS (minutes).
    #[serde(default = "default_notify_interval")]
    pub notify_interval: usize,
    #[serde(default = "yes")]
    pub notify_issues: bool,
    #[serde(default = "yes")]
    pub notify_my_issues: bool,
    /// Announce every movie and episode added to the server, followed or not.
    #[serde(default)]
    pub notify_anything: bool,
    /// "user id|date added" of the newest title already seen by that check; empty = start afresh.
    #[serde(default)]
    pub new_mark: String,
    /// Look for a newer release when Foyer starts.
    #[serde(default = "yes")]
    pub update_check: bool,
    /// Install it automatically (applies on the next start).
    #[serde(default = "yes")]
    pub update_install: bool,
    #[serde(default)]
    pub debug_logging: bool,
    /// Closing the window hides it to the tray icon instead of quitting.
    #[serde(default)]
    pub close_to_tray: bool,
    /// Index into CARD_SCALES; 2 = default size.
    #[serde(default = "default_card_scale")]
    pub card_scale: usize,
    #[serde(default)]
    pub card_auto: bool,
    /// Index into UI_SCALES; 2 = 100%.
    #[serde(default = "default_ui_scale")]
    pub ui_scale: usize,
    /// Last window size (physical pixels) and whether it was maximised.
    #[serde(default)]
    pub win_w: u32,
    #[serde(default)]
    pub win_h: u32,
    #[serde(default)]
    pub win_max: bool,
    /// Series the user wants new-episode notifications for.
    #[serde(default)]
    pub followed: Vec<Follow>,
    /// Blank the episode descriptions of unwatched episodes.
    pub hide_spoilers: bool,
    /// Detail pages: the description sits behind an info icon instead of on the page.
    #[serde(default)]
    pub desc_icon: bool,
    /// Take a title off the Seerr watchlist once it has been watched.
    pub watchlist_autoremove: bool,
    /// Show when a series' next episode airs (asks TVmaze).
    #[serde(default = "yes")]
    pub next_air: bool,
    /// Last Emby server version we announced an update for.
    pub server_update_seen: String,
    /// Switch the screen to a refresh rate that suits the video while it plays full screen.
    pub match_refresh: bool,
    /// Windows: take remote presses from a Pulse-Eight USB-CEC adapter.
    pub cec: bool,
    /// Android: keep checking for notifications while Foyer is closed.
    #[serde(default = "yes")]
    pub background_notify: bool,
    /// Android: start and resume downloads only on an unmetered network.
    pub wifi_only_downloads: bool,
    /// How many files download at the same time (1 to 4).
    pub downloads_at_once: usize,
    /// Smart downloads: keep the next unwatched episodes of series you already keep offline
    /// (index into SMART_EPISODES; 0 = off).
    pub smart_downloads: usize,
    /// Smart downloads: delete an offline episode once you have watched it.
    pub smart_remove_watched: bool,
    /// Most space offline downloads may use (index into STORAGE_LIMITS_GB; 0 = no limit).
    pub storage_limit: usize,
    /// When "Play next" appears if the server marked no credits (index into NEXT_PROMPT_SECS).
    pub next_prompt: usize,
    /// How long before the end the next episode starts loading (index into PRELOAD_SECS).
    pub preload_lead: usize,
    /// The roulette card at the end of Home's banner.
    pub roulette: bool,
    /// Plain-text subtitles: size (index into SUB_SCALES), colour (into SUB_COLOURS) and a box behind them.
    pub sub_size: usize,
    pub sub_colour: usize,
    pub sub_box: bool,
    /// Titles hidden from every list.
    pub hidden_items: Vec<Hide>,
    /// Movies, series and seasons removed from Continue Watching / Next Up.
    pub cw_hidden: Vec<Hide>,
}

/// Seconds before the end; 0 = only once the video has ended.
pub const NEXT_PROMPT_SECS: [f64; 5] = [40.0, 20.0, 60.0, 90.0, 0.0];
/// Seconds before the end of an episode (the settings list follows this order).
pub const PRELOAD_SECS: [f64; 5] = [30.0, 60.0, 120.0, 180.0, 240.0];
pub const SUB_SCALES: [f64; 4] = [0.75, 1.0, 1.3, 1.65];
pub const SUB_COLOURS: [&str; 3] = ["#FFFFFF", "#FFE45C", "#BFBFBF"];
pub const SPEEDS: [f64; 5] = [1.0, 1.25, 1.5, 2.0, 0.75];

impl Config {
    /// The mpv options for the chosen subtitle look. Picture subtitles (PGS, VobSub) can't be restyled.
    pub fn subtitle_options(&self) -> Vec<(&'static str, String)> {
        let mut out = vec![
            ("sub-scale", SUB_SCALES[self.sub_size.min(SUB_SCALES.len() - 1)].to_string()),
            ("sub-color", SUB_COLOURS[self.sub_colour.min(SUB_COLOURS.len() - 1)].to_string()),
        ];
        if self.sub_box {
            // Older mpv draws a box from the back colour alone; newer ones need the style named too.
            out.push(("sub-back-color", "#B0000000".to_string()));
            out.push(("sub-border-style", "background-box".to_string()));
        }
        out
    }
}

pub const CARD_SCALES: [f32; 5] = [0.6, 0.8, 1.0, 1.15, 1.3];

/// The whole interface, on top of the system's display scale.
pub const UI_SCALES: [f32; 5] = [0.75, 0.85, 1.0, 1.1, 1.25];

/// The scale to use for a setting (an index into UI_SCALES) on a screen whose shorter side is `short_side` units
/// (Android's dp; None on a desktop). Below 340 units wide, rows of buttons run off a phone's screen, so enlarging
/// stops there; the normal size is never reduced.
pub fn fitting_ui_scale(setting: usize, short_side: Option<f32>) -> f32 {
    let scale = UI_SCALES[setting.min(UI_SCALES.len() - 1)];
    short_side.map_or(scale, |w| scale.min((w / 340.0).max(1.0)))
}

/// The size the TV layout is drawn for, in logical pixels (what a 1080p or 4K TV gives an Android app).
pub const TV_SCREEN: (f32, f32) = (960.0, 540.0);

/// Posters side by side in the TV layout.
pub const TV_ACROSS: [i32; 3] = [5, 6, 7];

fn default_tv_across() -> usize {
    1
}

/// A computer's TV mode: the interface scale that gives a window of `size` units the room of a TV, times the chosen
/// interface size.
pub fn tv_ui_scale(setting: usize, size: (f32, f32)) -> f32 {
    let fit = (size.0 / TV_SCREEN.0).min(size.1 / TV_SCREEN.1);
    (fit * UI_SCALES[setting.min(UI_SCALES.len() - 1)]).clamp(0.5, 8.0)
}

fn default_ui_scale() -> usize {
    2
}

fn default_card_scale() -> usize {
    2
}

fn default_notify_interval() -> usize {
    1
}

fn default_rewind_secs() -> i32 {
    10
}

fn default_forward_secs() -> i32 {
    30
}

/// Choices offered in Settings for the rewind / skip-forward step.
/// After this many episodes autoplay in a row, stop and ask whether you're still watching.
pub const AUTOPLAY_STREAK_LIMIT: u32 = 5;

pub const SKIP_STEPS: [i32; 7] = [5, 10, 15, 30, 45, 60, 90];

pub fn skip_step_index(secs: i32) -> i32 {
    SKIP_STEPS.iter().position(|&v| v == secs).unwrap_or(1) as i32
}

static DEFAULT_ACCENT_MODE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(1);

/// Platforms with a system accent (Windows, Android's Material You) make "follow the system" the
/// default for new installs. Call before loading the config.
pub fn set_default_accent_mode(mode: usize) {
    DEFAULT_ACCENT_MODE.store(mode, std::sync::atomic::Ordering::Relaxed);
}

fn default_accent_mode() -> usize {
    DEFAULT_ACCENT_MODE.load(std::sync::atomic::Ordering::Relaxed)
}

fn default_accent_rgb() -> u32 {
    0xC9A96A
}

impl Default for Config {
    fn default() -> Self {
        Config {
            server: String::new(),
            kind: emby_api::Kind::Emby,
            multi_server: false,
            servers: Vec::new(),
            user_id: String::new(),
            user_name: String::new(),
            token: String::new(),
            device_id: String::new(),
            search_history: Vec::new(),
            quality: String::new(),
            autoplay_next: true,
            show_clock: true,
            seasonal: true,
            clock_24h: false,
            haptics: true,
            clock_with_controls: false,
            clock_size: 0,
            hw_decode: true,
            auto_skip_intro: false,
            rewind_secs: default_rewind_secs(),
            forward_secs: default_forward_secs(),
            hw_mode: 0,
            audio_level: 0,
            always_on_top: false,
            sub_lang: 0,
            sub_pref: String::new(),
            pictures: BTreeMap::new(),
            versions: BTreeMap::new(),
            material: 0,
            accent_mode: default_accent_mode(),
            accent_rgb: default_accent_rgb(),
            accent_exact: false,
            nav_pinned: false,
            tv_mode: false,
            tv_across: default_tv_across(),
            hover_backdrop: false,
            download_dir: String::new(),
            library_sort: 0,
            seerr_enabled: false,
            seerr_url: String::new(),
            seerr_cookie: String::new(),
            hidden_rows: Vec::new(),
            row_order: Vec::new(),
            notify_enabled: true,
            notify_movies: true,
            notify_windows: true,
            request_alert: Default::default(),
            notify_others: false,
            title_rules: Vec::new(),
            notify_interval: default_notify_interval(),
            notify_issues: true,
            notify_my_issues: true,
            notify_anything: false,
            new_mark: String::new(),
            update_check: true,
            update_install: true,
            debug_logging: false,
            close_to_tray: false,
            card_scale: default_card_scale(),
            ui_scale: default_ui_scale(),
            card_auto: false,
            win_w: 0,
            win_h: 0,
            win_max: false,
            followed: Vec::new(),
            hide_spoilers: false,
            desc_icon: false,
            watchlist_autoremove: false,
            next_air: true,
            server_update_seen: String::new(),
            match_refresh: false,
            cec: false,
            background_notify: true,
            wifi_only_downloads: false,
            downloads_at_once: 2,
            smart_downloads: 0,
            smart_remove_watched: false,
            storage_limit: 0,
            next_prompt: 0,
            preload_lead: 3,
            roulette: false,
            sub_size: 1,
            sub_colour: 0,
            sub_box: false,
            hidden_items: Vec::new(),
            cw_hidden: Vec::new(),
        }
    }
}


#[derive(Serialize, Deserialize, Clone)]
pub struct SavedServer {
    pub kind: emby_api::Kind,
    pub url: String,
    pub user_id: String,
    pub user_name: String,
    pub token: String,
    /// Salted hash of the PIN asked for when switching to this profile; empty = none.
    #[serde(default)]
    pub pin: String,
}


/// The platform's way of locking a secret to this user account: (seal, open). None where there is none.
type Seal = fn(&str) -> Option<String>;
static SEALER: OnceLock<(Seal, Seal)> = OnceLock::new();

/// Called once at start-up, before the config is read.
pub fn set_secret_sealer(seal: Seal, open: Seal) {
    let _ = SEALER.set((seal, open));
}

const SEALED: &str = "sealed:";

fn secrets(c: &mut Config) -> impl Iterator<Item = &mut String> {
    [&mut c.token, &mut c.seerr_cookie].into_iter().chain(c.servers.iter_mut().map(|s| &mut s.token))
}

/// Anything that can't be sealed stays as it is, so a sign-in is never lost.
fn seal_secrets(c: &mut Config, seal: impl Fn(&str) -> Option<String>) {
    for s in secrets(c).filter(|s| !s.is_empty() && !s.starts_with(SEALED)) {
        if let Some(x) = seal(s) {
            *s = format!("{SEALED}{x}");
        }
    }
}

/// A value that can't be opened (another user or PC) is left sealed: the server rejects it and Foyer
/// asks to sign in again, and nothing is overwritten meanwhile.
fn open_secrets(c: &mut Config, open: impl Fn(&str) -> Option<String>) {
    for s in secrets(c) {
        if let Some(plain) = s.strip_prefix(SEALED).and_then(&open) {
            *s = plain;
        }
    }
}

pub fn load_config() -> Config {
    let path = data_dir().join("config.json");
    let mut c: Config = match std::fs::read_to_string(&path) {
        Ok(text) => match serde_json::from_str(&text) {
            Ok(c) => c,
            Err(e) => {
                // Never silently replace a file we couldn't read: keep it so nothing is lost.
                crate::log(&format!("config.json unreadable ({e}); kept as config.bad.json"));
                let _ = std::fs::copy(&path, data_dir().join("config.bad.json"));
                Config::default()
            }
        },
        Err(_) => Config::default(),
    };
    if let Some((_, open)) = SEALER.get() {
        open_secrets(&mut c, open);
    }
    if c.device_id.is_empty() {
        c.device_id = uuid::Uuid::new_v4().simple().to_string();
        save_config(&c);
    }
    c
}

pub fn save_config(c: &Config) {
    let _ = std::fs::create_dir_all(data_dir());
    let mut c = c.clone();
    if let Some((seal, _)) = SEALER.get() {
        seal_secrets(&mut c, seal);
    }
    if let Ok(s) = serde_json::to_string_pretty(&c) {
        let _ = write_atomic(&data_dir().join("config.json"), s.as_bytes());
    }
}

/// Writes `path` through a temporary file and a rename, so a crash or a killed background job (Android
/// stops them freely) can never leave a half-written file behind: readers see the old or the new one.
/// The file is readable by this user only (the settings hold the sign-in token, which is only sealed on
/// Windows).
pub fn write_atomic(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    // Each writer gets its own temporary file: two saving at once must not truncate each other's.
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(format!(".{}-{}.tmp", std::process::id(), NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    let tmp = std::path::PathBuf::from(tmp);
    let mut open = std::fs::OpenOptions::new();
    open.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        open.mode(0o600);
    }
    let written = open.open(&tmp).and_then(|mut f| f.write_all(bytes)).and_then(|_| std::fs::rename(&tmp, path));
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    written
}


pub const HOME_ROWS: [(&str, &str, &str); 6] = [
    ("media", "My Media", "Shortcuts to your libraries."),
    ("continue", "Continue Watching", "Shows what you were part-way through."),
    ("nextup", "Next Up", "The episode after the one you are on."),
    ("requests", "My requests", "Your recent Seerr requests with their status. Needs Requests to be enabled."),
    ("latest", "Recently added", "Titles added to each library on the server lately, whatever their age."),
    ("released", "Recently released", "Movies and shows with the newest release or air dates."),
];

/// The saved row order, with any rows it doesn't mention appended in the default order.
pub fn home_order(cfg: &Config) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    // Known rows only, each once (a hand-edited or merged file can repeat one anywhere in the list).
    for k in &cfg.row_order {
        if HOME_ROWS.iter().any(|r| r.0 == k.as_str()) && !out.contains(k) {
            out.push(k.clone());
        }
    }
    for (k, _, _) in HOME_ROWS {
        if !out.iter().any(|o| o == k) {
            out.push(k.to_string());
        }
    }
    out
}


impl Config {
    /// The setting a requested title has until it is given its own.
    pub fn request_default(&self, tv: bool) -> crate::alerts::Alert {
        use crate::alerts::Alert;
        match tv {
            true => self.request_alert,
            false if self.notify_movies => Alert::Once,
            false => Alert::Never,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;


    #[test]
    fn secrets_are_sealed_and_never_lost() {
        let mut c = Config { token: "t".into(), seerr_cookie: "k".into(), ..Default::default() };
        c.servers.push(SavedServer { kind: emby_api::Kind::Emby, url: "u".into(), user_id: "i".into(), user_name: "n".into(), token: "s".into(), pin: String::new() });
        let seal = |s: &str| Some(s.chars().rev().collect::<String>() + "!");
        let open = |s: &str| s.strip_suffix('!').map(|s| s.chars().rev().collect::<String>());
        seal_secrets(&mut c, seal);
        assert_eq!((c.token.as_str(), c.seerr_cookie.as_str(), c.servers[0].token.as_str()), ("sealed:t!", "sealed:k!", "sealed:s!"));
        seal_secrets(&mut c, seal); // never twice
        open_secrets(&mut c, |_| None); // can't be opened here: kept
        assert_eq!(c.token, "sealed:t!");
        open_secrets(&mut c, open);
        assert_eq!((c.token.as_str(), c.seerr_cookie.as_str(), c.servers[0].token.as_str()), ("t", "k", "s"));
        seal_secrets(&mut c, |_| None); // sealing failed: stays readable
        assert_eq!(c.token, "t");
    }

    #[test]
    fn enlarging_stops_where_a_phone_runs_out_of_width() {
        assert_eq!(fitting_ui_scale(4, None), 1.25);
        assert_eq!(fitting_ui_scale(4, Some(540.0)), 1.25); // TV
        assert!((fitting_ui_scale(4, Some(360.0)) - 360.0 / 340.0).abs() < 0.001);
        assert_eq!(fitting_ui_scale(2, Some(320.0)), 1.0);
        assert_eq!(fitting_ui_scale(0, Some(320.0)), 0.75);
        assert_eq!(fitting_ui_scale(99, None), 1.25);
    }

    #[test]
    fn settings_from_before_the_interface_size_keep_the_normal_one() {
        let mut v = serde_json::to_value(Config::default()).unwrap();
        v.as_object_mut().unwrap().remove("ui_scale");
        let c: Config = serde_json::from_value(v).unwrap();
        assert_eq!(UI_SCALES[c.ui_scale], 1.0);
    }

    #[test]
    fn home_rows_are_listed_once_each() {
        let cfg = Config { row_order: vec!["latest".into(), "media".into(), "latest".into(), "bogus".into()], ..Default::default() };
        let order = home_order(&cfg);
        assert_eq!(&order[..2], ["latest", "media"]);
        assert_eq!(order.len(), HOME_ROWS.len());
    }

    #[test]
    fn atomic_writes_replace_the_whole_file() {
        let dir = std::env::temp_dir().join(format!("foyer-atomic-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("state.json");
        write_atomic(&path, b"a much longer first version").unwrap();
        write_atomic(&path, b"short").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"short");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "no temporary file left");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn old_config_without_new_fields_still_loads() {
        let old = r#"{"server":"http://x:8096","user_id":"u","user_name":"n","token":"t","device_id":"d","debug_logging":true}"#;
        let c: Config = serde_json::from_str(old).expect("old config must still parse");
        assert_eq!(c.token, "t");
        assert!(c.debug_logging);
        assert_eq!(PRELOAD_SECS[c.preload_lead], 180.0);
        assert!(!c.roulette);
        assert!(c.seasonal);
        assert_eq!(c.hw_mode, 0);
        assert_eq!(c.audio_level, 0);
        assert!(c.row_order.is_empty());
        assert!(c.hw_decode && c.notify_issues);
    }
}
