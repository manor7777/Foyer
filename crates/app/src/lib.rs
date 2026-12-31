use emby_api::{Browse, Client, ImageKind, Item, MediaStream, User, TICKS_PER_SEC};
use serde::{Deserialize, Serialize};
use slint::{ComponentHandle, Image, Model, ModelRc, Rgba8Pixel, SharedPixelBuffer, SharedString, VecModel, Weak};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::runtime::Handle;
use tokio::sync::Semaphore;
use foyer_core::remote::Action;

slint::include_modules!();

/// Set while the server can't be reached and Foyer shows only what is downloaded.
static OFFLINE: AtomicBool = AtomicBool::new(false);
/// Haptic feedback switched on (Settings > Appearance); Android only does anything with it.
fn msg_is_new(s: &str) -> bool {
    s.ends_with(" NEW")
}

static HAPTICS: AtomicBool = AtomicBool::new(true);
/// When the running pull-to-refresh started, so the status is on screen long enough to read.
static PULL_STARTED: Mutex<Option<Instant>> = Mutex::new(None);

/// Set after each frame is drawn; the picture-in-picture resize waits for it so resizes don't queue up unpainted.
static FRAME_DRAWN: AtomicBool = AtomicBool::new(true);

/// Size (width << 32 | height, physical pixels) of the texture the video is drawn into during a picture-in-picture resize; 0 = not resizing.
static PIP_TEX: AtomicU64 = AtomicU64::new(0);

/// Timing of the picture-in-picture drag (microseconds), logged once a second while dragging so the slow part can be found.
struct Perf {
    on: AtomicBool,
    drag: AtomicBool,
    frames: AtomicU64,
    mpv_sum: AtomicU64,
    mpv_max: AtomicU64,
    draw_sum: AtomicU64,
    draw_max: AtomicU64,
    gap_sum: AtomicU64,
    gap_max: AtomicU64,
    steps: AtomicU64,
    swp_sum: AtomicU64,
    swp_max: AtomicU64,
}
static PERF: Perf = Perf {
    on: AtomicBool::new(false),
    drag: AtomicBool::new(false),
    frames: AtomicU64::new(0),
    mpv_sum: AtomicU64::new(0),
    mpv_max: AtomicU64::new(0),
    draw_sum: AtomicU64::new(0),
    draw_max: AtomicU64::new(0),
    gap_sum: AtomicU64::new(0),
    gap_max: AtomicU64::new(0),
    steps: AtomicU64::new(0),
    swp_sum: AtomicU64::new(0),
    swp_max: AtomicU64::new(0),
};

fn perf_add(sum: &AtomicU64, max: &AtomicU64, d: Duration) {
    let us = d.as_micros() as u64;
    sum.fetch_add(us, Ordering::Relaxed);
    max.fetch_max(us, Ordering::Relaxed);
}

/// One line with the averages and worst cases since the last one, then starts over.
fn perf_report() {
    let g = |a: &AtomicU64| a.swap(0, Ordering::Relaxed);
    let (frames, steps) = (g(&PERF.frames).max(1), g(&PERF.steps).max(1));
    dlog(&format!(
        "video draw: {} frames, {} resize steps; ms avg/max: mpv render {:.1}/{:.1}, whole draw {:.1}/{:.1}, between frames {:.1}/{:.1}, SetWindowPos {:.1}/{:.1}",
        frames,
        steps,
        g(&PERF.mpv_sum) as f64 / frames as f64 / 1000.0,
        g(&PERF.mpv_max) as f64 / 1000.0,
        g(&PERF.draw_sum) as f64 / frames as f64 / 1000.0,
        g(&PERF.draw_max) as f64 / 1000.0,
        g(&PERF.gap_sum) as f64 / frames as f64 / 1000.0,
        g(&PERF.gap_max) as f64 / 1000.0,
        g(&PERF.swp_sum) as f64 / steps as f64 / 1000.0,
        g(&PERF.swp_max) as f64 / 1000.0,
    ));
}

#[cfg(windows)]
mod engine;
mod platform;
mod update;
mod seerr;
mod notes;
mod airing;
mod alerts;
mod hide;
mod cardmenu;
mod cast;
mod downloads;
mod thumbs;
mod offline_sync;
mod prefs;
mod queue;
mod roulette;
mod season;
mod setup;
mod shuffle;
#[doc(hidden)]
pub use roulette::sample_art as roulette_sample;
pub use season::show as show_season;
mod dvr;
mod tvnav;
mod sysmedia;
#[cfg(windows)]
mod media;
/// Windows-only media flyout / media keys; nothing to do elsewhere.
#[cfg(not(windows))]
mod media {
    use crate::AppWindow;
    pub fn sync(_ui: &AppWindow, _tx: &std::sync::mpsc::Sender<player::Control>) {}
    pub fn close() {}
}
use hide::HideTarget;
use notes::NoteRec;
pub use setup::code_image;
use seerr::SeerrState;
use foyer_core::color::{parse_hex, rgb_to_hsv};
use foyer_core::{
    Picture, clock, data_dir, decide, duration_label, fmt_bps, fmt_size, home_order, load_config, quality_label, save_config, skip_step_index, Config, Quality, SavedServer, AUTOPLAY_STREAK_LIMIT,
    fitting_ui_scale, CARD_SCALES, UI_SCALES, HOME_ROWS, PRESETS, SKIP_STEPS,
};

// ---------------------------------------------------------------- config

static DEBUG: AtomicBool = AtomicBool::new(false);

fn logs_dir() -> PathBuf {
    data_dir().join("logs")
}

/// Copies of the logs to hand out, with access tokens blanked: mpv.log still holds them while
/// something is playing, and the live file can't be rewritten under mpv.
fn redacted_log_copies() -> PathBuf {
    let to = data_dir().join("logs-export");
    let _ = std::fs::remove_dir_all(&to);
    let _ = std::fs::create_dir_all(&to);
    for e in std::fs::read_dir(logs_dir()).into_iter().flatten().flatten() {
        let copy = to.join(e.file_name());
        if std::fs::copy(e.path(), &copy).is_ok() {
            player::redact_log(&copy.to_string_lossy());
        }
    }
    to
}

/// Extensive diagnostics, written only when switched on in Settings. Never receives passwords,
/// tokens or cookies.
fn dlog(msg: &str) {
    use std::io::Write;
    if !DEBUG.load(Ordering::Relaxed) {
        return;
    }
    let dir = logs_dir();
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("debug.log");
    if std::fs::metadata(&path).map(|m| m.len() > 20_000_000).unwrap_or(false) {
        let _ = std::fs::rename(&path, dir.join("debug.old.log"));
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(f, "{} {msg}", chrono::Local::now().format("%F %T%.3f"));
    }
}

fn debug_banner(cfg: &Config) {
    let host = |u: &str| u.split("://").last().unwrap_or("").split('/').next().unwrap_or("").to_string();
    dlog("=== Foyer advanced logging is on ===");
    dlog(&format!("version {} | exe {:?}", env!("CARGO_PKG_VERSION"), std::env::current_exe().ok()));
    dlog(&format!("os: {}", platform::os_version()));
    dlog(&format!(
        "settings: quality={:?} hwdec={} autoplay={} material={} accent_mode={} nav_pinned={} seerr={} notify={}",
        Quality::from_cfg(&cfg.quality),
        cfg.hw_decode,
        cfg.autoplay_next,
        cfg.material,
        cfg.accent_mode,
        cfg.nav_pinned,
        cfg.seerr_enabled,
        cfg.notify_enabled
    ));
    dlog(&format!("media server host: {} | seerr host: {}", host(&cfg.server), host(&cfg.seerr_url)));
    dlog("(passwords, tokens and cookies are never written to this log)");
}

/// Appends a line to %APPDATA%\EmbyRevived\app.log (for diagnosing server/playback issues).
fn applog(msg: &str) {
    use std::io::Write;
    let _ = std::fs::create_dir_all(data_dir());
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(data_dir().join("app.log")) {
        let _ = writeln!(f, "{} {msg}", chrono::Local::now().format("%F %T"));
    }
    dlog(msg);
}

/// What is playing now, for subtitle search and external subtitles.
#[derive(Default)]
struct NowPlaying {
    item: String,
    source: String,
    added: std::collections::HashSet<i32>,
    /// Where this title's picture fit and version are remembered (the series, else the item).
    key: String,
    picture: Picture,
    /// The item's versions as the menu shows them, which one is playing, and what to remember for each.
    versions: Vec<String>,
    version: usize,
    version_prefs: Vec<Option<String>>,
    /// Emby stream indexes of the audio tracks in file order (mpv's track 1, 2...); empty when transcoding,
    /// where the server sends just the one chosen track. For switching tracks from another device.
    audio_order: Vec<i32>,
    /// Emby stream indexes of the subtitles handed to mpv as separate files, in the order they were added.
    sub_order: Vec<i32>,
    /// mpv's subtitle track ids, as last reported.
    sub_ids: Vec<i64>,
}


const PICTURE_MODES: [&str; 7] = [
    "Original shape",
    "Fill the screen (crops the edges)",
    "Stretch to the screen",
    "Force 16:9",
    "Force 4:3",
    "Force 2.39:1 (wide cinema)",
    "Force 1.85:1",
];

fn picture_rows(p: Picture) -> Vec<TrackRow> {
    PICTURE_MODES.iter().enumerate().map(|(i, l)| TrackRow { id: i as i32, label: (*l).into(), selected: p.mode == i as u8 }).collect()
}

/// Shows the picture menu's state for what is playing now.
fn show_picture(ui: &AppWindow, p: Picture) {
    ui.set_picture_rows(ModelRc::new(VecModel::from(picture_rows(p))));
    ui.set_picture_zoom(p.zoom);
    ui.set_picture_changed(!p.is_default());
}

/// Version rows at the end of the quality menu (ids 100 and up), when the item has more than one.
fn refresh_version_rows(ui: &AppWindow, now: &NowPlaying) {
    let mut rows: Vec<TrackRow> = ui.get_quality_rows().iter().filter(|r| r.id < 100).collect();
    if now.versions.len() > 1 {
        for (i, l) in now.versions.iter().enumerate() {
            rows.push(TrackRow { id: 100 + i as i32, label: format!("Version: {l}").into(), selected: i == now.version });
        }
    }
    ui.set_quality_rows(ModelRc::new(VecModel::from(rows)));
}

fn quality_rows(q: Quality, resolved: &str) -> Vec<TrackRow> {
    let mut rows = vec![
        TrackRow { id: 1, label: "Original (Direct)".into(), selected: q == Quality::Direct },
        TrackRow { id: 0, label: quality_label(Quality::Auto, resolved).into(), selected: q == Quality::Auto },
    ];
    for (i, p) in PRESETS.iter().enumerate() {
        rows.push(TrackRow { id: 2 + i as i32, label: p.long.into(), selected: q == Quality::Max(i) });
    }
    rows
}

const SUB_LANGS: [(&str, &str); 15] = [
    ("English", "eng"),
    ("Spanish", "spa"),
    ("French", "fre"),
    ("German", "ger"),
    ("Italian", "ita"),
    ("Portuguese", "por"),
    ("Dutch", "dut"),
    ("Russian", "rus"),
    ("Japanese", "jpn"),
    ("Chinese", "chi"),
    ("Korean", "kor"),
    ("Arabic", "ara"),
    ("Polish", "pol"),
    ("Swedish", "swe"),
    ("Turkish", "tur"),
];

fn posters_dir() -> PathBuf {
    data_dir().join("posters")
}

/// Loads the cached poster files (if any) and hands them to the login backdrop.
fn load_posters(weak: Weak<AppWindow>) {
    std::thread::spawn(move || {
        let Ok(rd) = std::fs::read_dir(posters_dir()) else { return };
        let mut bufs: Vec<SharedPixelBuffer<Rgba8Pixel>> = Vec::new();
        for entry in rd.flatten().take(48) {
            let Ok(bytes) = std::fs::read(entry.path()) else { continue };
            if let Ok(img) = image::load_from_memory(&bytes) {
                let rgba = img.to_rgba8();
                let (w, h) = rgba.dimensions();
                bufs.push(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(rgba.as_raw(), w, h));
            }
        }
        if bufs.is_empty() {
            return;
        }
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(ui) = weak.upgrade() {
                let imgs: Vec<Image> = bufs.into_iter().map(Image::from_rgba8).collect();
                ui.set_posters(ModelRc::new(VecModel::from(imgs)));
            }
        });
    });
}

/// A signed-in server kept for quick switching.
fn login_error(e: &emby_api::Error) -> String {
    match e {
        emby_api::Error::Http(h) if h.status().is_some_and(|s| s.as_u16() == 401 || s.as_u16() == 400) => "Wrong user name or password.".to_string(),
        emby_api::Error::Http(h) if h.is_connect() || h.is_timeout() => "Couldn't reach the server. Check the address.".to_string(),
        emby_api::Error::Other(m) => m.clone(),
        e => format!("Sign-in failed: {e}"),
    }
}

// ---------------------------------------------------------------- view data

#[derive(Clone)]
struct CardData {
    id: String,
    kind: String,
    title: String,
    subtitle: String,
    progress: f32,
    played: bool,
    favorite: bool,
    image: Option<String>,
    current: bool,
    next_season: bool,
    /// Status tag drawn on the card ("Available", "Requested"...) and its colour kind.
    badge: String,
    badge_kind: i32,
    /// Blurb shown when hovering a Seerr card.
    overview: String,
}

const GUIDE_MINUTES: i64 = 240;
const PX_PER_MIN: f32 = 6.0;

struct ProgData {
    id: String,
    channel: String,
    timer: String,
    series_timer: String,
    title: String,
    sub: String,
    x: f32,
    w: f32,
    now: bool,
}

struct ChanData {
    id: String,
    name: String,
    number: String,
    progs: Vec<ProgData>,
}

/// An episode in the player: "South Park S1:E4 Big Gay Al's Big Gay Boat Ride". `series` is for one that doesn't say.
fn episode_title(e: &Item, series: &str) -> String {
    format!("{} {} {}", e.series_name.as_deref().unwrap_or(series), episode_tag(e), e.name).trim().to_string()
}

fn episode_tag(i: &Item) -> String {
    match (i.parent_index_number, i.index_number) {
        (Some(s), Some(e)) => format!("S{s}:E{e}"),
        (None, Some(e)) => format!("E{e}"),
        _ => String::new(),
    }
}

fn images_dir() -> PathBuf {
    data_dir().join("images")
}

/// Picture bytes from the disk cache, else from the network (and stored). Only pictures are
/// cached, never lists, so content stays fresh; Emby's URLs carry the image tag, so a changed
/// picture is a new URL. Old and excess files are pruned at start.
async fn cached_image(client: &Client, url: &str) -> Result<Vec<u8>, emby_api::Error> {
    let path = image_cache_path(url);
    // Disk work off the async workers, so a slow card (an SD card on a TV stick) doesn't hold up the network.
    let p = path.clone();
    let hit = tokio::task::spawn_blocking(move || {
        let b = std::fs::read(&p).ok()?;
        // Used now: the cache is pruned oldest-first by this time, so pictures seen often stay.
        if let Ok(f) = std::fs::File::options().append(true).open(&p) {
            let _ = f.set_modified(std::time::SystemTime::now());
        }
        Some(b)
    })
    .await
    .ok()
    .flatten();
    if let Some(b) = hit {
        return Ok(b);
    }
    let bytes = client.fetch_bytes(url).await?;
    let b = bytes.clone();
    // Atomic: a picture cut short by a crash or a closed app would otherwise be served from the cache for a month.
    let _ = tokio::task::spawn_blocking(move || {
        let _ = std::fs::create_dir_all(images_dir());
        let _ = foyer_core::write_atomic(&path, &b);
    })
    .await;
    Ok(bytes)
}

/// Decoded pictures kept in memory, so going back to a page shows its posters at once instead of reading and
/// decoding every file again. Least recently used ones go first once over the budget.
struct DecodedCache {
    map: std::collections::HashMap<String, (SharedPixelBuffer<Rgba8Pixel>, u64)>,
    bytes: usize,
    tick: u64,
}

static DECODED: Mutex<Option<DecodedCache>> = Mutex::new(None);

/// Phones and TV sticks have far less memory than a desktop.
fn decoded_budget() -> usize {
    if cfg!(target_os = "android") { 48 << 20 } else { 160 << 20 }
}

fn decoded_get(url: &str) -> Option<SharedPixelBuffer<Rgba8Pixel>> {
    let mut g = DECODED.lock().unwrap();
    let c = g.as_mut()?;
    c.tick += 1;
    let tick = c.tick;
    let e = c.map.get_mut(url)?;
    e.1 = tick;
    Some(e.0.clone())
}

fn decoded_put(url: &str, buf: &SharedPixelBuffer<Rgba8Pixel>) {
    let size = buf.as_bytes().len();
    let budget = decoded_budget();
    if size > budget / 8 {
        return; // a huge backdrop would push out dozens of posters
    }
    let mut g = DECODED.lock().unwrap();
    let c = g.get_or_insert_with(|| DecodedCache { map: Default::default(), bytes: 0, tick: 0 });
    c.tick += 1;
    if let Some(old) = c.map.insert(url.to_string(), (buf.clone(), c.tick)) {
        c.bytes -= old.0.as_bytes().len();
    }
    c.bytes += size;
    while c.bytes > budget {
        let Some(oldest) = c.map.iter().min_by_key(|(_, v)| v.1).map(|(k, _)| k.clone()) else { break };
        if let Some(v) = c.map.remove(&oldest) {
            c.bytes -= v.0.as_bytes().len();
        }
    }
}

fn image_cache_path(url: &str) -> PathBuf {
    let key = url.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3));
    images_dir().join(format!("{key:016x}"))
}

/// The most the picture cache keeps from one start to the next.
const IMAGE_CACHE_BYTES: u64 = 500 * 1024 * 1024;

fn prune_image_cache() {
    prune_dir(&images_dir(), Duration::from_secs(30 * 86400), IMAGE_CACHE_BYTES);
}

/// Removes files older than `max_age`, then the oldest ones until the rest fit in `max_bytes`.
fn prune_dir(dir: &std::path::Path, max_age: Duration, max_bytes: u64) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let cutoff = std::time::SystemTime::now() - max_age;
    let mut files: Vec<_> = rd
        .flatten()
        .filter_map(|e| {
            let m = e.metadata().ok()?;
            Some((m.modified().ok()?, m.len(), e.path()))
        })
        .collect();
    files.sort_by(|a, b| b.0.cmp(&a.0)); // newest first
    let mut kept = 0;
    for (modified, len, path) in files {
        kept += len;
        if modified < cutoff || kept > max_bytes {
            let _ = std::fs::remove_file(path);
        }
    }
}

#[cfg(test)]
mod cache_tests {
    use super::*;

    #[test]
    fn prunes_the_oldest_pictures_over_the_cap() {
        let dir = std::env::temp_dir().join(format!("foyer-prune-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let now = std::time::SystemTime::now();
        for (name, age) in [("new", 1), ("mid", 100), ("old", 200)] {
            let f = std::fs::File::create(dir.join(name)).unwrap();
            f.set_len(10).unwrap();
            f.set_modified(now - Duration::from_secs(age)).unwrap();
        }
        prune_dir(&dir, Duration::from_secs(3600), 25);
        assert!(dir.join("new").exists() && dir.join("mid").exists() && !dir.join("old").exists());
        prune_dir(&dir, Duration::from_secs(50), 1000);
        assert!(dir.join("new").exists() && !dir.join("mid").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn decoded_pictures_stay_within_the_budget() {
        let side = 400u32; // 640 KB each
        let buf = SharedPixelBuffer::<Rgba8Pixel>::new(side, side);
        let n = decoded_budget() / buf.as_bytes().len() + 10;
        for i in 0..n {
            decoded_put(&format!("u{i}"), &buf);
            // keep the first one in use, so it is never the least recently used
            assert!(decoded_get("u0").is_some());
        }
        let bytes = DECODED.lock().unwrap().as_ref().unwrap().bytes;
        assert!(bytes <= decoded_budget());
        assert!(decoded_get("u1").is_none(), "an old, unused picture went first");
        assert!(decoded_get(&format!("u{}", n - 1)).is_some());
    }
}

fn card_for(client: &Client, i: &Item, wide: bool) -> CardData {
    let is_ep = i.kind == "Episode";
    let (title, subtitle) = if is_ep {
        let tag = episode_tag(i);
        let sub = if tag.is_empty() { i.name.clone() } else { format!("{tag} · {}", i.name) };
        (i.series_name.clone().unwrap_or_else(|| i.name.clone()), sub)
    } else {
        (i.name.clone(), i.production_year.map(|y| y.to_string()).unwrap_or_default())
    };
    let image = if wide {
        let order: &[ImageKind] = if is_ep {
            &[ImageKind::Primary, ImageKind::Thumb, ImageKind::Backdrop]
        } else {
            &[ImageKind::Thumb, ImageKind::Backdrop, ImageKind::Primary]
        };
        order.iter().find_map(|k| client.image_url(i, *k, 480))
    } else {
        client.image_url(i, ImageKind::Primary, 300)
    };
    let kind = if i.collection_type.as_deref() == Some("livetv") { "LiveTvView".to_string() } else { i.kind.clone() };
    CardData {
        id: i.id.clone(),
        kind,
        title,
        subtitle,
        progress: i.progress(),
        played: i.user_data.as_ref().is_some_and(|u| u.played),
        favorite: i.user_data.as_ref().is_some_and(|u| u.is_favorite),
        image,
        current: false,
                    next_season: false,
                    badge: String::new(),
                    badge_kind: 0,
                    overview: String::new(),
    }
}

fn to_card(c: &CardData) -> Card {
    Card {
        id: c.id.clone().into(),
        kind: c.kind.clone().into(),
        title: c.title.clone().into(),
        subtitle: c.subtitle.clone().into(),
        image: Image::default(),
        progress: c.progress,
        played: c.played,
        favorite: c.favorite,
        current: c.current,
        next_season: c.next_season,
        badge: c.badge.clone().into(),
        badge_kind: c.badge_kind,
        overview: c.overview.clone().into(),
        followed: c.kind == "Series" && notes::is_followed_id(&c.id),
        loading: c.image.is_some(),
    }
}

fn cards_model(cards: &[CardData]) -> ModelRc<Card> {
    ModelRc::new(VecModel::from(cards.iter().map(to_card).collect::<Vec<_>>()))
}

/// The banner an administrator can set to send people using other apps to Foyer. Pointless inside Foyer, so exactly
/// this text (whatever its spacing) is not shown.
const GET_FOYER: &str = "If you are on Windows, Android, Chromecast/Google TV, or Linux - We recommend downloading Foyer for a better experience: https://github.com/manor7777/Foyer/releases";

fn recommends_foyer(banner: &str) -> bool {
    banner.split_whitespace().eq(GET_FOYER.split_whitespace())
}

/// Updates the Home rows in place, so the scroll position, the focused card and loaded pictures survive.
/// Fills Home's carousel: the first card of Continue Watching, Next Up, then what was newly added
/// (up to five slides, each from a different row, in the order of the user's own rows). `done`: every row is in.
fn set_hero_row(ui: &AppWindow, done: bool) {
    let rows = ui.get_rows();
    let mut slides: Vec<HeroSlide> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for i in 0..rows.row_count() {
        let Some(r) = rows.row_data(i) else { continue };
        let label = if r.title == "Continue Watching" || r.title == "Next Up" {
            r.title.to_string()
        } else if r.title.starts_with("Recently added to ") {
            "Newly added".to_string()
        } else {
            continue;
        };
        let Some(first) = r.cards.row_data(0) else { continue };
        if seen.contains(&first.id.to_string()) {
            continue;
        }
        seen.push(first.id.to_string());
        if slides.len() < 5 {
            slides.push(HeroSlide { row: i as i32, label: label.into() });
        }
    }
    let on_roulette = ui.get_hero_slides().row_data(ui.get_hero_i().max(0) as usize).is_some_and(|s| s.row == roulette::ROW);
    if roulette::shown() {
        // Not on its own while the other slides are still on their way.
        if !slides.is_empty() || done {
            slides.push(HeroSlide { row: roulette::ROW, label: "Roulette".into() });
            if on_roulette {
                ui.set_hero_i(slides.len() as i32 - 1);
            }
        } else if on_roulette {
            return;
        }
    }
    let ok = slides.len() as i32 > ui.get_hero_i();
    if let Some(m) = in_place(&ui.get_hero_slides(), slides) {
        ui.set_hero_slides(m);
    }
    if !ok {
        ui.set_hero_i(0);
    }
}

/// Puts `fresh` into a list already on screen, changing only the entries that differ: a list made anew drops the focus
/// and whatever is moving in it. Gives back a new list for the page if this one cannot be changed.
fn in_place<T: Clone + PartialEq + 'static>(list: &ModelRc<T>, fresh: Vec<T>) -> Option<ModelRc<T>> {
    let Some(model) = list.as_any().downcast_ref::<VecModel<T>>() else { return Some(ModelRc::new(VecModel::from(fresh))) };
    while model.row_count() > fresh.len() {
        model.remove(model.row_count() - 1);
    }
    for (i, row) in fresh.into_iter().enumerate() {
        match model.row_data(i) {
            Some(old) if old == row => {}
            Some(_) => model.set_row_data(i, row),
            None => model.push(row),
        }
    }
    None
}

fn merge_rows(model: &VecModel<Row>, fresh: Vec<Row>) {
    for i in (0..model.row_count()).rev() {
        if model.row_data(i).is_some_and(|old| !fresh.iter().any(|r| r.title == old.title)) {
            model.remove(i);
        }
    }
    let count = fresh.len();
    for (i, row) in fresh.into_iter().enumerate() {
        match model.row_data(i) {
            Some(old) if old.title == row.title => merge_cards(&old.cards, &row.cards),
            _ => model.insert(i, row),
        }
    }
    while model.row_count() > count {
        model.remove(count);
    }
}

fn merge_cards(old: &ModelRc<Card>, new: &ModelRc<Card>) {
    let Some(model) = old.as_any().downcast_ref::<VecModel<Card>>() else { return };
    let had: Vec<Card> = model.iter().collect();
    for (i, mut card) in new.iter().enumerate() {
        if let Some(h) = had.iter().find(|h| h.id == card.id) {
            card.image = h.image.clone();
            card.loading = h.loading;
        }
        if i >= model.row_count() {
            model.push(card);
        } else if model.row_data(i).as_ref() != Some(&card) {
            model.set_row_data(i, card);
        }
    }
    while model.row_count() > new.row_count() {
        model.remove(new.row_count());
    }
}

// ---------------------------------------------------------------- images

#[derive(Clone, Copy)]
enum Slot {
    Home(usize, usize),
    Grid(usize),
    Episode(usize),
    Season(usize),
    Backdrop,
    Poster,
    Logo(usize),
    Cast(usize),
    Related(usize),
    DetailLogo,
    SRow(usize, usize),
    SCard(usize),
    SCast(usize),
    SBackdrop,
    SPoster,
    SReq(usize),
    SIssue(usize),
    SIssuePoster,
    SPersonPhoto,
    Session(usize),
}

fn set_card_image(m: &ModelRc<Card>, i: usize, img: Image) {
    if let Some(mut c) = m.row_data(i) {
        c.image = img;
        c.loading = false;
        m.set_row_data(i, c);
    }
}

fn apply_image(ui: &AppWindow, slot: Slot, img: Image) {
    match slot {
        Slot::Home(r, c) => {
            if let Some(row) = ui.get_rows().row_data(r) {
                set_card_image(&row.cards, c, img);
            }
        }
        Slot::Grid(i) => set_card_image(&ui.get_cards(), i, img),
        Slot::Episode(i) => set_card_image(&ui.get_episodes(), i, img),
        Slot::Season(i) => set_card_image(&ui.get_season_cards(), i, img),
        Slot::Cast(i) => set_card_image(&ui.get_detail_cast(), i, img),
        Slot::DetailLogo => {
            let mut d = ui.get_detail();
            d.logo = img;
            ui.set_detail(d);
        }
        Slot::Related(i) => set_card_image(&ui.get_related(), i, img),
        Slot::SRow(r, c) => {
            if let Some(row) = ui.get_sr_rows().row_data(r) {
                set_card_image(&row.cards, c, img);
            }
        }
        Slot::SCard(i) => set_card_image(&ui.get_sr_cards(), i, img),
        Slot::SCast(i) => set_card_image(&ui.get_sr_cast(), i, img),
        Slot::SBackdrop => {
            let mut d = ui.get_sr_detail();
            d.backdrop = img;
            ui.set_sr_detail(d);
        }
        Slot::SPoster => {
            let mut d = ui.get_sr_detail();
            d.poster = img;
            ui.set_sr_detail(d);
        }
        Slot::SReq(i) => {
            let m = ui.get_sr_requests();
            if let Some(mut r) = m.row_data(i) {
                r.poster = img;
                m.set_row_data(i, r);
            }
        }
        Slot::SIssue(i) => {
            let m = ui.get_sr_issues();
            if let Some(mut r) = m.row_data(i) {
                r.poster = img;
                m.set_row_data(i, r);
            }
        }
        Slot::Session(i) => {
            let m = ui.get_sessions();
            if let Some(mut r) = m.row_data(i) {
                r.image = img;
                m.set_row_data(i, r);
            }
        }
        Slot::SPersonPhoto => {
            let mut p = ui.get_sr_person();
            p.photo = img;
            ui.set_sr_person(p);
        }
        Slot::SIssuePoster => {
            let mut d = ui.get_sr_issue();
            d.poster = img;
            ui.set_sr_issue(d);
        }
        Slot::Backdrop => {
            let mut d = ui.get_detail();
            d.backdrop = img;
            ui.set_detail(d);
        }
        Slot::Poster => {
            let mut d = ui.get_detail();
            d.poster = img;
            ui.set_detail(d);
        }
        Slot::Logo(i) => {
            let m = ui.get_channels();
            if let Some(mut c) = m.row_data(i) {
                c.logo = img;
                m.set_row_data(i, c);
            }
        }
    }
}

/// Bumped on every poster enter / leave so a slow banner fetch can't land after the pointer moved on.
static HOVER_GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

// ---------------------------------------------------------------- app context

/// The A-Z bucket a title sorts under: its first letter or digit, uppercased; "#" for digits and symbols.
pub(crate) fn letter_of(name: &str) -> String {
    match name.chars().find(|c| c.is_alphanumeric()) {
        Some(c) if c.is_alphabetic() => c.to_uppercase().next().unwrap_or(c).to_string(),
        _ => "#".to_string(),
    }
}

/// Whether a title passes an A-Z filter (an empty filter lets everything through).
pub(crate) fn letter_ok(name: &str, letter: &str) -> bool {
    letter.is_empty() || letter_of(name) == letter
}

#[derive(Clone, PartialEq, Debug)]
enum Page {
    Home,
    Library { id: String, title: String },
    Detail { id: String },
    Person { id: String },
    Genre { name: String, kind: String },
    Search(String),
    Favorites,
    LiveTv,
    Server,
    Settings,
    SeerrConnect,
    SeerrDiscover,
    SeerrDetail { kind: String, id: i64 },
    SeerrRequests,
    SeerrWatchlist,
    SeerrBrowse { title: String },
    /// A studio, network or genre: (tile kind, TMDB id, name).
    SeerrCollection { kind: String, id: i64, name: String },
    SeerrPerson { id: i64 },
    SeerrIssues,
    SeerrIssue { id: i64 },
    SeerrUsers,
    SeerrUser { id: i64 },
    Notifications,
    ManageAlerts,
    Downloads,
    Recordings,
}

/// How a page was left, so going back to it returns to the same place.
#[derive(Default, Clone, Copy)]
struct LeftAt {
    scroll: f32,
    /// Titles loaded on a library or genre page (0 on other pages).
    loaded: usize,
    /// Where the focused control was, when a remote, a controller or the keyboard was in use.
    focus: Option<(f32, f32)>,
}

/// How many titles a library or genre page loads at a time.
const GRID_PAGE: usize = 120;

struct State {
    client: Option<Client>,
    user: Option<User>,
    cfg: Config,
    nav: Vec<Page>,
    /// How each page in `nav` was left, and what to restore on the page being shown.
    nav_left: Vec<LeftAt>,
    restore: Option<LeftAt>,
    /// How many titles the library or genre page being reopened had loaded, so "Load more" need not be pressed again.
    reload_count: usize,
    playing: bool,
    block_back_until: Instant,
    series_id: Option<String>,
    season_ids: Vec<String>,
    hide_target: Option<HideTarget>,
    /// Emby stream indexes behind the detail page's audio dropdown.
    audio_streams: Vec<i32>,
    /// The playable item on the detail page (for switching between its versions).
    detail_item: Option<Item>,
    /// Emby stream index and language behind each subtitle dropdown entry after "Off".
    sub_streams: Vec<(i32, String)>,
    player_tx: Option<std::sync::mpsc::Sender<player::Control>>,
    remote: Option<tokio::task::JoinHandle<()>>,
    /// Plex sign-in waiting for a server choice: the plex.tv client, the user and the choices.
    plex_pending: Option<(Client, User, Vec<emby_api::PlexServer>)>,
    /// Emby Connect sign-in waiting for a server choice.
    connect_pending: Option<emby_api::ConnectAccount>,
    last_move: Instant,
    last_click: Option<Instant>,
    click_gen: u64,
    /// Window size / position / maximised state to go back to when leaving picture-in-picture.
    pip_saved: Option<(slint::PhysicalSize, slint::PhysicalPosition, bool)>,
    /// Which edge or corner of the picture-in-picture window is being dragged (see `platform::drag_resize`),
    /// so the opposite side can stay put while the window keeps the video's shape.
    pip_dir: Option<i32>,
    /// Width the picture-in-picture window had when it was last closed, reused the next time this session.
    pip_width: Option<u32>,
    lib: LibView,
    sr: SeerrState,
    setup: setup::SetupState,
    /// Log of every notification Foyer has shown, newest first.
    notes: Vec<NoteRec>,
    alerts: alerts::PageState,
    /// The Mine tab's favourites and which sub-tab (TV / Movies / Other) is showing.
    fav_items: Vec<Item>,
    fav_sub: usize,
    /// Coming back to Favourites (not opening it afresh): keep its search, letter and tab.
    fav_keep: bool,
    /// A library page's sort, genre, letter and search as they were when you opened something from it, and whether
    /// the page being opened is a return to it.
    lib_saved: Option<LibView>,
    lib_keep: bool,
    /// Search text on the Mine tab.
    fav_query: String,
    fav_letter: String,
    /// The season last picked on each series' page (series id -> season id), so going back lands on it.
    picked_season: std::collections::HashMap<String, String>,
    /// The genre page being shown (name, item types) and how far into it "Load more" has got.
    genre_more: Option<(String, String, usize)>,
}

/// What the library page is currently showing.
#[derive(Default, Clone)]
struct LibView {
    parent: String,
    title: String,
    sort: usize,
    genre: Option<String>,
    letter: Option<String>,
    search: Option<String>,
    loaded: usize,
    total: usize,
    genres: Vec<String>,
}

/// (SortBy, descending), in the same order as the UI's sort menu.
const SORTS: [(&str, bool); 6] = [
    ("SortName", false),
    ("SortName", true),
    ("DateCreated,SortName", true),
    ("PremiereDate,SortName", true),
    ("PremiereDate,SortName", false),
    ("CommunityRating,SortName", true),
];

#[derive(Clone)]
struct Ctx {
    ui: Weak<AppWindow>,
    rt: Handle,
    st: Arc<Mutex<State>>,
    gen: Arc<AtomicU64>,
    detect_gen: Arc<AtomicU64>,
    sem: Arc<Semaphore>,
    surface: player::Surface,
    now: Arc<Mutex<NowPlaying>>,
    bandwidth: Arc<Mutex<Option<(Instant, f64)>>>,
    restart: Arc<Mutex<Option<f64>>>,
    /// No window: a background notification check in a process Android started for it.
    headless: bool,
}

/// The system's display scale alone, for sizes that Settings > Interface size leaves as they are (the
/// picture-in-picture window).
fn system_scale(w: &slint::Window) -> f32 {
    w.scale_factor() / i_slint_core::api::ui_scale()
}

/// Settings > Interface size, while the window is up.
fn apply_ui_scale(ui: &AppWindow, scale: f32) {
    ui.global::<Scale>().set_ui(scale);
    if let Err(e) = i_slint_core::api::set_ui_scale(ui.window(), scale) {
        applog(&format!("interface size: {e}"));
    }
}

/// Settings > Appearance > TV mode on a computer: the interface as large as on a TV, whatever the window's size.
/// Called now and then, as the window can be resized or moved to another screen.
fn fit_tv_mode(ui: &AppWindow, setting: usize) {
    let w = ui.window();
    let scale = if ui.get_tv_mode() && !ui.get_pip() {
        let size = w.size().to_logical(system_scale(w));
        if size.width < 1.0 || size.height < 1.0 {
            return;
        }
        foyer_core::tv_ui_scale(setting, (size.width, size.height))
    } else {
        fitting_ui_scale(setting, platform::short_side())
    };
    if (scale / i_slint_core::api::ui_scale() - 1.0).abs() > 0.005 {
        apply_ui_scale(ui, scale);
    }
}

/// Turns the TV layout on or off on a computer.
pub fn show_tv_mode(ui: &AppWindow, on: bool) {
    let device = ui.global::<Device>();
    device.set_tv_mode(on);
    device.set_tv(on);
    ui.set_tv_mode(on);
}

/// The libraries, for the sidebar and for the TV layout's bar: shows and films (else the first two that are not live TV)
/// get a button, the rest go under More.
pub fn show_libraries(ui: &AppWindow, libs: Vec<Card>) {
    let kind = |k: &str| libs.iter().position(|l| l.subtitle == k);
    let mut bar: Vec<usize> = [kind("tvshows"), kind("movies")].into_iter().flatten().collect();
    for (i, _) in libs.iter().enumerate().filter(|(_, l)| l.subtitle != "livetv") {
        if bar.len() < 2 && !bar.contains(&i) {
            bar.push(i);
        }
    }
    let more: Vec<Card> = libs.iter().enumerate().filter(|(i, _)| !bar.contains(i)).map(|(_, l)| l.clone()).collect();
    ui.set_tv_libs(ModelRc::new(VecModel::from(bar.iter().map(|i| libs[*i].clone()).collect::<Vec<_>>())));
    ui.set_tv_more(ModelRc::new(VecModel::from(more)));
    ui.set_libraries(ModelRc::new(VecModel::from(libs)));
}

impl Ctx {
    fn new(ui: Weak<AppWindow>, rt: Handle, surface: player::Surface, cfg: Config, headless: bool) -> Ctx {
        Ctx {
            ui,
            rt,
            st: Arc::new(Mutex::new(State {
                client: None,
                user: None,
                cfg,
                nav: Vec::new(),
                nav_left: Vec::new(),
                restore: None,
                reload_count: 0,
                playing: false,
                block_back_until: Instant::now(),
                series_id: None,
                season_ids: Vec::new(),
                hide_target: None,
                audio_streams: Vec::new(),
                detail_item: None,
                sub_streams: Vec::new(),
                player_tx: None,
                remote: None,
                plex_pending: None,
                connect_pending: None,
                last_move: Instant::now(),
                last_click: None,
                click_gen: 0,
                pip_saved: None,
                pip_dir: None,
                pip_width: None,
                lib: LibView::default(),
                sr: SeerrState::default(),
                setup: Default::default(),
                notes: notes::load_notes(),
                alerts: Default::default(),
                fav_items: Vec::new(),
                fav_sub: 0,
                fav_keep: false,
                lib_saved: None,
                lib_keep: false,
                fav_query: String::new(),
                fav_letter: String::new(),
                picked_season: Default::default(),
                genre_more: None,
            })),
            gen: Arc::new(AtomicU64::new(0)),
            detect_gen: Arc::new(AtomicU64::new(0)),
            sem: Arc::new(Semaphore::new(6)),
            surface,
            now: Arc::new(Mutex::new(NowPlaying::default())),
            bandwidth: Arc::new(Mutex::new(None)),
            restart: Arc::new(Mutex::new(None)),
            headless,
        }
    }

    fn session(&self) -> Option<(Client, String)> {
        let s = self.st.lock().unwrap();
        Some((s.client.clone()?, s.user.as_ref()?.id.clone()))
    }

    /// Starts a new page load; older in-flight loads stop applying their results.
    fn begin(&self) -> u64 {
        if let Some(ui) = self.ui.upgrade() {
            ui.set_busy(true);
        }
        self.gen.fetch_add(1, Ordering::SeqCst) + 1
    }

    fn post(&self, my: u64, f: impl FnOnce(&AppWindow) + Send + 'static) {
        let (ui, gen) = (self.ui.clone(), self.gen.clone());
        let _ = slint::invoke_from_event_loop(move || {
            if gen.load(Ordering::SeqCst) == my {
                if let Some(ui) = ui.upgrade() {
                    f(&ui);
                }
            }
        });
    }

    fn spawn_images(&self, client: &Client, my: u64, jobs: Vec<(Slot, String)>) {
        // Pictures already decoded this session go straight on screen, in one hop to the UI thread.
        let mut hits = Vec::new();
        let mut misses = Vec::new();
        for (slot, url) in jobs {
            match decoded_get(&url) {
                Some(buf) => hits.push((slot, buf)),
                None => misses.push((slot, url)),
            }
        }
        if !hits.is_empty() {
            self.post(my, move |ui| {
                for (slot, buf) in hits {
                    apply_image(ui, slot, Image::from_rgba8(buf));
                }
            });
        }
        for (slot, url) in misses {
            let (ctx, client) = (self.clone(), client.clone());
            self.rt.spawn(async move {
                // A flaky mobile connection often drops one picture: try again a couple of times. The download slot
                // is only held while fetching, not while waiting to retry, so one bad picture doesn't hold up others.
                let mut got = None;
                for wait_ms in [0u64, 600, 1800] {
                    if wait_ms > 0 {
                        tokio::time::sleep(Duration::from_millis(wait_ms)).await;
                    }
                    let Ok(_permit) = ctx.sem.clone().acquire_owned().await else { return };
                    if ctx.gen.load(Ordering::SeqCst) != my {
                        return;
                    }
                    match cached_image(&client, &url).await {
                        Ok(b) => {
                            got = Some(b);
                            break;
                        }
                        Err(_) => continue,
                    }
                }
                let Some(bytes) = got else {
                    // stop the shimmer; the card falls back to its title
                    ctx.post(my, move |ui| apply_image(ui, slot, Image::default()));
                    return;
                };
                let decoded = tokio::task::spawn_blocking(move || {
                    let rgba = image::load_from_memory(&bytes).ok()?.to_rgba8();
                    let (w, h) = rgba.dimensions();
                    Some(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(rgba.as_raw(), w, h))
                })
                .await
                .ok()
                .flatten();
                match decoded {
                    Some(buf) => {
                        decoded_put(&url, &buf);
                        ctx.post(my, move |ui| apply_image(ui, slot, Image::from_rgba8(buf)));
                    }
                    None => {
                        // Not a picture (an error page, or a damaged file): forget it so the next look fetches it
                        // again, and stop the shimmer so the card falls back to its title.
                        let _ = std::fs::remove_file(image_cache_path(&url));
                        ctx.post(my, move |ui| apply_image(ui, slot, Image::default()));
                    }
                }
            });
        }
    }

    /// The server can't be reached: stay signed in and show the downloads.
    fn enter_offline(&self, ui: &AppWindow) {
        OFFLINE.store(true, Ordering::SeqCst);
        let name = self.st.lock().unwrap().cfg.user_name.clone();
        ui.set_offline(true);
        ui.set_busy(false);
        ui.set_restoring(false);
        ui.set_user_name(name.into());
        self.sync_servers(ui);
        self.st.lock().unwrap().nav.clear();
        self.navigate(Page::Downloads, true);
        enter_page();
    }

    /// A client for playing downloaded files when there is no session.
    fn offline_session(&self) -> Option<(Client, String)> {
        if !OFFLINE.load(Ordering::SeqCst) {
            return None;
        }
        let s = self.st.lock().unwrap();
        Some((Client::new(&s.cfg.server, s.cfg.device_id.clone()).with_kind(s.cfg.kind).with_token(s.cfg.token.clone()), s.cfg.user_id.clone()))
    }

    /// A small message at the bottom of the window that goes away by itself.
    fn show_toast(&self, ui: &AppWindow, msg: String) {
        ui.set_toast(msg.into());
        let weak = self.ui.clone();
        slint::Timer::single_shot(Duration::from_secs(5), move || {
            if let Some(ui) = weak.upgrade() {
                ui.set_toast("".into());
            }
        });
    }

    fn fail(&self, my: u64, err: emby_api::Error) {
        let status = match &err {
            emby_api::Error::Http(e) => e.status().map(|s| s.as_u16()),
            _ => None,
        };
        let network = matches!(&err, emby_api::Error::Http(e) if e.status().is_none());
        if network && downloads::any_offline() && !OFFLINE.load(Ordering::SeqCst) {
            let ctx = self.clone();
            self.post(my, move |ui| ctx.enter_offline(ui));
            return;
        }
        if status != Some(401) {
            // Not a sign-out: the item moved or the server hiccuped. Stay signed in and go home.
            let msg = if status == Some(404) {
                "That item is no longer on the server (it may have been updated).".to_string()
            } else {
                format!("Couldn't load from the server: {err}")
            };
            let ctx = self.clone();
            self.post(my, move |ui| {
                ui.set_busy(false);
                ctx.show_toast(ui, msg);
                // Step back to the page before (keeping the rest of the history) rather than jump to Home.
                let prev = {
                    let mut s = ctx.st.lock().unwrap();
                    if s.nav.len() > 1 {
                        s.nav.pop();
                        s.restore = s.nav_left.get(s.nav.len().saturating_sub(1)).copied();
                        s.nav.last().cloned()
                    } else {
                        None
                    }
                };
                match prev {
                    Some(p) => ctx.navigate(p, false),
                    None if !matches!(ctx.st.lock().unwrap().nav.last(), Some(Page::Home)) => ctx.go_home(),
                    None => {}
                }
            });
            return;
        }
        let msg = "Your session expired. Please sign in again.".to_string();
        let ctx = self.clone();
        self.post(my, move |ui| {
            ui.set_busy(false);
            ui.set_login_error(msg.into());
            ctx.show_login(ui);
        });
    }

    fn show_login(&self, ui: &AppWindow) {
        let server = self.st.lock().unwrap().cfg.server.clone();
        let kind = self.st.lock().unwrap().cfg.kind;
        ui.set_server_text(server.into());
        ui.set_login_kind(emby_api::Kind::ALL.iter().position(|k| *k == kind).unwrap_or(0) as i32);
        ui.set_detect_note("".into());
        ui.set_login_cancel(false);
        ui.set_plex_picking(false);
        self.sync_servers(ui);
        ui.set_page("login".into());
    }

    /// Pushes the saved-server list and the multi-server switch to the UI.
    fn sync_servers(&self, ui: &AppWindow) {
        let s = self.st.lock().unwrap();
        let label = |x: &SavedServer| {
            let h = x.url.split("://").last().unwrap_or("");
            format!("{} · {} · {}", x.kind.label(), h, x.user_name)
        };
        let names: Vec<SharedString> = s.cfg.servers.iter().map(|x| label(x).into()).collect();
        let active = s.cfg.servers.iter().position(|x| x.url == s.cfg.server && x.user_id == s.cfg.user_id).unwrap_or(0);
        ui.set_multi_server(s.cfg.multi_server);
        ui.set_server_list(ModelRc::new(VecModel::from(names)));
        ui.set_active_server(active as i32);
    }

    /// Switches to another saved server using its stored token, asking for its PIN first if it has one.
    fn switch_to(&self, i: i32) {
        let locked = {
            let s = self.st.lock().unwrap();
            s.cfg.servers.get(i.max(0) as usize).is_some_and(|x| !x.pin.is_empty() && !(x.url == s.cfg.server && x.user_id == s.cfg.user_id))
        };
        match self.ui.upgrade() {
            Some(ui) if locked => {
                // The switcher goes back to showing who is signed in until the PIN is right.
                self.sync_servers(&ui);
                let g = ui.global::<Prefs>();
                g.set_pin_for(i);
                g.set_pin_error("".into());
            }
            _ => self.switch_now(i),
        }
    }

    fn switch_now(&self, i: i32) {
        {
            let mut s = self.st.lock().unwrap();
            let Some(sv) = s.cfg.servers.get(i as usize).cloned() else { return };
            if sv.url == s.cfg.server && sv.user_id == s.cfg.user_id {
                return;
            }
            s.cfg.server = sv.url;
            s.cfg.kind = sv.kind;
            s.cfg.user_id = sv.user_id;
            s.cfg.user_name = sv.user_name;
            s.cfg.token = sv.token;
            save_config(&s.cfg);
            s.user = None;
            s.client = None; // the old session's token stays valid so you can switch back
            s.nav.clear();
            if let Some(h) = s.remote.take() {
                h.abort();
            }
        }
        self.gen.fetch_add(1, Ordering::SeqCst);
        self.try_saved_login();
    }

    fn remove_server(&self, i: i32) {
        let active = {
            let mut s = self.st.lock().unwrap();
            let Some(sv) = s.cfg.servers.get(i as usize).cloned() else { return };
            if sv.url == s.cfg.server && sv.user_id == s.cfg.user_id {
                true
            } else {
                s.cfg.servers.remove(i as usize);
                save_config(&s.cfg);
                false
            }
        };
        if active {
            self.sign_out();
        } else if let Some(ui) = self.ui.upgrade() {
            self.sync_servers(&ui);
        }
    }

    /// Sign-in page for an extra server, keeping the current session.
    fn add_server(&self) {
        self.gen.fetch_add(1, Ordering::SeqCst);
        if let Some(ui) = self.ui.upgrade() {
            self.show_login(&ui);
            ui.set_server_text("".into());
            ui.set_login_cancel(true);
        }
    }

    /// Asks the typed address what it is (after a short pause) and sets the kind dropdown.
    fn detect_server(&self, text: String) {
        let my = self.detect_gen.fetch_add(1, Ordering::SeqCst) + 1;
        let Some(ui) = self.ui.upgrade() else { return };
        if text.trim().len() < 3 {
            ui.set_detect_note("".into());
            return;
        }
        ui.set_detect_note("Detecting…".into());
        let ctx = self.clone();
        self.rt.spawn(async move {
            tokio::time::sleep(Duration::from_millis(700)).await;
            if ctx.detect_gen.load(Ordering::SeqCst) != my {
                return;
            }
            let found = emby_api::detect(&text).await;
            let _ = slint::invoke_from_event_loop(move || {
                let Some(ui) = ctx.ui.upgrade() else { return };
                if ctx.detect_gen.load(Ordering::SeqCst) != my {
                    return;
                }
                match found {
                    Some((base, kind)) => {
                        ui.set_login_kind(emby_api::Kind::ALL.iter().position(|k| *k == kind).unwrap_or(0) as i32);
                        // A bare host gets the port the server actually answered on.
                        if !text.contains("://") && !text.trim().rsplit_once(':').is_some_and(|(_, p)| p.parse::<u16>().is_ok()) {
                            ui.set_server_text(base.into());
                        }
                        ui.set_detect_note(format!("Detected {}", kind.label()).into());
                    }
                    None => ui.set_detect_note("Couldn't identify a server there. Pick the type yourself.".into()),
                }
            });
        });
    }

    // ---- navigation

    fn navigate(&self, page: Page, push: bool) {
        // Offline there is nothing to browse but downloads (and settings).
        let page = if OFFLINE.load(Ordering::SeqCst) && !matches!(page, Page::Downloads | Page::Settings | Page::Notifications) { Page::Downloads } else { page };
        dlog(&format!("navigate {page:?} push={push}"));
        // A hovered poster's banner art must not outlive the page it was hovered on (it showed behind the Alerts or
        // Settings page opened from a notification during playback).
        HOVER_GEN.fetch_add(1, Ordering::SeqCst);
        if let Some(ui) = self.ui.upgrade() {
            ui.global::<Hover>().set_active(false);
        }
        if let Page::Library { id, .. } = &page {
            let mut s = self.st.lock().unwrap();
            s.lib_keep = !push && s.lib_saved.as_ref().is_some_and(|l| l.parent == *id);
        }
        // Favourites opened afresh starts clean; coming back to it keeps its search, letter and tab.
        if matches!(page, Page::Favorites) {
            self.st.lock().unwrap().fav_keep = !push;
        }
        // Opening Discover afresh starts without the last search; coming back to it keeps the search.
        if push && matches!(page, Page::SeerrDiscover) {
            self.st.lock().unwrap().sr.search.clear();
        }
        let target = {
            let mut s = self.st.lock().unwrap();
            let (live, focus) = self.ui.upgrade().map_or((0.0, None), |ui| (ui.global::<PageScroll>().get_y(), if dpad_in_use(&ui) { tvnav::anchor(ui.window()) } else { None }));
            s.reload_count = 0;
            let target = if push {
                // Leaving a page: remember how it was left, and start the new one at the top.
                if let Some(top) = s.nav.len().checked_sub(1) {
                    let loaded = match s.nav.last() {
                        Some(Page::Library { .. }) => s.lib.loaded,
                        Some(Page::Genre { .. }) => s.genre_more.as_ref().map_or(0, |g| g.2),
                        _ => 0,
                    };
                    s.nav_left.resize(top + 1, LeftAt::default());
                    s.nav_left[top] = LeftAt { scroll: live, loaded, focus };
                }
                if matches!(s.nav.last(), Some(Page::Library { .. })) {
                    s.lib_saved = Some(s.lib.clone());
                }
                s.nav.push(page.clone());
                Some(LeftAt::default())
            } else {
                // Back to a page: as it was left. Reloading the same page: leave it where it is.
                let left = s.restore.take();
                s.reload_count = left.map_or(0, |l| l.loaded);
                left
            };
            let n = s.nav.len();
            s.nav_left.truncate(n);
            if let Some(ui) = self.ui.upgrade() {
                ui.set_can_go_back(s.nav.len() > 1);
                ui.set_current_lib(match s.nav.last() {
                    Some(Page::Library { id, .. }) => id.as_str().into(),
                    _ => "".into(),
                });
            }
            target
        };
        if let Some(left) = target {
            if let Some(ui) = self.ui.upgrade() {
                ui.global::<PageScroll>().set_y(0.0);
            }
            self.restore_later(left);
        }
        match page {
            Page::Home => self.show_home(),
            Page::Library { id, title } => self.show_children(id, title),
            Page::Detail { id } => self.show_detail(id, None),
            Page::Person { id } => self.show_person(id),
            Page::Genre { name, kind } => self.show_genre(name, kind),
            Page::Search(t) => self.show_search(t),
            Page::Favorites => self.show_favorites(),
            Page::LiveTv => self.show_guide(),
            Page::Recordings => self.show_recordings(),
            Page::Server => self.load_server(true),
            Page::Settings => self.show_settings(),
            Page::SeerrConnect => self.show_sr_connect(),
            Page::SeerrDiscover => self.show_sr_discover(),
            Page::SeerrDetail { kind, id } => self.show_sr_detail(kind, id),
            Page::SeerrRequests => {
                self.load_sr_quota();
                self.show_sr_requests()
            }
            Page::SeerrWatchlist => {
                self.load_sr_quota();
                self.show_sr_watchlist()
            }
            Page::SeerrBrowse { title } => self.show_sr_browse(title),
            Page::SeerrCollection { kind, id, name } => {
                if let Some(k) = seerr::collection(&kind, id) {
                    self.show_sr_collection(k, name)
                }
            }
            Page::SeerrPerson { id } => self.show_sr_person(id),
            Page::SeerrIssues => {
                self.load_sr_quota();
                self.show_sr_issues()
            }
            Page::SeerrIssue { id } => self.show_sr_issue(id),
            Page::SeerrUsers => {
                self.load_sr_quota();
                self.show_sr_users()
            }
            Page::SeerrUser { id } => self.show_sr_user(id),
            Page::Notifications => self.show_notifications(),
            Page::ManageAlerts => self.show_manage_alerts(),
            Page::Downloads => self.show_downloads(),
        }
    }

    fn go_back(&self) {
        let page = {
            let mut s = self.st.lock().unwrap();
            // The mini player leaves the pages usable, so Back works there as usual.
            let full = s.playing && !self.ui.upgrade().is_some_and(|ui| ui.get_mini());
            if full || Instant::now() < s.block_back_until || s.nav.len() < 2 {
                return;
            }
            s.nav.pop();
            s.restore = s.nav_left.get(s.nav.len().saturating_sub(1)).copied();
            s.nav.last().cloned()
        };
        if let Some(p) = page {
            self.navigate(p, false);
        }
    }

    /// Puts the page just opened back as it was left: its scroll position, then the focus. Lists and pictures load
    /// after the page appears, so it waits until the page is long enough. Gives up if the person scrolls or moves first.
    fn restore_later(&self, left: LeftAt) {
        let y = left.scroll;
        if y > -1.0 && left.focus.is_none() {
            restore_cancel();
            return;
        }
        let weak = self.ui.clone();
        let tries = std::cell::Cell::new(0u32);
        let ticks = std::cell::Cell::new(0u32);
        // Ticks for which the page has stayed where it was put.
        let held = std::cell::Cell::new(0u32);
        let timer = slint::Timer::default();
        timer.start(slint::TimerMode::Repeated, Duration::from_millis(16), move || {
            let Some(ui) = weak.upgrade() else { return };
            let g = ui.global::<PageScroll>();
            ticks.set(ticks.get() + 1);
            // The clock (about 3 s) only runs once the server has answered; a long library takes a while (30 s at most).
            let loading = ui.get_busy() && ticks.get() < 1900;
            if !loading {
                tries.set(tries.get() + 1);
            }
            let late = tries.get() > 190;
            let now = g.get_y();
            if y < -1.0 && held.get() == 0 {
                if now < -1.0 {
                    // The person scrolled before we got there: leave it.
                    return restore_cancel();
                }
                if g.get_range() >= -y - 2.0 {
                    // The page is long enough: jump straight back (a glide felt slow).
                    g.set_y(y);
                } else if late {
                    // Never got long enough: go as far as it does.
                    g.set_y(-g.get_range().max(0.0));
                } else {
                    return;
                }
                held.set(1);
                return;
            }
            // `range` can still be the previous page's for a moment, and an emptied list snaps back to the top when its
            // titles arrive: then go there again.
            if y < -1.0 && now > -1.0 && !late {
                held.set(0);
                return;
            }
            held.set(held.get() + 1);
            if loading || (held.get() < 10 && !late) {
                return;
            }
            let Some(at) = left.focus else { return restore_cancel() };
            // Looking through every control is not free, so not on every tick.
            if (late || ticks.get() % 4 == 0) && (tvnav::focus_at(ui.window(), at, late) || late) {
                restore_cancel();
            }
        });
        RESTORE.with(|r| *r.borrow_mut() = Some(timer));
    }

    fn go_home(&self) {
        self.st.lock().unwrap().nav.clear();
        self.navigate(Page::Home, true);
    }

    fn reload_current(&self) {
        let page = self.st.lock().unwrap().nav.last().cloned();
        if let Some(p) = page {
            self.navigate(p, false);
        }
    }

    fn open_item(&self, id: String, kind: String) {
        if let Some(rest) = kind.strip_prefix("seerr:") {
            let mut parts = rest.split(':');
            let k = parts.next().unwrap_or("movie").to_string();
            let available = parts.next() == Some("1");
            self.sr_open_target(k, id, available);
            return;
        }
        if kind == "Person" {
            // Prefer the Seerr cast page (TMDB credits, requestable); fall back to the library's own.
            let Some((client, uid)) = self.session() else { return };
            let ctx = self.clone();
            self.rt.spawn(async move {
                let tmdb = client.item(&uid, &id).await.ok().and_then(|p| p.provider_ids.iter().find(|(k, _)| k.eq_ignore_ascii_case("tmdb")).and_then(|(_, v)| v.parse::<i64>().ok()));
                let linked = ctx.st.lock().unwrap().sr.client.is_some();
                let _ = slint::invoke_from_event_loop(move || match tmdb.filter(|_| linked) {
                    Some(id) => ctx.navigate(Page::SeerrPerson { id }, true),
                    None => ctx.navigate(Page::Person { id }, true),
                });
            });
            return;
        }
        if kind == "person" {
            return;
        }
        if kind == "TvChannel" {
            self.play_live(id, String::new());
            return;
        }
        let page = if kind == "LiveTvView" {
            Page::LiveTv
        } else if kind == "CollectionFolder" || kind == "UserView" {
            Page::Library { id, title: String::new() }
        } else {
            Page::Detail { id }
        };
        self.navigate(page, true);
    }

    // ---- pages

    /// Updates Home, if it is showing, a moment from now (several notifications arrive together). Any thread.
    fn refresh_home_soon(&self) {
        static LATEST: AtomicU64 = AtomicU64::new(0);
        let n = LATEST.fetch_add(1, Ordering::SeqCst) + 1;
        let ctx = self.clone();
        self.rt.spawn(async move {
            tokio::time::sleep(Duration::from_secs(3)).await;
            if LATEST.load(Ordering::SeqCst) != n {
                return;
            }
            let _ = slint::invoke_from_event_loop(move || {
                let Some(ui) = ctx.ui.upgrade() else { return };
                // Not while something plays: our own progress reports would refresh Home every few seconds (it is
                // reloaded anyway when the player closes).
                let (home, playing) = {
                    let s = ctx.st.lock().unwrap();
                    (matches!(s.nav.last(), Some(Page::Home)), s.playing)
                };
                if home && !playing && ui.get_page().as_str() == "home" && !ui.get_busy() {
                    ctx.load_home(true);
                }
            });
        });
    }

    /// Pull to refresh was let go past the line: reload what the page shows, then say how it went.
    fn pull_refresh(&self) {
        *PULL_STARTED.lock().unwrap() = Some(Instant::now());
        let (page, ui) = {
            let ui = self.ui.upgrade();
            (ui.as_ref().map(|u| u.get_page().to_string()).unwrap_or_default(), ui)
        };
        if ui.is_none() {
            return;
        }
        if page == "home" {
            self.load_home(true);
        } else {
            // Lists reload through the same path as opening the page again (their filters are kept).
            let current = self.st.lock().unwrap().nav.last().cloned();
            if let Some(p) = current {
                self.navigate(p, false);
            }
            self.pull_finish("UPDATED");
        }
        // Whatever happens, the panel does not stay up for ever.
        let ctx = self.clone();
        self.rt.spawn(async move {
            tokio::time::sleep(Duration::from_secs(12)).await;
            ctx.pull_finish("COULD NOT REFRESH");
        });
    }

    /// Shows `msg` in the pull panel (once it has been up for 0.8 s), then lets the page spring back.
    /// Does nothing if no pull is running, so it is safe to call from every loader.
    fn pull_finish(&self, msg: &str) {
        let msg = msg.to_string();
        let ctx = self.clone();
        self.rt.spawn(async move {
            let wait = PULL_STARTED
                .lock()
                .unwrap()
                .map(|t| Duration::from_millis(800).saturating_sub(t.elapsed()))
                .unwrap_or_default();
            tokio::time::sleep(wait).await;
            let _ = slint::invoke_from_event_loop(move || {
                let Some(ui) = ctx.ui.upgrade() else { return };
                let pull = ui.global::<Pull>();
                if !pull.get_refreshing() || !pull.get_status().is_empty() {
                    return;
                }
                *PULL_STARTED.lock().unwrap() = None;
                pull.set_status(msg.into());
                if msg_is_new(&pull.get_status()) {
                    platform::haptic(1);
                }
                let weak = ui.as_weak();
                slint::Timer::single_shot(Duration::from_millis(1000), move || {
                    if let Some(ui) = weak.upgrade() {
                        let pull = ui.global::<Pull>();
                        pull.set_refreshing(false);
                        pull.set_status("".into());
                    }
                });
            });
        });
    }

    /// A refresh nobody asked for found new titles: a small pill offers to scroll up to them for a few seconds.
    fn show_new_pill(&self, n: i32) {
        let Some(ui) = self.ui.upgrade() else { return };
        ui.global::<Pull>().set_new_count(n);
        let weak = ui.as_weak();
        slint::Timer::single_shot(Duration::from_secs(8), move || {
            if let Some(ui) = weak.upgrade() {
                ui.global::<Pull>().set_new_count(0);
            }
        });
    }

    fn show_home(&self) {
        self.load_home(false);
    }

    /// The administrator's message between the carousel and the rows (Emby).
    fn load_home_banner(&self, my: u64, client: Client, uid: String) {
        // The last message stays up while it is looked up again, so Home doesn't jump; never another server's.
        static FROM: Mutex<String> = Mutex::new(String::new());
        if let Some(ui) = self.ui.upgrade() {
            let mut from = FROM.lock().unwrap();
            if *from != client.base() {
                *from = client.base().to_string();
                ui.set_home_banner("".into());
            }
        }
        let ctx = self.clone();
        self.rt.spawn(async move {
            match client.home_banner(&uid).await {
                Ok(text) => {
                    let text = text.filter(|t| !recommends_foyer(t)).unwrap_or_default();
                    ctx.post(my, move |ui| ui.set_home_banner(text.into()));
                }
                Err(e) => dlog(&format!("home banner: {e}")),
            }
        });
    }

    /// `quiet` updates the Home already on screen in place, with no spinner and no error page.
    fn load_home(&self, quiet: bool) {
        let Some((client, uid)) = self.session() else { return };
        let my = if quiet { self.gen.fetch_add(1, Ordering::SeqCst) + 1 } else { self.begin() };
        if let (false, Some(ui)) = (quiet, self.ui.upgrade()) {
            ui.set_page("home".into());
            ui.set_rows(ModelRc::new(VecModel::<Row>::default()));
        }
        self.roulette_art();
        self.load_home_banner(my, client.clone(), uid.clone());
        let ctx = self.clone();
        self.rt.spawn(async move {
            let (resume, next, views) = tokio::join!(client.resume(&uid), client.next_up(&uid), client.views(&uid));
            // A quiet refresh keeps what is on screen rather than drop rows the server failed to send.
            let mut failed = resume.is_err() || next.is_err();
            let views = match views {
                Ok(v) => v,
                Err(_) if quiet => return ctx.pull_finish("COULD NOT REFRESH"),
                Err(e) => return ctx.fail(my, e),
            };
            {
                let libs: Vec<CardData> = views
                    .iter()
                    .map(|v| {
                        let mut c = card_for(&client, v, true);
                        c.subtitle = v.collection_type.clone().unwrap_or_default();
                        c
                    })
                    .collect();
                ctx.post(my, move |ui| show_libraries(ui, libs.iter().map(to_card).collect()));
            }
            let hidden = ctx.st.lock().unwrap().cfg.hidden_rows.clone();
            let shown = |name: &str| !hidden.iter().any(|h| h == name);
            let mut idx = 0usize;
            let mut fresh: Vec<(String, bool, Vec<CardData>)> = Vec::new();
            let mut add_cards = |title: &str, wide: bool, cards: Vec<CardData>, ctx: &Ctx| {
                if cards.is_empty() {
                    return;
                }
                if quiet {
                    fresh.push((title.to_string(), wide, cards));
                    return;
                }
                let jobs = cards.iter().enumerate().filter_map(|(c, card)| card.image.clone().map(|u| (Slot::Home(idx, c), u))).collect();
                let title = title.to_string();
                ctx.post(my, move |ui| {
                    ui.set_busy(false);
                    let row = Row { title: title.into(), wide, cards: cards_model(&cards) };
                    if let Some(m) = ui.get_rows().as_any().downcast_ref::<VecModel<Row>>() {
                        m.push(row);
                    }
                    set_hero_row(ui, false);
                });
                ctx.spawn_images(&client, my, jobs);
                idx += 1;
            };
            let cfg = ctx.st.lock().unwrap().cfg.clone();
            let to_cards = |items: &[Item], wide: bool| -> Vec<CardData> { items.iter().filter(|i| !hide::hidden(&cfg, i, false)).map(|i| card_for(&client, i, wide)).collect() };

            let mut resume = resume.unwrap_or_default();
            resume.retain(|i| !hide::hidden(&cfg, i, true));
            let order = home_order(&ctx.st.lock().unwrap().cfg);
            let next = next.unwrap_or_default();
            dlog(&format!("next up: the server returned {} shows", next.len()));
            let next = next.into_iter().filter(|i| !hide::hidden(&cfg, i, true)).collect::<Vec<_>>();
            // Every row's request starts now, together; the rows are still added in the chosen order as each one lands.
            let wanted = |k: &str| order.iter().any(|o| o == k) && shown(k);
            let next_task = wanted("nextup").then(|| {
                let (c, u, r) = (client.clone(), uid.clone(), resume.clone());
                tokio::spawn(async move { next_up_items(&c, &u, &r, next).await })
            });
            let requests_task = (wanted("requests") && {
                let s = ctx.st.lock().unwrap();
                s.cfg.seerr_enabled && s.sr.client.is_some()
            })
            .then(|| {
                let c = ctx.clone();
                tokio::spawn(async move { c.sr_home_cards().await })
            });
            let mut latest_tasks: Vec<_> = if wanted("latest") {
                views
                    .iter()
                    .take(6)
                    .filter(|v| matches!(v.collection_type.as_deref(), Some("movies" | "tvshows" | "homevideos" | "boxsets" | "music")))
                    .map(|v| {
                        let (c, u, id) = (client.clone(), uid.clone(), v.id.clone());
                        (v.name.clone(), tokio::spawn(async move { c.latest(&u, &id).await }))
                    })
                    .collect()
            } else {
                Vec::new()
            };
            let mut released_task = wanted("released").then(|| {
                let (c, u) = (client.clone(), uid.clone());
                let today = chrono::Local::now().format("%Y-%m-%d").to_string();
                tokio::spawn(async move { c.recently_released(&u, &today).await })
            });
            let (mut next_task, mut requests_task) = (next_task, requests_task);
            for key in order {
                if !shown(&key) {
                    continue;
                }
                match key.as_str() {
                    "media" => add_cards("My Media", true, to_cards(&views, true), &ctx),
                    "continue" => add_cards("Continue Watching", true, to_cards(&resume, true), &ctx),
                    "nextup" => {
                        if let Some(t) = next_task.take() {
                            let n = t.await.unwrap_or_default();
                            add_cards("Next Up", true, to_cards(&n, true), &ctx);
                        }
                    }
                    "requests" => {
                        if let Some(t) = requests_task.take() {
                            add_cards("My requests", false, t.await.unwrap_or_default(), &ctx);
                        }
                    }
                    "latest" => {
                        for (name, t) in std::mem::take(&mut latest_tasks) {
                            match t.await {
                                Ok(Ok(latest)) => add_cards(&format!("Recently added to {name}"), false, to_cards(&latest, false), &ctx),
                                _ => failed = true,
                            }
                        }
                    }
                    "released" => {
                        if let Some(t) = released_task.take() {
                            match t.await {
                                Ok(Ok(list)) => add_cards("Recently released", false, to_cards(&list, false), &ctx),
                                _ => failed = true,
                            }
                        }
                    }
                    _ => {}
                }
            }
            if !quiet {
                ctx.post(my, |ui| {
                    ui.set_busy(false);
                    set_hero_row(ui, true);
                });
            } else if failed {
                ctx.pull_finish("COULD NOT REFRESH");
            } else {
                let urls: Vec<Vec<Option<String>>> = fresh.iter().map(|(_, _, cards)| cards.iter().map(|c| c.image.clone()).collect()).collect();
                let ctx2 = ctx.clone();
                ctx.post(my, move |ui| {
                    let rows: Vec<Row> = fresh.into_iter().map(|(title, wide, cards)| Row { title: title.into(), wide, cards: cards_model(&cards) }).collect();
                    let model = ui.get_rows();
                    let Some(m) = model.as_any().downcast_ref::<VecModel<Row>>() else { return };
                    // How many titles are on Home now that were not before (a pull says so; otherwise a pill offers them).
                    let ids = |rows: &mut dyn Iterator<Item = Row>| -> std::collections::HashSet<String> {
                        rows.flat_map(|r| (0..r.cards.row_count()).filter_map(move |c| r.cards.row_data(c)).map(|c| c.id.to_string()).collect::<Vec<_>>()).collect()
                    };
                    let old = ids(&mut (0..m.row_count()).filter_map(|r| m.row_data(r)));
                    let fresh_ids = ids(&mut rows.iter().cloned());
                    let new_n = if old.is_empty() { 0 } else { fresh_ids.difference(&old).count() };
                    merge_rows(m, rows);
                    if ui.global::<Pull>().get_refreshing() {
                        ctx2.pull_finish(&if new_n > 0 { format!("{new_n} NEW") } else { "UP TO DATE".to_string() });
                    } else if new_n > 0 {
                        ctx2.show_new_pill(new_n as i32);
                    }
                    set_hero_row(ui, true);
                    // Only cards still without a picture: the ones already on screen kept theirs in the merge.
                    let mut jobs = Vec::new();
                    for (r, row_urls) in urls.into_iter().enumerate() {
                        let Some(row) = m.row_data(r) else { continue };
                        for (c, url) in row_urls.into_iter().enumerate() {
                            if let (Some(u), Some(card)) = (url, row.cards.row_data(c)) {
                                if card.loading {
                                    jobs.push((Slot::Home(r, c), u));
                                }
                            }
                        }
                    }
                    ctx2.spawn_images(&client, my, jobs);
                });
            }
        });
    }

    fn show_person(&self, id: String) {
        let Some((client, uid)) = self.session() else { return };
        let my = self.begin();
        if let Some(ui) = self.ui.upgrade() {
            ui.set_cards(ModelRc::new(VecModel::<Card>::default()));
            ui.set_grid_title("".into());
            ui.set_page("grid".into());
        }
        let ctx = self.clone();
        self.rt.spawn(async move {
            let name = client.item(&uid, &id).await.map(|p| p.name).unwrap_or_default();
            match client.person_items(&uid, &id).await {
                Ok(items) => ctx.show_grid(my, &client, name, items, "grid"),
                Err(e) => ctx.fail(my, e),
            }
        });
    }

    fn show_genre(&self, name: String, kind: String) {
        {
            let mut st = self.st.lock().unwrap();
            st.genre_more = Some((name.clone(), kind, 0));
            st.lib.parent.clear(); // "Load more" now means more of this genre
        }
        if let Some(ui) = self.ui.upgrade() {
            ui.set_cards(ModelRc::new(VecModel::<Card>::default()));
            ui.set_grid_title(name.into());
            ui.set_page("grid".into());
        }
        self.load_genre(false);
    }

    /// The first (or next) page of the genre on screen. A big library's genre is far too long for one request.
    fn load_genre(&self, append: bool) {
        let Some((client, uid)) = self.session() else { return };
        let Some((name, kind, offset)) = self.st.lock().unwrap().genre_more.clone() else { return };
        let offset = if append { offset } else { 0 };
        let count = self.grid_count(append);
        let my = if append { self.gen.load(Ordering::SeqCst) } else { self.begin() };
        let ctx = self.clone();
        self.rt.spawn(async move {
            match client.genre_page(&uid, &name, &kind, offset, count).await {
                Ok((items, total)) => {
                    let loaded = offset + items.len();
                    {
                        let mut st = ctx.st.lock().unwrap();
                        match st.genre_more.as_mut() {
                            Some(g) if g.0 == name && g.1 == kind => g.2 = loaded,
                            _ => return,
                        }
                    }
                    if append {
                        ctx.append_grid(my, &client, items, loaded < total);
                    } else {
                        ctx.show_grid(my, &client, name, items, "grid");
                        ctx.post(my, move |ui| ui.set_lib_can_more(loaded < total));
                    }
                }
                Err(e) => ctx.fail(my, e),
            }
        });
    }

    /// How many titles to ask for: one page, or everything that was loaded when a page is reopened by going back to it.
    fn grid_count(&self, append: bool) -> usize {
        let back = std::mem::take(&mut self.st.lock().unwrap().reload_count);
        if append { GRID_PAGE } else { back.max(GRID_PAGE) }
    }

    /// "Load more" on a grid page: the library's next page, or the genre's.
    fn grid_more(&self) {
        if self.st.lock().unwrap().genre_more.is_some() {
            self.load_genre(true);
        } else {
            self.load_library(true);
        }
    }

    /// Adds cards to the end of the grid on screen. Picture slots are counted from what the grid really holds,
    /// as hidden items never become cards.
    fn append_grid(&self, my: u64, client: &Client, items: Vec<Item>, can_more: bool) {
        let items = self.visible(items);
        let cards: Vec<CardData> = items.iter().map(|i| card_for(client, i, false)).collect();
        let (ctx, client) = (self.clone(), client.clone());
        self.post(my, move |ui| {
            ui.set_busy(false);
            ui.set_lib_can_more(can_more);
            let model = ui.get_cards();
            let Some(m) = model.as_any().downcast_ref::<VecModel<Card>>() else { return };
            let base = m.row_count();
            let mut jobs = Vec::new();
            for (i, c) in cards.iter().enumerate() {
                m.push(to_card(c));
                if let Some(u) = c.image.clone() {
                    jobs.push((Slot::Grid(base + i), u));
                }
            }
            ctx.spawn_images(&client, my, jobs);
        });
    }

    fn show_grid(&self, my: u64, client: &Client, title: String, items: Vec<Item>, page: &'static str) {
        let items = self.visible(items);
        let cards: Vec<CardData> = items.iter().map(|i| card_for(client, i, false)).collect();
        let jobs = cards.iter().enumerate().filter_map(|(i, c)| c.image.clone().map(|u| (Slot::Grid(i), u))).collect();
        self.post(my, move |ui| {
            ui.set_busy(false);
            ui.set_fav_watched(-1);
            ui.set_fav_tabs(ModelRc::new(VecModel::<SharedString>::default()));
            ui.set_lib_controls(false);
            ui.set_lib_can_more(false);
            ui.set_grid_title(title.into());
            ui.set_cards(cards_model(&cards));
            ui.set_page(page.into());
        });
        self.spawn_images(client, my, jobs);
    }

    fn show_guide(&self) {
        let Some((client, uid)) = self.session() else { return };
        let my = self.begin();
        if let Some(ui) = self.ui.upgrade() {
            ui.set_channels(ModelRc::new(VecModel::<Chan>::default()));
            ui.set_page("livetv".into());
        }
        let ctx = self.clone();
        self.rt.spawn(async move {
            let channels = match client.live_channels(&uid, 150).await {
                Ok(c) => c,
                Err(e) => return ctx.fail(my, e),
            };
            let now = chrono::Utc::now().timestamp();
            let from = now - now % 1800;
            let to = from + GUIDE_MINUTES * 60;
            let iso = |t: i64| {
                chrono::DateTime::from_timestamp(t, 0)
                    .unwrap_or_default()
                    .to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
            };
            let ids: Vec<String> = channels.iter().map(|c| c.id.clone()).collect();
            let programs = client.live_programs(&uid, &ids, &iso(from), &iso(to)).await.unwrap_or_default();

            let clock = |t: i64| {
                chrono::DateTime::from_timestamp(t, 0)
                    .map(|d| d.with_timezone(&chrono::Local).format("%-I:%M %p").to_string())
                    .unwrap_or_default()
            };
            let parse = |s: &Option<String>| {
                s.as_deref().and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok()).map(|d| d.timestamp())
            };

            let mut by_channel: std::collections::HashMap<String, Vec<ProgData>> = std::collections::HashMap::new();
            for p in &programs {
                let (Some(cid), Some(st), Some(en)) = (p.channel_id.clone(), parse(&p.start_date), parse(&p.end_date)) else {
                    continue;
                };
                let a = ((st - from).max(0) as f32) / 60.0;
                let b = ((en.min(to) - from) as f32) / 60.0;
                let (x, w) = (a * PX_PER_MIN + 1.0, (b - a) * PX_PER_MIN - 2.0);
                if w < 4.0 {
                    continue;
                }
                by_channel.entry(cid.clone()).or_default().push(ProgData {
                    id: p.id.clone(),
                    channel: cid,
                    timer: p.timer_id.clone().unwrap_or_default(),
                    series_timer: p.series_timer_id.clone().unwrap_or_default(),
                    title: p.name.clone(),
                    sub: p.episode_title.clone().unwrap_or_else(|| format!("{} – {}", clock(st), clock(en))),
                    x,
                    w,
                    now: st <= now && now < en,
                });
            }

            let chans: Vec<ChanData> = channels
                .iter()
                .map(|c| ChanData {
                    id: c.id.clone(),
                    name: c.name.clone(),
                    number: c.number.clone().unwrap_or_default(),
                    progs: by_channel.remove(&c.id).unwrap_or_default(),
                })
                .collect();
            let jobs: Vec<(Slot, String)> = channels
                .iter()
                .enumerate()
                .filter_map(|(i, c)| client.image_url(c, ImageKind::Primary, 120).map(|u| (Slot::Logo(i), u)))
                .collect();
            let marks: Vec<(String, f32)> = (0..GUIDE_MINUTES / 30)
                .map(|i| (clock(from + i * 1800), (i * 30) as f32 * PX_PER_MIN))
                .collect();

            ctx.post(my, move |ui| {
                ui.set_busy(false);
                ui.set_guide_width(GUIDE_MINUTES as f32 * PX_PER_MIN);
                ui.set_time_marks(ModelRc::new(VecModel::from(
                    marks.into_iter().map(|(l, x)| TimeMark { label: l.into(), x }).collect::<Vec<_>>(),
                )));
                let rows: Vec<Chan> = chans
                    .into_iter()
                    .map(|c| Chan {
                        id: c.id.into(),
                        name: c.name.into(),
                        number: c.number.into(),
                        logo: Image::default(),
                        progs: ModelRc::new(VecModel::from(
                            c.progs
                                .into_iter()
                                .map(|p| Prog { id: p.id.into(), title: p.title.into(), sub: p.sub.into(), x: p.x, w: p.w, now: p.now, channel: p.channel.into(), timer: p.timer.into(), series_timer: p.series_timer.into() })
                                .collect::<Vec<_>>(),
                        )),
                    })
                    .collect();
                ui.set_channels(ModelRc::new(VecModel::from(rows)));
            });
            ctx.spawn_images(&client, my, jobs);
        });
    }

    fn show_children(&self, id: String, title: String) {
        self.show_server_library(id, title);
    }

    /// Favourites page: everything the user has hearted.
    fn show_favorites(&self) {
        let (id, title) = (String::new(), "Favourites".to_string());
        let Some((client, uid)) = self.session() else { return };
        {
            let mut s = self.st.lock().unwrap();
            s.lib = LibView { parent: id, title: title.clone(), ..Default::default() };
            if !s.fav_keep {
                s.fav_query.clear();
                s.fav_letter.clear();
            }
        }
        let (keep_query, keep_letter, keep) = {
            let s = self.st.lock().unwrap();
            (s.fav_query.clone(), s.fav_letter.clone(), s.fav_keep)
        };
        let my = self.begin();
        if let Some(ui) = self.ui.upgrade() {
            ui.set_fav_query(keep_query.into());
            ui.set_fav_letter(keep_letter.into());
            ui.set_fav_watched(-1);
            ui.set_cards(ModelRc::new(VecModel::<Card>::default()));
            ui.set_grid_title(title.clone().into());
            ui.set_lib_controls(false);
            ui.set_lib_can_more(false);
            // The sub-tabs (and with them the bottom bar's selected Favourites tab) show straight away, not once the
            // list has loaded; "Other" joins them if there is anything for it.
            ui.set_fav_tabs(ModelRc::new(VecModel::from(vec![SharedString::from("TV"), SharedString::from("Movies")])));
            ui.set_fav_tab(if keep { self.st.lock().unwrap().fav_sub.min(1) as i32 } else { 0 });
            ui.set_page("grid".into());
        }
        let ctx = self.clone();
        self.rt.spawn(async move {
            match client.favorites(&uid, 20000).await {
                Ok(items) => {
                    {
                        // Open on the first sub-tab that has something in it.
                        let mut s = ctx.st.lock().unwrap();
                        if !keep {
                            s.fav_sub = (0..3).find(|k| items.iter().any(|i| fav_group(i) == *k)).unwrap_or(0);
                        }
                        s.fav_items = items;
                    }
                    ctx.favs_view(my, &client);
                }
                Err(e) => ctx.fail(my, e),
            }
        });
    }

    /// Shows the Mine tab's current TV / Movies / Other sub-tab.
    fn favs_view(&self, my: u64, client: &Client) {
        let (items, sub, title, query, letter) = {
            let s = self.st.lock().unwrap();
            (s.fav_items.clone(), s.fav_sub, s.lib.title.clone(), s.fav_query.trim().to_lowercase(), s.fav_letter.clone())
        };
        let mut tabs = vec!["TV", "Movies"];
        if items.iter().any(|i| fav_group(i) == 2) {
            tabs.push("Other");
        }
        let sub = sub.min(tabs.len() - 1);
        // A search looks through everything; otherwise just the picked sub-tab.
        let shown: Vec<Item> = items
            .into_iter()
            .filter(|i| if query.is_empty() { fav_group(i) == sub } else { i.name.to_lowercase().contains(&query) })
            .filter(|i| letter_ok(&i.name, &letter))
            .collect();
        let (shown, watched) = split_watched(self.visible(shown));
        self.show_grid(my, client, title, shown, "grid");
        self.post(my, move |ui| {
            ui.set_fav_watched(watched);
            ui.set_fav_tabs(ModelRc::new(VecModel::from(tabs.into_iter().map(SharedString::from).collect::<Vec<_>>())));
            ui.set_fav_tab(sub as i32);
        });
    }

    fn fav_search(&self, q: String) {
        let Some((client, _)) = self.session() else { return };
        self.st.lock().unwrap().fav_query = q;
        let my = self.begin();
        self.favs_view(my, &client);
    }

    fn fav_letter_picked(&self, l: String) {
        let Some((client, _)) = self.session() else { return };
        let chosen = {
            let mut s = self.st.lock().unwrap();
            s.fav_letter = if l == "All" || s.fav_letter == l { String::new() } else { l };
            s.fav_letter.clone()
        };
        if let Some(ui) = self.ui.upgrade() {
            ui.set_fav_letter(chosen.into());
        }
        let my = self.begin();
        self.favs_view(my, &client);
    }

    fn fav_tab_picked(&self, i: i32) {
        let Some((client, _)) = self.session() else { return };
        self.st.lock().unwrap().fav_sub = i.max(0) as usize;
        let my = self.begin();
        self.favs_view(my, &client);
    }

    fn show_server_library(&self, id: String, title: String) {
        let sort = {
            let mut st = self.st.lock().unwrap();
            let sort = st.cfg.library_sort.min(SORTS.len() - 1);
            st.lib = match st.lib_saved.take().filter(|_| std::mem::take(&mut st.lib_keep)) {
                // Back from an item: the sort, genre, letter and search it was left with.
                Some(saved) if saved.parent == id => LibView { loaded: 0, total: 0, title: title.clone(), ..saved },
                _ => LibView { parent: id, title: title.clone(), sort, ..Default::default() },
            };
            st.genre_more = None;
            st.lib.sort
        };
        let lv = self.st.lock().unwrap().lib.clone();
        if let Some(ui) = self.ui.upgrade() {
            ui.set_cards(ModelRc::new(VecModel::<Card>::default()));
            ui.set_grid_title(title.into());
            ui.set_lib_controls(true);
            ui.set_fav_tabs(ModelRc::new(VecModel::<SharedString>::default()));
            ui.set_lib_can_more(false);
            ui.set_lib_total(0);
            ui.set_lib_sort_index(sort as i32);
            let mut genres = vec![SharedString::from("All genres")];
            genres.extend(lv.genres.iter().map(|g| SharedString::from(g.as_str())));
            let genre_index = lv.genre.as_ref().and_then(|g| lv.genres.iter().position(|x| x == g)).map_or(0, |p| p + 1);
            ui.set_lib_genre_index(genre_index as i32);
            ui.set_lib_letter(lv.letter.clone().unwrap_or_default().into());
            ui.set_lib_query(lv.search.clone().unwrap_or_default().into());
            ui.set_lib_genres(ModelRc::new(VecModel::from(genres)));
            ui.set_page("grid".into());
        }
        self.load_library(false);
    }

    /// Loads the first page (after a sort/filter change) or the next one of the current library.
    fn load_library(&self, append: bool) {
        let Some((client, uid)) = self.session() else { return };
        let my = if append { self.gen.load(Ordering::SeqCst) } else { self.begin() };
        let lv = self.st.lock().unwrap().lib.clone();
        if lv.parent.is_empty() {
            return;
        }
        let (sort_by, descending) = SORTS[lv.sort.min(SORTS.len() - 1)];
        let offset = if append { lv.loaded } else { 0 };
        let query = Browse {
            sort_by: sort_by.into(),
            descending,
            genre: lv.genre.clone(),
            letter: lv.letter.clone(),
            search: lv.search.clone(),
            start: offset,
            limit: self.grid_count(append),
        };
        let ctx = self.clone();
        self.rt.spawn(async move {
            let title = if !append && lv.title.is_empty() {
                client.item(&uid, &lv.parent).await.map(|i| i.name).unwrap_or_default()
            } else {
                lv.title.clone()
            };
            let genres = if !append && lv.genres.is_empty() { client.genres(&uid, &lv.parent).await.unwrap_or_default() } else { Vec::new() };
            match client.browse(&uid, &lv.parent, &query).await {
                Ok((items, total)) => {
                    {
                        let mut st = ctx.st.lock().unwrap();
                        if st.lib.parent == lv.parent {
                            st.lib.loaded = offset + items.len();
                            st.lib.total = total;
                            if !append {
                                st.lib.title = title.clone();
                            }
                            if !genres.is_empty() {
                                st.lib.genres = genres.clone();
                            }
                        }
                    }
                    ctx.show_library_page(my, &client, title, items, total, genres, append, offset);
                }
                Err(e) => ctx.fail(my, e),
            }
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn show_library_page(&self, my: u64, client: &Client, title: String, items: Vec<Item>, total: usize, genres: Vec<String>, append: bool, offset: usize) {
        // `offset` counts the server's items; the grid can hold fewer (hidden ones never become cards).
        let can_more = offset + items.len() < total;
        if append {
            return self.append_grid(my, client, items, can_more);
        }
        let items = self.visible(items);
        let cards: Vec<CardData> = items.iter().map(|i| card_for(client, i, false)).collect();
        let jobs = cards.iter().enumerate().filter_map(|(i, c)| c.image.clone().map(|u| (Slot::Grid(i), u))).collect();
        self.post(my, move |ui| {
            ui.set_busy(false);
            ui.set_lib_controls(true);
            ui.set_lib_total(total as i32);
            ui.set_lib_can_more(can_more);
            ui.set_grid_title(title.into());
            ui.set_cards(cards_model(&cards));
            if !genres.is_empty() {
                let mut g = vec![SharedString::from("All genres")];
                g.extend(genres.into_iter().map(SharedString::from));
                ui.set_lib_genres(ModelRc::new(VecModel::from(g)));
            }
            ui.set_page("grid".into());
        });
        self.spawn_images(client, my, jobs);
    }

    /// Watched / favourite toggle on the detail page: updates at once, reverts if the server refuses.
    fn toggle_detail_flag(&self, favorite: bool) {
        let Some((client, uid)) = self.session() else { return };
        let Some(ui) = self.ui.upgrade() else { return };
        let mut d = ui.get_detail();
        let id = d.id.to_string();
        let now = if favorite { !d.favorite } else { !d.played };
        if favorite {
            d.favorite = now;
        } else {
            d.played = now;
            if now {
                d.can_resume = false;
                d.progress = 0.0;
                d.remaining = "".into();
            }
        }
        ui.set_detail(d);
        let weak = self.ui.clone();
        self.rt.spawn(async move {
            let res = if favorite { client.set_favorite(&uid, &id, now).await } else { client.set_played(&uid, &id, now).await };
            if let Err(e) = res {
                applog(&format!("toggle {} failed: {e}", if favorite { "favourite" } else { "watched" }));
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(ui) = weak.upgrade() {
                        let mut d = ui.get_detail();
                        if d.id.as_str() == id {
                            if favorite {
                                d.favorite = !now;
                            } else {
                                d.played = !now;
                            }
                            ui.set_detail(d);
                        }
                    }
                });
            }
        });
    }

    fn lib_set(&self, f: impl FnOnce(&mut LibView)) {
        {
            let mut st = self.st.lock().unwrap();
            f(&mut st.lib);
            st.lib.loaded = 0;
        }
        // A new sort, filter or search starts at the top, or a short result would be off the screen.
        restore_cancel();
        if let Some(ui) = self.ui.upgrade() {
            ui.global::<PageScroll>().set_y(0.0);
        }
        self.load_library(false);
    }

    fn set_history_ui(&self, ui: &AppWindow) {
        let h = self.st.lock().unwrap().cfg.search_history.clone();
        ui.set_history(ModelRc::new(VecModel::from(h.into_iter().map(SharedString::from).collect::<Vec<_>>())));
    }

    fn add_history(&self, term: &str) {
        let mut s = self.st.lock().unwrap();
        let h = &mut s.cfg.search_history;
        h.retain(|x| !x.eq_ignore_ascii_case(term));
        h.insert(0, term.to_string());
        h.truncate(12);
        save_config(&s.cfg);
    }

    fn clear_history(&self) {
        {
            let mut s = self.st.lock().unwrap();
            s.cfg.search_history.clear();
            save_config(&s.cfg);
        }
        if let Some(ui) = self.ui.upgrade() {
            self.set_history_ui(&ui);
        }
    }

    /// Search from the search page replaces the current entry instead of stacking.
    fn do_search(&self, term: String) {
        {
            let mut s = self.st.lock().unwrap();
            if matches!(s.nav.last(), Some(Page::Search(_))) {
                s.nav.pop();
            }
        }
        self.navigate(Page::Search(term), true);
    }

    fn show_search(&self, term: String) {
        let Some((client, uid)) = self.session() else { return };
        let my = self.begin();
        if let Some(ui) = self.ui.upgrade() {
            ui.set_cards(ModelRc::new(VecModel::<Card>::default()));
            ui.set_search_text(term.clone().into());
            ui.set_page("search".into());
        }
        if term.is_empty() {
            if let Some(ui) = self.ui.upgrade() {
                ui.set_search_active(false);
                ui.set_busy(false);
                self.set_history_ui(&ui);
            }
            return;
        }
        self.add_history(&term);
        if let Some(ui) = self.ui.upgrade() {
            ui.set_search_active(true);
            ui.set_grid_title(format!("Results for “{term}”").into());
            self.set_history_ui(&ui);
        }
        let ctx = self.clone();
        self.rt.spawn(async move {
            match client.search(&uid, &term).await {
                Ok(items) => ctx.show_grid(my, &client, format!("Results for “{term}”"), items, "search"),
                Err(e) => ctx.fail(my, e),
            }
        });
    }

    // ---- settings

    fn sync_settings(&self, ui: &AppWindow) {
        self.sync_hidden(ui);
        self.sync_servers(ui);
        let s = self.st.lock().unwrap();
        let q = Quality::from_cfg(&s.cfg.quality);
        ui.set_quality_index(match q {
            Quality::Direct => 0,
            Quality::Auto => 1,
            Quality::Max(i) => 2 + i as i32,
        });
        ui.set_autoplay_next(s.cfg.autoplay_next);
        ui.set_show_clock(s.cfg.show_clock);
        ui.set_clock_24h(s.cfg.clock_24h);
        ui.set_haptics(s.cfg.haptics);
        platform::draw_into_cutout();
        HAPTICS.store(s.cfg.haptics, Ordering::Relaxed);
        ui.set_clock_with_controls(s.cfg.clock_with_controls);
        ui.set_clock_size(s.cfg.clock_size as i32);
        ui.set_auto_skip_intro(s.cfg.auto_skip_intro);
        ui.set_rewind_secs(s.cfg.rewind_secs);
        ui.set_forward_secs(s.cfg.forward_secs);
        ui.set_rewind_index(skip_step_index(s.cfg.rewind_secs));
        ui.set_forward_index(skip_step_index(s.cfg.forward_secs));
        ui.set_hw_decode(s.cfg.hw_decode);
        ui.set_hw_mode(s.cfg.hw_mode as i32);
        ui.set_audio_level(s.cfg.audio_level.min(2) as i32);
        ui.set_on_top(s.cfg.always_on_top);
        ui.set_sub_lang_index(s.cfg.sub_lang as i32);
        ui.set_material_index(s.cfg.material as i32);
        ui.set_nav_pinned(s.cfg.nav_pinned);
        let across = s.cfg.tv_across.min(foyer_core::TV_ACROSS.len() - 1);
        ui.set_tv_across_index(across as i32);
        ui.global::<Scale>().set_across(foyer_core::TV_ACROSS[across]);
        ui.set_hover_backdrop(s.cfg.hover_backdrop);
        ui.set_match_refresh(s.cfg.match_refresh);
        ui.set_cec_on(s.cfg.cec);
        ui.set_background_notify(s.cfg.background_notify);
        ui.set_start_at_login(platform::start_at_login());
        let shown = |n: &str| !s.cfg.hidden_rows.iter().any(|h| h == n);
        let _ = shown;
        ui.set_home_rows(home_rows_model(&s.cfg));
        ui.set_home_continue(shown("continue"));
        ui.set_home_nextup(shown("nextup"));
        ui.set_home_requests(shown("requests"));
        ui.set_home_media(shown("media"));
        ui.set_home_latest(shown("latest"));
        ui.set_seerr_on(s.cfg.seerr_enabled);
        ui.set_notify_enabled(s.cfg.notify_enabled);
        ui.set_notify_movies(s.cfg.notify_movies);
        ui.set_notify_windows(s.cfg.notify_windows);
        ui.set_notify_issues(s.cfg.notify_issues);
        ui.set_notify_my_issues(s.cfg.notify_my_issues);
        ui.set_notify_anything(s.cfg.notify_anything);
        ui.set_update_check_on(s.cfg.update_check);
        ui.set_update_install_on(s.cfg.update_install);
        ui.set_app_version(update::current_version().into());
        ui.set_notify_interval(s.cfg.notify_interval as i32);
        ui.set_debug_logging(s.cfg.debug_logging);
        ui.set_close_to_tray(s.cfg.close_to_tray);
        ui.set_hide_spoilers(s.cfg.hide_spoilers);
        ui.set_desc_icon(s.cfg.desc_icon);
        ui.set_watchlist_auto(s.cfg.watchlist_autoremove);
        ui.set_next_air_on(s.cfg.next_air);
        ui.set_ui_scale_index(s.cfg.ui_scale.min(UI_SCALES.len() - 1) as i32);
        ui.set_card_scale_index(s.cfg.card_scale.min(CARD_SCALES.len() - 1) as i32);
        ui.global::<Scale>().set_base(CARD_SCALES[s.cfg.card_scale.min(CARD_SCALES.len() - 1)]);
        ui.global::<Scale>().set_auto(s.cfg.card_auto);
        ui.set_card_auto(s.cfg.card_auto);
        ui.set_sr_url(s.cfg.seerr_url.clone().into());
    }

    /// Applies the configured accent: the Windows one, or the picked colour.
    fn refresh_accent(&self, sync_picker: bool) {
        let (mode, picked, exact) = {
            let s = self.st.lock().unwrap();
            (s.cfg.accent_mode, s.cfg.accent_rgb, s.cfg.accent_exact)
        };
        let rgb = if mode == 0 { platform::system_accent().unwrap_or(picked) } else { picked };
        if let Some(ui) = self.ui.upgrade() {
            ui.set_accent_mode(mode as i32);
            ui.set_accent_exact(exact);
            apply_accent(&ui, rgb, exact, sync_picker);
        }
    }

    fn show_settings(&self) {
        self.begin();
        if let Some(ui) = self.ui.upgrade() {
            ui.set_busy(false);
            self.sync_settings(&ui);
            ui.set_page("settings".into());
        }
    }

    fn update_cfg(&self, f: impl FnOnce(&mut Config)) {
        let mut s = self.st.lock().unwrap();
        // A background check changes the file as it is now, never a copy taken before the app saved.
        if self.headless {
            s.cfg = load_config();
        }
        f(&mut s.cfg);
        save_config(&s.cfg);
        notes::sync_followed(&s.cfg.followed);
        if !self.headless {
            platform::schedule_background_checks(background_minutes(&s.cfg));
        }
    }

    // ---- server administration

    fn load_server(&self, first: bool) {
        let Some((client, _)) = self.session() else { return };
        let my = if first {
            let my = self.begin();
            if let Some(ui) = self.ui.upgrade() {
                ui.set_page("server".into());
            }
            my
        } else {
            self.gen.load(Ordering::SeqCst)
        };
        let ctx = self.clone();
        self.rt.spawn(async move {
            let (info, sessions, tasks, folders, activity) = tokio::join!(
                client.system_info(),
                client.sessions(),
                client.scheduled_tasks(),
                client.virtual_folders(),
                client.activity(15)
            );
            let info = match info {
                Ok(i) => i,
                Err(e) => {
                    if first {
                        ctx.fail(my, e);
                    }
                    return;
                }
            };
            let local = |s: &Option<String>| {
                s.as_deref()
                    .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
                    .map(|d| d.with_timezone(&chrono::Local).format("%b %-d, %-I:%M %p").to_string())
                    .unwrap_or_default()
            };

            let detail = [
                Some(format!("{} Server {}", client.kind().label(), info.version)),
                info.operating_system.clone(),
                info.local_address.clone(),
            ]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join("  ·  ");
            let info_row = ServerInfo {
                name: info.server_name.clone().into(),
                detail: detail.into(),
                update: info.has_update_available,
                restart_pending: info.has_pending_restart,
            };

            // Only people who are actually watching something.
            let playing: Vec<_> = sessions.unwrap_or_default().into_iter().filter(|s| s.user_name.is_some() && s.now_playing_item.is_some()).collect();
            let session_images: Vec<Option<String>> = playing
                .iter()
                .map(|s| s.now_playing_item.as_ref().and_then(|i| client.image_url(i, ImageKind::Backdrop, 400).or_else(|| client.image_url(i, ImageKind::Primary, 400))))
                .collect();
            let session_data: Vec<(String, String, String, bool, f32, bool, String, f32)> = playing
                .into_iter()
                .map(|s| {
                    let who = [s.user_name.clone(), s.client.clone().zip(s.device_name.clone()).map(|(c, d)| format!("{c} on {d}"))]
                        .into_iter()
                        .flatten()
                        .collect::<Vec<_>>()
                        .join(" · ");
                    let i = s.now_playing_item.as_ref().expect("filtered");
                    let now = if i.kind == "Episode" {
                        format!("{} {} {}", i.series_name.clone().unwrap_or_default(), episode_tag(i), i.name)
                    } else {
                        i.name.clone()
                    };
                    let pos = s.play_state.as_ref().and_then(|p| p.position_ticks).unwrap_or(0);
                    let total = i.run_time_ticks.unwrap_or(0);
                    (
                        s.id.clone(),
                        who,
                        now,
                        s.play_state.as_ref().is_some_and(|p| p.is_paused),
                        if total > 0 { (pos as f32 / total as f32).clamp(0.0, 1.0) } else { 0.0 },
                        s.supports_remote_control,
                        format!("{} / {}", clock(pos / TICKS_PER_SEC), clock(total / TICKS_PER_SEC)),
                        (total / TICKS_PER_SEC) as f32,
                    )
                })
                .collect();

            let task_rows: Vec<TaskRow> = tasks
                .unwrap_or_default()
                .into_iter()
                .map(|t| {
                    let running = t.state == "Running" || t.state == "Cancelling";
                    let pct = t.current_progress_percentage.unwrap_or(0.0);
                    TaskRow {
                        id: t.id.clone().into(),
                        name: t.name.clone().into(),
                        status: if running {
                            format!("{} · {} {pct:.0}%", t.category.clone().unwrap_or_default(), t.state)
                        } else {
                            format!("{} · {}", t.category.clone().unwrap_or_default(), t.state)
                        }
                        .into(),
                        progress: (pct / 100.0) as f32,
                        running,
                    }
                })
                .collect();

            let folder_rows: Vec<FolderRow> = folders
                .unwrap_or_default()
                .into_iter()
                .map(|f| FolderRow { name: f.name.into(), paths: f.locations.join("   ·   ").into() })
                .collect();

            let activity_rows: Vec<ActivityRow> = activity
                .unwrap_or_default()
                .into_iter()
                .map(|a| ActivityRow { text: a.name.into(), date: local(&a.date).into() })
                .collect();

            let (ctx2, client2) = (ctx.clone(), client.clone());
            ctx.post(my, move |ui| {
                ui.set_busy(false);
                ui.set_server_info(info_row);
                // Update sessions in place when the set is unchanged, so a message being typed survives
                // refreshes; pictures are only fetched again when the title changes.
                let session_rows: Vec<SessionRow> = session_data
                    .into_iter()
                    .map(|(id, title, now, paused, progress, remote, clock, total_secs)| SessionRow {
                        id: id.into(),
                        title: title.into(),
                        now: now.into(),
                        paused,
                        progress,
                        remote,
                        image: Image::default(),
                        clock: clock.into(),
                        total_secs,
                    })
                    .collect();
                let m = ui.get_sessions();
                let mut fetch = Vec::new();
                let same = m.row_count() == session_rows.len() && session_rows.iter().enumerate().all(|(i, r)| m.row_data(i).is_some_and(|o| o.id == r.id));
                if same {
                    for (i, mut r) in session_rows.into_iter().enumerate() {
                        let old = m.row_data(i).expect("same");
                        if old.now == r.now {
                            r.image = old.image;
                        } else {
                            fetch.push(i);
                        }
                        m.set_row_data(i, r);
                    }
                } else {
                    fetch = (0..session_rows.len()).collect();
                    ui.set_sessions(ModelRc::new(VecModel::from(session_rows)));
                }
                let jobs = fetch.into_iter().filter_map(|i| session_images[i].clone().map(|u| (Slot::Session(i), u))).collect();
                ctx2.spawn_images(&client2, my, jobs);
                // In place, as this runs every few seconds: the focus stays on the task or folder it is on.
                if let Some(m) = in_place(&ui.get_tasks(), task_rows) {
                    ui.set_tasks(m);
                }
                if let Some(m) = in_place(&ui.get_folders(), folder_rows) {
                    ui.set_folders(m);
                }
                if let Some(m) = in_place(&ui.get_activity(), activity_rows) {
                    ui.set_activity(m);
                }
            });
        });
    }

    /// Runs an admin action in the background, then refreshes the server page.
    fn server_action<F, Fut>(&self, f: F)
    where
        F: FnOnce(Client) -> Fut + Send + 'static,
        Fut: std::future::Future<Output = emby_api::Result<()>> + Send + 'static,
    {
        let Some((client, _)) = self.session() else { return };
        let ctx = self.clone();
        self.rt.spawn(async move {
            let _ = f(client).await;
            tokio::time::sleep(Duration::from_millis(600)).await;
            ctx.load_server(false);
        });
    }

    fn show_detail(&self, id: String, preselect_season: Option<String>) {
        let Some((client, uid)) = self.session() else { return };
        let my = self.begin();
        if let Some(ui) = self.ui.upgrade() {
            ui.set_detail(Detail::default());
            prefs::show_detail_ends(&ui, None);
            ui.set_next_air("".into());
            ui.set_next_air_note("".into());
            ui.set_seasons(ModelRc::new(VecModel::<SharedString>::default()));
            ui.set_episodes(ModelRc::new(VecModel::<Card>::default()));
            ui.set_season_cards(ModelRc::new(VecModel::<Card>::default()));
            ui.set_season_play(-1);
            ui.set_series_play_id("".into());
            ui.set_detail_genres(ModelRc::new(VecModel::<SharedString>::default()));
            ui.set_detail_cast(ModelRc::new(VecModel::<Card>::default()));
            ui.set_related(ModelRc::new(VecModel::<Card>::default()));
            ui.set_info_rows(ModelRc::new(VecModel::<InfoRow>::default()));
            ui.set_version_options(ModelRc::new(VecModel::<SharedString>::default()));
            ui.set_info_open(false);
            ui.set_desc_open(false);
            ui.set_page("detail".into());
        }
        let ctx = self.clone();
        self.rt.spawn(async move {
            let item = match client.item(&uid, &id).await {
                Ok(i) => i,
                Err(e) => return ctx.fail(my, e),
            };
            let season = preselect_season.or_else(|| ctx.st.lock().unwrap().picked_season.get(&item.id).cloned());
            // Folders other than series (collections, playlists, albums...) show their contents.
            if item.is_folder && item.kind != "Series" && item.kind != "Season" {
                return match client.children(&uid, &item.id, 300).await {
                    Ok(items) => ctx.show_grid(my, &client, item.name.clone(), items, "grid"),
                    Err(e) => ctx.fail(my, e),
                };
            }

            let mut meta: Vec<String> = Vec::new();
            if let Some(y) = item.production_year {
                meta.push(y.to_string());
            }
            if let Some(r) = item.run_time_ticks.filter(|t| *t > 0) {
                meta.push(duration_label(r));
            }
            if let Some(r) = &item.official_rating {
                meta.push(r.clone());
            }
            if let Some(r) = item.community_rating {
                meta.push(format!("★ {r:.1}"));
            }
            if !item.genres.is_empty() {
                meta.push(item.genres.join(", "));
            }
            ctx.show_next_air(my, &client, &uid, &item);
            // Pressing Play soon after should not have to fetch the same things again first.
            *OPEN_ITEM.lock().unwrap() = Some((item.id.clone(), Instant::now(), item.clone()));
            if let (true, Some(series)) = (matches!(item.kind.as_str(), "Episode" | "Season"), item.series_id.clone()) {
                let (c, u) = (client.clone(), uid.clone());
                tokio::spawn(async move { cached_series(&c, &u, &series).await });
            }
            let resume_ticks = client.saved_position(&uid, &item).await;
            let resume_secs = resume_ticks / TICKS_PER_SEC;
            let played = item.user_data.as_ref().is_some_and(|u| u.played);
            applog(&format!(
                "detail {} ({}): item position={} saved position={} played={} runtime={:?}",
                item.id,
                item.name,
                item.resume_ticks(),
                resume_ticks,
                played,
                item.run_time_ticks
            ));
            // Header facts: rating, date, runtime, when it would end if started now.
            let remaining_ticks = item.run_time_ticks.map(|t| (t - if resume_secs >= 5 { resume_ticks } else { 0 }).max(0));
            let mut meta: Vec<String> = Vec::new();
            if let Some(r) = item.community_rating {
                meta.push(format!("★ {r:.1}"));
            }
            let date = item
                .premiere_date
                .as_deref()
                .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
                .map(|d| d.format("%-d %b %Y").to_string());
            if let Some(d) = date {
                meta.push(d);
            } else if let Some(y) = item.production_year {
                meta.push(y.to_string());
            }
            if let Some(rt) = item.run_time_ticks.filter(|t| *t > 0) {
                meta.push(duration_label(rt));
            }
            if let Some(r) = &item.official_rating {
                meta.push(r.clone());
            }
            let left_secs = remaining_ticks.filter(|t| *t > 0 && item.is_playable()).map(|t| t / TICKS_PER_SEC);
            if item.kind == "Season" && !item.genres.is_empty() {
                meta.push(item.genres.join(", "));
            }
            let d_progress = match (item.run_time_ticks, resume_ticks) {
                (Some(rt), p) if rt > 0 && p > 0 => (p as f32 / rt as f32).clamp(0.0, 1.0),
                _ => 0.0,
            };
            let d_remaining = if resume_secs >= 5 { remaining_ticks.map(|t| format!("{} remaining", duration_label(t))).unwrap_or_default() } else { String::new() };
            let d_favorite = item.user_data.as_ref().is_some_and(|u| u.is_favorite);
            let (d_summary, info_rows) = media_info(&item);
            let subtitle = if item.kind == "Episode" {
                let tag = episode_tag(&item);
                format!("{} {}", item.series_name.clone().unwrap_or_default(), tag).trim().to_string()
            } else {
                String::new()
            };
            let detail = (
                item.id.clone(),
                item.kind.clone(),
                item.name.clone(),
                subtitle,
                meta.join("  ·  "),
                if item.kind == "Episode" && !item.user_data.as_ref().is_some_and(|u| u.played) && ctx.st.lock().unwrap().cfg.hide_spoilers { String::new() } else { item.overview.clone().unwrap_or_default() },
                item.is_playable(),
                format!("Resume from {}", clock(resume_secs)),
                resume_secs >= 5,
            );
            let mut jobs = Vec::new();
            // Backdrop, else the series' (episodes), else the item's own still.
            if let Some(u) = client.image_url(&item, ImageKind::Backdrop, 1920).or_else(|| client.image_url(&item, ImageKind::Primary, 1920)) {
                jobs.push((Slot::Backdrop, u));
            }
            // A season or episode with no picture of its own shows its series' poster.
            if let Some(u) = client.image_url(&item, ImageKind::Primary, 400).or_else(|| client.series_poster_url(&item, 400)) {
                jobs.push((Slot::Poster, u));
            }
            if let Some(u) = client.image_url(&item, ImageKind::Logo, 600) {
                jobs.push((Slot::DetailLogo, u));
            }

            // Series: seasons + episodes of the season you are most likely on.
            let mut season_names: Vec<String> = Vec::new();
            let mut season_ids: Vec<String> = Vec::new();
            let mut season_index = 0usize;
            let mut episodes: Vec<Item> = Vec::new();
            let mut season_cards: Vec<CardData> = Vec::new();
            if item.kind == "Series" {
                if let Ok(mut seasons) = client.seasons(&uid, &item.id).await {
                    // Specials (season 0) go last and are never the default.
                    seasons.sort_by_key(|s| match s.index_number {
                        Some(0) | None => i32::MAX,
                        Some(n) => n,
                    });
                    let is_special = |s: &Item| s.index_number.unwrap_or(0) == 0;
                    season_index = seasons
                        .iter()
                        .position(|s| Some(&s.id) == season.as_ref())
                        .or_else(|| seasons.iter().position(|s| !is_special(s) && s.user_data.as_ref().and_then(|u| u.unplayed_item_count).unwrap_or(0) > 0))
                        .or_else(|| seasons.iter().position(|s| !is_special(s)))
                        .unwrap_or(0);
                    season_names = seasons.iter().map(|s| s.name.clone()).collect();
                    season_ids = seasons.iter().map(|s| s.id.clone()).collect();
                    // One season needs no folder: its episodes go straight on the page.
                    if seasons.len() == 1 {
                        episodes = client.episodes(&uid, &item.id, &seasons[0].id).await.unwrap_or_default();
                    }
                    season_cards = seasons
                        .iter()
                        .filter(|_| seasons.len() > 1)
                        .map(|s| {
                            let mut c = card_for(&client, s, false);
                            // no season poster: use the series'
                            if c.image.is_none() {
                                c.image = client.image_url(&item, ImageKind::Primary, 300);
                            }
                            c.subtitle = match s.user_data.as_ref().and_then(|u| u.unplayed_item_count) {
                                Some(n) if n > 0 => format!("{n} unwatched"),
                                _ => String::new(),
                            };
                            c
                        })
                        .collect();
                }
            } else if item.kind == "Season" {
                if let Some(sid) = &item.series_id {
                    episodes = client.episodes(&uid, sid, &item.id).await.unwrap_or_default();
                }
            }
            let spoil = ctx.st.lock().unwrap().cfg.hide_spoilers;
            let ep_cards: Vec<CardData> = episodes.iter().map(|e| episode_row(&client, e, spoil)).collect();
            // Series Play button: the episode in progress, else the first unwatched, else the first.
            let mut series_play: (String, bool, String) = Default::default();
            if item.kind == "Series" {
                if let Some(all) = fresh_series(&client, &uid, &item.id).await {
                    let main: Vec<&Item> = all.iter().filter(|e| e.parent_index_number != Some(0)).collect();
                    let pool = if main.is_empty() { all.iter().collect() } else { main };
                    let pick = pool
                        .iter()
                        .find(|e| e.resume_ticks() > 0)
                        .or_else(|| pool.iter().find(|e| !e.user_data.as_ref().is_some_and(|u| u.played)))
                        .or(pool.first());
                    if let Some(e) = pick {
                        let resume = e.resume_ticks() > 0;
                        series_play = (e.id.clone(), resume, format!("{} {}", if resume { "Resume" } else { "Play" }, episode_tag(e)).trim().to_string());
                    }
                }
            }
            let d_genres: Vec<SharedString> = if matches!(item.kind.as_str(), "Movie" | "Series") { item.genres.iter().map(|g| g.as_str().into()).collect() } else { Vec::new() };
            // Season Play button: the episode in progress, else the first unwatched, else the first.
            let play_ep = if item.kind == "Season" {
                episodes
                    .iter()
                    .position(|e| e.resume_ticks() > 0)
                    .or_else(|| episodes.iter().position(|e| !e.user_data.as_ref().is_some_and(|u| u.played)))
                    .or(if episodes.is_empty() { None } else { Some(0) })
            } else {
                None
            };
            let play_label = play_ep
                .map(|i| format!("{} {}", if episodes[i].resume_ticks() > 0 { "Resume" } else { "Play" }, episode_tag(&episodes[i])).trim().to_string())
                .unwrap_or_default();
            jobs.extend(season_cards.iter().enumerate().filter_map(|(i, c)| c.image.clone().map(|u| (Slot::Season(i), u))));
            jobs.extend(ep_cards.iter().enumerate().filter_map(|(i, c)| c.image.clone().map(|u| (Slot::Episode(i), u))));

            // Cast & crew
            let cast_cards: Vec<CardData> = item
                .people
                .iter()
                .filter(|p| matches!(p.kind.as_deref(), Some("Actor" | "GuestStar" | "Director")))
                .take(24)
                .map(|p| CardData {
                    id: p.id.clone(),
                    kind: "Person".into(),
                    title: p.name.clone(),
                    subtitle: p.role.clone().filter(|r| !r.is_empty()).or(p.kind.clone()).unwrap_or_default(),
                    progress: 0.0,
                    played: false,
                    favorite: false,
                    image: client.person_image_url(p, 300),
                    current: false,
                    next_season: false,
                    badge: String::new(),
                    badge_kind: 0,
                    overview: String::new(),
                })
                .collect();
            jobs.extend(cast_cards.iter().enumerate().filter_map(|(i, c)| c.image.clone().map(|u| (Slot::Cast(i), u))));

            // The row under the details: the rest of this season (scrolled to this episode and
            // ending with a card for the next season), or similar titles for movies and series.
            let mut related_cards: Vec<CardData> = Vec::new();
            let mut related_index = 0usize;
            let mut related_title = String::new();
            let mut related_wide = true;
            if item.kind == "Episode" {
                related_title = "More from this season".to_string();
                if let (Some(series), Some(season)) = (&item.series_id, &item.season_id) {
                    if let Ok(eps) = client.episodes(&uid, series, season).await {
                        related_index = eps.iter().position(|e| e.id == item.id).unwrap_or(0);
                        related_cards = eps
                            .iter()
                            .map(|e| {
                                let tag = episode_tag(e);
                                CardData {
                                    id: e.id.clone(),
                                    kind: e.kind.clone(),
                                    title: if tag.is_empty() { e.name.clone() } else { format!("{tag}  {}", e.name) },
                                    subtitle: e.run_time_ticks.filter(|t| *t > 0).map(duration_label).unwrap_or_default(),
                                    progress: e.progress(),
                                    played: e.user_data.as_ref().is_some_and(|u| u.played),
                                    favorite: false,
                                    image: client.image_url(e, ImageKind::Primary, 480),
                                    current: e.id == item.id,
                                    next_season: false,
                                    badge: String::new(),
                                    badge_kind: 0,
                                    overview: String::new(),
                                }
                            })
                            .collect();
                    }
                    // A closing card that jumps to episode 1 of the next season, if there is one.
                    if let Ok(mut seasons) = client.seasons(&uid, series).await {
                        seasons.sort_by_key(|s| match s.index_number {
                            Some(0) | None => i32::MAX,
                            Some(n) => n,
                        });
                        if let Some(pos) = seasons.iter().position(|s| &s.id == season) {
                            if let Some(next) = seasons.get(pos + 1).filter(|s| s.index_number.unwrap_or(0) != 0) {
                                if let Ok(first) = client.episodes(&uid, series, &next.id).await {
                                    if let Some(f) = first.first() {
                                        related_cards.push(CardData {
                                            id: f.id.clone(),
                                            kind: f.kind.clone(),
                                            title: next.name.clone(),
                                            subtitle: format!("Starts with {} {}", episode_tag(f), f.name),
                                            progress: 0.0,
                                            played: false,
                                            favorite: false,
                                            image: None,
                                            current: false,
                                            next_season: true,
                                            badge: String::new(),
                                            badge_kind: 0,
                                            overview: String::new(),
                                        });
                                    }
                                }
                            }
                        }
                    }
                }
            } else if matches!(item.kind.as_str(), "Movie" | "Series") {
                related_title = "More like this".to_string();
                related_wide = false;
                if let Ok(list) = client.similar(&uid, &item.id, 20).await {
                    related_cards = ctx.visible(list).iter().map(|i| card_for(&client, i, false)).collect();
                }
            }
            jobs.extend(related_cards.iter().enumerate().filter_map(|(i, c)| c.image.clone().map(|u| (Slot::Related(i), u))));
            let related_offset = related_index as f32 * 254.0 * CARD_SCALES[ctx.st.lock().unwrap().cfg.card_scale.min(CARD_SCALES.len() - 1)];

            *AUDIO_PICK.lock().unwrap() = None;
            *SUB_PICK.lock().unwrap() = None;
            let tracks = DetailTracks::of(&item);
            let versions: Vec<SharedString> = if item.is_playable() { version_labels(&item).into_iter().map(SharedString::from).collect() } else { Vec::new() };
            let version_index = chosen_index(&item) as i32;
            {
                let mut s = ctx.st.lock().unwrap();
                s.sub_streams = tracks.sub_idx.clone();
                s.detail_item = item.is_playable().then(|| item.clone());
                s.series_id = (item.kind == "Series").then(|| item.id.clone());
                s.season_ids = season_ids;
                s.hide_target = Some(HideTarget {
                    kind: item.kind.clone(),
                    id: item.id.clone(),
                    name: item.name.clone(),
                    series_id: item.series_id.clone().unwrap_or_default(),
                    series_name: item.series_name.clone().unwrap_or_default(),
                    season_id: item.season_id.clone().unwrap_or_default(),
                    season_name: item.parent_index_number.map(|n| format!("Season {n}")).unwrap_or_default(),
                });
                s.audio_streams = tracks.audio_idx.clone();
            }
            let following = item.kind == "Series" && ctx.is_following(&item.id);
            let d_series_id = if item.kind == "Episode" || item.kind == "Season" { item.series_id.clone().unwrap_or_default() } else { String::new() };
            ctx.post(my, move |ui| {
                ui.set_busy(false);
                ui.set_detail(Detail {
                    id: detail.0.into(),
                    kind: detail.1.into(),
                    title: detail.2.into(),
                    subtitle: detail.3.into(),
                    meta: detail.4.into(),
                    overview: detail.5.into(),
                    backdrop: Image::default(),
                    poster: Image::default(),
                    playable: detail.6,
                    resume_label: detail.7.into(),
                    can_resume: detail.8,
                    logo: Image::default(),
                    played,
                    favorite: d_favorite,
                    following: false,
                    progress: d_progress,
                    remaining: d_remaining.into(),
                    summary: d_summary.into(),
                    series_id: d_series_id.into(),
                });
                prefs::show_detail_ends(&ui, left_secs);
                ui.set_following(following);
                tracks.show(&ui);
                ui.set_version_options(ModelRc::new(VecModel::from(versions)));
                ui.set_version_index(version_index);
                ui.set_info_rows(ModelRc::new(VecModel::from(info_rows)));
                ui.set_seasons(ModelRc::new(VecModel::from(season_names.into_iter().map(SharedString::from).collect::<Vec<_>>())));
                ui.set_season_index(season_index as i32);
                ui.set_episodes(cards_model(&ep_cards));
                ui.set_season_cards(cards_model(&season_cards));
                ui.set_season_play(play_ep.map_or(-1, |i| i as i32));
                ui.set_series_play_id(series_play.0.into());
                ui.set_series_play_resume(series_play.1);
                ui.set_series_play_label(series_play.2.into());
                ui.set_detail_genres(ModelRc::new(VecModel::from(d_genres)));
                ui.set_season_play_label(play_label.into());
                ui.set_detail_cast(cards_model(&cast_cards));
                ui.set_related(cards_model(&related_cards));
                ui.set_related_offset(related_offset);
                ui.set_related_title(related_title.into());
                ui.set_related_wide(related_wide);
            });
            ctx.spawn_images(&client, my, jobs);
        });
    }

    /// The detail page's version dropdown: kept for the whole series (or the movie), and the audio,
    /// subtitle and file details switch to that version's.
    fn select_version(&self, index: i32) {
        let Some(ui) = self.ui.upgrade() else { return };
        let Some(item) = self.st.lock().unwrap().detail_item.clone() else { return };
        if item.id != ui.get_detail().id.as_str() {
            return;
        }
        self.remember_version(pref_key(&item), version_pref(&item, index.max(0) as usize));
        *AUDIO_PICK.lock().unwrap() = None;
        *SUB_PICK.lock().unwrap() = None;
        let tracks = DetailTracks::of(&item);
        {
            let mut s = self.st.lock().unwrap();
            s.audio_streams = tracks.audio_idx.clone();
            s.sub_streams = tracks.sub_idx.clone();
        }
        tracks.show(&ui);
        let (summary, rows) = media_info(&item);
        let mut d = ui.get_detail();
        d.summary = summary.into();
        ui.set_detail(d);
        ui.set_info_rows(ModelRc::new(VecModel::from(rows)));
    }

    fn select_audio(&self, index: i32) {
        let Some(ui) = self.ui.upgrade() else { return };
        let idx = self.st.lock().unwrap().audio_streams.get(index.max(0) as usize).copied();
        *AUDIO_PICK.lock().unwrap() = idx.map(|i| (ui.get_detail().id.to_string(), i));
    }

    /// The detail page's subtitle dropdown: 0 is Off. The language is remembered and wins over the
    /// file's own default (and over English) the next time any title is opened.
    fn select_detail_sub(&self, index: i32) {
        let Some(ui) = self.ui.upgrade() else { return };
        let pick = (index > 0).then(|| self.st.lock().unwrap().sub_streams.get(index as usize - 1).cloned()).flatten();
        let pref = match &pick {
            Some((_, lang)) if !lang.is_empty() => lang.clone(),
            Some(_) => String::new(),
            None => "off".to_string(),
        };
        *SUB_PICK.lock().unwrap() = Some((ui.get_detail().id.to_string(), pick.map(|p| p.0)));
        if index <= 0 || !pref.is_empty() {
            *SUB_PREF.lock().unwrap() = pref.clone();
            self.update_cfg(|c| c.sub_pref = pref);
        }
    }

    fn select_season(&self, index: i32) {
        let (series, season) = {
            let s = self.st.lock().unwrap();
            (s.series_id.clone(), s.season_ids.get(index.max(0) as usize).cloned())
        };
        let (Some(series), Some(season), Some((client, uid))) = (series, season, self.session()) else { return };
        self.st.lock().unwrap().picked_season.insert(series.clone(), season.clone());
        let my = self.gen.load(Ordering::SeqCst);
        let ctx = self.clone();
        self.rt.spawn(async move {
            let Ok(eps) = client.episodes(&uid, &series, &season).await else { return };
            let spoil = ctx.st.lock().unwrap().cfg.hide_spoilers;
            let cards: Vec<CardData> = eps.iter().map(|e| episode_row(&client, e, spoil)).collect();
            let jobs = cards.iter().enumerate().filter_map(|(i, c)| c.image.clone().map(|u| (Slot::Episode(i), u))).collect();
            ctx.post(my, move |ui| ui.set_episodes(cards_model(&cards)));
            ctx.spawn_images(&client, my, jobs);
        });
    }

    // ---- sign in / out

    fn after_login(&self, ui: &AppWindow, client: Client, user: User, server: &str) {
        ui.set_is_plex(client.kind() == emby_api::Kind::Plex);
        ui.global::<Prefs>().set_can_playlist(client.kind() != emby_api::Kind::Plex);
        {
            let mut s = self.st.lock().unwrap();
            s.cfg.server = client.base().to_string();
            s.cfg.kind = client.kind();
            s.cfg.user_id = user.id.clone();
            s.cfg.user_name = user.name.clone();
            s.cfg.token = client.token().unwrap_or_default().to_string();
            let entry = SavedServer { kind: s.cfg.kind, url: s.cfg.server.clone(), user_id: user.id.clone(), user_name: user.name.clone(), token: s.cfg.token.clone(), pin: String::new() };
            match s.cfg.servers.iter_mut().find(|x| x.url == entry.url && x.user_id == entry.user_id) {
                Some(x) => *x = SavedServer { pin: std::mem::take(&mut x.pin), ..entry },
                None => s.cfg.servers.push(entry),
            }
            save_config(&s.cfg);
            ui.global::<DvrUi>().set_can_record(user.can_record() && client.kind() != emby_api::Kind::Plex);
            s.client = Some(client);
            s.user = Some(user.clone());
            platform::schedule_background_checks(background_minutes(&s.cfg));
        }
        let _ = server;
        self.start_remote();
        self.refresh_posters();
        OFFLINE.store(false, Ordering::SeqCst);
        self.dl_resume();
        offline_sync::flush(self);
        self.dl_smart_sync();
        ui.set_offline(false);
        ui.global::<DownloadsUi>().set_allowed(user.can_download() && !downloads::no_downloads());
        ui.set_is_admin(user.is_admin());
        self.setup_done(&user.name);
        ui.set_user_name(user.name.into());
        ui.set_login_error("".into());
        self.sync_servers(ui);
        self.go_home();
        enter_page();
    }

    /// Emby Connect: sign in to the emby.media account, then pick one of its servers.
    fn connect_login(&self, user: String, pass: String) {
        let Some(ui) = self.ui.upgrade() else { return };
        if user.trim().is_empty() || pass.is_empty() {
            self.login_failed(&ui, "Enter your Emby Connect email or user name and password.");
            return;
        }
        ui.set_busy(true);
        ui.set_login_error("".into());
        let ctx = self.clone();
        self.rt.spawn(async move {
            let res = emby_api::connect_sign_in(user.trim(), &pass).await;
            let _ = slint::invoke_from_event_loop(move || {
                let Some(ui) = ctx.ui.upgrade() else { return };
                ui.set_busy(false);
                match res {
                    Ok(a) if a.servers.is_empty() => ctx.login_failed(&ui, "No servers are linked to that Emby Connect account."),
                    Ok(a) => {
                        let names: Vec<SharedString> = a.servers.iter().map(|s| format!("{}{}", s.name, if s.user_type == "Guest" { "  (shared with you)" } else { "" }).into()).collect();
                        let only = a.servers.len() == 1;
                        ctx.st.lock().unwrap().connect_pending = Some(a);
                        ui.set_plex_servers(ModelRc::new(VecModel::from(names)));
                        ui.set_plex_picking(true);
                        if only {
                            ctx.pick_plex_server(0);
                        } else {
                            ctx.setup_choose(&ui);
                        }
                    }
                    Err(e) => ctx.login_failed(&ui, &login_error(&e)),
                }
            });
        });
    }

    fn connect_to_server(&self, account: String, server: emby_api::ConnectServer) {
        if let Some(ui) = self.ui.upgrade() {
            ui.set_busy(true);
            ui.set_login_error("".into());
        }
        let device = self.st.lock().unwrap().cfg.device_id.clone();
        let ctx = self.clone();
        self.rt.spawn(async move {
            let res = emby_api::connect_server(&account, &server, &device).await;
            let _ = slint::invoke_from_event_loop(move || {
                let Some(ui) = ctx.ui.upgrade() else { return };
                ui.set_busy(false);
                match res {
                    Ok((client, user)) => {
                        ui.set_plex_picking(false);
                        ctx.st.lock().unwrap().connect_pending = None;
                        ctx.after_login(&ui, client, user, "");
                    }
                    Err(e) => ctx.login_failed(&ui, &login_error(&e)),
                }
            });
        });
    }

    fn login(&self, server: String, user: String, pass: String, kind: i32) {
        // The fourth choice on the sign-in page, after Emby, Jellyfin and Plex.
        if kind as usize == emby_api::Kind::ALL.len() {
            return self.connect_login(user, pass);
        }
        let kind = emby_api::Kind::ALL.get(kind as usize).copied().unwrap_or_default();
        let plex = kind == emby_api::Kind::Plex;
        if (!plex && server.trim().is_empty()) || user.trim().is_empty() {
            if let Some(ui) = self.ui.upgrade() {
                self.login_failed(&ui, if plex { "Enter your Plex email or user name." } else { "Enter the server address and a user name." });
            }
            return;
        }
        if let Some(ui) = self.ui.upgrade() {
            ui.set_busy(true);
            ui.set_login_error("".into());
        }
        let device = self.st.lock().unwrap().cfg.device_id.clone();
        let ctx = self.clone();
        self.rt.spawn(async move {
            if plex {
                // Plex signs in to plex.tv, then you pick one of the servers your account can use.
                let mut acct = Client::new("https://plex.tv", device).with_kind(kind);
                let res = async {
                    let u = acct.login(user.trim(), &pass).await?;
                    let servers = acct.plex_servers().await?;
                    Ok::<_, emby_api::Error>((u, servers))
                }
                .await;
                let _ = slint::invoke_from_event_loop(move || {
                    let Some(ui) = ctx.ui.upgrade() else { return };
                    ui.set_busy(false);
                    match res {
                        Ok((u, servers)) => ctx.plex_choose(&ui, acct, u, servers, &server),
                        Err(e) => ctx.login_failed(&ui, &login_error(&e)),
                    }
                });
                return;
            }
            let mut client = Client::new(&server, device).with_kind(kind);
            let res = client.login(user.trim(), &pass).await;
            let _ = slint::invoke_from_event_loop(move || {
                let Some(ui) = ctx.ui.upgrade() else { return };
                ui.set_busy(false);
                match res {
                    Ok(u) => ctx.after_login(&ui, client, u, &server),
                    Err(e) => ctx.login_failed(&ui, &login_error(&e)),
                }
            });
        });
    }

    /// After plex.tv sign-in: connect straight away when the typed address matches a server (or
    /// there is only one), otherwise show the picker.
    fn plex_choose(&self, ui: &AppWindow, acct: Client, user: User, servers: Vec<emby_api::PlexServer>, typed: &str) {
        let pre = servers.iter().find(|s| !typed.trim().is_empty() && s.matches(typed)).or(if servers.len() == 1 { servers.first() } else { None }).cloned();
        match pre {
            Some(srv) => self.plex_connect_to(acct, user, srv),
            None if servers.is_empty() => self.login_failed(ui, "No Plex servers are linked to that account."),
            None => {
                let names: Vec<SharedString> = servers.iter().map(|s| format!("{}{}", s.name, if s.owned { "" } else { "  (shared with you)" }).into()).collect();
                self.st.lock().unwrap().plex_pending = Some((acct, user, servers));
                ui.set_plex_servers(ModelRc::new(VecModel::from(names)));
                ui.set_plex_picking(true);
                self.setup_choose(ui);
            }
        }
    }

    fn plex_connect_to(&self, acct: Client, mut user: User, srv: emby_api::PlexServer) {
        if let Some(ui) = self.ui.upgrade() {
            ui.set_busy(true);
            ui.set_login_error("".into());
        }
        let ctx = self.clone();
        self.rt.spawn(async move {
            let res = match acct.plex_connect(&srv).await {
                Ok(c) => {
                    let owner = c.plex_is_owner().await;
                    Ok((c, owner))
                }
                Err(e) => Err(e),
            };
            let _ = slint::invoke_from_event_loop(move || {
                let Some(ui) = ctx.ui.upgrade() else { return };
                ui.set_busy(false);
                match res {
                    Ok((client, owner)) => {
                        user.policy = Some(emby_api::Policy { is_administrator: owner, ..Default::default() });
                        ui.set_plex_picking(false);
                        ctx.st.lock().unwrap().plex_pending = None;
                        ctx.after_login(&ui, client, user, "");
                    }
                    Err(e) => ctx.login_failed(&ui, &login_error(&e)),
                }
            });
        });
    }

    /// A server picked from the list a Plex or Emby Connect sign-in showed.
    fn pick_plex_server(&self, i: i32) {
        let connect = self.st.lock().unwrap().connect_pending.clone();
        if let Some(a) = connect {
            if let Some(srv) = a.servers.get(i as usize).cloned() {
                self.connect_to_server(a.user_id, srv);
            }
            return;
        }
        let pending = self.st.lock().unwrap().plex_pending.clone();
        if let Some((acct, user, servers)) = pending {
            if let Some(srv) = servers.get(i as usize).cloned() {
                self.plex_connect_to(acct, user, srv);
            }
        }
    }

    fn cancel_plex_pick(&self) {
        {
            let mut s = self.st.lock().unwrap();
            s.plex_pending = None;
            s.connect_pending = None;
        }
        if let Some(ui) = self.ui.upgrade() {
            ui.set_plex_picking(false);
            ui.set_login_error("".into());
        }
    }

    fn try_saved_login(&self) {
        let cfg = self.st.lock().unwrap().cfg.clone();
        if let Some(ui) = self.ui.upgrade() {
            ui.set_server_text(cfg.server.clone().into());
        }
        if cfg.token.is_empty() || cfg.user_id.is_empty() || cfg.server.is_empty() {
            return;
        }
        if let Some(ui) = self.ui.upgrade() {
            ui.set_busy(true);
            ui.set_restoring(true);
        }
        let ctx = self.clone();
        self.rt.spawn(async move {
            let client = saved_client(&cfg);
            let res = client.validate(&cfg.user_id).await;
            let _ = slint::invoke_from_event_loop(move || {
                let Some(ui) = ctx.ui.upgrade() else { return };
                ui.set_busy(false);
                ui.set_restoring(false);
                // A network error keeps you on the login page without discarding the token.
                match res {
                    Ok(mut u) => {
                        if cfg.kind == emby_api::Kind::Plex {
                            u.name = cfg.user_name.clone();
                        }
                        ctx.after_login(&ui, client, u, &cfg.server)
                    }
                    Err(e) => {
                        let network = matches!(&e, emby_api::Error::Http(h) if h.status().is_none());
                        if network && downloads::any_offline() {
                            if OFFLINE.load(Ordering::SeqCst) {
                                ctx.show_toast(&ui, "Still can't reach the server.".into());
                            } else {
                                ctx.enter_offline(&ui);
                            }
                        } else {
                            ctx.show_login(&ui);
                            ui.set_login_error("Couldn't sign in to that server. Check it's online, or sign in again.".into());
                        }
                    }
                }
            });
        });
    }

    fn sign_out(&self) {
        let client = {
            let mut s = self.st.lock().unwrap();
            s.cfg.token.clear();
            let (url, uid) = (s.cfg.server.clone(), s.cfg.user_id.clone());
            s.cfg.servers.retain(|x| !(x.url == url && x.user_id == uid));
            save_config(&s.cfg);
            s.user = None;
            s.nav.clear();
            if let Some(h) = s.remote.take() {
                h.abort();
            }
            s.client.take()
        };
        if let Some(c) = client {
            self.rt.spawn(async move { c.logout().await });
        }
        self.gen.fetch_add(1, Ordering::SeqCst);
        if let Some(ui) = self.ui.upgrade() {
            ui.set_busy(false);
            ui.set_is_admin(false);
            self.show_login(&ui);
        }
    }

    /// Registers this device as remotely controllable and listens for dashboard commands.
    /// Caches a fresh random set of film and show posters from the user's own library, for the
    /// login backdrop. At most once every few days.
    fn refresh_posters(&self) {
        let Some((client, uid)) = self.session() else { return };
        let dir = posters_dir();
        let fresh = std::fs::read_dir(&dir)
            .ok()
            .map(|rd| {
                let files: Vec<_> = rd.flatten().collect();
                files.len() >= 24
                    && files
                        .iter()
                        .filter_map(|f| f.metadata().ok()?.modified().ok())
                        .max()
                        .is_some_and(|t| t.elapsed().map(|e| e < Duration::from_secs(3 * 86400)).unwrap_or(false))
            })
            .unwrap_or(false);
        if fresh {
            return;
        }
        let weak = self.ui.clone();
        self.rt.spawn(async move {
            let Ok(items) = client.random_items(&uid, 48).await else { return };
            let mut saved: Vec<(usize, Vec<u8>)> = Vec::new();
            for (i, it) in items.iter().enumerate() {
                if let Some(url) = client.image_url(it, ImageKind::Primary, 300) {
                    if let Ok(bytes) = client.fetch_bytes(&url).await {
                        saved.push((i, bytes));
                    }
                }
            }
            if saved.len() < 8 {
                return;
            }
            let _ = std::fs::remove_dir_all(&dir);
            let _ = std::fs::create_dir_all(&dir);
            for (i, bytes) in saved {
                let _ = std::fs::write(dir.join(format!("p{i:02}.img")), bytes);
            }
            applog("login poster wall refreshed");
            load_posters(weak);
        });
    }

    fn start_remote(&self) {
        let Some((client, _)) = self.session() else { return };
        if client.kind() == emby_api::Kind::Plex {
            return; // Plex has no equivalent of Emby's dashboard remote control
        }
        let ctx = self.clone();
        let handler: Arc<dyn Fn(emby_api::remote::RemoteEvent) + Send + Sync> = Arc::new(move |ev| ctx.handle_remote(ev));
        let handle = self.rt.spawn(emby_api::remote::run(client, handler));
        if let Some(old) = self.st.lock().unwrap().remote.replace(handle) {
            old.abort();
        }
    }

    fn handle_remote(&self, ev: emby_api::remote::RemoteEvent) {
        use emby_api::remote::{PlayMode, RemoteEvent as E};
        use player::Control as K;
        // Casting to a Cast device: the dashboard's buttons control the device, not a local player.
        if self.cast_remote(&ev) {
            return;
        }
        let send = |k: K| {
            if let Some(tx) = &self.st.lock().unwrap().player_tx {
                let _ = tx.send(k);
            }
        };
        match ev {
            E::Pause => send(K::SetPause(true)),
            E::Unpause => send(K::SetPause(false)),
            E::PlayPause => send(K::TogglePause),
            E::Stop => send(K::Quit),
            E::SeekTicks(t) => send(K::SeekTo(t as f64 / TICKS_PER_SEC as f64)),
            // read the setting first: `send` locks `st` too, and the guard would still be held
            E::Rewind => {
                let secs = self.st.lock().unwrap().cfg.rewind_secs.max(1);
                send(K::SeekBy(-secs))
            }
            E::FastForward => {
                let secs = self.st.lock().unwrap().cfg.forward_secs.max(1);
                send(K::SeekBy(secs))
            }
            E::SetVolume(v) => send(K::SetVolume(v)),
            E::Mute => send(K::SetMute(true)),
            E::Unmute => send(K::SetMute(false)),
            E::ToggleMute => send(K::ToggleMute),
            E::Next => goto_episode(self, false),
            E::Previous => goto_episode(self, true),
            E::Message { header, text } => {
                if self.st.lock().unwrap().playing {
                    send(K::SetPause(true));
                }
                let ctx = self.clone();
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(ui) = ctx.ui.upgrade() {
                        ui.set_message_header(header.into());
                        ui.set_message_text(text.into());
                        ui.set_message_open(true);
                    }
                });
            }
            E::Play { item_ids, start_ticks, mode } => {
                let playing = self.st.lock().unwrap().playing;
                if playing && matches!(mode, PlayMode::Next | PlayMode::Last) {
                    queue::add_remote(item_ids.into_iter(), matches!(mode, PlayMode::Next));
                    queue::show_later(&self.ui);
                    return;
                }
                let mut ids = std::collections::VecDeque::from(item_ids);
                let Some(first) = ids.pop_front() else { return };
                // Wait for the current player (if any) to hand over before queueing the rest.
                let ctx = self.clone();
                let _ = slint::invoke_from_event_loop(move || {
                    ctx.play(first, start_ticks > 0, false);
                    queue::clear();
                    queue::add_remote(ids.into_iter(), false);
                    queue::show_later(&ctx.ui);
                });
            }
            E::SetAudioStream(index) => {
                let pos = self.now.lock().unwrap().audio_order.iter().position(|i| *i == index);
                if let Some(p) = pos {
                    send(K::SelectAudio(p as i64 + 1));
                }
            }
            E::SetSubtitleStream(index) => {
                if index < 0 {
                    return send(K::SelectSub(-1));
                }
                // Subtitles given to mpv as files come last in its list, in the order they were added.
                let id = {
                    let now = self.now.lock().unwrap();
                    let n = now.sub_order.len();
                    now.sub_order.iter().position(|i| *i == index).and_then(|p| now.sub_ids.len().checked_sub(n).map(|first| first + p)).and_then(|k| now.sub_ids.get(k).copied())
                };
                if let Some(id) = id {
                    send(K::SelectSub(id));
                }
            }
            E::GoHome | E::DisplayContent { .. } => {
                // Only while browsing: a film playing on this screen isn't interrupted by someone else's tap.
                if self.st.lock().unwrap().playing {
                    return;
                }
                let page = match ev {
                    E::DisplayContent { item_id } => Page::Detail { id: item_id },
                    _ => Page::Home,
                };
                let ctx = self.clone();
                let _ = slint::invoke_from_event_loop(move || ctx.navigate(page, true));
            }
            E::LibraryChanged | E::UserDataChanged => self.refresh_home_soon(),
        }
    }

    /// Back to the sign-in page (server field editable) without signing out.
    fn switch_server(&self) {
        self.gen.fetch_add(1, Ordering::SeqCst);
        if let Some(ui) = self.ui.upgrade() {
            ui.set_busy(false);
            self.show_login(&ui);
        }
    }

    fn discover(&self) {
        if let Some(ui) = self.ui.upgrade() {
            ui.set_discovering(true);
            ui.set_discover_note("Looking for servers on your network…".into());
            ui.set_discovered(ModelRc::new(VecModel::<SharedString>::default()));
        }
        let ctx = self.clone();
        self.rt.spawn(async move {
            let found = emby_api::discover(Duration::from_secs(3)).await.unwrap_or_default();
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(ui) = ctx.ui.upgrade() {
                    let n = found.len();
                    let list: Vec<SharedString> = found.into_iter().map(|s| SharedString::from(s.address)).collect();
                    ui.set_discovered(ModelRc::new(VecModel::from(list)));
                    ui.set_discovering(false);
                    ui.set_discover_note(
                        if n == 0 {
                            "No servers found. Servers on another network or behind a proxy don't show up here, so type the address instead.".to_string()
                        } else {
                            format!("Found {n} server{}. Tap one to use it.", if n == 1 { "" } else { "s" })
                        }
                        .into(),
                    );
                }
            });
        });
    }

    // ---- player UI actions

    fn send_control(&self, c: player::Control) {
        dlog(&format!("control {c:?}"));
        if let Some(tx) = &self.st.lock().unwrap().player_tx {
            let _ = tx.send(c);
        }
    }

    /// Poster hover: once the pointer rests on a poster, fetch the title's banner art and
    /// cross-fade it in behind the page. Sweeping across posters starts nothing, and moving
    /// from one poster to the next keeps the current backdrop until the next one is ready.
    fn hover_entered(&self, id: String, kind: String) {
        let my = HOVER_GEN.fetch_add(1, Ordering::SeqCst) + 1;
        if !self.st.lock().unwrap().cfg.hover_backdrop
            || !matches!(kind.as_str(), "Movie" | "Series" | "Season" | "Episode" | "BoxSet" | "Video" | "MusicVideo")
        {
            self.hover_fade_out(my);
            return;
        }
        let Some((client, uid)) = self.session() else { return };
        let ctx = self.clone();
        self.rt.spawn(async move {
            tokio::time::sleep(Duration::from_millis(400)).await;
            if HOVER_GEN.load(Ordering::SeqCst) != my {
                return;
            }
            // Series / movie banner, never the episode's own thumbnail.
            let buf = async {
                let item = client.item(&uid, &id).await.ok()?;
                let url = client.image_url(&item, ImageKind::Backdrop, 1280)?;
                let bytes = client.fetch_bytes(&url).await.ok()?;
                tokio::task::spawn_blocking(move || {
                    let rgba = image::load_from_memory(&bytes).ok()?.to_rgba8();
                    let (w, h) = rgba.dimensions();
                    Some(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(rgba.as_raw(), w, h))
                })
                .await
                .ok()
                .flatten()
            }
            .await;
            let Some(buf) = buf else {
                ctx.hover_fade_out(my);
                return;
            };
            let weak = ctx.ui.clone();
            let _ = slint::invoke_from_event_loop(move || {
                if HOVER_GEN.load(Ordering::SeqCst) != my {
                    return;
                }
                if let Some(ui) = weak.upgrade() {
                    let h = ui.global::<Hover>();
                    let img = Image::from_rgba8(buf);
                    if !h.get_active() {
                        // Nothing showing: load into the front layer and fade it in.
                        h.set_front_b(false);
                        h.set_image(img);
                    } else {
                        // Cross-fade: load into the hidden layer and make it the front one.
                        let b = !h.get_front_b();
                        if b { h.set_image_b(img) } else { h.set_image(img) }
                        h.set_front_b(b);
                    }
                    h.set_active(true);
                }
            });
        });
    }

    fn hover_left(&self) {
        let my = HOVER_GEN.fetch_add(1, Ordering::SeqCst) + 1;
        // Grace period: if the pointer lands on another poster, its hover takes over and the
        // current backdrop stays up instead of flashing out and back in.
        let ctx = self.clone();
        self.rt.spawn(async move {
            tokio::time::sleep(Duration::from_millis(300)).await;
            ctx.hover_fade_out(my);
        });
    }

    /// Fades the backdrop out, unless a newer hover has happened since `my`.
    fn hover_fade_out(&self, my: u64) {
        let weak = self.ui.clone();
        let _ = slint::invoke_from_event_loop(move || {
            if HOVER_GEN.load(Ordering::SeqCst) != my {
                return;
            }
            if let Some(ui) = weak.upgrade() {
                ui.global::<Hover>().set_active(false);
            }
        });
    }

    /// Picture-in-picture: shrink this window to a small borderless always-on-top video in the
    /// screen corner; leaving puts it back as it was.
    fn apply_pip(&self, on: bool) {
        // Android's picture-in-picture is the system's window, handled in sysmedia.rs.
        if cfg!(target_os = "android") {
            return;
        }
        let Some(ui) = self.ui.upgrade() else { return };
        let w = ui.window();
        if on {
            if self.st.lock().unwrap().pip_saved.is_some() {
                return;
            }
            ui.set_mini(false);
            if w.is_fullscreen() {
                w.set_fullscreen(false);
            }
            self.st.lock().unwrap().pip_saved = Some((w.size(), w.position(), w.is_maximized()));
            self.st.lock().unwrap().pip_dir = None;
            if w.is_maximized() {
                w.set_maximized(false);
            }
            let sf = system_scale(w);
            let pw = self.st.lock().unwrap().pip_width.unwrap_or((480.0 * sf) as u32);
            let ph = (pw as f32 / ui.get_video_aspect().max(0.2)) as u32;
            platform::set_decorations(w, false);
            let area = platform::monitor_area(w);
            // Let the lowered minimum size take effect before resizing.
            let weak = self.ui.clone();
            slint::Timer::single_shot(Duration::from_millis(60), move || {
                let Some(ui) = weak.upgrade() else { return };
                ui.window().set_size(slint::PhysicalSize::new(pw, ph));
                if let Some((mx, my, mw, mh)) = area {
                    let (margin, bottom) = ((24.0 * sf) as i32, (72.0 * sf) as i32);
                    ui.window().set_position(slint::PhysicalPosition::new(mx + mw as i32 - pw as i32 - margin, my + mh as i32 - ph as i32 - bottom));
                }
            });
        } else {
            let Some((size, pos, max)) = self.st.lock().unwrap().pip_saved.take() else { return };
            {
                let mut s = self.st.lock().unwrap();
                s.pip_dir = None;
                s.pip_width = Some(w.size().width);
            }
            platform::set_decorations(w, true);
            w.set_size(size);
            w.set_position(pos);
            if max {
                w.set_maximized(true);
            }
            if ui.get_tv_mode() {
                w.set_fullscreen(true);
            }
        }
    }

    /// Resizes the picture-in-picture window while the mouse button is held, keeping the video's shape and the
    /// side opposite the dragged edge fixed. Moves and resizes in a single call, so it doesn't judder.
    fn pip_resize_drag(&self, dir: i32) {
        thread_local! {
            static DRAG: std::cell::RefCell<Option<slint::Timer>> = const { std::cell::RefCell::new(None) };
        }
        let Some(ui) = self.ui.upgrade() else { return };
        let Some(c0) = platform::cursor_pos() else { return };
        let w = ui.window();
        let (p0, s0) = (w.position(), w.size());
        let (w0, h0) = (s0.width as i32, s0.height as i32);
        let aspect = ui.get_video_aspect().max(0.2);
        let min_w = (240.0 * system_scale(w)) as i32;
        let max_w = platform::monitor_area(w).map_or(i32::MAX, |m| m.2 as i32).max(min_w);
        // Fixed-size video target for the whole drag (see PIP_TEX), big enough that it stays sharp.
        let tw = w0.max((1280.0 * system_scale(w)) as i32).min(max_w.max(w0));
        PIP_TEX.store(((tw as u64) << 32) | (tw as f32 / aspect).round() as u64, Ordering::Relaxed);
        ui.set_pip_tex(true);
        let weak = self.ui.clone();
        let last = std::cell::Cell::new((w0, h0));
        let applied = std::cell::Cell::new(Instant::now());
        let timer = slint::Timer::default();
        PERF.drag.store(true, Ordering::Relaxed);
        timer.start(slint::TimerMode::Repeated, Duration::from_millis(8), move || {
            let Some(ui) = weak.upgrade() else { return };
            if !platform::left_button_down() {
                PERF.drag.store(false, Ordering::Relaxed);
                perf_report();
                PIP_TEX.store(0, Ordering::Relaxed);
                ui.set_pip_tex(false);
                DRAG.with(|d| *d.borrow_mut() = None);
                return;
            }
            // One resize per drawn frame: the next one waits until the last has been painted (but never for long).
            if !FRAME_DRAWN.load(Ordering::SeqCst) && applied.get().elapsed() < Duration::from_millis(100) {
                return;
            }
            let Some((cx, cy)) = platform::cursor_pos() else { return };
            let (dx, dy) = (cx - c0.0, cy - c0.1);
            let raw_w = match dir {
                0 => ((h0 - dy) as f32 * aspect).round() as i32,
                1 => ((h0 + dy) as f32 * aspect).round() as i32,
                3 | 5 | 7 => w0 - dx,
                _ => w0 + dx,
            };
            let nw = raw_w.clamp(min_w, max_w);
            let nh = (nw as f32 / aspect).round() as i32;
            if (nw, nh) == last.replace((nw, nh)) {
                return;
            }
            let x = if matches!(dir, 3 | 5 | 7) { p0.x + w0 - nw } else { p0.x };
            let y = if matches!(dir, 0 | 4 | 5) { p0.y + h0 - nh } else { p0.y };
            FRAME_DRAWN.store(false, Ordering::SeqCst);
            applied.set(Instant::now());
            let t_swp = Instant::now();
            platform::set_window_rect(ui.window(), x, y, nw, nh);
            PERF.steps.fetch_add(1, Ordering::Relaxed);
            perf_add(&PERF.swp_sum, &PERF.swp_max, t_swp.elapsed());
        });
        DRAG.with(|d| *d.borrow_mut() = Some(timer));
    }

    /// Updates the player's time-of-day label (only when the text changes).
    fn refresh_clock(&self) {
        let h24 = self.st.lock().unwrap().cfg.clock_24h;
        let now = prefs::time_of_day(chrono::Local::now(), h24);
        if let Some(ui) = self.ui.upgrade() {
            if ui.get_clock_text().as_str() != now {
                ui.set_clock_text(now.into());
            }
            prefs::refresh_ends(&ui);
            prefs::refresh_detail_ends(&ui);
            season::refresh(&ui);
        }
    }

    fn mouse_moved(&self) {
        self.st.lock().unwrap().last_move = Instant::now();
    }

    /// Single click = pause (after a short wait), double click = full screen.
    fn video_click(&self) {
        if let Some(ui) = self.ui.upgrade() {
            ui.set_menu_hold(false);
        }
        let now = Instant::now();
        let (double, gen) = {
            let mut s = self.st.lock().unwrap();
            let double = s.last_click.is_some_and(|t| now.duration_since(t) < Duration::from_millis(350));
            s.click_gen += 1;
            s.last_click = if double { None } else { Some(now) };
            (double, s.click_gen)
        };
        // Pause/resume immediately so a click feels instant; a quick second click undoes
        // that toggle and goes full screen instead.
        let _ = gen;
        self.send_control(player::Control::TogglePause);
        if double {
            if let Some(ui) = self.ui.upgrade() {
                ui.window().set_fullscreen(!ui.window().is_fullscreen());
            }
        }
    }

    fn open_sub_search(&self) {
        self.send_control(player::Control::SetPause(true));
        if let Some(ui) = self.ui.upgrade() {
            ui.set_sub_results(ModelRc::new(VecModel::<SubResult>::default()));
            ui.set_sub_dialog_open(true);
        }
        let idx = self.st.lock().unwrap().cfg.sub_lang as i32;
        if let Some(ui) = self.ui.upgrade() {
            ui.set_sub_lang_index(idx);
        }
        self.sub_search(idx);
    }

    fn close_sub_search(&self) {
        if let Some(ui) = self.ui.upgrade() {
            ui.set_sub_dialog_open(false);
            ui.set_menu_hold(false);
        }
        self.send_control(player::Control::SetPause(false));
    }

    fn sub_search(&self, lang_index: i32) {
        let Some((client, _)) = self.session() else { return };
        let item = self.now.lock().unwrap().item.clone();
        let Some(ui) = self.ui.upgrade() else { return };
        if item.is_empty() {
            ui.set_sub_status("Subtitle search isn't available for live TV.".into());
            return;
        }
        let code = SUB_LANGS.get(lang_index.max(0) as usize).map(|l| l.1).unwrap_or("eng");
        ui.set_sub_busy(true);
        ui.set_sub_status("Searching…".into());
        ui.set_sub_results(ModelRc::new(VecModel::<SubResult>::default()));
        let weak = self.ui.clone();
        self.rt.spawn(async move {
            let res = client.search_subtitles(&item, code).await;
            applog(&format!("subtitle search {code} for {item}: {}", match &res { Ok(l) => format!("{} results", l.len()), Err(e) => e.to_string() }));
            let _ = slint::invoke_from_event_loop(move || {
                let Some(ui) = weak.upgrade() else { return };
                ui.set_sub_busy(false);
                match res {
                    Ok(list) => {
                        ui.set_sub_status(if list.is_empty() { "No subtitles found.".into() } else { format!("{} results. Click one to use it.", list.len()).into() });
                        let rows: Vec<SubResult> = list
                            .into_iter()
                            .map(|r| {
                                let detail = [
                                    r.provider_name.clone(),
                                    r.format.clone(),
                                    r.author.clone(),
                                    r.download_count.map(|d| format!("{d} downloads")),
                                    r.is_hash_match.filter(|m| *m).map(|_| "exact match".to_string()),
                                ]
                                .into_iter()
                                .flatten()
                                .collect::<Vec<_>>()
                                .join("  ·  ");
                                SubResult { id: r.id.into(), title: r.name.into(), detail: detail.into() }
                            })
                            .collect();
                        ui.set_sub_results(ModelRc::new(VecModel::from(rows)));
                    }
                    Err(e) => ui.set_sub_status(format!("Search failed: {e}. Is a subtitle provider set up on the server?").into()),
                }
            });
        });
    }

    fn sub_download(&self, id: String) {
        let Some((client, uid)) = self.session() else { return };
        let now = self.now.clone();
        let item = now.lock().unwrap().item.clone();
        if let Some(ui) = self.ui.upgrade() {
            ui.set_sub_busy(true);
            ui.set_sub_status("Downloading…".into());
        }
        let ctx = self.clone();
        self.rt.spawn(async move {
            let weak = ctx.ui.clone();
            let fail = move |msg: String| {
                let weak = weak.clone();
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(ui) = weak.upgrade() {
                        ui.set_sub_busy(false);
                        ui.set_sub_status(msg.into());
                    }
                });
            };
            if let Err(e) = client.download_subtitle(&item, &id).await {
                applog(&format!("subtitle download failed: {e}"));
                return fail(format!("Download failed: {e}"));
            }
            // The server saves the file asynchronously: poll until the new subtitle shows up.
            let mut added = 0;
            for attempt in 0..10 {
                if attempt > 0 {
                    let weak = ctx.ui.clone();
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(ui) = weak.upgrade() {
                            ui.set_sub_status(format!("Downloaded. Waiting for the server to list it… ({attempt}/10)").into());
                        }
                    });
                    tokio::time::sleep(std::time::Duration::from_secs(1)).await;
                }
                let full = match client.item(&uid, &item).await {
                    Ok(i) => i,
                    Err(e) => return fail(format!("Downloaded, but couldn't reload the item: {e}")),
                };
                let mut n = now.lock().unwrap();
                let source = n.source.clone();
                let src = full.media_sources.iter().find(|m| m.id == source).or(full.media_sources.first());
                if let Some(src) = src {
                    for st in src.media_streams.iter().filter(|m| m.kind == "Subtitle" && m.is_external) {
                        if n.added.insert(st.index) {
                            if let Some(url) = client.subtitle_url(&full.id, &src.id, st) {
                                ctx.send_control(player::Control::AddSubtitle {
                                    url,
                                    title: st.display_title.clone().or(st.title.clone()).unwrap_or_else(|| "Downloaded".into()),
                                    lang: st.language.clone().unwrap_or_default(),
                                });
                                added += 1;
                            }
                        }
                    }
                }
                if added > 0 {
                    break;
                }
            }
            if added == 0 {
                return fail("Downloaded, but the server didn't list a new subtitle yet. Try again in a moment.".into());
            }
            let ctx2 = ctx.clone();
            let _ = slint::invoke_from_event_loop(move || ctx2.close_sub_search());
        });
    }

    // ---- playback

    /// Plays an item, then auto-continues to the next episode only after a *clean* finish.
    /// Errors never advance and never touch the saved position unless real playback happened.
    fn quality(&self) -> Quality {
        Quality::from_cfg(&self.st.lock().unwrap().cfg.quality)
    }

    /// `transcode` is the error dialog's "Try transcode": a moderate fixed quality.
    fn play(&self, id: String, resume: bool, transcode: bool) {
        let quality = if transcode { Quality::Max(3) } else { self.quality() };
        self.start_playback(Source::Item { id, resume, quality, from: None }, String::new());
    }

    /// Changes quality from the player menu; restarts at the current position if playing.
    fn pick_quality(&self, idx: i32) {
        if idx >= 100 {
            self.pick_version((idx - 100) as usize);
            return;
        }
        let q = match idx {
            0 => Quality::Auto,
            1 => Quality::Direct,
            n => Quality::Max(((n - 2).max(0) as usize).min(PRESETS.len() - 1)),
        };
        {
            let mut s = self.st.lock().unwrap();
            s.cfg.quality = q.to_cfg();
            save_config(&s.cfg);
        }
        let Some(ui) = self.ui.upgrade() else { return };
        ui.set_menu_hold(false);
        ui.set_quality_label(quality_label(q, "").into());
        ui.set_quality_rows(ModelRc::new(VecModel::from(quality_rows(q, ""))));
        refresh_version_rows(&ui, &self.now.lock().unwrap());
        if ui.get_playing() && !ui.get_player_live() {
            *self.restart.lock().unwrap() = Some((ui.get_player_pos() as f64).max(0.0));
            self.send_control(player::Control::Quit);
        }
    }

    /// Switches the playing title to another version (from the quality menu) at the same position.
    /// The choice is kept for the rest of the series.
    fn pick_version(&self, i: usize) {
        let Some(ui) = self.ui.upgrade() else { return };
        ui.set_menu_hold(false);
        let (key, pref, same) = {
            let now = self.now.lock().unwrap();
            if i >= now.versions.len() {
                return;
            }
            (now.key.clone(), now.version_prefs.get(i).cloned().flatten(), i == now.version)
        };
        if same {
            return;
        }
        self.remember_version(key, pref);
        if ui.get_playing() && !ui.get_player_live() {
            *self.restart.lock().unwrap() = Some((ui.get_player_pos() as f64).max(0.0));
            self.send_control(player::Control::Quit);
        }
    }

    fn remember_version(&self, key: String, pref: Option<String>) {
        if key.is_empty() {
            return;
        }
        {
            let mut v = VERSIONS.lock().unwrap();
            match &pref {
                Some(p) => v.insert(key.clone(), p.clone()),
                None => v.remove(&key),
            };
        }
        self.update_cfg(|c| {
            match pref {
                Some(p) => c.versions.insert(key, p),
                None => c.versions.remove(&key),
            };
        });
    }

    /// The player's picture menu: a fit (`mode` >= 0) or a zoom step (`zoom_by`, 0 resets everything).
    fn change_picture(&self, mode: Option<u8>, zoom_by: Option<i32>) {
        let Some(ui) = self.ui.upgrade() else { return };
        let (key, p) = {
            let mut now = self.now.lock().unwrap();
            if let Some(m) = mode {
                now.picture.mode = m.min(PICTURE_MODES.len() as u8 - 1);
            }
            match zoom_by {
                Some(0) => now.picture = Picture::default(),
                Some(d) => now.picture.zoom = (now.picture.zoom + d).clamp(50, 300),
                None => {}
            }
            (now.key.clone(), now.picture)
        };
        if mode.is_some() {
            ui.set_menu_hold(false);
        }
        self.send_control(player::Control::SetPicture { mode: p.mode, zoom: p.zoom });
        show_picture(&ui, p);
        if key.is_empty() {
            return;
        }
        {
            let mut m = PICTURES.lock().unwrap();
            if p.is_default() {
                m.remove(&key);
            } else {
                m.insert(key.clone(), p);
            }
        }
        self.update_cfg(|c| {
            if p.is_default() {
                c.pictures.remove(&key);
            } else {
                c.pictures.insert(key, p);
            }
        });
    }

    fn play_live(&self, channel_id: String, name: String) {
        self.start_playback(Source::Live { channel_id }, name);
    }

    fn start_playback(&self, source: Source, title_hint: String) {
        let Some((client, uid)) = self.session().or_else(|| self.offline_session()) else { return };
        {
            let mut s = self.st.lock().unwrap();
            if s.playing {
                // Playing in the mini player while browsing: stop it, then start this one.
                let mini = self.ui.upgrade().is_some_and(|ui| ui.get_mini());
                if mini {
                    if let Some(tx) = &s.player_tx {
                        let _ = tx.send(player::Control::Quit);
                    }
                    drop(s);
                    let (c, title) = (self.clone(), title_hint);
                    std::thread::spawn(move || {
                        for _ in 0..100 {
                            std::thread::sleep(Duration::from_millis(50));
                            if !c.st.lock().unwrap().playing {
                                break;
                            }
                        }
                        let _ = slint::invoke_from_event_loop(move || c.start_playback(source, title));
                    });
                }
                return;
            }
            s.playing = true;
        }
        if let Some(ui) = self.ui.upgrade() {
            ui.set_play_error("".into());
            ui.set_player_title(title_hint.into());
            ui.set_player_pos(0.0);
            ui.set_player_dur(0.0);
            ui.set_player_paused(false);
            ui.set_player_started(false);
            ui.set_controls_shown(true);
            ui.set_player_live(matches!(source, Source::Live { .. }));
            ui.set_mini(false);
            ui.set_playing(true);
        }
        let (tx, rx) = std::sync::mpsc::channel();
        self.st.lock().unwrap().player_tx = Some(tx.clone());
        let (autoplay, hw_decode, hw_mode, auto_skip_intro, audio_level) = {
            let s = self.st.lock().unwrap();
            (s.cfg.autoplay_next, s.cfg.hw_decode, if s.cfg.hw_mode == 0 { auto_hw_mode() } else { s.cfg.hw_mode }, s.cfg.auto_skip_intro, s.cfg.audio_level.min(2) as u8)
        };
        let ctx = self.clone();
        std::thread::spawn(move || {
            let env = PlayEnv { controls: rx, surface: ctx.surface.clone(), ui: ctx.ui.clone(), now: ctx.now.clone(), bandwidth: ctx.bandwidth.clone(), restart: ctx.restart.clone(), hw_decode, hw_mode, auto_skip_intro, audio_level, autoplay, tx };
            let mut source = source;
            shuffle::begin(source.id());
            // Where playback started, to land on the episode you actually finished on (autoplay may have moved on).
            let first_id = source.id().to_string();
            let mut error: Option<(String, String)> = None; // (item id, message)
            // Episodes that rolled on by themselves since you last pressed something.
            let mut auto_streak = 0;
            let mut still_watching = false;
            loop {
                let result = play_one(&ctx.rt, &client, &uid, &source, &env);
                ctx.watchlist_prune(source.id());
                match result {
                    PlayResult::Next(next) => {
                        // "Play next" pressed on the prompt works even with autoplay off.
                        let forced = std::mem::take(&mut SKIP.lock().unwrap().force_next);
                        if !autoplay && !forced {
                            break;
                        }
                        if forced {
                            auto_streak = 0;
                        } else {
                            auto_streak += 1;
                            if auto_streak >= AUTOPLAY_STREAK_LIMIT {
                                still_watching = true;
                                break;
                            }
                        }
                        if let Source::Item { quality, .. } = source {
                            let resume = queue::from_queue(&next);
                            source = Source::Item { id: next, resume, quality, from: None };
                        }
                        // Show "Loading…" for the episode opening, as when playing from the page.
                        let weak = ctx.ui.clone();
                        let _ = slint::invoke_from_event_loop(move || {
                            if let Some(ui) = weak.upgrade() {
                                ui.set_player_started(false);
                                ui.set_controls_shown(true);
                            }
                        });
                    }
                    PlayResult::Restart(pos) => {
                        // Quality changed: reopen the same item at the same position.
                        if let Source::Item { id, .. } = &source {
                            source = Source::Item { id: id.clone(), resume: false, quality: ctx.quality(), from: Some(pos) };
                        }
                        let weak = ctx.ui.clone();
                        let _ = slint::invoke_from_event_loop(move || {
                            if let Some(ui) = weak.upgrade() {
                                ui.set_player_started(false);
                                ui.set_controls_shown(true);
                            }
                        });
                    }
                    PlayResult::Done => break,
                    PlayResult::Failed(m) => {
                        error = Some((source.id().to_string(), m));
                        break;
                    }
                }
            }
            let last_id = source.id().to_string();
            // Closed instead of moving on: let go of what was fetched for the next episode.
            drop(take_preload("", ""));
            // The page shown next reads the position and watched mark from the server: give the last report a moment.
            let last = LAST_REPORTS.lock().unwrap().take();
            if let Some(h) = last {
                let _ = ctx.rt.block_on(async { tokio::time::timeout(Duration::from_secs(2), h).await });
                applog("play: progress reporter finished");
            }
            queue::clear();
            let shuffled = shuffle::on();
            shuffle::end();
            queue::now_playing(&ctx.ui, None);
            let ctx2 = ctx.clone();
            applog("play: play thread finished, handing back to the UI");
            VIDEO_FPS.store(0, Ordering::Relaxed);
            let _ = slint::invoke_from_event_loop(move || {
                applog("ui: leaving the player");
                {
                    let mut s = ctx2.st.lock().unwrap();
                    // Started from an episode's page and finished on a later one: show the later one.
                    if error.is_none() && first_id != last_id {
                        if let Some(Page::Detail { id }) = s.nav.last_mut() {
                            if *id == first_id {
                                *id = last_id.clone();
                            }
                        }
                    }
                    s.playing = false;
                    s.player_tx = None;
                    // The UI is still leaving the player: ignore back input briefly.
                    s.block_back_until = Instant::now() + Duration::from_millis(1500);
                }
                let Some(ui) = ctx2.ui.upgrade() else { return };
                ui.set_mini(false);
                ctx2.apply_pip(false);
                ui.set_pip(false);
                ui.set_playing(false);
                media::close();
                // Smart downloads: the server has the new watched state a moment after playback stops.
                {
                    let c = ctx2.clone();
                    ctx2.rt.spawn(async move {
                        tokio::time::sleep(Duration::from_secs(6)).await;
                        let c2 = c.clone();
                        let _ = slint::invoke_from_event_loop(move || c2.dl_smart_sync());
                    });
                }
                // Leave full screen with the player, otherwise the browse pages have no window controls.
                if ui.window().is_fullscreen() && !ui.get_tv_mode() {
                    ui.window().set_fullscreen(false);
                }
                if let Some((id, m)) = error {
                    ui.set_failed_id(id.into());
                    ui.set_play_error(m.into());
                } else {
                    ctx2.reload_current();
                }
                if still_watching {
                    ui.set_message_header("Still watching?".into());
                    ui.set_message_text(
                        format!(
                            "{AUTOPLAY_STREAK_LIMIT} episodes have played in a row, so autoplay has stopped. {} to keep going.",
                            if shuffled { "Press Shuffle" } else { "Pick the next episode" }
                        )
                        .into(),
                    );
                    ui.set_message_open(true);
                }
                applog("ui: left the player");
            });
        });
    }
}

/// Settings search: every word typed must appear in the text, or (for 3+ letters) be a loose
/// in-order match inside one word, so "subtitel" or "hwdec" still find their setting.
fn fuzzy_match(query: &str, hay: &str) -> bool {
    let hay = hay.to_lowercase();
    query.to_lowercase().split_whitespace().all(|t| {
        hay.contains(t)
            || (t.chars().count() >= 3
                && hay.split(|c: char| !c.is_alphanumeric()).any(|w| {
                    let mut it = w.chars();
                    t.chars().all(|c| it.any(|x| x == c))
                }))
    })
}

fn rgb_of(c: slint::Color) -> u32 {
    ((c.red() as u32) << 16) | ((c.green() as u32) << 8) | c.blue() as u32
}

/// Pushes the accent seed into the theme, used as it is (`exact`) or softened. `sync_picker` also moves the picker controls.
pub fn apply_accent(ui: &AppWindow, rgb: u32, exact: bool, sync_picker: bool) {
    let colour = |c: u32| slint::Color::from_rgb_u8((c >> 16) as u8, (c >> 8) as u8, c as u8);
    let p = ui.global::<Palette>();
    p.set_exact_ink(colour(foyer_core::color::ink_on(rgb)));
    p.set_exact_text_dark(colour(foyer_core::color::readable(rgb, true)));
    p.set_exact_text_light(colour(foyer_core::color::readable(rgb, false)));
    p.set_exact(exact);
    ui.global::<Palette>().set_seed(slint::Color::from_rgb_u8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8));
    ui.set_accent_hex(format!("#{rgb:06X}").into());
    if sync_picker {
        let (h, s, v) = rgb_to_hsv(rgb);
        if s > 0.01 {
            ui.set_pick_h(h);
        }
        ui.set_pick_s(s);
        ui.set_pick_v(v);
    }
}

/// Window material: 0 solid, 1 Mica, 2 Acrylic (Windows 11 only; solid elsewhere).
fn apply_material(ui: &AppWindow, idx: usize) {
    let idx = if platform::SUPPORTS_MATERIAL { idx } else { 0 };
    platform::set_material(ui.window(), idx);
    ui.global::<Palette>().set_material(idx as i32);
}

/// The "Next Up" row: the episode *after* the one you're partway through for each series, plus
/// the server's own suggestions for series you've finished an episode of.
async fn next_up_items(client: &Client, uid: &str, resume: &[Item], server: Vec<Item>) -> Vec<Item> {
    let mut lookups = Vec::new();
    for r in resume.iter().filter(|r| r.kind == "Episode") {
        if let Some(series) = r.series_id.clone() {
            let (c, u, id, season) = (client.clone(), uid.to_string(), r.id.clone(), r.season_id.clone());
            lookups.push(tokio::spawn(async move { c.episode_after(&u, &series, season.as_deref(), &id).await }));
        }
    }
    let mut out: Vec<Item> = Vec::new();
    for l in lookups {
        if let Ok(Some(item)) = l.await {
            if !out.iter().any(|o| o.id == item.id) {
                out.push(item);
            }
        }
    }
    for n in server {
        let in_progress = resume.iter().any(|r| r.id == n.id || (r.series_id.is_some() && r.series_id == n.series_id));
        let represented = out.iter().any(|o| o.id == n.id || (o.series_id.is_some() && o.series_id == n.series_id));
        if !in_progress && !represented {
            out.push(n);
        }
    }
    out.retain(|i| !resume.iter().any(|r| r.id == i.id));
    // The server is asked for more than a row should show (it orders by last watched, so a series finished a
    // while ago can sit past the first few); keep the row to a sensible length.
    out.truncate(30);
    out
}

/// A one-line summary (like "1080p HEVC · English EAC3 5.1 · 3 subtitle tracks") and the
/// expandable file/codec details for the detail page.
fn media_info(item: &Item) -> (String, Vec<InfoRow>) {
    let mut rows: Vec<InfoRow> = Vec::new();
    let Some(src) = chosen_source(item) else { return (String::new(), rows) };
    let head = |t: &str| InfoRow { head: true, label: t.into(), value: "".into() };
    let row = |l: &str, v: String| InfoRow { head: false, label: l.into(), value: v.into() };

    rows.push(head("File"));
    if let Some(p) = &src.path {
        rows.push(row("Path", p.clone()));
    }
    if let Some(c) = &src.container {
        rows.push(row("Container", c.to_uppercase()));
    }
    if let Some(sz) = src.size {
        rows.push(row("Size", fmt_size(sz)));
    }
    if let Some(b) = src.bitrate {
        rows.push(row("Total bitrate", fmt_bps(b)));
    }

    let video: Option<&MediaStream> = src.media_streams.iter().find(|m| m.kind == "Video");
    let audios: Vec<&MediaStream> = src.media_streams.iter().filter(|m| m.kind == "Audio").collect();
    let subs: Vec<&MediaStream> = src.media_streams.iter().filter(|m| m.kind == "Subtitle").collect();

    if let Some(v) = video {
        rows.push(head("Video"));
        let codec = [v.codec.clone().map(|c| c.to_uppercase()), v.profile.clone()].into_iter().flatten().collect::<Vec<_>>().join(" · ");
        if !codec.is_empty() {
            rows.push(row("Codec", codec));
        }
        if let (Some(w), Some(h)) = (v.width, v.height) {
            rows.push(row("Resolution", format!("{w} × {h}")));
        }
        if let Some(f) = v.average_frame_rate.filter(|f| *f > 0.0) {
            rows.push(row("Frame rate", format!("{f:.3} fps")));
        }
        if let Some(b) = v.bit_rate {
            rows.push(row("Bitrate", fmt_bps(b)));
        }
        if let Some(d) = v.bit_depth {
            rows.push(row("Bit depth", format!("{d}-bit")));
        }
        if let Some(r) = v.video_range.clone().filter(|r| !r.is_empty()) {
            rows.push(row("Dynamic range", r));
        }
    }
    for (i, a) in audios.iter().enumerate() {
        rows.push(head(&format!("Audio {}", i + 1)));
        if let Some(t) = a.display_title.clone().or(a.title.clone()) {
            rows.push(row("Track", t));
        }
        if let Some(c) = &a.codec {
            rows.push(row("Codec", c.to_uppercase()));
        }
        if let Some(l) = a.channel_layout.clone().or(a.channels.map(|c| format!("{c} channels"))) {
            rows.push(row("Channels", l));
        }
        if let Some(b) = a.bit_rate {
            rows.push(row("Bitrate", fmt_bps(b)));
        }
        if let Some(r) = a.sample_rate {
            rows.push(row("Sample rate", format!("{:.1} kHz", r as f64 / 1000.0)));
        }
    }
    if !subs.is_empty() {
        rows.push(head("Subtitles"));
        for st in &subs {
            let label = st.display_title.clone().or(st.title.clone()).or(st.language.clone()).unwrap_or_else(|| "Subtitle".into());
            let kind = if st.is_external { "External" } else { "Embedded" };
            rows.push(row(&label, format!("{} · {kind}", st.codec.clone().unwrap_or_default().to_uppercase())));
        }
    }

    let mut parts: Vec<String> = Vec::new();
    if let Some(v) = video {
        if let Some(t) = v.display_title.clone() {
            parts.push(t);
        }
    }
    if let Some(a) = audios.iter().find(|a| a.is_default).or(audios.first()) {
        if let Some(t) = a.display_title.clone().or(a.title.clone()) {
            parts.push(t);
        }
    }
    parts.push(if subs.is_empty() { "No subtitles".into() } else { format!("{} subtitle track{}", subs.len(), if subs.len() == 1 { "" } else { "s" }) });
    if item.media_sources.len() > 1 {
        parts.push(format!("{} versions", item.media_sources.len()));
    }
    (parts.join("  ·  "), rows)
}

fn episode_row(client: &Client, e: &Item, hide_spoilers: bool) -> CardData {
    let played = e.user_data.as_ref().is_some_and(|u| u.played);
    let rt = e.run_time_ticks.filter(|t| *t > 0).map(duration_label).unwrap_or_default();
    let title = match (e.parent_index_number, e.index_number) {
        (Some(s), Some(n)) => format!("S{s:02}E{n:02} - {}", e.name),
        (None, Some(n)) => format!("E{n:02} - {}", e.name),
        _ => e.name.clone(),
    };
    CardData {
        id: e.id.clone(),
        kind: e.kind.clone(),
        title,
        subtitle: rt,
        progress: e.progress(),
        played,
        favorite: e.user_data.as_ref().is_some_and(|u| u.is_favorite),
        image: client.image_url(e, ImageKind::Primary, 320),
        current: false,
                    next_season: false,
                    badge: String::new(),
                    badge_kind: 0,
                    overview: if hide_spoilers && !played { String::new() } else { e.overview.clone().unwrap_or_default() },
    }
}

enum Source {
    Item { id: String, resume: bool, quality: Quality, from: Option<f64> },
    Live { channel_id: String },
}

impl Source {
    fn id(&self) -> &str {
        match self {
            Source::Item { id, .. } => id,
            Source::Live { channel_id } => channel_id,
        }
    }
}

/// Set when someone switched to Auto because a video kept stopping: when, and the most to trust the connection with.
static LINK_LIMIT: Mutex<Option<(Instant, f64)>> = Mutex::new(None);
/// The bitrate of the video that keeps stopping, while the offer to switch to Auto is open.
static STOPPING: Mutex<Option<i64>> = Mutex::new(None);

fn link_limit() -> Option<f64> {
    LINK_LIMIT.lock().unwrap().filter(|(at, _)| at.elapsed() < Duration::from_secs(3600)).map(|(_, l)| l)
}

struct PlayEnv {
    controls: std::sync::mpsc::Receiver<player::Control>,
    surface: player::Surface,
    ui: Weak<AppWindow>,
    now: Arc<Mutex<NowPlaying>>,
    bandwidth: Arc<Mutex<Option<(Instant, f64)>>>,
    restart: Arc<Mutex<Option<f64>>>,
    hw_decode: bool,
    hw_mode: usize,
    auto_skip_intro: bool,
    audio_level: u8,
    autoplay: bool,
    tx: std::sync::mpsc::Sender<player::Control>,
}

impl PlayEnv {
    fn push_quality(&self, q: Quality, resolved: &str) {
        let (weak, resolved) = (self.ui.clone(), resolved.to_string());
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(ui) = weak.upgrade() {
                ui.set_quality_label(quality_label(q, &resolved).into());
                ui.set_quality_rows(ModelRc::new(VecModel::from(quality_rows(q, &resolved))));
            }
        });
    }

    /// What the connection can carry, for choosing a quality: the speed test, but no more than a video that kept stopping
    /// lately showed (`LINK_LIMIT`).
    fn link(&self, rt: &Handle, client: &Client) -> Option<f64> {
        let measured = self.bandwidth(rt, client);
        link_limit().map_or(measured, |l| Some(measured.map_or(l, |m| m.min(l))))
    }

    /// Link speed, cached for a few minutes. None if it can't be measured.
    fn bandwidth(&self, rt: &Handle, client: &Client) -> Option<f64> {
        if let Some((at, v)) = *self.bandwidth.lock().unwrap() {
            if at.elapsed() < Duration::from_secs(300) {
                return Some(v);
            }
        }
        let v = rt.block_on(client.measure_bandwidth(6_000_000, Duration::from_secs(4)));
        applog(&format!("bandwidth test: {}", v.map_or("failed".to_string(), |b| format!("{:.1} Mbps", b / 1e6))));
        if let Some(v) = v {
            *self.bandwidth.lock().unwrap() = Some((Instant::now(), v));
        }
        v
    }

    fn push_state(&self, t: &player::Tick) {
        let (weak, t, tx) = (self.ui.clone(), t.clone(), self.tx.clone());
        let _ = slint::invoke_from_event_loop(move || {
            let Some(ui) = weak.upgrade() else { return };
            // The episode being left can report once more as it stops. Showing that took "Loading…" away again, so
            // Next seemed to have done nothing.
            if SKIP.lock().unwrap().quit_sent {
                return;
            }
            ui.set_player_started(true);
            ui.set_player_pos(t.position as f32);
            ui.set_player_dur(t.duration as f32);
            prefs::refresh_ends(&ui);
            ui.set_player_paused(t.paused);
            ui.set_player_volume(t.volume as f32);
            ui.set_player_muted(t.muted);
            if t.aspect > 0.2 {
                ui.set_video_aspect(t.aspect as f32);
            }
            ui.set_player_audio(t.audio.into());
            ui.set_player_sub(t.subtitle.into());
            let delay_changed = (ui.get_player_audio_delay() - t.audio_delay as f32).abs() > 0.001;
            ui.set_player_audio_delay(t.audio_delay as f32);
            ui.set_player_sub_delay(t.sub_delay as f32);
            let level = ui.get_audio_level();
            let delay_rows = |d: f64| {
                let mut v = level_rows(level);
                v.push(prefs::speed_row());
                v.extend([
                    TrackRow { id: -10, label: "Audio later  (+50 ms)".into(), selected: false },
                    TrackRow { id: -11, label: "Audio earlier  (−50 ms)".into(), selected: false },
                    TrackRow { id: -12, label: format!("Reset audio delay  (now {d:+.2} s)").into(), selected: false },
                ]);
                v
            };
            if t.tracks.is_none() && delay_changed {
                let mut rows: Vec<TrackRow> = ui.get_audio_tracks().iter().filter(|r| r.id >= 0).collect();
                rows.extend(delay_rows(t.audio_delay));
                ui.set_audio_tracks(ModelRc::new(VecModel::from(rows)));
            }
            if let Some(tracks) = &t.tracks {
                let rows = |kind: &str| -> Vec<TrackRow> {
                    tracks
                        .iter()
                        .filter(|x| x.kind == kind)
                        .map(|x| TrackRow { id: x.id as i32, label: x.label.clone().into(), selected: x.selected })
                        .collect()
                };
                let mut audio = rows("audio");
                audio.extend(delay_rows(t.audio_delay));
                ui.set_audio_tracks(ModelRc::new(VecModel::from(audio)));
                let mut subs = rows("sub");
                let none_selected = !subs.iter().any(|r| r.selected);
                subs.insert(0, TrackRow { id: -1, label: "Off".into(), selected: none_selected });
                ui.set_sub_tracks(ModelRc::new(VecModel::from(subs)));
            }
            media::sync(&ui, &tx);
        });
    }
}

/// The volume levelling choices at the end of the player's audio menu (ids -20 off, -21 level, -22 compress).
fn level_rows(level: i32) -> Vec<TrackRow> {
    ["Volume levelling: off", "Level volume (even out loud and quiet)", "Compress volume (squash the range)"]
        .iter()
        .enumerate()
        .map(|(i, l)| TrackRow { id: -20 - i as i32, label: (*l).into(), selected: level == i as i32 })
        .collect()
}

/// Rebuilds the audio menu's levelling rows after a change, leaving the tracks and delay rows as they are.
fn refresh_level_rows(ui: &AppWindow) {
    let level = ui.get_audio_level();
    let mut rows: Vec<TrackRow> = ui.get_audio_tracks().iter().filter(|r| !(-22..=-20).contains(&r.id)).collect();
    let at = rows.iter().position(|r| r.id < 0).unwrap_or(rows.len());
    for (i, r) in level_rows(level).into_iter().enumerate() {
        rows.insert(at + i, r);
    }
    ui.set_audio_tracks(ModelRc::new(VecModel::from(rows)));
}

enum Rep {
    Start(i64),
    Progress(i64, bool),
    Stop(i64),
}

/// The reports of the video that just ended, while they are still being sent.
static LAST_REPORTS: Mutex<Option<tokio::task::JoinHandle<()>>> = Mutex::new(None);

/// Reports go through one background task, in order, so the player loop never waits on the
/// (possibly remote) server and remote-control commands stay instant.
fn spawn_reporter(
    rt: &Handle,
    client: Client,
    item: String,
    source: String,
    session: String,
    method: &'static str,
) -> (tokio::sync::mpsc::UnboundedSender<Rep>, tokio::task::JoinHandle<()>) {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<Rep>();
    // The episode before may still be sending its last report. The server must hear that one first, or it would take
    // this episode for stopped.
    let before = LAST_REPORTS.lock().unwrap().take();
    let h = rt.spawn(async move {
        if let Some(b) = before {
            let _ = b.await;
        }
        while let Some(m) = rx.recv().await {
            // Where it stopped is kept with a downloaded copy, and sent later if the server can't take it now.
            let stopped = match m {
                Rep::Stop(t) => Some(t),
                _ => None,
            };
            if let Some(t) = stopped {
                downloads::save_position(&item, t);
            }
            if OFFLINE.load(Ordering::SeqCst) {
                if let Some(t) = stopped {
                    offline_sync::remember(&client, &item, t);
                }
                continue;
            }
            let sent = tokio::time::timeout(Duration::from_secs(8), async {
                let (label, res) = match m {
                    Rep::Start(t) => (format!("start pos={t}"), client.report_start(&item, &source, &session, t, method).await),
                    Rep::Progress(t, p) => (format!("progress pos={t} paused={p}"), client.report_progress(&item, &source, &session, t, p, method).await),
                    Rep::Stop(t) => (format!("stop pos={t}"), client.report_stopped(&item, &source, &session, t, method).await),
                };
                let outcome = match &res {
                    Ok(_) => "ok".to_string(),
                    Err(e) => e.to_string(),
                };
                applog(&format!("report {label} item={item}: {outcome}"));
                res.is_ok()
            })
            .await;
            if let (Some(t), false) = (stopped, matches!(sent, Ok(true))) {
                offline_sync::remember(&client, &item, t);
            }
        }
    });
    (tx, h)
}

/// What the "Skip intro" / "Play next" prompts need, shared between the player thread and the UI.
struct SkipState {
    intro: Option<(f64, f64)>,
    duration: f64,
    /// 0 nothing shown, 1 skip intro, 2 play next / keep watching.
    kind: i32,
    credits_dismissed: bool,
    force_next: bool,
    /// Neighbouring episodes in the series (across seasons), for the previous / next buttons.
    prev_ep: Option<String>,
    next_ep: Option<String>,
    /// Set by the previous / next buttons: the episode to switch to once mpv has stopped.
    goto: Option<String>,
    /// The whole series in order (id, player title) and where the last press landed in it. Presses step from
    /// there, so skipping several episodes quickly chains instead of colliding with the one still loading.
    eps: Vec<(String, String)>,
    cur: usize,
    /// mpv is running for the current episode: only then does a press need to stop it (once).
    live: bool,
    quit_sent: bool,
    ui: Option<slint::Weak<AppWindow>>,
}

impl SkipState {
    /// Marks the current episode as being left. True when the player still has to be told (once per episode).
    fn leave(&mut self) -> bool {
        let tell = self.live && !self.quit_sent;
        self.quit_sent |= tell;
        if tell {
            self.kind = 0;
        }
        tell
    }
}

/// Shows the episode being opened: its title (if known) and "Loading…", in place of the one being left.
fn show_opening(ui: &AppWindow, title: SharedString) {
    if !title.is_empty() {
        ui.set_player_title(title);
    }
    ui.set_player_started(false);
    ui.set_controls_shown(true);
    ui.set_player_pos(0.0);
    ui.set_player_dur(0.0);
    ui.set_skip_kind(0);
    ui.set_auto_offer(false);
}

/// Previous / next episode button: stop this one and let the play loop open the other.
fn goto_episode(c: &Ctx, prev: bool) {
    let tx = c.st.lock().unwrap().player_tx.clone();
    if let Some(tx) = tx {
        goto_with(&tx, prev);
    }
}

fn goto_with(tx: &std::sync::mpsc::Sender<player::Control>, prev: bool) {
    let (title, ui, has_prev, quit) = {
        let mut k = SKIP.lock().unwrap();
        // Something queued comes before the next episode. It has its own series (or none), worked out when it opens.
        let idx = if let Some(q) = if prev { None } else { queue::pop() } {
            k.eps = vec![(q.id, q.title)];
            Some(0)
        } else {
            if prev { k.cur.checked_sub(1) } else { Some(k.cur + 1) }.filter(|i| *i < k.eps.len())
        };
        let Some(i) = idx else { return };
        let (id, title) = k.eps[i].clone();
        k.cur = i;
        k.prev_ep = i.checked_sub(1).map(|p| k.eps[p].0.clone());
        k.next_ep = k.eps.get(i + 1).map(|n| n.0.clone());
        k.goto = Some(id);
        k.force_next = true;
        k.kind = 0;
        // One Quit per switch: a second one would be left waiting and stop the episode that opens next.
        let quit = k.leave();
        (title, k.ui.clone(), k.prev_ep.is_some(), quit)
    };
    // Show the episode being opened at once (its title, and "Loading…") instead of the one being left.
    if let Some(weak) = ui {
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(ui) = weak.upgrade() {
                show_opening(&ui, title.into());
                ui.set_player_has_prev(has_prev);
                queue::show(&ui);
            }
        });
    }
    if quit {
        let _ = tx.send(player::Control::Quit);
    }
}

/// The audio track picked on the detail page: (item id, Emby stream index). Anything else
/// plays English when the file has it.
static AUDIO_PICK: Mutex<Option<(String, i32)>> = Mutex::new(None);

/// The subtitle picked on the detail page: (item id, Emby stream index, or None for Off).
static SUB_PICK: Mutex<Option<(String, Option<i32>)>> = Mutex::new(None);
/// Last picked subtitle language ("off" = none), mirrored from the config for the player thread.
static SUB_PREF: Mutex<String> = Mutex::new(String::new());

/// Subtitles Foyer can switch on itself: external files and embedded text tracks (both are
/// handed to the player from the server). Picture subtitles stay with the player's own menu.
fn sub_streams(item: &Item) -> Vec<&MediaStream> {
    chosen_source(item).map(|s| s.media_streams.iter().filter(|m| m.kind == "Subtitle" && (m.is_external || m.is_text_subtitle_stream)).collect()).unwrap_or_default()
}

/// Dropdown position (0 = Off) to start with: the remembered language, else the file's own
/// default / forced track, else Off.
fn default_sub(streams: &[&MediaStream], pref: &str) -> usize {
    if pref == "off" {
        return 0;
    }
    if !pref.is_empty() {
        let lang = |s: &MediaStream| s.language.as_deref().unwrap_or("").to_ascii_lowercase();
        let hit = streams.iter().position(|s| lang(s) == pref && !s.is_forced).or_else(|| streams.iter().position(|s| lang(s) == pref));
        if let Some(p) = hit {
            return p + 1;
        }
    }
    streams.iter().position(|s| s.is_default || s.is_forced).map_or(0, |p| p + 1)
}

/// The detail page's audio and subtitle dropdowns for the version that will play.
struct DetailTracks {
    audio_labels: Vec<SharedString>,
    audio_default: usize,
    audio_idx: Vec<i32>,
    sub_labels: Vec<SharedString>,
    sub_default: usize,
    sub_idx: Vec<(i32, String)>,
}

impl DetailTracks {
    fn of(item: &Item) -> Self {
        let streams = if item.is_playable() { audio_streams(item) } else { Vec::new() };
        let audio_labels = streams
            .iter()
            .enumerate()
            .map(|(n, a)| a.display_title.clone().or(a.title.clone()).or(a.language.clone()).unwrap_or_else(|| format!("Track {}", n + 1)).into())
            .collect();
        let audio_default = default_audio(&streams);
        let audio_idx = streams.iter().map(|a| a.index).collect();
        let streams = if item.is_playable() { sub_streams(item) } else { Vec::new() };
        let mut sub_labels: Vec<SharedString> = vec!["Off".into()];
        sub_labels.extend(streams.iter().enumerate().map(|(n, a)| SharedString::from(a.display_title.clone().or(a.title.clone()).or(a.language.clone()).unwrap_or_else(|| format!("Subtitle {}", n + 1)))));
        let pref = SUB_PREF.lock().unwrap().clone();
        let sub_default = default_sub(&streams, &pref);
        let sub_idx = streams.iter().map(|a| (a.index, a.language.clone().unwrap_or_default().to_ascii_lowercase())).collect();
        DetailTracks { audio_labels, audio_default, audio_idx, sub_labels, sub_default, sub_idx }
    }

    fn show(&self, ui: &AppWindow) {
        ui.set_audio_options(ModelRc::new(VecModel::from(self.audio_labels.clone())));
        ui.set_audio_index(self.audio_default as i32);
        ui.set_sub_options(ModelRc::new(VecModel::from(self.sub_labels.clone())));
        ui.set_sub_index(self.sub_default as i32);
    }
}

/// Picture fit and version choices per series (or movie), mirrored from the config for the player thread.
static PICTURES: Mutex<BTreeMap<String, Picture>> = Mutex::new(BTreeMap::new());
static VERSIONS: Mutex<BTreeMap<String, String>> = Mutex::new(BTreeMap::new());

/// Where per-series choices are kept: the series for an episode, else the item itself.
fn pref_key(item: &Item) -> String {
    item.series_id.clone().filter(|s| !s.is_empty()).unwrap_or_else(|| item.id.clone())
}

/// What tells each version of an item apart: its name (or file name) without the words every
/// version shares, so "Show S01E01 - Black & White" becomes "Black & White".
fn version_tags(item: &Item) -> Vec<String> {
    let names: Vec<String> = item
        .media_sources
        .iter()
        .map(|m| {
            m.name.clone().filter(|n| !n.trim().is_empty()).or_else(|| {
                let p = m.path.as_deref()?;
                let file = p.rsplit(['/', '\\']).next()?;
                Some(file.rsplit_once('.').map_or(file, |(stem, _)| stem).to_string())
            })
            .unwrap_or_default()
        })
        .collect();
    if names.len() < 2 {
        return names;
    }
    let sep = |c: char| c.is_whitespace() || "-_.()[]{}".contains(c);
    let words: Vec<Vec<&str>> = names.iter().map(|n| n.split(sep).filter(|w| !w.is_empty()).collect()).collect();
    let min = words.iter().map(Vec::len).min().unwrap_or(0);
    let same = |at: &dyn Fn(&[&str]) -> usize| words.iter().all(|w| w[at(w)].eq_ignore_ascii_case(words[0][at(&words[0])]));
    let pre = (0..min).take_while(|&i| same(&|_| i)).count();
    let suf = (0..min - pre).take_while(|&i| same(&|w| w.len() - 1 - i)).count();
    words
        .iter()
        .zip(&names)
        .map(|(w, full)| {
            let t = w[pre..w.len() - suf].join(" ");
            if t.is_empty() { full.clone() } else { t }
        })
        .collect()
}

/// The version list for menus: the tag, then the picture height when the tag doesn't already say it.
fn version_labels(item: &Item) -> Vec<String> {
    version_tags(item)
        .into_iter()
        .zip(&item.media_sources)
        .enumerate()
        .map(|(i, (tag, src))| {
            let tag = if tag.is_empty() { format!("Version {}", i + 1) } else { tag };
            let h = src.media_streams.iter().find(|m| m.kind == "Video").and_then(|v| v.height);
            match h {
                Some(h) if !tag.contains(&h.to_string()) => format!("{tag} · {h}p"),
                _ => tag,
            }
        })
        .collect()
}

/// Which version plays: the one picked for this series (or movie) when this item has it, else the
/// server's default (the first).
fn chosen_index(item: &Item) -> usize {
    let n = item.media_sources.len();
    if n < 2 {
        return 0;
    }
    let Some(saved) = VERSIONS.lock().unwrap().get(&pref_key(item)).cloned() else { return 0 };
    let (pos, tag) = match saved.split_once(':') {
        Some((p, t)) => (p.parse::<usize>().ok(), t.to_string()),
        None => (None, saved),
    };
    version_tags(item).iter().position(|t| t.eq_ignore_ascii_case(&tag)).or(pos.filter(|p| *p < n)).unwrap_or(0)
}

fn chosen_source(item: &Item) -> Option<&emby_api::MediaSource> {
    item.media_sources.get(chosen_index(item))
}

/// The value kept in `Config::versions` for picking version `idx` of `item` (None = the default).
fn version_pref(item: &Item, idx: usize) -> Option<String> {
    (idx > 0).then(|| format!("{idx}:{}", version_tags(item).get(idx).cloned().unwrap_or_default()))
}

fn audio_streams(item: &Item) -> Vec<&MediaStream> {
    chosen_source(item).map(|s| s.media_streams.iter().filter(|m| m.kind == "Audio").collect()).unwrap_or_default()
}

fn is_english(s: &MediaStream) -> bool {
    s.language.as_deref().is_some_and(|l| matches!(l.to_ascii_lowercase().as_str(), "eng" | "en" | "english"))
}

/// Position of the English track (else the file's default, else the first).
fn default_audio(streams: &[&MediaStream]) -> usize {
    streams.iter().position(|s| is_english(s)).or_else(|| streams.iter().position(|s| s.is_default)).unwrap_or(0)
}

static SKIP: Mutex<SkipState> = Mutex::new(SkipState { intro: None, duration: 0.0, kind: 0, credits_dismissed: false, force_next: false, prev_ep: None, next_ep: None, goto: None, eps: Vec::new(), cur: 0, live: false, quit_sent: false, ui: None });

enum PlayResult {
    Done,
    Next(String),
    Restart(f64),
    Failed(String),
}

const MIN_REAL_PLAY_SECS: f64 = 5.0;

/// Stops the monitor sleeping while a video plays. The flag belongs to the calling (player) thread.
#[cfg(windows)]
fn keep_display_on(on: bool) {
    use windows_sys::Win32::System::Power::{SetThreadExecutionState, ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED};
    // SAFETY: plain flag call with no pointers.
    unsafe { SetThreadExecutionState(if on { ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED } else { ES_CONTINUOUS }) };
}

/// Android: the screensaver / sleep used to start in the middle of a film on TV sticks.
#[cfg(not(windows))]
fn keep_display_on(on: bool) {
    platform::keep_screen_on(on);
}

fn ticks(secs: f64) -> i64 {
    (secs * TICKS_PER_SEC as f64) as i64
}

/// The series' episode list, kept for a few minutes so skipping through a series (or autoplay) doesn't fetch it again.
static SERIES_CACHE: Mutex<Option<(String, Instant, Vec<Item>)>> = Mutex::new(None);
/// The next episode's details, fetched while this one plays so it starts sooner.
static NEXT_ITEM: Mutex<Option<(String, Item)>> = Mutex::new(None);

async fn cached_series(c: &Client, uid: &str, series: &str) -> Option<Vec<Item>> {
    if let Some((id, at, eps)) = &*SERIES_CACHE.lock().unwrap() {
        if id == series && at.elapsed() < Duration::from_secs(600) {
            return Some(eps.clone());
        }
    }
    fresh_series(c, uid, series).await
}

/// Fetches the series' episodes anew and keeps them for when one is played.
async fn fresh_series(c: &Client, uid: &str, series: &str) -> Option<Vec<Item>> {
    let eps = c.series_episodes(uid, series).await.ok()?;
    *SERIES_CACHE.lock().unwrap() = Some((series.to_string(), Instant::now(), eps.clone()));
    Some(eps)
}

/// The title whose page was opened last, and when.
static OPEN_ITEM: Mutex<Option<(String, Instant, Item)>> = Mutex::new(None);

/// The details from the title's own page, if that was loaded in the last two minutes. Used once: anything may have
/// changed after playing.
fn opened_item(id: &str) -> Option<Item> {
    OPEN_ITEM.lock().unwrap().take().filter(|(i, at, _)| i == id && at.elapsed() < Duration::from_secs(120)).map(|(_, _, item)| item)
}

fn prefetched_item(id: &str) -> Option<Item> {
    let mut g = NEXT_ITEM.lock().unwrap();
    match g.take() {
        Some((pid, item)) if pid == id => Some(item),
        _ => None,
    }
}

/// The next episode's opening part, fetched while this one ends: (item, version, what has arrived).
static NEXT_MEDIA: Mutex<Option<(String, String, foyer_core::preload::Preload)>> = Mutex::new(None);
/// Bumped whenever an episode opens or closes, so a preload still being set up for an earlier one is dropped.
static PRELOAD_GEN: AtomicU64 = AtomicU64::new(0);

/// Drops any preload and returns it if it is for this item and version.
fn take_preload(item: &str, source: &str) -> Option<foyer_core::preload::Preload> {
    let mut g = NEXT_MEDIA.lock().unwrap();
    PRELOAD_GEN.fetch_add(1, Ordering::SeqCst);
    g.take().filter(|(i, s, _)| i == item && s == source).map(|(_, _, p)| p)
}

/// Fetches the start of the next episode into memory. Only when it will play as the original file: a converted
/// stream is made by the server as it plays.
fn preload_next(rt: &Handle, client: &Client, uid: &str, id: String, quality: Quality, measured: Option<f64>) {
    let gen = PRELOAD_GEN.load(Ordering::SeqCst);
    let (rt2, client, uid) = (rt.clone(), client.clone(), uid.to_string());
    rt.spawn(async move {
        if downloads::offline_path(&id).is_some() {
            return;
        }
        let known = NEXT_ITEM.lock().unwrap().as_ref().filter(|(n, _)| *n == id).map(|(_, i)| i.clone());
        let item = match known {
            Some(i) => i,
            None => match client.item(&uid, &id).await {
                Ok(i) => i,
                Err(_) => return,
            },
        };
        // The list of episodes is only kept for ten minutes: have it ready again, as playing waits for it.
        if let Some(series) = item.series_id.as_deref() {
            cached_series(&client, &uid, series).await;
        }
        let Some(source) = chosen_source(&item) else { return };
        if decide(quality, source.bitrate, measured).0.is_some() || !source.media_streams.iter().any(|m| m.kind == "Video") {
            return;
        }
        let Ok(url) = client.stream_url(&item.id, &source.id, &uuid::Uuid::new_v4().simple().to_string(), None, None, None) else { return };
        let size = foyer_core::preload::head_bytes(source.bitrate, cfg!(target_os = "android"));
        let mut slot = NEXT_MEDIA.lock().unwrap();
        if PRELOAD_GEN.load(Ordering::SeqCst) == gen {
            applog(&format!("preload: fetching up to {} MB of the next episode", size >> 20));
            *slot = Some((id, source.id.clone(), foyer_core::preload::Preload::start(&rt2, url, size)));
        }
    });
}

fn play_one(rt: &Handle, client: &Client, uid: &str, src: &Source, env: &PlayEnv) -> PlayResult {
    // Resolve what to play.
    let session = uuid::Uuid::new_v4().simple().to_string();
    let mut audio_pos: Option<i64> = None;
    // The series' episode list (for "previous" / "play next") is fetched while the rest is worked out, not after.
    let mut episodes_task: Option<tokio::task::JoinHandle<Option<Vec<Item>>>> = None;
    let (item_id, source_id, url, title, start, live_stream, item, method) = match src {
        Source::Item { id, resume, quality, from } => {
            // A downloaded copy plays from disk (no server needed).
            let local = downloads::offline_path(id).and_then(|p| downloads::offline_item(id).map(|i| (p, i)));
            let (local_path, local_item) = match local {
                Some((p, i)) => (Some(p), Some(i)),
                None => (None, None),
            };
            let mut item = match local_item {
                Some(i) => i,
                None => match prefetched_item(id).or_else(|| opened_item(id).filter(|_| from.is_none())).map(Ok).unwrap_or_else(|| rt.block_on(client.item(uid, id))) {
                    Ok(i) => i,
                    Err(e) => return PlayResult::Failed(format!("Couldn't load the item: {e}")),
                },
            };
            let mut server_url: Option<String> = None;
            // A file the server has not analysed yet lists no video track. Ask it to analyse the file first.
            let unprobed = |i: &Item| chosen_source(i).is_some_and(|s| !s.media_streams.iter().any(|m| m.kind == "Video")) && !i.media_sources.iter().any(|s| s.live_stream_id.is_some());
            if local_path.is_none() && !OFFLINE.load(Ordering::SeqCst) && unprobed(&item) {
                let probed = rt.block_on(client.probe_sources(uid, &item.id));
                if probed.iter().any(|s| s.media_streams.iter().any(|m| m.kind == "Video")) {
                    item.media_sources = probed;
                } else {
                    // Still nothing known about the picture: use the URL the server itself offers for this file.
                    server_url = probed.iter().find_map(|s| client.server_stream_url(s));
                    dlog(&format!("play: server offered {} for an unanalysed file", if server_url.is_some() { "a stream URL" } else { "no stream URL" }));
                }
            }
            if let (true, false, Some(series)) = (item.kind == "Episode" && !shuffle::on(), OFFLINE.load(Ordering::SeqCst), item.series_id.clone()) {
                let (c, u) = (client.clone(), uid.to_string());
                episodes_task = Some(rt.spawn(async move { cached_series(&c, &u, &series).await }));
            }
            // Started now, used below: the saved position comes back while the speed test runs.
            let saved_task = (*resume && from.is_none() && !OFFLINE.load(Ordering::SeqCst) && local_path.is_none()).then(|| {
                let (c, u, i) = (client.clone(), uid.to_string(), item.clone());
                rt.spawn(async move { c.saved_position(&u, &i).await })
            });
            let source = chosen_source(&item).map(|s| s.id.clone()).unwrap_or_else(|| item.id.clone());
            // Auto = direct play unless a speed test shows the file won't fit through the link.
            let src_bps = item.media_sources.iter().find(|m| m.id == source).or(item.media_sources.first()).and_then(|m| m.bitrate);
            // A bitrate the server does not know only matters once a video has kept stopping.
            let src_bps = src_bps.filter(|b| *b > 0).or(link_limit().map(|_| foyer_core::buffering::UNKNOWN_BPS));
            let measured = if *quality == Quality::Auto && src_bps.is_some() && local_path.is_none() { env.link(rt, client) } else { None };
            let (mut preset, mut resolved) = if local_path.is_some() { decide(Quality::Direct, src_bps, None) } else { decide(*quality, src_bps, measured) };
            // Still no usable video track after asking the server (or the picture is read as raw video, which a
            // wrongly tagged file gives: black picture, working sound): let the server transcode it.
            let bad_video = chosen_source(&item).is_some_and(|s| {
                let mut v = s.media_streams.iter().filter(|m| m.kind == "Video").peekable();
                v.peek().is_none() || v.any(|m| m.codec.as_deref().is_some_and(|c| c.eq_ignore_ascii_case("rawvideo")))
            });
            if local_path.is_none() && preset.is_none() && bad_video && !item.media_sources.iter().any(|s| s.live_stream_id.is_some()) {
                preset = Some(0);
                resolved = PRESETS[0].short.into();
            }
            // The dropdown's pick for this item, else English, else whatever the file defaults to.
            let streams = audio_streams(&item);
            let pos = match &*AUDIO_PICK.lock().unwrap() {
                Some((pid, idx)) if *pid == item.id => streams.iter().position(|s| s.index == *idx),
                _ => None,
            }
            .unwrap_or_else(|| default_audio(&streams));
            let audio_index = streams.get(pos).map(|s| s.index);
            audio_pos = (!streams.is_empty()).then_some(pos as i64 + 1);
            let url = match &local_path {
                Some(p) => p.to_string_lossy().into_owned(),
                None if preset.is_some() && server_url.is_some() => server_url.clone().unwrap_or_default(),
                None => match client.stream_url(&item.id, &source, &session, preset.map(|i| (PRESETS[i].bps, PRESETS[i].height)), audio_index, None) {
                    Ok(u) => u,
                    Err(e) => return PlayResult::Failed(e.to_string()),
                },
            };
            if preset.is_some() {
                audio_pos = None;
            }
            let audio_order: Vec<i32> = if preset.is_some() { Vec::new() } else { streams.iter().map(|s| s.index).collect() };
            env.push_quality(*quality, &resolved);
            let start = match from {
                Some(p) => *p,
                None if *resume && OFFLINE.load(Ordering::SeqCst) => item.resume_ticks() as f64 / TICKS_PER_SEC as f64,
                None if *resume => match saved_task {
                    Some(t) => rt.block_on(t).unwrap_or(0) as f64 / TICKS_PER_SEC as f64,
                    None => rt.block_on(client.saved_position(uid, &item)) as f64 / TICKS_PER_SEC as f64,
                },
                None => 0.0,
            };
            applog(&format!(
                "play {} resume={resume} start={start:.1}s quality={quality:?} source={:?} bps measured={:?} -> {}",
                item.id,
                src_bps,
                measured.map(|m| m as i64),
                preset.map_or("direct".to_string(), |i| PRESETS[i].long.to_string())
            ));
            let method: &'static str = if preset.is_some() { "Transcode" } else { "DirectPlay" };
            let title = match item.kind.as_str() {
                "Episode" => format!("{} {} {}", item.series_name.clone().unwrap_or_default(), episode_tag(&item), item.name),
                _ => item.name.clone(),
            };
            env.now.lock().unwrap().audio_order = audio_order;
            (item.id.clone(), source, url, title, start, None, Some(item), method)
        }
        Source::Live { channel_id } => match rt.block_on(client.open_live(uid, channel_id)) {
            Ok(ls) => (channel_id.clone(), ls.source_id.clone(), ls.url.clone(), String::new(), 0.0, ls.live_stream_id.clone(), None, "DirectStream"),
            Err(e) => return PlayResult::Failed(format!("Couldn't open the channel: {e}")),
        },
    };
    let is_live = item.is_none();
    // The episode after this one (for the "Play next" prompt and for autoplay).
    // Whole series, so the last episode of a season links on to the next season.
    let series_name = item.as_ref().and_then(|i| i.series_name.clone()).unwrap_or_default();
    let mut series: Vec<(String, String)> = item
        .as_ref()
        .filter(|i| i.kind == "Episode" && !OFFLINE.load(Ordering::SeqCst))
        .and_then(|_| rt.block_on(episodes_task.take()?).ok().flatten())
        .map(|eps| eps.iter().map(|e| (e.id.clone(), episode_title(e, &series_name))).collect())
        .unwrap_or_default();
    if let Some(order) = item.as_ref().and_then(|i| shuffle::order_at(&i.id, &title)) {
        series = order;
    }
    let here = item.as_ref().and_then(|i| series.iter().position(|e| e.0 == i.id));
    if here.is_none() {
        series.clear();
    }
    let (prev_ep, next_ep): (Option<String>, Option<String>) = match here {
        Some(p) => (p.checked_sub(1).map(|q| series[q].0.clone()), series.get(p + 1).map(|n| n.0.clone())),
        None => (None, None),
    };
    {
        let p = prev_ep.is_some();
        let _ = env.ui.upgrade_in_event_loop(move |ui| ui.set_player_has_prev(p));
    }
    {
        // Scene markers: the server's chapters (not the intro / credits markers) as ticks on the seek bar.
        let ticks: Vec<f32> = item.as_ref().map(|i| i.chapters.iter().filter(|c| c.marker_type.as_deref().is_none_or(|m| m.eq_ignore_ascii_case("chapter")) && c.start_position_ticks > 0).map(|c| (c.start_position_ticks as f64 / 10_000_000.0) as f32).collect()).unwrap_or_default();
        let weak = env.ui.clone();
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(ui) = weak.upgrade() {
                ui.set_player_chapters(ModelRc::new(VecModel::from(ticks)));
            }
        });
    }
    let credits_marker = item.as_ref().and_then(|i| i.credits_start());
    {
        let mut k = SKIP.lock().unwrap();
        // A press made while this episode was still loading is kept: the episode asked for opens next.
        let pending = k.goto.take().filter(|g| *g != item_id);
        let cur = pending.as_ref().and_then(|g| series.iter().position(|e| e.0 == *g)).or(here).unwrap_or(0);
        let (p, n) = match (&pending, here) {
            (Some(_), _) => (cur.checked_sub(1).map(|q| series[q].0.clone()), series.get(cur + 1).map(|x| x.0.clone())),
            _ => (prev_ep.clone(), next_ep.clone()),
        };
        *k = SkipState {
            intro: item.as_ref().and_then(|i| i.intro()),
            duration: 0.0,
            kind: 0,
            credits_dismissed: false,
            force_next: k.force_next,
            prev_ep: p,
            next_ep: n,
            goto: pending,
            eps: series,
            cur,
            live: false,
            quit_sent: false,
            ui: Some(env.ui.clone()),
        };
    }
    queue::now_playing(&env.ui, (!is_live).then(|| item_id.clone()));
    let mut intro_auto_done = false;
    let mut ext_subs: Vec<player::ExtSub> = Vec::new();
    let mut decoupled = false;
    {
        let mut now = env.now.lock().unwrap();
        let audio_order = std::mem::take(&mut now.audio_order);
        *now = NowPlaying { audio_order, ..NowPlaying::default() };
        if let Some(item) = &item {
            now.item = item.id.clone();
            now.source = source_id.clone();
            now.key = pref_key(item);
            now.picture = PICTURES.lock().unwrap().get(&now.key).copied().unwrap_or_default();
            now.versions = version_labels(item);
            now.version = item.media_sources.iter().position(|m| m.id == source_id).unwrap_or(0);
            now.version_prefs = (0..item.media_sources.len()).map(|i| version_pref(item, i)).collect();
            let src = item.media_sources.iter().find(|m| m.id == source_id).or(item.media_sources.first());
            if let Some(src) = src {
                // Embedded text subtitles are fetched from the server too, so mpv never demuxes them out of the stream.
                let subs = sub_streams(item);
                let chosen: Option<i32> = match &*SUB_PICK.lock().unwrap() {
                    Some((pid, pick)) if *pid == item.id => *pick,
                    _ => default_sub(&subs, &SUB_PREF.lock().unwrap()).checked_sub(1).and_then(|p| subs.get(p)).map(|s| s.index),
                };
                for st in src.media_streams.iter().filter(|m| m.kind == "Subtitle" && (m.is_external || m.is_text_subtitle_stream) && !OFFLINE.load(Ordering::SeqCst)) {
                    if let Some(url) = client.subtitle_url(&item.id, &src.id, st) {
                        decoupled |= !st.is_external;
                        ext_subs.push(player::ExtSub {
                            select: chosen == Some(st.index),
                            url,
                            title: st.display_title.clone().or(st.title.clone()).unwrap_or_else(|| "External".into()),
                            lang: st.language.clone().unwrap_or_default(),
                        });
                        now.added.insert(st.index);
                        now.sub_order.push(st.index);
                    }
                }
            }
        }
    }
    let picture = env.now.lock().unwrap().picture;
    {
        let (weak, now) = (env.ui.clone(), env.now.clone());
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(ui) = weak.upgrade() {
                let now = now.lock().unwrap();
                show_picture(&ui, now.picture);
                refresh_version_rows(&ui, &now);
            }
        });
    }
    match &item {
        Some(item) => {
            let downloaded = downloads::offline_path(&item.id).is_some();
            let original = if method == "Transcode" { client.stream_url(&item.id, &source_id, &session, None, None, None).ok() } else { Some(url.clone()) };
            if let Some(original) = original {
                thumbs::start(rt.clone(), env.ui.clone(), thumbs::Source { client: client.clone(), uid: uid.to_string(), item: item.clone(), source_id: source_id.clone(), url: original, downloaded });
            }
        }
        None => thumbs::stop(),
    }
    // The start of this episode may already be here (fetched while the last one ended): play it through a local address
    // that answers from memory first. A system-wide web proxy would be asked for that address too, so not then.
    let ready = take_preload(&item_id, &source_id);
    let proxied = ["http_proxy", "HTTP_PROXY", "all_proxy", "ALL_PROXY"].iter().any(|v| std::env::var_os(v).is_some_and(|s| !s.is_empty()));
    let served = ready.filter(|_| method == "DirectPlay" && url.starts_with("http") && !proxied).and_then(|p| {
        let bytes = p.loaded();
        let s = rt.block_on(p.serve(url.clone()));
        applog(&format!("preload: {} KB ready, {}", bytes >> 10, if s.is_some() { "used" } else { "not used" }));
        s
    });
    let mpv_url = served.as_ref().map_or(url.as_str(), |s| s.url.as_str());
    let src_bps = item.as_ref().and_then(|i| i.media_sources.iter().find(|m| m.id == source_id).or(i.media_sources.first())).and_then(|m| m.bitrate);
    let (rtx, rh) = spawn_reporter(rt, client.clone(), item_id.clone(), source_id, session, method);

    // Show the title in the control strip.
    if !title.is_empty() {
        let (weak, t) = (env.ui.clone(), title.clone());
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(ui) = weak.upgrade() {
                ui.set_player_title(t.into());
            }
        });
    }

    let mut started = false; // "now playing" has been reported
    let mut real = false; // >= 5 s of genuine playback: only then may the saved position move
    let mut last_pos = start;
    let mut last_paused = false;
    let mut duration = 0.0;
    let mut last_tick = Instant::now();
    let mut last_report = Instant::now();
    {
        // Only now does a press need to stop mpv. One made while this episode loaded stops it right away.
        let mut k = SKIP.lock().unwrap();
        k.live = true;
        if let (Some(n), false) = (next_ep.clone(), is_live || OFFLINE.load(Ordering::SeqCst)) {
            let (c, u) = (client.clone(), uid.to_string());
            rt.spawn(async move {
                if let Ok(item) = c.item(&u, &n).await {
                    *NEXT_ITEM.lock().unwrap() = Some((n, item));
                }
            });
        }
        if k.goto.is_some() {
            k.quit_sent = true;
            let _ = env.tx.send(player::Control::Quit);
        }
    }
    let play_quality = match src {
        Source::Item { quality, .. } => *quality,
        _ => Quality::Direct,
    };
    // The title whose opening has been fetched, and the one the "Play next" prompt names (the queue can change).
    let mut preloaded: Option<String> = None;
    let mut prompted: Option<String> = None;
    let mut handed_over = false;
    // Only the original from the server can be swapped for something lighter, whether it was asked for or Auto chose it.
    let on_auto = play_quality == Quality::Auto;
    let mut watch = ((on_auto || play_quality == Quality::Direct) && method == "DirectPlay" && !is_live && url.starts_with("http") && foyer_core::buffering::can_go_lower(src_bps))
        .then(foyer_core::buffering::Watch::default);
    let opened = Instant::now();
    let outcome = player::play(
        mpv_url,
        &player::Options { title, start_secs: start, external_subs: ext_subs, decoupled, audio_pos, hw_decode: env.hw_decode, hw_mode: env.hw_mode as u8, audio_level: env.audio_level, keep_open: !env.autoplay && next_ep.is_some(), picture: (picture.mode, picture.zoom), debug_log: DEBUG.load(Ordering::Relaxed).then(|| logs_dir().join("mpv.log").to_string_lossy().into_owned()), extra: prefs::player_options(is_live) },
        &env.controls,
        &env.surface,
        &mut |t| {
            let dt = last_tick.elapsed().as_secs_f64();
            last_tick = Instant::now();
            let expected = last_pos + if last_paused { 0.0 } else { dt };
            let jumped = started && (t.position - expected).abs() > 3.0;
            let pause_changed = started && t.paused != last_paused;
            last_pos = t.position;
            last_paused = t.paused;
            duration = t.duration;
            if !is_live && t.position - start >= MIN_REAL_PLAY_SECS {
                real = true;
            }
            if let Some(d) = &t.diag {
                applog(&format!("mpv {d}"));
            }
            VIDEO_FPS.store(if t.fps > 0.0 { t.fps.to_bits() } else { 0 }, Ordering::Relaxed);
            if let Some(tracks) = &t.tracks {
                env.now.lock().unwrap().sub_ids = tracks.iter().filter(|k| k.kind == "sub").map(|k| k.id).collect();
            }
            env.push_state(&t);
            keep_display_on(!t.paused && !t.eof);
            // Offered once each time something is played.
            if watch.as_mut().is_some_and(|w| w.look(opened.elapsed().as_secs_f64(), t.loading && !t.paused && !t.eof, jumped || pause_changed)) {
                watch = None;
                applog(&format!("play: keeps stopping to load ({src_bps:?} bps)"));
                *STOPPING.lock().unwrap() = Some(src_bps.unwrap_or(0));
                let _ = env.ui.upgrade_in_event_loop(move |ui| {
                    ui.set_auto_offer_lower(on_auto);
                    ui.set_auto_offer(true);
                });
            }
            if !is_live {
                let mut k = SKIP.lock().unwrap();
                k.duration = t.duration;
                let pos = t.position;
                let in_intro = k.intro.filter(|(a, b)| pos >= a - 0.5 && pos < b - 1.0);
                if let (Some((_, end)), true) = (in_intro, env.auto_skip_intro && !intro_auto_done) {
                    intro_auto_done = true;
                    let _ = env.tx.send(player::Control::SeekTo(end));
                }
                let lead = prefs::next_lead();
                let credits_at = credits_marker.unwrap_or(if t.duration > 300.0 && lead > 0.0 { t.duration - lead } else { f64::MAX });
                let queued = queue::peek();
                let upcoming = queued.as_ref().map(|q| q.id.clone()).or_else(|| next_ep.clone());
                // With autoplay off the last picture stays up waiting for a press, but a queued title was asked for.
                if t.eof && queued.is_some() && !handed_over {
                    handed_over = true;
                    let _ = env.tx.send(player::Control::Finish);
                }
                let kind = if in_intro.is_some() && !(env.auto_skip_intro && intro_auto_done) {
                    1
                } else if upcoming.is_some() && (t.eof || (!k.credits_dismissed && t.duration > 0.0 && pos >= credits_at)) {
                    2
                } else {
                    0
                };
                // Have the opening of what comes next here by the time the prompt shows.
                if let (Some(n), false) = (&upcoming, preloaded == upcoming || OFFLINE.load(Ordering::SeqCst)) {
                    if t.duration > 0.0 && (t.eof || pos >= foyer_core::preload::start_at(t.duration, prefs::preload_lead(), credits_marker, credits_at)) {
                        // Something else was queued since: let go of what was fetched for the title before it.
                        if preloaded.replace(n.clone()).is_some() {
                            drop(take_preload("", ""));
                        }
                        let measured = env.bandwidth.lock().unwrap().map(|(_, v)| v).into_iter().chain(link_limit()).reduce(f64::min);
                        preload_next(rt, client, uid, n.clone(), play_quality, measured);
                    }
                }
                if !k.quit_sent && (kind != k.kind || (kind == 2 && prompted != upcoming)) {
                    k.kind = kind;
                    prompted = upcoming;
                    let next_title = if let (2, Some(q)) = (kind, queued) { q.title } else if kind == 2 { k.eps.get(k.cur + 1).map(|e| e.1.clone()).unwrap_or_default() } else { String::new() };
                    let weak = env.ui.clone();
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(ui) = weak.upgrade() {
                            ui.set_next_title(next_title.into());
                            ui.set_skip_kind(kind);
                        }
                    });
                }
            }
            // Position reported to the server: the real one only after genuine playback.
            let reported = if real || is_live { t.position } else { start };
            if !started {
                // Report immediately so the server shows "now playing" with its remote-control
                // buttons right away. Start doesn't move the resume position.
                started = true;
                last_report = Instant::now();
                let _ = rtx.send(Rep::Start(ticks(reported)));
            } else if jumped || pause_changed || last_report.elapsed() >= Duration::from_secs(10) {
                last_report = Instant::now();
                let _ = rtx.send(Rep::Progress(ticks(reported), t.paused));
            }
        },
    );

    {
        // mpv is gone: no press needs to stop it any more, and a Quit sent just as it ended must not be left
        // waiting to stop the next episode (pressing Next at the very end of one dropped the app to the home page).
        let mut k = SKIP.lock().unwrap();
        k.live = false;
        while env.controls.try_recv().is_ok() {}
    }
    drop(served);
    thumbs::stop();
    applog("play: mpv finished");
    // Keep the screen awake across the handover to the next episode (the next player turns it off at the end).
    keep_display_on(matches!(outcome, player::Outcome::Finished) && (next_ep.is_some() || !queue::is_empty()));
    let stop_pos = if real || is_live { last_pos } else { start };
    let mut next = None;
    match &outcome {
        player::Outcome::Finished => {
            let end = if duration > 0.0 && !is_live { duration } else { last_pos };
            if !started {
                let _ = rtx.send(Rep::Start(0));
            }
            let _ = rtx.send(Rep::Stop(ticks(end)));
            // A Next / Previous pressed as it ended wins. Then anything queued, which plays even with autoplay off
            // (it was asked for), and then the next episode.
            let pressed = SKIP.lock().unwrap().goto.take();
            next = pressed.or_else(|| {
                let q = queue::pop()?;
                SKIP.lock().unwrap().force_next = true;
                Some(q.id)
            });
            next = next.or_else(|| next_ep.clone());
        }
        // A failed start (nothing played) writes nothing, so Continue Watching is untouched.
        player::Outcome::Stopped | player::Outcome::Failed(_) => {
            if started {
                let _ = rtx.send(Rep::Stop(ticks(stop_pos)));
            }
        }
    }
    drop(rtx);
    // Not waited for here: with a distant server that held up the next episode by up to two seconds.
    *LAST_REPORTS.lock().unwrap() = Some(rh);
    if let Some(ls) = live_stream {
        rt.block_on(client.close_live(&ls));
    }

    {
        let mut k = SKIP.lock().unwrap();
        k.kind = 0;
    }
    let weak = env.ui.clone();
    let _ = slint::invoke_from_event_loop(move || {
        if let Some(ui) = weak.upgrade() {
            ui.set_skip_kind(0);
            ui.set_auto_offer(false);
        }
    });
    let restart_pos = env.restart.lock().unwrap().take();
    match outcome {
        player::Outcome::Finished => match next {
            Some(n) => PlayResult::Next(n),
            None => PlayResult::Done,
        },
        player::Outcome::Stopped => match (SKIP.lock().unwrap().goto.take(), restart_pos) {
            (Some(id), _) => PlayResult::Next(id),
            (None, Some(p)) => PlayResult::Restart(p),
            (None, None) => PlayResult::Done,
        },
        player::Outcome::Failed(m) => PlayResult::Failed(m),
    }
}

/// The signed-in server as saved in the settings.
fn saved_client(cfg: &Config) -> Client {
    Client::new(&cfg.server, cfg.device_id.clone()).with_kind(cfg.kind).with_token(cfg.token.clone())
}

/// How often Android should check while Foyer is closed, in minutes (0: not at all).
fn background_minutes(cfg: &Config) -> u64 {
    let on = cfg.notify_enabled && cfg.background_notify && cfg.notify_windows && !cfg.token.is_empty();
    if on {
        seerr::NOTIFY_INTERVALS[cfg.notify_interval.min(seerr::NOTIFY_INTERVALS.len() - 1)].max(15)
    } else {
        0
    }
}

// ---------------------------------------------------------------- game controllers, CEC remotes, refresh rate

/// The player's controls stay up while one of its menus is open. A menu closed without choosing anything (Back on a
/// remote, a tap beside it) tells nobody, so look: true when one has just gone and the controls may hide again.
fn release_menu_hold(ui: &AppWindow) -> bool {
    let gone = ui.get_menu_hold() && !tvnav::menu_open(ui.window());
    if gone {
        ui.set_menu_hold(false);
    }
    gone
}

/// A press from a game controller or a CEC remote, delivered as the key it stands for.
fn remote_action(ui: &AppWindow, action: Action) {
    use slint::platform::{Key, WindowEvent};
    ui.global::<DpadNav>().set_pad(true);
    let playing = ui.get_full_player();
    let command = match action {
        Action::Rewind => Some("back10"),
        Action::Forward => Some("fwd30"),
        Action::Subtitles => Some("subs"),
        Action::Audio => Some("audio"),
        Action::PlayPause => Some("pause"),
        _ => None,
    };
    if let Some(command) = command {
        if playing {
            ui.invoke_player_key(command.into());
        }
        return;
    }
    let w = ui.window();
    // Nothing focused yet: the first press only shows where the focus is.
    if !playing && action != Action::Back && !tvnav::has_focus(w) {
        restore_cancel();
        tvnav::focus_start(w, false);
        return;
    }
    let key = match action {
        Action::Up => Key::UpArrow,
        Action::Down => Key::DownArrow,
        Action::Left => Key::LeftArrow,
        Action::Right => Key::RightArrow,
        Action::Select => Key::Return,
        _ => Key::Back,
    };
    let text: SharedString = key.into();
    w.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
    w.dispatch_event(WindowEvent::KeyReleased { text });
}

/// A handler for the platform's controller and CEC threads.
fn remote_handler(weak: Weak<AppWindow>) -> impl Fn(Action) + Send + 'static {
    move |action| {
        let weak = weak.clone();
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(ui) = weak.upgrade() {
                remote_action(&ui, action);
            }
        });
    }
}

/// Frames per second of what is playing, as f64 bits (0 when nothing is).
static VIDEO_FPS: AtomicU64 = AtomicU64::new(0);

thread_local! {
    /// Running while a page is being put back as it was left (see `restore_later`).
    static RESTORE: std::cell::RefCell<Option<slint::Timer>> = const { std::cell::RefCell::new(None) };
    /// Running while "Load more" fetches the entries the focus should move on to.
    static FOLLOW: std::cell::RefCell<Option<slint::Timer>> = const { std::cell::RefCell::new(None) };
}

fn restore_cancel() {
    // Taken out first: dropping a timer from inside its own callback must not happen while the cell is borrowed.
    let old = RESTORE.with(|r| r.borrow_mut().take());
    drop(old);
}

fn follow_cancel() {
    let old = FOLLOW.with(|r| r.borrow_mut().take());
    drop(old);
}

/// Something other than a pointer moves the focus: a TV remote or a game controller.
fn dpad_in_use(ui: &AppWindow) -> bool {
    ui.global::<Device>().get_tv() || ui.global::<DpadNav>().get_pad()
}

/// "Load more" was pressed with the focus on it: once the new entries are there, move to the first of them. The button
/// itself is pushed far down the page, or goes away.
fn follow_more(ui: &AppWindow) {
    let Some(more) = tvnav::more_start(ui.window()) else { return };
    let weak = ui.as_weak();
    let started = Instant::now();
    let timer = slint::Timer::default();
    timer.start(slint::TimerMode::Repeated, Duration::from_millis(50), move || {
        let Some(ui) = weak.upgrade() else { return };
        if tvnav::more_step(ui.window(), &more) || started.elapsed() > Duration::from_secs(30) {
            follow_cancel();
        }
    });
    FOLLOW.with(|f| *f.borrow_mut() = Some(timer));
}

impl Ctx {
    /// Matches the screen's refresh rate to the video while it plays full screen, and puts it back after.
    /// Called about once a second on the UI thread; it only acts when what is wanted changes.
    fn refresh_tick(&self, ui: &AppWindow, applied: &std::cell::Cell<u64>) {
        let on = self.st.lock().unwrap().cfg.match_refresh;
        // On a desktop a windowed video shares the screen with everything else, so only full screen counts.
        let full = ui.get_full_player() && !ui.get_pip() && (!cfg!(windows) || ui.window().is_fullscreen());
        let want = if on && full { VIDEO_FPS.load(Ordering::Relaxed) } else { 0 };
        if applied.replace(want) == want {
            return;
        }
        let w = ui.window();
        platform::set_display_mode(w, None);
        if want == 0 {
            return;
        }
        let fps = f64::from_bits(want);
        if let Some((now, modes)) = platform::display_modes(w) {
            let rates: Vec<f64> = modes.iter().map(|m| m.1).collect();
            if let Some(i) = foyer_core::refresh::best_refresh(fps, now, &rates) {
                applog(&format!("refresh rate: {now} Hz -> {} Hz for {fps:.3} fps", modes[i].1));
                platform::set_display_mode(w, Some(modes[i].0));
            }
        }
    }
}

/// The running app, so Android's background job uses it rather than a second copy of the settings.
#[cfg(target_os = "android")]
static LIVE: Mutex<Option<Ctx>> = Mutex::new(None);

/// One round of notification checks for Android's scheduled job, with or without the app running.
#[cfg(target_os = "android")]
pub(crate) fn background_check() {
    name_device();
    let live = LIVE.lock().unwrap().clone();
    if let Some(ctx) = live {
        ctx.rt.block_on(ctx.check_now());
        return;
    }
    foyer_core::set_data_base(platform::data_base());
    foyer_core::set_log(applog);
    let cfg = load_config();
    if background_minutes(&cfg) == 0 {
        return;
    }
    DEBUG.store(cfg.debug_logging, Ordering::Relaxed);
    let Ok(rt) = tokio::runtime::Runtime::new() else { return };
    let ctx = Ctx::new(Weak::default(), rt.handle().clone(), player::Surface::new(|| {}), cfg.clone(), true);
    rt.block_on(async {
        let client = saved_client(&cfg);
        let Ok(mut user) = client.validate(&cfg.user_id).await else { return };
        if cfg.kind == emby_api::Kind::Plex {
            user.name = cfg.user_name.clone();
        }
        {
            let mut s = ctx.st.lock().unwrap();
            s.client = Some(client);
            s.user = Some(user);
        }
        ctx.sr_restore_now().await;
        ctx.check_now().await;
    });
}

// ---------------------------------------------------------------- main

thread_local! {
    /// TV: a page was opened from the bar; until then, wait for it and move the focus into it.
    static ENTER: std::cell::Cell<Option<Instant>> = const { std::cell::Cell::new(None) };
    /// For `keep_focus`: the place, how far it was scrolled at the last look, and when it scrolled without a focus.
    static SCROLLED: std::cell::RefCell<Option<(String, f32, Option<Instant>)>> = const { std::cell::RefCell::new(None) };
    /// The page the focus was last in, and where on the screen.
    static LAST_AT: std::cell::RefCell<Option<(String, (f32, f32))>> = const { std::cell::RefCell::new(None) };
}

fn enter_page() {
    ENTER.with(|e| e.set(Some(Instant::now() + Duration::from_secs(15))));
}

/// Tells the focus code which layout is on screen. Dialogs and the player have no bar.
fn nav_layout(ui: &AppWindow) {
    let bar = ui.get_tv_bar() && !ui.get_any_modal();
    tvnav::set_layout(ui.global::<Device>().get_tv(), bar.then(|| ui.get_tv_tab().max(0) as usize), if ui.get_any_modal() { 0.0 } else { ui.get_tv_now_room() });
}

/// After the focus may have moved: whether it is in the navigation, and which settings row it is on.
fn nav_note(ui: &AppWindow) {
    let nav = ui.global::<DpadNav>();
    nav.set_in_nav(tvnav::focus_in_nav(ui.window()));
    let (x, y) = if ui.global::<Device>().get_tv() { tvnav::mark(ui.window()) } else { None }.map_or((-1.0, -100_000.0), |(x, y)| (x, y - nav.get_content_top()));
    if let Some(at) = tvnav::anchor(ui.window()).filter(|_| !nav.get_in_nav() && !ui.get_any_modal()) {
        LAST_AT.with(|l| *l.borrow_mut() = Some((place(ui), at)));
    }
    nav.set_mark_x(x);
    nav.set_mark_y(y);
}

/// What is open, for `LAST_AT`: a place on one title's page means nothing on another's.
fn place(ui: &AppWindow) -> String {
    format!("{}|{}|{}|{}", ui.get_page(), ui.get_detail().id, ui.get_current_lib(), ui.get_grid_title())
}

/// The focused control has gone, because the list it was in was made anew or its entry was removed. Carry on beside
/// where it was; on another page, at the start.
fn refocus(ui: &AppWindow) {
    let at = LAST_AT.with(|l| l.borrow().clone()).filter(|(p, _)| *p == place(ui) && !ui.get_any_modal());
    if !at.is_some_and(|(_, at)| tvnav::focus_at(ui.window(), at, true)) {
        tvnav::focus_start(ui.window(), false);
    }
}

/// To the TV layout's bar, which shows at the top of a page only.
fn to_bar(ui: &AppWindow) {
    let scroll = ui.global::<PageScroll>();
    scroll.set_y(0.0);
    scroll.set_at_top(true);
    tvnav::focus_start(ui.window(), true);
}

/// TV: there is no pointer, so focus must always be somewhere or the remote does nothing. Slint drops the focus when the
/// focused control goes away (the sign-in form after signing in, a page that was left): put it back where the remote was,
/// in the navigation or the page. Run every 250 ms.
fn keep_focus(ui: &AppWindow, was_in_nav: &std::cell::Cell<bool>) {
    // While a page is being put back, or more entries load, the focus is about to be set.
    if !ui.global::<Device>().get_tv() || ui.get_full_player() || RESTORE.with(|r| r.borrow().is_some()) || FOLLOW.with(|f| f.borrow().is_some()) {
        return;
    }
    nav_layout(ui);
    let w = ui.window();
    if let Some(until) = ENTER.with(|e| e.get()) {
        let ready = !ui.get_busy() && !ui.get_any_modal();
        if (ready && tvnav::focus_page(w, false)) || Instant::now() > until {
            ENTER.with(|e| e.set(None));
        }
    }
    let scroll = ui.global::<PageScroll>();
    let y = scroll.get_y();
    let here = place(ui);
    // When the page last scrolled without a focus: only a wheel, a touchpad or a finger does that.
    let scrolled = SCROLLED.with(|s| {
        let mut s = s.borrow_mut();
        let when = match &*s {
            _ if tvnav::has_focus(w) => None,
            Some((p, at, _)) if *p == here && (at - y).abs() > 1.0 => Some(Instant::now()),
            Some((p, _, when)) if *p == here => *when,
            _ => None,
        };
        *s = Some((here, y, when));
        when
    });
    let in_page = !ui.get_any_modal() && !tvnav::menu_open(w);
    if tvnav::has_focus(w) {
        was_in_nav.set(tvnav::focus_in_nav(w));
    } else if in_page && scrolled.is_some_and(|t| t.elapsed() < Duration::from_millis(400)) {
        // Still scrolling. A focus now would only jump along and get in the way.
    } else if in_page && (y < -1.0 || scrolled.is_some()) {
        // Scrolled there with a mouse: carry on from what is on screen, at the top of the page too. Going back to where
        // the focus was would pull the page away from under the person.
        let at = LAST_AT.with(|l| l.borrow().clone()).filter(|(p, _)| *p == place(ui)).map_or((0.0, 0.0), |(_, at)| at);
        let found = tvnav::focus_in_view(w, at, y);
        scroll.set_y(y);
        if !found && y >= -1.0 {
            tvnav::focus_start(w, false);
        }
    } else if was_in_nav.get() {
        tvnav::focus_start(w, true);
    } else {
        refocus(ui);
    }
    nav_note(ui);
}

/// TV remote: arrows move focus to the nearest control that way (tvnav.rs); 4 = to the navigation
/// rail; 5 = into a dialog that just opened. Run after the current key event has finished, not from inside its handler.
pub fn wire_dpad(ui: &AppWindow) {
    let step = |weak: Weak<AppWindow>, dir: i32| {
        // A dialog that just opened is only built on the next frame; give it a moment.
        slint::Timer::single_shot(Duration::from_millis(if dir == 5 { 120 } else { 0 }), move || {
            let Some(ui) = weak.upgrade() else { return };
            let w = ui.window();
            nav_layout(&ui);
            if dir < 5 {
                ENTER.with(|e| e.set(None));
            }
            if dir < 4 && !tvnav::has_focus(w) {
                refocus(&ui);
            }
            if dir == 4 {
                to_bar(&ui);
            } else if dir == 5 {
                tvnav::settle(w);
            } else if !tvnav::step(w, dir) && dir == tvnav::UP {
                if ui.get_tv_bar() && !ui.get_any_modal() && !tvnav::focus_in_nav(w) {
                    to_bar(&ui);
                } else if ui.get_page() == "home" {
                    // Nothing further up: the wordmark is there, which only a pointer can tap.
                    ui.global::<Roulette>().invoke_tapped_by_remote();
                }
            }
            // Going up, the first row brings the top of the page with it: what is above cannot be selected.
            let scroll = ui.global::<PageScroll>();
            if dir == tvnav::UP && scroll.get_y() < 0.0 && !ui.get_full_player() && !ui.get_any_modal() && tvnav::at_first_row(w, scroll.get_y()) {
                scroll.set_y(0.0);
            }
            nav_note(&ui);
        });
    };
    let weak = ui.as_weak();
    ui.on_dpad(move |dir| {
        restore_cancel();
        step(weak.clone(), dir)
    });
    let weak = ui.as_weak();
    ui.global::<DpadNav>().on_step(move |dir| step(weak.clone(), dir));
    let weak = ui.as_weak();
    ui.global::<DpadNav>().on_menu_opened(move |row| {
        // The menu is only built on the next frame.
        let weak = weak.clone();
        slint::Timer::single_shot(Duration::from_millis(30), move || {
            if let Some(ui) = weak.upgrade() {
                tvnav::focus_nth(ui.window(), row.max(0) as usize);
            }
        });
    });
    let weak = ui.as_weak();
    ui.global::<DpadNav>().on_follow_more(move || {
        if let Some(ui) = weak.upgrade() {
            follow_more(&ui);
        }
    });
    ui.global::<DpadNav>().on_enter_page(enter_page);
    let weak = ui.as_weak();
    ui.on_app_background(move || match weak.upgrade() {
        // A computer in TV mode: Back leaves full screen, where the window can be closed or minimised.
        Some(ui) if ui.get_tv_mode() => ui.window().set_fullscreen(false),
        _ => platform::move_to_back(),
    });
}

/// Before anything talks to a server: the name its dashboard shows for this device.
fn name_device() {
    if let Some(name) = platform::device_name() {
        let _ = emby_api::DEVICE_NAME.set(name);
    }
}

/// Starts the app. Shared by the desktop `main` and the Android activity entry point.
pub fn run() -> Result<(), slint::PlatformError> {
    foyer_core::set_data_base(platform::data_base());
    foyer_core::set_secret_sealer(platform::seal_secret, platform::open_secret);
    name_device();
    platform::register_app_identity();
    // Android: new installs follow Material You when the phone has it (Windows keeps its own default).
    // The beta ships its brass accent instead, so the redesign is seen as designed; Settings can still pick "system".
    if cfg!(target_os = "android") && platform::system_accent().is_some() && !update::is_beta() {
        foyer_core::set_default_accent_mode(0);
    }
    foyer_core::set_log(applog);
    // A hang or crash during playback skips the end-of-playback redaction; do it now, before anything new is logged.
    player::redact_log(&logs_dir().join("mpv.log").to_string_lossy());
    std::panic::set_hook(Box::new(|info| {
        let _ = std::fs::create_dir_all(data_dir());
        let report = format!("{} {info}\n{}\n", chrono::Local::now().format("%F %T"), std::backtrace::Backtrace::force_capture());
        let _ = std::fs::write(data_dir().join("crash.log"), &report);
        // Settings > Advanced > Export logs picks this one up.
        let _ = std::fs::create_dir_all(logs_dir());
        let _ = std::fs::write(logs_dir().join("crash.log"), &report);
    }));

    let Some(instance_lock) = notes::single_instance(std::env::args().any(|a| a == "--restarted")) else { return Ok(()) };
    let rt = tokio::runtime::Runtime::new().expect("tokio runtime");
    std::thread::spawn(prune_image_cache);
    let ui = AppWindow::new()?;
    platform::set_app_id();
    {
        let ff = platform::form_factor();
        let device = ui.global::<Device>();
        device.set_touch(ff == platform::FormFactor::Touch);
        device.set_tv(ff == platform::FormFactor::Tv);
        device.set_linux(cfg!(target_os = "linux"));
    }
    // Phones turn to landscape while a video plays (TVs already are, desktops have no use for it).
    if platform::form_factor() == platform::FormFactor::Touch {
        ui.on_playing_changed(platform::set_landscape);
    }
    wire_dpad(&ui);
    notes::serve_instance(instance_lock, ui.as_weak());

    player::set_log(applog);
    // Video: mpv draws into this window's OpenGL surface before Slint draws the UI over it.
    let surface = {
        let weak = Mutex::new(ui.as_weak());
        player::Surface::new(move || {
            let w = weak.lock().unwrap().clone();
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(ui) = w.upgrade() {
                    if ui.get_video_tex() {
                        ui.set_mini_tick(ui.get_mini_tick().wrapping_add(1));
                    }
                    ui.window().request_redraw();
                }
            });
        })
    };
    {
        let (s, weak) = (surface.clone(), ui.as_weak());
        let last_tex = std::cell::Cell::new((0u32, 0i32, 0i32));
        let (t_before, t_after, t_log) = (std::cell::Cell::new(Instant::now()), std::cell::Cell::new(Instant::now()), std::cell::Cell::new(Instant::now()));
        if let Err(e) = ui.window().set_rendering_notifier(move |state, api| match state {
            slint::RenderingState::BeforeRendering => {
                t_before.set(Instant::now());
                if let (slint::GraphicsAPI::NativeOpenGL { get_proc_address }, Some(ui)) = (api, weak.upgrade()) {
                    // Timing is only collected with debug logging on (Settings > Advanced).
                    PERF.on.store(DEBUG.load(Ordering::Relaxed) && (PERF.drag.load(Ordering::Relaxed) || ui.get_video_tex()), Ordering::Relaxed);
                    let size = ui.window().size();
                    // In the in-app mini player the video goes into a texture the UI draws as an image.
                    let mini = match PIP_TEX.load(Ordering::Relaxed) {
                        0 => ui.get_video_tex().then(|| {
                            let sf = ui.window().scale_factor();
                            ((ui.get_mini_w() * sf) as i32, (ui.get_mini_h() * sf) as i32)
                        }),
                        v => Some(((v >> 32) as i32, (v & 0xffff_ffff) as i32)),
                    };
                    let t_mpv = Instant::now();
                    let rendered = s.render(*get_proc_address, size.width as i32, size.height as i32, mini);
                    if PERF.on.load(Ordering::Relaxed) {
                        perf_add(&PERF.mpv_sum, &PERF.mpv_max, t_mpv.elapsed());
                    }
                    if let Some(tex) = rendered {
                        let key = (tex, mini.map_or(0, |m| m.0), mini.map_or(0, |m| m.1));
                        if let (Some(id), true) = (std::num::NonZeroU32::new(tex), last_tex.replace(key) != key) {
                            // SAFETY: the texture belongs to this window's GL context and outlives the image
                            // (it is only freed once the UI stops showing it).
                            let img = unsafe {
                                slint::BorrowedOpenGLTextureBuilder::new_gl_2d_rgba_texture(id, [key.1 as u32, key.2 as u32].into())
                                    .origin(slint::BorrowedOpenGLTextureOrigin::TopLeft)
                                    .build()
                            };
                            ui.set_mini_frame(img);
                        }
                    }
                }
            }
            slint::RenderingState::AfterRendering => {
                s.report_swap();
                FRAME_DRAWN.store(true, Ordering::SeqCst);
                if PERF.on.load(Ordering::Relaxed) {
                    PERF.frames.fetch_add(1, Ordering::Relaxed);
                    perf_add(&PERF.draw_sum, &PERF.draw_max, t_before.get().elapsed());
                    perf_add(&PERF.gap_sum, &PERF.gap_max, t_after.get().elapsed());
                    if t_log.get().elapsed() > Duration::from_secs(1) {
                        t_log.set(Instant::now());
                        perf_report();
                    }
                }
                t_after.set(Instant::now());
            }
            // Setup too: if the old surface was already dead, Slint could not announce its teardown, and the video
            // would go on being drawn with a graphics context that no longer exists.
            slint::RenderingState::RenderingSetup | slint::RenderingState::RenderingTeardown => s.teardown(),
            _ => {}
        }) {
            eprintln!("video unavailable: {e}");
        }
    }
    let cfg = load_config();
    *SUB_PREF.lock().unwrap() = cfg.sub_pref.clone();
    *PICTURES.lock().unwrap() = cfg.pictures.clone();
    *VERSIONS.lock().unwrap() = cfg.versions.clone();
    // Before the window opens, so its first frame already has the chosen size.
    let tv_mode = cfg.tv_mode && platform::form_factor() == platform::FormFactor::Desktop;
    if tv_mode {
        show_tv_mode(&ui, true);
    }
    let ui_scale = fitting_ui_scale(cfg.ui_scale, platform::short_side());
    i_slint_core::api::init_ui_scale(ui_scale);
    ui.global::<Scale>().set_ui(ui_scale);
    let ctx = Ctx::new(ui.as_weak(), rt.handle().clone(), surface, cfg, false);
    // The TV layout: keeps the focus somewhere, and on a computer keeps the interface as large as on a TV.
    let tv_timer = slint::Timer::default();
    // TV mode opens full screen, once there is a window (it can start hidden in the tray).
    let go_full = std::rc::Rc::new(std::cell::Cell::new(tv_mode));
    {
        let (c, go_full, was_in_nav) = (ctx.clone(), go_full.clone(), std::cell::Cell::new(false));
        tv_timer.start(slint::TimerMode::Repeated, Duration::from_millis(250), move || {
            let Some(ui) = c.ui.upgrade() else { return };
            if ui.get_tv_mode() && ui.window().is_visible() {
                if go_full.take() {
                    ui.window().set_fullscreen(true);
                }
                let setting = c.st.lock().unwrap().cfg.ui_scale;
                fit_tv_mode(&ui, setting);
            }
            keep_focus(&ui, &was_in_nav);
        });
    }
    let c = ctx.clone();
    ui.on_nav_fresh(move || {
        let mut s = c.st.lock().unwrap();
        s.nav.clear();
        s.nav_left.clear();
    });
    let c = ctx.clone();
    ui.on_set_tv_mode(move |on| {
        c.update_cfg(|cfg| cfg.tv_mode = on);
        let (c, go_full) = (c.clone(), go_full.clone());
        // Once this event is done with: everything on screen changes.
        slint::Timer::single_shot(Duration::ZERO, move || {
            let Some(ui) = c.ui.upgrade() else { return };
            show_tv_mode(&ui, on);
            go_full.set(on);
            if !on {
                ui.window().set_fullscreen(false);
                let setting = c.st.lock().unwrap().cfg.ui_scale;
                fit_tv_mode(&ui, setting);
            }
        });
    });
    let c = ctx.clone();
    ui.on_set_tv_across(move |i| {
        let i = (i.max(0) as usize).min(foyer_core::TV_ACROSS.len() - 1);
        c.update_cfg(|cfg| cfg.tv_across = i);
        if let Some(ui) = c.ui.upgrade() {
            ui.global::<Scale>().set_across(foyer_core::TV_ACROSS[i]);
        }
    });
    #[cfg(target_os = "android")]
    {
        *LIVE.lock().unwrap() = Some(ctx.clone());
    }

    ui.set_rows(ModelRc::new(VecModel::<Row>::default()));

    {
        let dvr = ui.global::<DvrUi>();
        let c = ctx.clone();
        dvr.on_open(move || c.navigate(Page::Recordings, true));
        let c = ctx.clone();
        dvr.on_record(move |id, series| c.dvr_record(id.to_string(), series));
        let c = ctx.clone();
        dvr.on_cancel(move |id, series| c.dvr_cancel(id.to_string(), series));
        let c = ctx.clone();
        dvr.on_remove(move |id| c.dvr_delete(id.to_string()));
    }
    let c = ctx.clone();
    ui.on_set_match_refresh(move |v| c.update_cfg(|cfg| cfg.match_refresh = v));
    let c = ctx.clone();
    ui.on_set_background_notify(move |v| c.update_cfg(|cfg| cfg.background_notify = v));
    let c = ctx.clone();
    ui.on_set_start_at_login(move |v| {
        if let Err(e) = platform::set_start_at_login(v) {
            if let Some(ui) = c.ui.upgrade() {
                ui.set_start_at_login(platform::start_at_login());
                c.show_toast(&ui, e);
            }
        }
    });
    let c = ctx.clone();
    ui.on_set_cec(move |v| {
        let Some(ui) = c.ui.upgrade() else { return };
        match platform::set_cec(v, remote_handler(ui.as_weak())) {
            Ok(()) => c.update_cfg(|cfg| cfg.cec = v),
            Err(e) => {
                ui.set_cec_on(false);
                c.update_cfg(|cfg| cfg.cec = false);
                c.show_toast(&ui, e);
            }
        }
    });
    platform::watch_controllers(remote_handler(ui.as_weak()));
    if ctx.st.lock().unwrap().cfg.cec {
        if let Err(e) = platform::set_cec(true, remote_handler(ui.as_weak())) {
            applog(&format!("CEC: {e}"));
        }
    }
    let refresh_timer = slint::Timer::default();
    {
        let (c, weak) = (ctx.clone(), ui.as_weak());
        let applied = std::cell::Cell::new(0);
        refresh_timer.start(slint::TimerMode::Repeated, Duration::from_secs(1), move || {
            if let Some(ui) = weak.upgrade() {
                c.refresh_tick(&ui, &applied);
            }
        });
    }
    let c = ctx.clone();
    setup::wire(&ui, &ctx);
    ui.on_login(move |s, u, p, k| c.login(s.to_string(), u.to_string(), p.to_string(), k));
    let c = ctx.clone();
    ui.on_detect_server(move |t| c.detect_server(t.to_string()));
    let c = ctx.clone();
    ui.on_pick_plex_server(move |i| c.pick_plex_server(i));
    let c = ctx.clone();
    ui.on_cancel_plex_pick(move || c.cancel_plex_pick());
    let c = ctx.clone();
    ui.on_switch_to_server(move |i| c.switch_to(i));
    let c = ctx.clone();
    ui.on_remove_server(move |i| c.remove_server(i));
    let c = ctx.clone();
    ui.on_add_server(move || c.add_server());
    let c = ctx.clone();
    ui.on_set_multi_server(move |v| {
        c.update_cfg(|cfg| cfg.multi_server = v);
        if let Some(ui) = c.ui.upgrade() {
            c.sync_servers(&ui);
        }
    });
    let c = ctx.clone();
    ui.on_discover(move || c.discover());
    let c = ctx.clone();
    ui.on_open_item(move |id, kind| c.open_item(id.to_string(), kind.to_string()));
    let c = ctx.clone();
    ui.on_open_library(move |id, t| c.navigate(Page::Library { id: id.to_string(), title: t.to_string() }, true));
    let c = ctx.clone();
    ui.on_go_back(move || c.go_back());
    let c = ctx.clone();
    ui.on_go_home(move || c.go_home());
    let c = ctx.clone();
    ui.on_search(move |typed| {
        // The on-screen keyboard commits the word it is composing when it is dismissed, a moment after this
        // fires, so search what the box holds then rather than what it held now.
        let c = c.clone();
        slint::Timer::single_shot(Duration::from_millis(200), move || {
            let held = c.ui.upgrade().map(|ui| ui.get_search_text().to_string()).unwrap_or_default();
            let t = if held.trim().is_empty() { typed.to_string() } else { held };
            let t = t.trim().to_string();
            if !t.is_empty() {
                c.do_search(t);
            }
        });
    });
    let c = ctx.clone();
    ui.on_open_search(move || c.navigate(Page::Search(String::new()), true));
    let c = ctx.clone();
    ui.on_clear_history(move || c.clear_history());
    let c = ctx.clone();
    ui.on_open_server(move || c.navigate(Page::Server, true));
    let c = ctx.clone();
    ui.on_refresh_server(move || c.load_server(false));
    let c = ctx.clone();
    ui.on_session_cmd(move |id, cmd| {
        let (id, cmd) = (id.to_string(), cmd.to_string());
        c.server_action(move |cl| async move { cl.session_playstate(&id, &cmd).await });
    });
    let c = ctx.clone();
    ui.on_session_seek(move |id, secs| {
        let (id, ticks) = (id.to_string(), secs.max(0.0) as i64 * TICKS_PER_SEC);
        c.server_action(move |cl| async move { cl.session_seek(&id, ticks).await });
    });
    let c = ctx.clone();
    ui.on_session_message(move |id, text| {
        let (id, text) = (id.to_string(), text.trim().to_string());
        if !text.is_empty() {
            c.server_action(move |cl| async move { cl.session_message(&id, "Message", &text).await });
        }
    });
    let c = ctx.clone();
    ui.on_task_run(move |id| {
        let id = id.to_string();
        c.server_action(move |cl| async move { cl.start_task(&id).await });
    });
    let c = ctx.clone();
    ui.on_task_stop(move |id| {
        let id = id.to_string();
        c.server_action(move |cl| async move { cl.stop_task(&id).await });
    });
    let c = ctx.clone();
    ui.on_library_scan(move || c.server_action(|cl| async move { cl.library_refresh().await }));
    let c = ctx.clone();
    ui.on_server_power(move |kind| {
        let kind = kind.to_string();
        c.server_action(move |cl| async move { cl.server_power(&kind).await });
    });
    let c = ctx.clone();
    ui.on_play(move |id, resume, transcode| c.play(id.to_string(), resume, transcode));
    let c = ctx.clone();
    ui.on_shuffle(move |id, kind, series| c.shuffle(id.to_string(), kind.to_string(), series.to_string()));
    let c = ctx.clone();
    ui.on_select_season(move |i| c.select_season(i));
    let c = ctx.clone();
    ui.on_select_audio(move |i| c.select_audio(i));
    let c = ctx.clone();
    ui.on_select_version(move |i| c.select_version(i));
    let c = ctx.clone();
    ui.on_pick_picture(move |i| c.change_picture(Some(i.clamp(0, 255) as u8), None));
    let c = ctx.clone();
    ui.on_picture_zoom_by(move |d| c.change_picture(None, Some(d)));
    let c = ctx.clone();
    ui.on_select_detail_sub(move |i| c.select_detail_sub(i));
    let c = ctx.clone();
    ui.on_note_action(move |a| c.note_action(a.to_string()));
    {
        let c = ctx.clone();
        platform::set_note_handler(Box::new(move |a| c.note_action(a)));
    }
    let c = ctx.clone();
    ui.on_sign_out(move || c.sign_out());
    let c = ctx.clone();
    {
        let d = ui.global::<DownloadsUi>();
        let c1 = c.clone();
        d.on_start(move |id, offline| c1.dl_start(id.to_string(), offline));
        let c2 = c.clone();
        d.on_cancel(move |id, offline| c2.dl_cancel(id.to_string(), offline));
        let c3 = c.clone();
        d.on_remove(move |id, offline| c3.dl_remove(id.to_string(), offline));
        let c4 = c.clone();
        d.on_play(move |id| c4.play(id.to_string(), true, false));
        let c5 = c.clone();
        d.on_remove_all(move || c5.dl_remove_all());
        let cr = c.clone();
        d.on_retry(move |id, offline| cr.dl_retry(id.to_string(), offline));
        let cp = c.clone();
        d.on_set_paused(move |on| cp.dl_set_paused(on));
        let c5 = c.clone();
        d.on_open_folder(move |id| c5.dl_open_folder(id.to_string()));
        d.set_folder(c.st.lock().unwrap().cfg.download_dir.clone().into());
        let c6 = c.clone();
        d.on_set_folder(move |p| c6.update_cfg(|cfg| cfg.download_dir = p.to_string()));
        let k = ui.global::<CastUi>();
        let c8 = c.clone();
        k.on_request(move |id, start| c8.cast_open(id.to_string(), start as f64));
        let c9 = c.clone();
        k.on_request_current(move || c9.cast_current());
        let c10 = c.clone();
        k.on_pick(move |i| c10.cast_pick(i));
        let ck = c.clone();
        k.on_seek(move |s| ck.cast_seek(s));
        let ck = c.clone();
        k.on_skip(move |d| ck.cast_skip(d));
        let ck = c.clone();
        k.on_episode(move |d| ck.cast_episode(d));
        let ck = c.clone();
        k.on_set_audio(move |i| ck.cast_tracks(Some(i.max(0) as usize), None, None));
        let ck = c.clone();
        k.on_set_sub(move |i| ck.cast_tracks(None, Some(i.max(0) as usize), None));
        let ck = c.clone();
        k.on_set_quality(move |i| ck.cast_tracks(None, None, Some(i.max(0) as usize)));
        let c11 = c.clone();
        k.on_toggle_pause(move || c11.cast_toggle_pause());
        let c12 = c.clone();
        k.on_stop(move || c12.cast_stop());
        let c6 = c.clone();
        ui.on_open_downloads(move || c6.navigate(Page::Downloads, true));
        let c7 = c.clone();
        ui.on_retry_online(move || c7.try_saved_login());
    }
    let weak = ui.as_weak();
    ui.global::<SettingsUi>().on_ask_remote_status(move || {
        if let Some(ui) = weak.upgrade() {
            ui.global::<SettingsUi>().set_remote_status(emby_api::remote::recent().into());
        }
    });
    ui.global::<SettingsUi>().on_matches(|q, hay| fuzzy_match(q.as_str(), hay.as_str()));
    let c = ctx.clone();
    ui.on_switch_server(move || c.switch_server());
    let c = ctx.clone();
    let c2 = ctx.clone();
    ui.on_player_key(move |name| {
        use player::Control as K;
        // Using a control counts as activity: with touch (or a remote) the bar must not vanish right after a skip.
        c2.mouse_moved();
        // The prompt buttons: "skip" = skip intro / play next, "keep" = dismiss the credits prompt.
        if matches!(name.as_str(), "skip" | "keep") {
            let mut k = SKIP.lock().unwrap();
            let send = |c: K| {
                if let Some(tx) = &c2.st.lock().unwrap().player_tx {
                    let _ = tx.send(c);
                }
            };
            match (name.as_str(), k.kind) {
                ("skip", 1) => {
                    if let Some((_, end)) = k.intro {
                        send(K::SeekTo(end));
                    }
                }
                ("skip", 2) => {
                    // Once per episode, and only while there is one to end: a second Finish would end the next one.
                    if !k.leave() {
                        return;
                    }
                    k.force_next = true;
                    send(K::Finish);
                    if let Some(ui) = c2.ui.upgrade() {
                        show_opening(&ui, ui.get_next_title());
                    }
                }
                ("keep", 2) => {
                    k.credits_dismissed = true;
                    k.kind = 0;
                    if let Some(ui) = c2.ui.upgrade() {
                        ui.set_skip_kind(0);
                    }
                }
                _ => {}
            }
            return;
        }
        if matches!(name.as_str(), "prev" | "next") {
            goto_episode(&c, name.as_str() == "prev");
            return;
        }
        if name.as_str() == "screenshot" {
            // Pictures\Foyer\Foyer-<unix secs>.png
            let dir = std::path::PathBuf::from(std::env::var("USERPROFILE").unwrap_or_default()).join("Pictures").join("Foyer");
            if std::fs::create_dir_all(&dir).is_ok() {
                let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
                let path = dir.join(format!("Foyer-{t}.png")).to_string_lossy().into_owned();
                dlog(&format!("screenshot {path}"));
                if let Some(tx) = &c.st.lock().unwrap().player_tx {
                    let _ = tx.send(K::Screenshot(path.clone()));
                }
                // mpv writes the file asynchronously; confirm once it has landed.
                let c = c.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(800));
                    if std::path::Path::new(&path).exists() {
                        c.notify_user("Screenshot saved".into(), path, None);
                    } else {
                        c.notify_user("Screenshot failed".into(), "mpv didn't write the file.".into(), None);
                    }
                });
            }
            return;
        }
        let (rewind, forward) = {
            let s = c.st.lock().unwrap();
            (s.cfg.rewind_secs.max(1), s.cfg.forward_secs.max(1))
        };
        let k = match name.as_str() {
            "quit" => K::Quit,
            "pause" => K::TogglePause,
            "back10" => K::SeekBy(-rewind),
            "fwd30" => K::SeekBy(forward),
            "volup" => K::VolumeBy(5),
            "voldown" => K::VolumeBy(-5),
            "mute" => K::ToggleMute,
            "subs" => K::CycleSubtitles,
            "audio" => K::CycleAudio,
            "audio-later" => K::AudioDelayBy(0.05),
            "audio-earlier" => K::AudioDelayBy(-0.05),
            _ => return,
        };
        if let Some(tx) = &c.st.lock().unwrap().player_tx {
            let _ = tx.send(k);
        }
    });
    let c = ctx.clone();
    ui.on_tune(move |id, name| c.play_live(id.to_string(), name.to_string()));
    let c = ctx.clone();
    ui.on_player_seek(move |secs| {
        c.mouse_moved();
        if let Some(tx) = &c.st.lock().unwrap().player_tx {
            let _ = tx.send(player::Control::SeekTo(secs as f64));
        }
    });
    ui.on_player_preview(|secs| thumbs::request(f64::from(secs)));
    let c = ctx.clone();
    ui.on_player_set_volume(move |v| {
        c.mouse_moved();
        if let Some(tx) = &c.st.lock().unwrap().player_tx {
            let _ = tx.send(player::Control::SetVolume(v.round() as i32));
        }
    });
    let c = ctx.clone();
    ui.on_dismiss_message(move || {
        if let Some(ui) = c.ui.upgrade() {
            ui.set_message_open(false);
        }
        // Resume playback that the message paused.
        let tx = {
            let s = c.st.lock().unwrap();
            if s.playing { s.player_tx.clone() } else { None }
        };
        if let Some(tx) = tx {
            let _ = tx.send(player::Control::SetPause(false));
        }
    });
    let weak = ui.as_weak();
    ui.on_dismiss_play_error(move || {
        if let Some(ui) = weak.upgrade() {
            ui.set_play_error("".into());
        }
    });

    let c = ctx.clone();
    ui.on_pick_quality(move |idx| c.pick_quality(idx));
    let c = ctx.clone();
    ui.on_auto_answer(move |yes| {
        let Some(bps) = STOPPING.lock().unwrap().take() else { return };
        if yes {
            // The speed test may well say all is fine, and Auto would play the original again.
            *LINK_LIMIT.lock().unwrap() = Some((Instant::now(), foyer_core::buffering::limit_after(Some(bps))));
            c.pick_quality(0);
        }
    });

    // ---- Seerr
    let c = ctx.clone();
    ui.on_open_seerr(move || c.sr_enter());
    let c = ctx.clone();
    ui.on_sr_connect(move |url, kind, login, pass| c.sr_connect(url.to_string(), kind, login.to_string(), pass.to_string()));
    let c = ctx.clone();
    ui.on_sr_disconnect(move || c.sr_disconnect());
    let c = ctx.clone();
    ui.on_sr_tab(move |i| {
        let page = match i {
            0 => Page::SeerrDiscover,
            1 => Page::SeerrRequests,
            2 => Page::SeerrWatchlist,
            3 => Page::SeerrIssues,
            _ => Page::SeerrUsers,
        };
        c.navigate(page, true);
    });
    let c = ctx.clone();
    ui.on_sr_search(move |q| c.sr_search(q.to_string()));
    let c = ctx.clone();
    ui.on_sr_letter_picked(move |l| c.sr_letter_picked(l.to_string()));
    let c = ctx.clone();
    ui.on_sr_browse(move |title| c.navigate(Page::SeerrBrowse { title: title.to_string() }, true));
    let c = ctx.clone();
    ui.on_sr_browse_load_more(move || c.load_sr_browse(true));
    let c = ctx.clone();
    ui.on_sr_browse_refilter(move || c.sr_browse_refilter());
    let c = ctx.clone();
    ui.on_sr_open_collection(move |kind, id, name| {
        if let Ok(id) = id.parse::<i64>() {
            c.navigate(Page::SeerrCollection { kind: kind.to_string(), id, name: name.to_string() }, true);
        }
    });
    let c = ctx.clone();
    ui.on_sr_open_person(move |id| {
        if let Ok(id) = id.parse::<i64>() {
            c.navigate(Page::SeerrPerson { id }, true);
        }
    });
    let c = ctx.clone();
    ui.on_sr_person_refilter(move || c.sr_person_refilter());
    let c = ctx.clone();
    ui.on_sr_watchlist_toggle(move || c.sr_watchlist_toggle());
    let c = ctx.clone();
    ui.on_follow_card(move |id, name| c.follow_card(id.to_string(), name.to_string()));
    let c = ctx.clone();
    ui.on_sr_open(move |kind, id| {
        if let Ok(id) = id.parse::<i64>() {
            c.navigate(Page::SeerrDetail { kind: kind.to_string(), id }, true);
        }
    });
    let c = ctx.clone();
    ui.on_sr_open_library(move |kind, id| {
        if let Ok(id) = id.parse::<i64>() {
            c.open_in_library(kind.to_string(), id);
        }
    });
    let c = ctx.clone();
    ui.on_sr_open_target(move |kind, tmdb, available| c.sr_open_target(kind.to_string(), tmdb.to_string(), available));
    let c = ctx.clone();
    ui.on_sr_request_start(move || c.sr_request_start());
    let c = ctx.clone();
    ui.on_sr_request_quick(move |kind, id| {
        if let Ok(id) = id.parse::<i64>() {
            c.sr_request_quick(kind.to_string(), id);
        }
    });
    let c = ctx.clone();
    ui.on_sr_request_submit(move || c.sr_request_submit());
    let c = ctx.clone();
    ui.on_sr_season_toggled(move |i, v| c.sr_season_toggled(i, v));
    let c = ctx.clone();
    ui.on_sr_report_start(move || c.sr_report_start());
    let c = ctx.clone();
    ui.on_sr_report_submit(move || c.sr_report_submit());
    let c = ctx.clone();
    ui.on_sr_report_toggle_kind(move |i| c.report_toggle_kind(i.max(0) as usize));
    let c = ctx.clone();
    ui.on_sr_report_pick_season(move |i| c.report_pick_season(i.max(0) as usize));
    let c = ctx.clone();
    ui.on_sr_report_toggle_ep(move |i| c.report_toggle_ep(i.max(0) as usize));
    let c = ctx.clone();
    ui.on_sr_report_all_eps(move |on| c.report_all_eps(on));
    let c = ctx.clone();
    ui.on_lib_report_issue(move || c.report_from_library());
    let c = ctx.clone();
    ui.on_sr_req_filter_changed(move |i| c.sr_req_filter(i));
    let c = ctx.clone();
    ui.on_sr_req_load_more(move || c.load_sr_requests(true));
    let c = ctx.clone();
    ui.on_sr_req_action(move |id, action| c.sr_req_action(id.to_string(), action.to_string()));
    let c = ctx.clone();
    ui.on_sr_issue_filter_changed(move |i| c.sr_issue_filter(i));
    let c = ctx.clone();
    ui.on_sr_issue_load_more(move || c.load_sr_issues(true));
    let c = ctx.clone();
    ui.on_sr_open_issue(move |id| {
        if let Ok(id) = id.parse::<i64>() {
            c.navigate(Page::SeerrIssue { id }, true);
        }
    });
    let c = ctx.clone();
    ui.on_sr_open_user(move |id| {
        if let Ok(id) = id.parse::<i64>() {
            c.navigate(Page::SeerrUser { id }, true);
        }
    });
    let c = ctx.clone();
    ui.on_sr_user_save(move || c.sr_user_save());
    let c = ctx.clone();
    ui.on_sr_req_scope_changed(move |i| c.sr_req_scope(i));
    let c = ctx.clone();
    ui.on_set_notify_issues(move |v| c.update_cfg(|cfg| cfg.notify_issues = v));
    let c = ctx.clone();
    ui.on_set_update_check_on(move |v| c.update_cfg(|cfg| cfg.update_check = v));
    let c = ctx.clone();
    ui.on_set_update_install_on(move |v| c.update_cfg(|cfg| cfg.update_install = v));
    let c = ctx.clone();
    ui.on_check_updates(move || c.update_check());
    let c = ctx.clone();
    ui.on_install_update(move || c.update_install());
    let c = ctx.clone();
    ui.on_restart_app(move || c.update_restart());
    let c = ctx.clone();
    ui.on_set_notify_my_issues(move |v| c.update_cfg(|cfg| cfg.notify_my_issues = v));
    let c = ctx.clone();
    ui.on_set_notify_anything(move |v| c.set_notify_anything(v));
    let c = ctx.clone();
    ui.on_sr_issue_comment(move |t| c.sr_issue_comment(t.to_string()));
    let c = ctx.clone();
    ui.on_sr_issue_resolve(move |r| c.sr_issue_resolve(r));
    let c = ctx.clone();
    ui.on_sr_issue_delete(move || c.sr_issue_delete());
    let c = ctx.clone();
    ui.on_set_seerr_on(move |v| {
        c.update_cfg(|cfg| cfg.seerr_enabled = v);
        if let Some(ui) = c.ui.upgrade() {
            ui.set_seerr_on(v);
        }
        if v {
            c.sr_restore();
        }
    });

    // ---- notifications
    let c = ctx.clone();
    ui.on_set_notify_enabled(move |v| c.update_cfg(|cfg| cfg.notify_enabled = v));
    let c = ctx.clone();
    ui.on_set_notify_movies(move |v| c.update_cfg(|cfg| cfg.notify_movies = v));
    let c = ctx.clone();
    ui.on_set_notify_windows(move |v| c.update_cfg(|cfg| cfg.notify_windows = v));
    let c = ctx.clone();
    ui.on_set_notify_interval(move |i| c.update_cfg(|cfg| cfg.notify_interval = i.max(0) as usize));
    let c = ctx.clone();
    ui.on_note_open_item(move |id| {
        if let Some(ui) = c.ui.upgrade() {
            ui.set_note_open(false);
        }
        c.open_note_item(id.as_str());
    });
    let c = ctx.clone();
    ui.on_open_notifications(move || c.navigate(Page::Notifications, true));
    let c = ctx.clone();
    ui.on_open_manage_alerts(move || c.navigate(Page::ManageAlerts, true));
    let c = ctx.clone();
    let alerts = ui.global::<AlertsUi>();
    alerts.on_search(move |q| c.alerts_search(q.to_string()));
    let c = ctx.clone();
    alerts.on_choose(move |key, i| c.alerts_choose(&key, i));
    let c = ctx.clone();
    alerts.on_pick(move |key, on| c.alerts_pick(&key, on));
    let c = ctx.clone();
    alerts.on_pick_all(move |on| c.alerts_pick_all(on));
    let c = ctx.clone();
    alerts.on_apply(move |i| c.alerts_apply(i));
    let c = ctx.clone();
    alerts.on_set_filter_tab(move |i| c.alerts_filter(i));
    let c = ctx.clone();
    alerts.on_set_default(move |i| c.alerts_series_default(i));
    let c = ctx.clone();
    alerts.on_include_others(move |v| c.alerts_include_others(v));
    let c = ctx.clone();
    alerts.on_mute_requests(move || c.alerts_mute_requests());
    let c = ctx.clone();
    ui.on_note_delete(move |id| c.note_delete(id.as_str()));
    let c = ctx.clone();
    ui.on_note_click(move |id, item| {
        c.note_mark_read(id.as_str());
        c.open_note_item(item.as_str());
    });
    let c = ctx.clone();
    ui.on_note_mark_read(move |id| c.note_mark_read(id.as_str()));
    let c = ctx.clone();
    ui.on_notes_mark_all_read(move || c.notes_mark_all_read());
    let c = ctx.clone();
    ui.on_notes_clear(move || c.notes_clear());
    let c = ctx.clone();
    ui.on_hide_item(move || c.hide_item());
    let c = ctx.clone();
    ui.on_cw_hide(move |season| c.cw_hide(season));
    let c = ctx.clone();
    ui.on_unhide(move |id, cw| c.unhide(id.as_str(), cw));
    let c = ctx.clone();
    ui.on_toggle_follow(move || c.toggle_follow());
    let c = ctx.clone();
    ui.on_fav_tab_picked(move |i| c.fav_tab_picked(i));
    let c = ctx.clone();
    ui.on_fav_letter_picked(move |l| c.fav_letter_picked(l.to_string()));
    let c = ctx.clone();
    ui.on_fav_search(move |q| c.fav_search(q.to_string()));
    let c = ctx.clone();
    ui.on_set_ui_scale(move |i| {
        let i = (i.max(0) as usize).min(UI_SCALES.len() - 1);
        c.update_cfg(|cfg| cfg.ui_scale = i);
        let ui = c.ui.clone();
        // Once the drop-down has closed and this event is done with: everything on screen moves.
        slint::Timer::single_shot(Duration::ZERO, move || {
            if let Some(ui) = ui.upgrade() {
                fit_tv_mode(&ui, i);
            }
        });
    });
    let c = ctx.clone();
    ui.on_set_card_scale(move |i| {
        let i = (i.max(0) as usize).min(CARD_SCALES.len() - 1);
        c.update_cfg(|cfg| cfg.card_scale = i);
        if let Some(ui) = c.ui.upgrade() {
            ui.global::<Scale>().set_base(CARD_SCALES[i]);
        }
    });
    let c = ctx.clone();
    ui.on_set_card_auto(move |v| {
        c.update_cfg(|cfg| cfg.card_auto = v);
        if let Some(ui) = c.ui.upgrade() {
            ui.global::<Scale>().set_auto(v);
        }
    });
    let c = ctx.clone();
    ui.on_set_hide_spoilers(move |v| c.update_cfg(|cfg| cfg.hide_spoilers = v));
    let c = ctx.clone();
    ui.on_set_desc_icon(move |v| c.update_cfg(|cfg| cfg.desc_icon = v));
    let c = ctx.clone();
    ui.on_set_next_air_on(move |v| c.update_cfg(|cfg| cfg.next_air = v));
    let c = ctx.clone();
    ui.on_set_watchlist_auto(move |v| c.update_cfg(|cfg| cfg.watchlist_autoremove = v));
    let c = ctx.clone();
    ui.on_lib_search(move |t| {
        thread_local! {
            static TYPING: slint::Timer = slint::Timer::default();
        }
        let want = Some(t.trim().to_string()).filter(|t| !t.is_empty());
        let page = c.st.lock().unwrap().lib.parent.clone();
        let c = c.clone();
        // One request once the typing pauses, not one for every letter.
        TYPING.with(|t| {
            t.start(slint::TimerMode::SingleShot, Duration::from_millis(250), move || {
                let wanted = {
                    let s = c.st.lock().unwrap();
                    // Not if the page was left meanwhile, or this is what it shows already.
                    matches!(s.nav.last(), Some(Page::Library { id, .. }) if *id == page) && s.lib.search != want
                };
                if wanted {
                    c.lib_set(|lv| lv.search = want.clone());
                }
            })
        });
    });
    let c = ctx.clone();
    ui.on_genre_click(move |g| {
        let kind = if c.ui.upgrade().is_some_and(|u| u.get_detail().kind == "Movie") { "Movie" } else { "Series" };
        c.navigate(Page::Genre { name: g.to_string(), kind: kind.into() }, true);
    });
    let c = ctx.clone();
    ui.on_set_close_to_tray(move |v| {
        c.update_cfg(|cfg| cfg.close_to_tray = v);
        notes::set_tray(v);
    });
    let weak = ui.as_weak();
    ui.on_note_dismiss(move || {
        if let Some(ui) = weak.upgrade() {
            ui.set_note_open(false);
        }
    });

    // ---- home screen rows
    let c = ctx.clone();
    ui.on_set_home_row(move |name, shown| {
        let name = name.to_string();
        c.update_cfg(|cfg| {
            cfg.hidden_rows.retain(|r| r != &name);
            if !shown {
                cfg.hidden_rows.push(name.clone());
            }
        });
    });

    let c = ctx.clone();
    ui.on_move_home_row(move |key, dir| {
        let key = key.to_string();
        c.update_cfg(|cfg| {
            let mut o = home_order(cfg);
            if let Some(i) = o.iter().position(|k| *k == key) {
                let j = (i as i32 + dir).clamp(0, o.len() as i32 - 1) as usize;
                o.swap(i, j);
            }
            cfg.row_order = o;
        });
        if let Some(ui) = c.ui.upgrade() {
            let cfg = c.st.lock().unwrap().cfg.clone();
            home_row_moved(&ui, &cfg, dir);
        }
    });

    // ---- debug logging
    let c = ctx.clone();
    ui.on_set_debug_logging(move |v| {
        c.update_cfg(|cfg| cfg.debug_logging = v);
        DEBUG.store(v, Ordering::Relaxed);
        if v {
            let _ = std::fs::create_dir_all(logs_dir());
            let cfg = c.st.lock().unwrap().cfg.clone();
            debug_banner(&cfg);
        }
    });
    ui.on_open_logs(move || {
        let _ = std::fs::create_dir_all(logs_dir());
        platform::open_folder(&logs_dir());
    });
    let c = ctx.clone();
    ui.on_export_logs(move || {
        let c = c.clone();
        std::thread::spawn(move || {
            let copies = redacted_log_copies();
            match platform::export_logs(&copies) {
                Err(e) if e == "No folder chosen." => {}
                Ok(m) => c.sr_notify("Logs saved", &m),
                Err(e) => c.sr_notify("Couldn't save logs", &e),
            }
            let _ = std::fs::remove_dir_all(&copies);
        });
    });
    ui.on_clear_logs(move || {
        if let Ok(rd) = std::fs::read_dir(logs_dir()) {
            for e in rd.flatten() {
                let _ = std::fs::remove_file(e.path());
            }
        }
    });
    let c = ctx.clone();
    ui.on_lib_sort_changed(move |i| {
        let i = i.max(0) as usize;
        c.update_cfg(|cfg| cfg.library_sort = i);
        c.lib_set(|lv| lv.sort = i);
    });
    let c = ctx.clone();
    ui.on_open_favorites(move || c.navigate(Page::Favorites, true));
    let c = ctx.clone();
    ui.on_lib_genre_changed(move |i| {
        c.lib_set(|lv| lv.genre = if i <= 0 { None } else { lv.genres.get(i as usize - 1).cloned() });
    });
    let c = ctx.clone();
    ui.on_lib_letter_picked(move |l| {
        let l = l.to_string();
        let mut chosen: Option<String> = None;
        c.lib_set(|lv| {
            // picking the active letter (or "All") clears it
            lv.letter = if l == "All" || lv.letter.as_deref() == Some(l.as_str()) { None } else { Some(l.clone()) };
            chosen = lv.letter.clone();
        });
        if let Some(ui) = c.ui.upgrade() {
            ui.set_lib_letter(chosen.unwrap_or_default().into());
        }
    });
    let c = ctx.clone();
    ui.on_lib_more(move || c.grid_more());
    let c = ctx.clone();
    ui.on_toggle_played(move || c.toggle_detail_flag(false));
    let c = ctx.clone();
    ui.on_toggle_favorite(move || c.toggle_detail_flag(true));
    let c = ctx.clone();
    ui.on_open_settings(move || c.navigate(Page::Settings, true));
    let c = ctx.clone();
    // The settings list is Original, Auto, then the presets; the player menu ids are Auto=0, Original=1, presets 2+.
    ui.on_set_quality_index(move |idx| c.pick_quality(match idx { 0 => 1, 1 => 0, n => n }));
    let c = ctx.clone();
    ui.on_set_autoplay(move |v| c.update_cfg(|cfg| cfg.autoplay_next = v));
    let c = ctx.clone();
    ui.on_set_show_clock(move |v| c.update_cfg(|cfg| cfg.show_clock = v));
    let c = ctx.clone();
    ui.on_set_clock_with_controls(move |v| c.update_cfg(|cfg| cfg.clock_with_controls = v));
    let c = ctx.clone();
    ui.on_set_haptics(move |v| {
        HAPTICS.store(v, Ordering::Relaxed);
        c.update_cfg(|cfg| cfg.haptics = v);
        if v {
            platform::haptic(1);
        }
    });
    ui.global::<Haptic>().on_fire(|kind| {
        if HAPTICS.load(Ordering::Relaxed) {
            platform::haptic(kind);
        }
    });
    {
        // Pull to refresh: the patched Flickable reports how far a pull went when it is let go.
        let weak = ui.as_weak();
        i_slint_core::items::set_pull_hook(move |off| {
            if let Some(ui) = weak.upgrade() {
                ui.global::<Pull>().invoke_released(off);
            }
        });
        ui.global::<Pull>().on_enable(i_slint_core::items::set_pull_enabled);
        let c = ctx.clone();
        ui.global::<Pull>().on_refresh(move || c.pull_refresh());
    }
    let c = ctx.clone();
    ui.on_set_clock_size(move |i| c.update_cfg(|cfg| cfg.clock_size = i.clamp(0, 3) as usize));
    let c = ctx.clone();
    ui.on_set_clock_24h(move |v| {
        c.update_cfg(|cfg| cfg.clock_24h = v);
        c.refresh_clock();
    });
    let c = ctx.clone();
    ui.on_set_auto_skip_intro(move |v| c.update_cfg(|cfg| cfg.auto_skip_intro = v));
    let c = ctx.clone();
    ui.on_set_rewind_index(move |i| {
        let v = SKIP_STEPS[(i.max(0) as usize).min(SKIP_STEPS.len() - 1)];
        c.update_cfg(|cfg| cfg.rewind_secs = v);
        if let Some(ui) = c.ui.upgrade() {
            ui.set_rewind_secs(v);
        }
    });
    let c = ctx.clone();
    ui.on_set_forward_index(move |i| {
        let v = SKIP_STEPS[(i.max(0) as usize).min(SKIP_STEPS.len() - 1)];
        c.update_cfg(|cfg| cfg.forward_secs = v);
        if let Some(ui) = c.ui.upgrade() {
            ui.set_forward_secs(v);
        }
    });
    let c = ctx.clone();
    ui.on_set_hw_mode(move |i| c.update_cfg(|cfg| cfg.hw_mode = i.max(0) as usize));
    let c = ctx.clone();
    ui.on_set_audio_level(move |i| {
        let l = i.clamp(0, 2);
        c.update_cfg(|cfg| cfg.audio_level = l as usize);
        c.send_control(player::Control::SetAudioLevel(l as u8));
        if let Some(ui) = c.ui.upgrade() {
            ui.set_audio_level(l);
            refresh_level_rows(&ui);
        }
    });
    let c = ctx.clone();
    ui.on_set_hwdec(move |v| c.update_cfg(|cfg| cfg.hw_decode = v));
    let c = ctx.clone();
    ui.on_set_sub_lang(move |i| c.update_cfg(|cfg| cfg.sub_lang = i.max(0) as usize));
    let c = ctx.clone();
    ui.on_set_on_top(move |v| {
        c.update_cfg(|cfg| cfg.always_on_top = v);
        if let Some(ui) = c.ui.upgrade() {
            // Only takes effect while a video is playing (see always-on-top in main.slint).
            ui.set_on_top(v);
        }
    });
    let c = ctx.clone();
    ui.on_set_accent_mode(move |i| {
        c.update_cfg(|cfg| cfg.accent_mode = i.max(0) as usize);
        c.refresh_accent(true);
    });
    let c = ctx.clone();
    ui.on_set_accent_exact(move |on| {
        c.update_cfg(|cfg| cfg.accent_exact = on);
        c.refresh_accent(false);
    });
    let c = ctx.clone();
    ui.on_set_accent_rgb(move |col| {
        let rgb = rgb_of(col);
        c.update_cfg(|cfg| cfg.accent_rgb = rgb);
        c.refresh_accent(true);
    });
    let c = ctx.clone();
    ui.on_accent_picked(move |col| {
        let rgb = rgb_of(col);
        c.update_cfg(|cfg| cfg.accent_rgb = rgb);
        c.refresh_accent(false);
    });
    let c = ctx.clone();
    ui.on_set_accent_hex(move |t| {
        if let Some(rgb) = parse_hex(t.as_str()) {
            c.update_cfg(|cfg| cfg.accent_rgb = rgb);
        }
        c.refresh_accent(true);
    });
    let c = ctx.clone();
    ui.on_set_hover_backdrop(move |v| {
        c.update_cfg(|cfg| cfg.hover_backdrop = v);
        if let Some(ui) = c.ui.upgrade() {
            ui.set_hover_backdrop(v);
            if !v {
                ui.global::<Hover>().set_active(false);
            }
        }
    });
    let c = ctx.clone();
    {
        let c = c.clone();
        ui.global::<Hover>().on_entered(move |id, kind| c.hover_entered(id.to_string(), kind.to_string()));
    }
    {
        let c = c.clone();
        ui.global::<Hover>().on_left(move || c.hover_left());
    }
    {
        let m = ui.global::<CardMenu>();
        let c1 = c.clone();
        m.on_opened(move |id| c1.card_menu_open(id.to_string()));
        let c2 = c.clone();
        m.on_flag(move |id, fav, v| c2.card_menu_flag(id.to_string(), fav, v));
        let c3 = c.clone();
        m.on_cw_hide(move |id, name| c3.card_menu_cw_hide(id.to_string(), name.to_string()));
        let c4 = c.clone();
        m.on_play(move |id, resume| c4.play(id.to_string(), resume, false));
    }
    queue::wire(&ui, &ctx);
    ui.set_hover_backdrop(ctx.st.lock().unwrap().cfg.hover_backdrop);
    let c = ctx.clone();
    ui.on_set_nav_pinned(move |v| {
        c.update_cfg(|cfg| cfg.nav_pinned = v);
        if let Some(ui) = c.ui.upgrade() {
            ui.set_nav_pinned(v);
        }
    });
    let c = ctx.clone();
    ui.on_set_material(move |i| {
        c.update_cfg(|cfg| cfg.material = i.max(0) as usize);
        if let Some(ui) = c.ui.upgrade() {
            apply_material(&ui, i.max(0) as usize);
        }
    });

    // Controls vanish the instant the cursor leaves the window; the mouse's Back thumb button and the
    // keyboard's Browser Back key go back a page. (Desktop only; Android's Back key is handled by the UI.)
    {
        let (weak, c) = (ui.as_weak(), ctx.clone());
        platform::watch_window_events(
            ui.window(),
            move || c.go_back(),
            move || {
                if let Some(ui) = weak.upgrade() {
                    ui.set_pointer_in(false);
                    if ui.get_playing() && !ui.get_menu_hold() && !ui.get_sub_dialog_open() {
                        ui.set_controls_shown(false);
                    }
                }
            },
        );
    }
    // Debug logging, hooks and the Seerr session.
    {
        let cfg = ctx.st.lock().unwrap().cfg.clone();
        DEBUG.store(cfg.debug_logging, Ordering::Relaxed);
        emby_api::set_log_hook(dlog);
        seerr_api::set_log_hook(dlog);
        if cfg.debug_logging {
            debug_banner(&cfg);
        }
    }
    // Only Windows downloads the video engine: Android's ships inside the APK, Linux's comes with the package.
    #[cfg(windows)]
    if !player::available() {
        let weak = ui.as_weak();
        let say = move |header: &str, text: String| {
            let (h, w) = (header.to_string(), weak.clone());
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(ui) = w.upgrade() {
                    ui.set_message_header(h.into());
                    ui.set_message_text(text.into());
                    ui.set_message_open(true);
                }
            });
        };
        ctx.rt.spawn(async move {
            say("Setting up video playback", "Foyer needs the mpv video engine and will download it once (about 30 MB).".into());
            match engine::install(|t| say("Setting up video playback", t)).await {
                Ok(p) => {
                    applog(&format!("video engine installed: {}", p.display()));
                    say("Video engine ready", "Playback is ready to use.".into());
                }
                Err(e) => {
                    applog(&format!("video engine download failed: {e}"));
                    say("Couldn't download the video engine", format!("{e}

Place libmpv-2.dll (or mpv-1.dll) next to foyer.exe and restart."));
                }
            }
        });
    }
    ctx.update_startup();
    ctx.sr_restore();
    ctx.sr_start_notifier();
    ctx.start_follow_checker();
    ctx.sync_settings(&ui);
    ctx.apply_notes(&ui);
    ctx.refresh_accent(true);
    // Follow changes made in Windows Personalization while "Match Windows" is selected.
    let accent_timer = slint::Timer::default();
    {
        let c = ctx.clone();
        let mut last = 0u32;
        accent_timer.start(slint::TimerMode::Repeated, Duration::from_secs(3), move || {
            if c.st.lock().unwrap().cfg.accent_mode != 0 {
                return;
            }
            if let Some(rgb) = platform::system_accent() {
                if rgb != last {
                    last = rgb;
                    c.refresh_accent(false);
                }
            }
        });
    }
    {
        // The window has to exist before a backdrop can be applied.
        let weak = ui.as_weak();
        let material = ctx.st.lock().unwrap().cfg.material;
        slint::Timer::single_shot(Duration::from_millis(400), move || {
            if let Some(ui) = weak.upgrade() {
                apply_material(&ui, material);
            }
        });
    }
    {
        let q = ctx.quality();
        ui.set_quality_label(quality_label(q, "").into());
        ui.set_quality_rows(ModelRc::new(VecModel::from(quality_rows(q, ""))));
    }
    let c = ctx.clone();
    ui.on_pick_audio(move |id| {
        if let Some(ui) = c.ui.upgrade() {
            ui.set_menu_hold(false);
        }
        if (-22..=-20).contains(&id) {
            // Not a track: a volume levelling choice, which stays until changed again.
            if let Some(ui) = c.ui.upgrade() {
                ui.invoke_set_audio_level((-20 - id) as i32);
            }
            return;
        }
        if id == prefs::SPEED_ROW {
            return c.next_speed();
        }
        c.send_control(match id {
            -10 => player::Control::AudioDelayBy(0.05),
            -11 => player::Control::AudioDelayBy(-0.05),
            -12 => player::Control::ResetAudioDelay,
            _ => player::Control::SelectAudio(id as i64),
        });
    });
    let c = ctx.clone();
    ui.on_sub_sync(move |d| {
        c.send_control(if d == 0.0 { player::Control::ResetSubDelay } else { player::Control::SubDelayBy(d as f64) });
    });
    let c = ctx.clone();
    ui.on_pick_sub(move |id| {
        if let Some(ui) = c.ui.upgrade() {
            ui.set_menu_hold(false);
        }
        c.send_control(player::Control::SelectSub(id as i64));
    });
    let c = ctx.clone();
    ui.on_open_sub_search(move || c.open_sub_search());
    let c = ctx.clone();
    ui.on_close_sub_search(move || c.close_sub_search());
    let c = ctx.clone();
    ui.on_sub_search(move |i| c.sub_search(i));
    let c = ctx.clone();
    ui.on_sub_download(move |id| c.sub_download(id.to_string()));
    let c = ctx.clone();
    ui.on_video_click(move || c.video_click());
    let c = ctx.clone();
    ui.on_mouse_moved(move || c.mouse_moved());
    // Like Chrome's PiP, resizing keeps the video's shape, and the side opposite the one you drag stays
    // where it is (dragging the top-left corner moves only the top-left corner).
    let weak = ui.as_weak();
    let c = ctx.clone();
    ui.on_pip_resized(move || {
        let Some(ui) = weak.upgrade() else { return };
        if !ui.get_pip() {
            return;
        }
        let w = ui.window();
        let s = w.size();
        let aspect = ui.get_video_aspect().max(0.2);
        let dir = c.st.lock().unwrap().pip_dir;
        match dir {
            // Top or bottom edge: the height decides, the width follows.
            Some(0) | Some(1) => {
                let tw = (s.height as f32 * aspect).round() as u32;
                if tw.abs_diff(s.width) > 2 {
                    w.set_size(slint::PhysicalSize::new(tw, s.height));
                }
            }
            // Anything else: the width decides, the height follows. Dragging a top corner moves the top
            // edge, so shift the window to keep its bottom edge where it was.
            _ => {
                let th = (s.width as f32 / aspect).round() as u32;
                if th.abs_diff(s.height) > 2 {
                    let p = w.position();
                    w.set_size(slint::PhysicalSize::new(s.width, th));
                    if matches!(dir, Some(4) | Some(5)) {
                        w.set_position(slint::PhysicalPosition::new(p.x, p.y + s.height as i32 - th as i32));
                    }
                }
            }
        }
    });
    let c = ctx.clone();
    ui.on_pip_changed(move |on| c.apply_pip(on));
    let weak = ui.as_weak();
    ui.on_pip_drag(move || {
        if let Some(ui) = weak.upgrade() {
            platform::drag_window(ui.window());
        }
    });
    let weak = ui.as_weak();
    let c = ctx.clone();
    ui.on_pip_resize(move |dir| {
        if let Some(ui) = weak.upgrade() {
            c.st.lock().unwrap().pip_dir = Some(dir);
            if platform::CUSTOM_RESIZE && platform::left_button_down() {
                c.pip_resize_drag(dir);
            } else {
                platform::drag_resize(ui.window(), dir);
            }
        }
    });
    let c = ctx.clone();
    let last_pos = std::cell::Cell::new(1000i64);
    ui.on_sub_lift(move |ratio| {
        // Tenths of a percent (the player drops the fraction on an mpv that only takes whole numbers).
        let tenths = ((100.0 - ratio * 100.0) * 10.0).round() as i64;
        if tenths != last_pos.replace(tenths) {
            if let Some(tx) = &c.st.lock().unwrap().player_tx {
                let _ = tx.send(player::Control::SubPos(tenths as f64 / 10.0));
            }
        }
    });
    ui.on_ui_busy(|busy| player::set_unblocked(busy));

    // Hide the player controls after 3 s without mouse movement (unless paused or a menu is open).
    // Time of day for the player's corner, e.g. "12:00am" (or "17:05").
    let clock_timer = slint::Timer::default();
    {
        let c = ctx.clone();
        c.refresh_clock();
        clock_timer.start(slint::TimerMode::Repeated, Duration::from_secs(10), move || c.refresh_clock());
    }
    // System media session + picture-in-picture (Android).
    let media_timer = slint::Timer::default();
    {
        let c = ctx.clone();
        platform::set_media_handler(Box::new(move |a| {
            let c = c.clone();
            let _ = slint::invoke_from_event_loop(move || c.media_action(a));
        }));
        let c = ctx.clone();
        let armed = std::cell::Cell::new(None);
        let visible = std::cell::Cell::new(true);
        media_timer.start(slint::TimerMode::Repeated, Duration::from_secs(1), move || c.sysmedia_tick(&armed, &visible));
    }
    let weak = ui.as_weak();
    ui.on_enter_system_pip(move || {
        if let Some(ui) = weak.upgrade() {
            if !platform::enter_pip(ui.get_video_aspect()) {
                applog("picture-in-picture is not available on this device");
            }
        }
    });
    let hide_timer = slint::Timer::default();
    {
        let c = ctx.clone();
        let cursor_hidden = std::cell::Cell::new(false);
        let tick = std::cell::Cell::new(0u32);
        hide_timer.start(slint::TimerMode::Repeated, Duration::from_millis(400), move || {
            let Some(ui) = c.ui.upgrade() else { return };
            // Android: follow Settings > Display > Font size (text only: the interface itself keeps its size).
            if cfg!(target_os = "android") {
                ui.global::<Scale>().set_text_scale(platform::font_scale().clamp(1.0, 1.5));
                // A foldable was opened or closed, or the screen split: the interface size may fit differently.
                let scale = fitting_ui_scale(c.st.lock().unwrap().cfg.ui_scale, platform::short_side());
                if (scale - i_slint_core::api::ui_scale()).abs() > 0.001 && !ui.get_pip() {
                    apply_ui_scale(&ui, scale);
                }
            }
            // The controls' three seconds count from when the picture appears. After a slow start they used to vanish at
            // once, under the finger.
            if ui.get_playing() && !ui.get_player_started() {
                c.mouse_moved();
            }
            if release_menu_hold(&ui) {
                c.mouse_moved();
            }
            // Follow the system's "reduce motion" setting (looked up now and then; it can be a process call).
            let n = tick.get();
            tick.set(n.wrapping_add(1));
            if n % 75 == 0 {
                ui.global::<Scale>().set_reduce_motion(platform::reduce_motion());
            }
            if ui.get_playing()
                && ui.get_controls_shown()
                && !ui.get_menu_hold()
                && !ui.get_sub_dialog_open()
                && !ui.get_message_open()
                && !ui.global::<CastUi>().get_open()
                && ui.get_player_started()
                // Pointer resting on the controls (Windows, Linux): they stay until it moves off them, so a click on
                // skip never lands on the picture (a pause) after the bar has gone. Touch relies on the timer, which
                // every button press restarts.
                && !(!cfg!(target_os = "android") && ui.get_pointer_in() && !ui.get_video_hover())
                && c.st.lock().unwrap().last_move.elapsed() > Duration::from_secs(3)
            {
                ui.set_controls_shown(false);
            }
            // Slint only re-applies its cursor rule on the next mouse event, so a still cursor would
            // stay visible after the controls fade. Drive the OS cursor directly as well.
            let hidden = ui.get_full_player() && !ui.get_pip() && !ui.global::<CastUi>().get_open() && ui.get_player_started() && !ui.get_controls_shown() && !ui.get_player_paused();
            if hidden != cursor_hidden.replace(hidden) {
                platform::set_cursor_visible(ui.window(), !hidden);
            }
        });
    }

    // Window size / maximised state: restore it, and keep it saved as it changes.
    notes::init_tray_events(ui.as_weak());
    {
        let cfg = ctx.st.lock().unwrap().cfg.clone();
        if cfg.win_w >= 600 && cfg.win_h >= 380 {
            ui.window().set_size(slint::PhysicalSize::new(cfg.win_w, cfg.win_h));
        }
        notes::set_tray(cfg.close_to_tray);
    }
    // An automatic update restart of a copy that was hidden in the tray comes back hidden too (needs the tray, or the
    // window could never be reached).
    // Started by Windows at sign-in: stay in the tray (which is then needed to reach the window).
    let at_sign_in = cfg!(windows) && std::env::args().any(|a| a == "--startup");
    if at_sign_in {
        notes::set_tray(true);
    }
    let start_hidden = at_sign_in || (std::env::args().any(|a| a == "--hidden") && ctx.st.lock().unwrap().cfg.close_to_tray);
    if !start_hidden {
        let _ = ui.show();
    }
    if ctx.st.lock().unwrap().cfg.win_max {
        ui.window().set_maximized(true);
    }
    let save_window = {
        let c = ctx.clone();
        move || {
            let Some(ui) = c.ui.upgrade() else { return };
            let w = ui.window();
            if w.is_fullscreen() || w.is_minimized() || ui.get_pip() {
                return;
            }
            let (max, size) = (w.is_maximized(), w.size());
            let (cw, ch, cm) = {
                let s = c.st.lock().unwrap();
                (s.cfg.win_w, s.cfg.win_h, s.cfg.win_max)
            };
            // A maximised window keeps the last normal size so un-maximising goes back to it.
            let resized = !max && size.width >= 600 && size.height >= 380 && (size.width != cw || size.height != ch);
            if resized || max != cm {
                c.update_cfg(|cfg| {
                    if resized {
                        cfg.win_w = size.width;
                        cfg.win_h = size.height;
                    }
                    cfg.win_max = max;
                });
            }
        }
    };
    let window_timer = slint::Timer::default();
    window_timer.start(slint::TimerMode::Repeated, Duration::from_secs(2), save_window.clone());
    {
        let c = ctx.clone();
        ui.window().on_close_requested(move || {
            save_window();
            if c.st.lock().unwrap().cfg.close_to_tray {
                // Don't leave a video playing in a hidden window.
                if let Some(tx) = &c.st.lock().unwrap().player_tx {
                    let _ = tx.send(player::Control::Quit);
                }
            } else {
                let _ = slint::quit_event_loop();
            }
            slint::CloseRequestResponse::HideWindow
        });
    }

    load_posters(ui.as_weak());
    downloads::load();
    prefs::init(&ui, &ctx);
    roulette::init(&ui, &ctx);
    season::init(&ui, &ctx);
    ctx.dl_sync_ui();
    ctx.try_saved_login();
    let result = slint::run_event_loop_until_quit();
    applog("shutdown: window closed");
    // Make sure the process really ends. Until it does it keeps the single-instance port, and a copy started by an
    // update restart (or from the Start menu) waits for that port and then gives up, so Foyer "closed and never reopened".
    // Dropping the runtime below waits for any task still blocked (a network call, a notification), which could take
    // many seconds, so this thread ends the process after a short grace period whatever is still running.
    #[cfg(not(target_os = "android"))]
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(3));
        applog("shutdown: still running 3 s after the window closed; ending the process");
        std::process::exit(0);
    });
    // cec-client must not outlive Foyer.
    let _ = platform::set_cec(false, |_| {});
    // Remove the tray icon explicitly; otherwise Windows can leave a dead one behind.
    notes::set_tray(false);
    drop(window_timer);
    drop(clock_timer);
    drop(hide_timer);
    drop(media_timer);
    drop(accent_timer);
    drop(refresh_timer);
    rt.shutdown_timeout(Duration::from_secs(2));
    applog("shutdown: done");
    result
}




/// Settings > Library > Home screen, after a row moved up or down. The list is changed in place, so its buttons stay,
/// and the remote goes along with the row, ready to move it again.
fn home_row_moved(ui: &AppWindow, cfg: &Config, dir: i32) {
    let (now, shown) = (home_rows_model(cfg), ui.get_home_rows());
    if now.row_count() != shown.row_count() {
        return ui.set_home_rows(now);
    }
    now.iter().enumerate().for_each(|(i, r)| shown.set_row_data(i, r));
    if dpad_in_use(ui) && tvnav::has_focus(ui.window()) {
        ui.invoke_dpad(if dir < 0 { tvnav::UP } else { tvnav::DOWN });
    }
}

fn home_rows_model(cfg: &Config) -> ModelRc<HomeRowCfg> {
    let rows: Vec<HomeRowCfg> = home_order(cfg)
        .iter()
        .filter_map(|k| HOME_ROWS.iter().find(|r| r.0 == k.as_str()))
        .map(|(k, t, d)| HomeRowCfg {
            key: (*k).into(),
            title: (*t).into(),
            description: (*d).into(),
            shown: !cfg.hidden_rows.iter().any(|h| h == k),
        })
        .collect();
    ModelRc::new(VecModel::from(rows))
}


/// Favourites in their two sections: the watched ones first, then the rest, each in the order they came. Also how many
/// are watched, or -1 (nothing moved) when some can't be watched at all, such as people and channels.
fn split_watched(items: Vec<Item>) -> (Vec<Item>, i32) {
    if items.iter().any(|i| fav_group(i) == 2) {
        return (items, -1);
    }
    let (mut watched, rest): (Vec<Item>, Vec<Item>) = items.into_iter().partition(|i| i.user_data.as_ref().is_some_and(|u| u.played));
    let n = watched.len() as i32;
    watched.extend(rest);
    (watched, n)
}

/// Which Mine sub-tab a favourite belongs to: 0 TV, 1 Movies, 2 anything else.
fn fav_group(i: &Item) -> usize {
    match i.kind.as_str() {
        "Series" | "Season" | "Episode" => 0,
        "Movie" => 1,
        _ => 2,
    }
}

/// Integrated graphics (Intel, or an AMD APU) rather than a dedicated card.
fn is_integrated(name: &str) -> bool {
    let n = name.to_lowercase();
    n.contains("intel") || n.contains("uhd") || n.contains("iris") || n.contains("vega") && !n.contains("frontier") || (n.contains("radeon") && n.contains("graphics") && !n.contains("rx "))
}

/// The decoding method used when the setting is "Automatic". With two GPUs the integrated one
/// is preferred, since it is the one that idles for video and shares memory with the CPU.
/// Currently every GPU gets the conversion path (copy-back decode into a plain 10-bit layout),
/// which is the combination that draws cleanly with the embedded player; per-vendor choices
/// belong here once other methods are verified.
fn auto_hw_mode() -> usize {
    static MODE: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *MODE.get_or_init(|| {
        let gpus = platform::gpu_names();
        let preferred = gpus.iter().find(|g| is_integrated(g)).or(gpus.first()).cloned().unwrap_or_default();
        dlog(&format!("graphics adapters: {gpus:?}; preferred for decoding: {preferred:?}"));
        1
    })
}


/// Android entry point (called by the NativeActivity glue in the APK).
#[cfg(target_os = "android")]
#[no_mangle]
fn android_main(app: slint::android::AndroidApp) {
    if let Some(dir) = app.internal_data_path() {
        std::env::set_var("FOYER_DATA_DIR", dir);
    }
    let (vm, activity) = (app.vm_as_ptr(), app.activity_as_ptr());
    platform::init(vm, activity);
    player::set_java_vm(vm);
    slint::android::init(app).expect("slint android init");
    if let Err(e) = run() {
        eprintln!("foyer exited with an error: {e}");
    }
    // The activity is gone but Android keeps the process. Everything set up above (Slint's platform, the
    // single-instance port, the runtime) would make the next launch exit straight away, leaving the app
    // unable to open until force-stopped; end the process so the next launch starts clean.
    std::process::exit(0);
}

#[cfg(test)]
mod home_tests {
    use super::*;

    #[test]
    fn only_the_get_foyer_banner_is_hidden() {
        assert!(recommends_foyer(GET_FOYER));
        assert!(recommends_foyer(&format!("  {}\n", GET_FOYER.replace(": https", ":\nhttps"))));
        assert!(!recommends_foyer(&format!("{GET_FOYER} Server down on Sunday.")));
        assert!(!recommends_foyer("Server down on Sunday."));
    }

    #[test]
    fn quiet_refresh_merges_rows_in_place() {
        let row = |title: &str, ids: &[&str]| Row { title: title.into(), wide: false, cards: ModelRc::new(VecModel::from(ids.iter().map(|i| Card { id: (*i).into(), ..Default::default() }).collect::<Vec<_>>())) };
        let model = VecModel::from(vec![row("Gone", &["x"]), row("Latest", &["a", "b"])]);
        let kept = model.row_data(1).unwrap().cards;
        merge_rows(&model, vec![row("Next Up", &["n"]), row("Latest", &["c", "a"])]);
        let titles: Vec<String> = model.iter().map(|r| r.title.to_string()).collect();
        assert_eq!(titles, ["Next Up", "Latest"]);
        // The same card list, updated: whatever was focused or scrolled in it stays.
        assert!(model.row_data(1).unwrap().cards == kept);
        let ids: Vec<String> = kept.iter().map(|c| c.id.to_string()).collect();
        assert_eq!(ids, ["c", "a"]);
    }
}

#[cfg(test)]
mod version_tests {
    use super::*;

    fn ep(id: &str, series: &str, names: &[&str]) -> Item {
        Item {
            id: id.into(),
            series_id: Some(series.into()),
            media_sources: names.iter().enumerate().map(|(i, n)| emby_api::MediaSource { id: format!("{id}-{i}"), name: Some((*n).into()), ..Default::default() }).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn versions_are_told_apart_by_the_words_that_differ() {
        let a = ep("e1", "s", &["Show S01E01 - Colour", "Show S01E01 - Black & White"]);
        assert_eq!(version_tags(&a), vec!["Colour", "Black & White"]);
        let b = ep("e2", "s", &["Film (2D)", "Film (3D)"]);
        assert_eq!(version_tags(&b), vec!["2D", "3D"]);
        let c = ep("e3", "s", &["Film", "Film - Extended"]);
        assert_eq!(version_tags(&c), vec!["Film", "Extended"]);
    }

    #[test]
    fn a_picked_version_carries_over_the_series() {
        // Later episodes list the versions in another order: the name wins over the position.
        let first = ep("e1", "series-x", &["Show S01E01 - Colour", "Show S01E01 - Black & White"]);
        let next = ep("e2", "series-x", &["Show S01E02 - Black & White", "Show S01E02 - Colour"]);
        let other = ep("e9", "series-y", &["Other - Colour", "Other - Black & White"]);
        VERSIONS.lock().unwrap().insert("series-x".into(), version_pref(&first, 1).unwrap());
        assert_eq!(chosen_index(&first), 1);
        assert_eq!(chosen_index(&next), 0);
        assert_eq!(chosen_source(&next).unwrap().id, "e2-0");
        assert_eq!(chosen_index(&other), 0);
        assert_eq!(version_pref(&first, 0), None);
        VERSIONS.lock().unwrap().remove("series-x");
    }
}

#[cfg(test)]
mod pad_tests;
