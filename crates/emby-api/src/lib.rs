//! Emby REST client: discovery, authentication, browsing, search, playback URLs
//! and playback reporting. Talks only to the user's own server.

mod connect;
mod dvr;
pub mod remote;

use serde::{Deserialize, Deserializer, Serialize};
use std::collections::HashMap;
use std::time::Duration;
use tokio::net::UdpSocket;

mod plex;
pub use connect::{connect_server, connect_sign_in, ConnectAccount, ConnectServer};
pub use dvr::{SeriesTimer, Timer};
pub use plex::PlexServer;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("network error: {0}")]
    Http(reqwest::Error),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error("not signed in")]
    NoSession,
    #[error("{0}")]
    Other(String),
}

/// The address is dropped from the message: stream and picture URLs carry the access token.
impl From<reqwest::Error> for Error {
    fn from(e: reqwest::Error) -> Self {
        Error::Http(e.without_url())
    }
}

pub type Result<T> = std::result::Result<T, Error>;

static LOG_HOOK: std::sync::OnceLock<fn(&str)> = std::sync::OnceLock::new();

/// Lets the host app receive debug lines (network timings etc.). Secrets are never passed.
pub fn set_log_hook(f: fn(&str)) {
    let _ = LOG_HOOK.set(f);
}

pub(crate) fn log(msg: &str) {
    if let Some(f) = LOG_HOOK.get() {
        f(msg);
    }
}

/// Emby ids arrive as numbers on most endpoints and as strings on others.
fn de_id<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<String, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Id {
        S(String),
        N(i64),
    }
    Ok(match Id::deserialize(d)? {
        Id::S(s) => s,
        Id::N(n) => n.to_string(),
    })
}

fn de_opt_id<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Option<String>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Id {
        S(String),
        N(i64),
    }
    Ok(Option::<Id>::deserialize(d)?.map(|i| match i {
        Id::S(s) => s,
        Id::N(n) => n.to_string(),
    }))
}

/// "host" / "host:port" / "http://host" -> "http://host:8096" style base URL.
pub fn normalize_server(input: &str) -> String {
    let s = input.trim().trim_end_matches('/');
    let (scheme, rest) = match s.split_once("://") {
        Some((sc, r)) => (sc.to_ascii_lowercase(), r),
        None => ("http".to_string(), s),
    };
    let rest = rest.trim_end_matches("/emby").trim_end_matches('/');
    let host_part = rest.split('/').next().unwrap_or(rest);
    let has_port = host_part.rsplit_once(':').is_some_and(|(_, p)| p.parse::<u16>().is_ok());
    // A bare host without scheme is assumed to be Emby's default http port.
    if !s.contains("://") && !has_port {
        return format!("{scheme}://{rest}:8096");
    }
    format!("{scheme}://{rest}")
}

/// Which media server software an address belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Kind {
    #[default]
    Emby,
    Jellyfin,
    Plex,
}

impl Kind {
    pub const ALL: [Kind; 3] = [Kind::Emby, Kind::Jellyfin, Kind::Plex];

    pub fn label(self) -> &'static str {
        match self {
            Kind::Emby => "Emby",
            Kind::Jellyfin => "Jellyfin",
            Kind::Plex => "Plex",
        }
    }
}

/// Works out what runs at `input` by asking it. Returns the base URL that answered and its kind.
/// A bare host is tried on Emby/Jellyfin's port 8096, then Plex's 32400.
pub async fn detect(input: &str) -> Option<(String, Kind)> {
    let http = reqwest::Client::builder().timeout(Duration::from_secs(4)).build().ok()?;
    let mut bases = vec![normalize_server(input)];
    if !input.contains("://") {
        let host = input.trim().trim_end_matches('/');
        if !host.rsplit_once(':').is_some_and(|(_, p)| p.parse::<u16>().is_ok()) {
            bases.push(format!("http://{host}:32400"));
        }
    }
    for base in bases {
        if let Ok(r) = http.get(format!("{base}/System/Info/Public")).send().await {
            if let Ok(v) = r.json::<serde_json::Value>().await {
                if v.get("Id").is_some() || v.get("ServerName").is_some() {
                    let jf = v.get("ProductName").and_then(|p| p.as_str()).is_some_and(|p| p.to_ascii_lowercase().contains("jellyfin"));
                    return Some((base, if jf { Kind::Jellyfin } else { Kind::Emby }));
                }
            }
        }
        if let Ok(r) = http.get(format!("{base}/identity")).header("Accept", "application/json").send().await {
            if let Ok(v) = r.json::<serde_json::Value>().await {
                if v.pointer("/MediaContainer/machineIdentifier").is_some() {
                    return Some((base, Kind::Plex));
                }
            }
        }
    }
    None
}

/// Finds the Emby or Jellyfin server behind an address typed without care: https before http when none is given, and the
/// address it really answers on when it sends requests elsewhere. None when nothing like that answers.
pub async fn find(input: &str) -> Option<(String, Kind)> {
    let typed = input.trim().trim_end_matches('/');
    let mut bases = Vec::new();
    if !typed.contains("://") {
        bases.push(normalize_server(&format!("https://{typed}")));
    }
    bases.push(normalize_server(typed));
    let http = reqwest::Client::builder().timeout(Duration::from_secs(6)).build().ok()?;
    let ask = |base: String| {
        let http = http.clone();
        async move {
            const PATH: &str = "/System/Info/Public";
            let r = http.get(format!("{base}{PATH}")).send().await.ok()?;
            let at = r.url().as_str().strip_suffix(PATH).map(str::to_string).unwrap_or(base);
            let v = r.json::<serde_json::Value>().await.ok()?;
            (v.get("Id").is_some() || v.get("ServerName").is_some()).then_some(())?;
            let jf = v.get("ProductName").and_then(|p| p.as_str()).is_some_and(|p| p.to_ascii_lowercase().contains("jellyfin"));
            Some((at, if jf { Kind::Jellyfin } else { Kind::Emby }))
        }
    };
    futures_util::future::join_all(bases.into_iter().map(ask)).await.into_iter().flatten().next()
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct DiscoveredServer {
    #[serde(deserialize_with = "de_id")]
    pub id: String,
    pub name: String,
    pub address: String,
}

/// LAN discovery: broadcast "who is EmbyServer?" on UDP 7359.
pub async fn discover(timeout: Duration) -> Result<Vec<DiscoveredServer>> {
    let sock = UdpSocket::bind("0.0.0.0:0").await?;
    sock.set_broadcast(true)?;
    sock.send_to(b"who is EmbyServer?", "255.255.255.255:7359").await?;
    let mut found: Vec<DiscoveredServer> = Vec::new();
    let mut buf = [0u8; 4096];
    let _ = tokio::time::timeout(timeout, async {
        while let Ok((n, _)) = sock.recv_from(&mut buf).await {
            if let Ok(s) = serde_json::from_slice::<DiscoveredServer>(&buf[..n]) {
                if !found.iter().any(|f| f.id == s.id) {
                    found.push(s);
                }
            }
        }
    })
    .await;
    Ok(found)
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct User {
    #[serde(deserialize_with = "de_id")]
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub policy: Option<Policy>,
}

impl User {
    pub fn is_admin(&self) -> bool {
        self.policy.as_ref().is_some_and(|p| p.is_administrator)
    }

    /// The server's "Allow media downloading" permission for this user.
    pub fn can_download(&self) -> bool {
        self.policy.as_ref().is_some_and(|p| p.enable_content_downloading)
    }

    /// The server's "Allow Live TV recording management" permission for this user.
    pub fn can_record(&self) -> bool {
        self.policy.as_ref().is_some_and(|p| p.enable_live_tv_management)
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Policy {
    pub is_administrator: bool,
    pub enable_content_downloading: bool,
    pub enable_live_tv_management: bool,
}

// ---- server administration types

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct SystemInfo {
    pub server_name: String,
    pub version: String,
    pub operating_system: Option<String>,
    pub has_pending_restart: bool,
    pub has_update_available: bool,
    pub local_address: Option<String>,
    pub wan_address: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct PlayState {
    pub is_paused: bool,
    pub position_ticks: Option<i64>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Session {
    pub id: String,
    pub device_id: Option<String>,
    pub user_name: Option<String>,
    pub client: Option<String>,
    pub device_name: Option<String>,
    pub now_playing_item: Option<Item>,
    pub play_state: Option<PlayState>,
    pub supports_remote_control: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Task {
    pub id: String,
    pub name: String,
    pub state: String,
    pub category: Option<String>,
    pub current_progress_percentage: Option<f64>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct VirtualFolder {
    pub name: String,
    pub locations: Vec<String>,
    pub collection_type: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct ActivityEntry {
    pub name: String,
    pub short_overview: Option<String>,
    pub date: Option<String>,
    pub severity: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct AuthResult {
    access_token: String,
    user: User,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct UserData {
    pub playback_position_ticks: i64,
    pub played: bool,
    pub played_percentage: Option<f64>,
    pub unplayed_item_count: Option<i32>,
    pub is_favorite: bool,
    /// RFC 3339.
    pub last_played_date: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct MediaSource {
    #[serde(deserialize_with = "de_id")]
    pub id: String,
    pub name: Option<String>,
    pub container: Option<String>,
    pub run_time_ticks: Option<i64>,
    pub direct_stream_url: Option<String>,
    pub transcoding_url: Option<String>,
    pub live_stream_id: Option<String>,
    pub size: Option<i64>,
    pub path: Option<String>,
    pub media_streams: Vec<MediaStream>,
    /// Overall bitrate of the file in bits per second.
    pub bitrate: Option<i64>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct MediaStream {
    pub index: i32,
    #[serde(rename = "Type")]
    pub kind: String,
    pub is_external: bool,
    pub is_text_subtitle_stream: bool,
    pub delivery_url: Option<String>,
    pub codec: Option<String>,
    pub language: Option<String>,
    pub display_title: Option<String>,
    pub title: Option<String>,
    pub profile: Option<String>,
    pub width: Option<i32>,
    pub height: Option<i32>,
    pub average_frame_rate: Option<f64>,
    pub bit_rate: Option<i64>,
    pub bit_depth: Option<i32>,
    pub channels: Option<i32>,
    pub channel_layout: Option<String>,
    pub sample_rate: Option<i32>,
    pub video_range: Option<String>,
    pub is_default: bool,
    pub is_forced: bool,
}

/// A subtitle offered by the server's providers (OpenSubtitles etc.).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct RemoteSubtitle {
    pub id: String,
    pub provider_name: Option<String>,
    pub name: String,
    pub format: Option<String>,
    pub author: Option<String>,
    pub download_count: Option<i64>,
    pub is_hash_match: Option<bool>,
    pub community_rating: Option<f32>,
}

fn encode_segment(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Person {
    #[serde(deserialize_with = "de_id")]
    pub id: String,
    pub name: String,
    pub role: Option<String>,
    /// Actor, Director, Writer, GuestStar...
    #[serde(rename = "Type")]
    pub kind: Option<String>,
    pub primary_image_tag: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Item {
    #[serde(deserialize_with = "de_id")]
    pub id: String,
    pub name: String,
    #[serde(rename = "Type")]
    pub kind: String,
    pub overview: Option<String>,
    pub production_year: Option<i32>,
    pub run_time_ticks: Option<i64>,
    pub community_rating: Option<f32>,
    pub official_rating: Option<String>,
    pub series_name: Option<String>,
    #[serde(deserialize_with = "de_opt_id")]
    pub series_id: Option<String>,
    /// The series poster's tag, so a changed poster is a new URL (and not served from the picture cache).
    pub series_primary_image_tag: Option<String>,
    #[serde(deserialize_with = "de_opt_id")]
    pub season_id: Option<String>,
    pub parent_index_number: Option<i32>,
    pub index_number: Option<i32>,
    pub image_tags: HashMap<String, String>,
    pub backdrop_image_tags: Vec<String>,
    pub user_data: Option<UserData>,
    pub media_sources: Vec<MediaSource>,
    pub genres: Vec<String>,
    /// "Virtual" for an episode the server only knows about (not on disk: "display missing episodes").
    pub location_type: Option<String>,
    pub is_folder: bool,
    pub collection_type: Option<String>,
    pub media_type: Option<String>,
    /// Live TV: channel number, and program start/end (RFC 3339, UTC).
    pub number: Option<String>,
    pub start_date: Option<String>,
    pub end_date: Option<String>,
    #[serde(deserialize_with = "de_opt_id")]
    pub channel_id: Option<String>,
    pub channel_name: Option<String>,
    pub episode_title: Option<String>,
    /// Live TV programs: set when a recording (or a series rule) covers it.
    #[serde(deserialize_with = "de_opt_id")]
    pub timer_id: Option<String>,
    #[serde(deserialize_with = "de_opt_id")]
    pub series_timer_id: Option<String>,
    pub people: Vec<Person>,
    pub provider_ids: HashMap<String, String>,
    #[serde(deserialize_with = "de_opt_id")]
    pub parent_backdrop_item_id: Option<String>,
    pub parent_backdrop_image_tags: Vec<String>,
    pub premiere_date: Option<String>,
    /// When it was added to the library (Emby only sends it to `recently_added`). Sorts as text.
    pub date_created: Option<String>,
    #[serde(deserialize_with = "de_opt_id")]
    pub parent_logo_item_id: Option<String>,
    pub parent_logo_image_tag: Option<String>,
    pub chapters: Vec<Chapter>,
    /// Jellyfin: the seek-bar tile sheets it has made, by media source then width.
    pub trickplay: Option<HashMap<String, HashMap<String, Trickplay>>>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Trickplay {
    pub width: u32,
    pub height: u32,
    /// Pictures across and down one sheet.
    pub tile_width: u32,
    pub tile_height: u32,
    pub thumbnail_count: u32,
    /// Milliseconds between pictures.
    pub interval: u64,
}

impl Trickplay {
    /// (sheet number, x, y) of the picture for `secs`.
    pub fn place(&self, secs: f64) -> Option<(u32, u32, u32)> {
        let per_sheet = self.tile_width.checked_mul(self.tile_height).filter(|n| *n > 0)?;
        if self.interval == 0 || self.thumbnail_count == 0 {
            return None;
        }
        let n = ((secs.max(0.0) * 1000.0) as u64 / self.interval).min(u64::from(self.thumbnail_count - 1)) as u32;
        let cell = n % per_sheet;
        Some((n / per_sheet, cell % self.tile_width * self.width, cell / self.tile_width * self.height))
    }
}

/// A chapter; the server also stores intro / credits markers as chapters with a `MarkerType`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Chapter {
    pub start_position_ticks: i64,
    pub name: Option<String>,
    pub marker_type: Option<String>,
    /// Set when the server has taken pictures from this file.
    pub image_tag: Option<String>,
}

impl Chapter {
    fn marker(&self) -> String {
        self.marker_type.clone().or_else(|| self.name.clone()).unwrap_or_default().to_lowercase().replace([' ', '_', '-'], "")
    }
}

impl Item {
    /// (start, end) of the intro in seconds, when the server has marked one.
    pub fn intro(&self) -> Option<(f64, f64)> {
        let at = |m: &str| self.chapters.iter().find(|c| c.marker() == m).map(|c| c.start_position_ticks as f64 / 10_000_000.0);
        let (s, e) = (at("introstart")?, at("introend")?);
        (e > s).then_some((s, e))
    }

    /// Where the end credits begin, in seconds, when the server has marked it.
    pub fn credits_start(&self) -> Option<f64> {
        self.chapters.iter().find(|c| c.marker() == "creditsstart").map(|c| c.start_position_ticks as f64 / 10_000_000.0)
    }

    /// An episode listed by the server but not on disk.
    pub fn is_missing(&self) -> bool {
        self.location_type.as_deref() == Some("Virtual")
    }

    pub fn is_playable(&self) -> bool {
        !self.is_missing() && !self.is_folder && matches!(self.media_type.as_deref(), Some("Video") | Some("Audio"))
    }

    pub fn resume_ticks(&self) -> i64 {
        self.user_data.as_ref().map_or(0, |u| u.playback_position_ticks)
    }

    /// 0.0..=1.0, only when partially watched.
    pub fn progress(&self) -> f32 {
        let (Some(rt), Some(ud)) = (self.run_time_ticks, &self.user_data) else {
            return 0.0;
        };
        if rt <= 0 || ud.playback_position_ticks <= 0 {
            return 0.0;
        }
        (ud.playback_position_ticks as f64 / rt as f64).clamp(0.0, 1.0) as f32
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct ItemList {
    #[serde(default)]
    items: Vec<Item>,
    #[serde(default)]
    total_record_count: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageKind {
    Primary,
    Backdrop,
    Thumb,
    Logo,
}

/// What list views need: enough for cards and the next-episode lookups, without the heavy
/// per-item data (media sources, people) that the item page fetches.
/// The administrator's banner among a user's home sections.
fn banner_in(sections: &serde_json::Value) -> Option<String> {
    let list = sections.as_array().or_else(|| sections["Sections"].as_array())?;
    let banner = list.iter().find(|s| s["Id"] == "systembanner" || s["TextInfo"]["Id"] == "systembanner")?;
    Some(plain_text(banner["TextInfo"]["Text"].as_str()?)).filter(|t| !t.is_empty())
}

/// Text that may hold simple HTML, without the tags. Line breaks stay; a lone "<" is just text.
fn plain_text(html: &str) -> String {
    let mut out = String::new();
    let mut rest = html;
    while let Some(at) = rest.find('<') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let tag = rest[1..].starts_with(|c: char| c.is_ascii_alphabetic() || c == '/' || c == '!');
        match rest.find('>').filter(|_| tag) {
            Some(end) => {
                let name = rest[1..end].trim_start_matches('/').to_ascii_lowercase();
                let name = name.split(|c: char| !c.is_ascii_alphanumeric()).next().unwrap_or("");
                if name == "br" || (rest.starts_with("</") && matches!(name, "p" | "div" | "li" | "h1" | "h2" | "h3")) {
                    out.push('\n');
                }
                rest = &rest[end + 1..];
            }
            None => {
                out.push('<');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    for (code, c) in [("&nbsp;", " "), ("&lt;", "<"), ("&gt;", ">"), ("&quot;", "\""), ("&#39;", "'"), ("&apos;", "'"), ("&amp;", "&")] {
        out = out.replace(code, c);
    }
    let lines: Vec<&str> = out.lines().map(str::trim).collect();
    lines.join("\n").trim().to_string()
}

#[cfg(test)]
mod banner_tests {
    use super::{banner_in, plain_text};
    use serde_json::json;

    #[test]
    fn finds_the_banner_among_the_home_sections() {
        let banner = json!({"Id": "systembanner", "Name": "", "ViewType": "text", "SectionType": "text", "TextInfo": {"Id": "systembanner", "Text": "hello", "Level": "Info"}});
        let row = json!({"Id": "1", "Name": "My Media", "SectionType": "userviews"});
        assert_eq!(banner_in(&json!([banner, row])).as_deref(), Some("hello"));
        assert_eq!(banner_in(&json!({"Sections": [row, banner]})).as_deref(), Some("hello"));
        // not set, and text that is something else
        assert_eq!(banner_in(&json!([row])), None);
        assert_eq!(banner_in(&json!([{"Id": "x", "ViewType": "text", "TextInfo": {"Text": "Premiere"}}])), None);
    }

    #[test]
    fn banners_lose_their_tags_and_keep_their_lines() {
        assert_eq!(plain_text("  Server down 9pm\r\nBack at 10  "), "Server down 9pm\nBack at 10");
        assert_eq!(plain_text("<p>Hi <b>all</b> &amp; welcome</p><p>Films<br/>and <a href='x'>more</a></p>"), "Hi all & welcome\nFilms\nand more");
        assert_eq!(plain_text("I <3 films, 1 < 2 > 0"), "I <3 films, 1 < 2 > 0");
        assert_eq!(plain_text("<br> <p></p>"), "");
    }
}

const LIST_FIELDS: &str = "ProductionYear,UserData,RunTimeTicks,SeriesName,SeriesId,SeasonId,ParentIndexNumber,IndexNumber,CommunityRating,OfficialRating,ParentBackdropItemId,ParentBackdropImageTags";

/// What a search inside one library may find: titles, not the seasons, episodes and songs inside them.
const BROWSE_SEARCH_TYPES: &str = "Movie,Series,BoxSet,Video,MusicVideo,MusicArtist,MusicAlbum,Playlist,Book,AudioBook,Photo,PhotoAlbum,Trailer";

const FIELDS: &str = "Overview,UserData,ProductionYear,RunTimeTicks,SeriesName,SeriesId,SeasonId,ParentIndexNumber,IndexNumber,CommunityRating,OfficialRating,Genres,MediaSources,People,ParentBackdropItemId,ParentBackdropImageTags,PremiereDate,ParentLogoItemId,ParentLogoImageTag,ProviderIds,Chapters";

#[derive(Debug, Clone)]
pub struct LiveStream {
    pub url: String,
    pub source_id: String,
    pub live_stream_id: Option<String>,
}

pub const TICKS_PER_SEC: i64 = 10_000_000;

/// What this device is called on the server's dashboard (set once at start-up where the OS knows, e.g. the phone's model).
pub static DEVICE_NAME: std::sync::OnceLock<String> = std::sync::OnceLock::new();
/// Reported to the server in the auth header (shown on its dashboard).
pub const CLIENT_NAME: &str = "Emby Theater"; // the server only offers remote control to clients it recognises; "Foyer" broke it (0.21.0)
pub const CLIENT_VERSION: &str = env!("CARGO_PKG_VERSION");

/// This device's own name: `DEVICE_NAME`, the computer's name, or a plain description.
fn device_name() -> String {
    // Linux has no COMPUTERNAME; its name is in /etc/hostname.
    let hostname = || std::fs::read_to_string("/etc/hostname").ok().filter(|_| cfg!(target_os = "linux"));
    let own = DEVICE_NAME.get().cloned().or_else(|| std::env::var("COMPUTERNAME").ok()).or_else(hostname).map(|n| header_safe(&n)).unwrap_or_default();
    if !own.is_empty() {
        return own;
    }
    if cfg!(target_os = "android") { "Android device" } else if cfg!(target_os = "linux") { "Linux PC" } else { "Windows PC" }.into()
}

/// The name goes inside quotes in a request header, which takes plain characters only: any other would make every
/// request fail.
fn header_safe(name: &str) -> String {
    name.chars().filter(|c| (c.is_ascii_graphic() || *c == ' ') && !matches!(c, '"' | '\\' | ',')).collect::<String>().trim().to_string()
}

/// A phone's or TV's name from its maker and model: "samsung-SM-S921B", "Google-Chromecast".
pub fn model_name(maker: &str, model: &str) -> String {
    let (maker, model) = (maker.trim(), model.trim());
    let named = model.to_lowercase().starts_with(&maker.to_lowercase());
    let name = if maker.is_empty() || named { model.to_string() } else { format!("{maker}-{model}") };
    name.split_whitespace().collect::<Vec<_>>().join("-").trim_matches('-').to_string()
}

/// How to sort/filter a library listing.
#[derive(Debug, Clone, Default)]
pub struct Browse {
    pub sort_by: String,
    pub descending: bool,
    pub genre: Option<String>,
    /// "A".."Z", or "#" for titles starting with a non-letter.
    pub letter: Option<String>,
    /// Free-text search within the library.
    pub search: Option<String>,
    pub start: usize,
    pub limit: usize,
}

#[derive(Clone)]
pub struct Client {
    base: String,
    http: reqwest::Client,
    device_id: String,
    token: Option<String>,
    kind: Kind,
    /// Plex only: item duration in ms by rating key (timeline reports need it).
    plex_dur: std::sync::Arc<std::sync::Mutex<HashMap<String, i64>>>,
    /// Plex only: file path of the item fetched last (what the bandwidth test downloads).
    plex_part: std::sync::Arc<std::sync::Mutex<Option<String>>>,
}

impl Client {
    pub fn new(server: &str, device_id: impl Into<String>) -> Self {
        Self {
            base: normalize_server(server),
            http: reqwest::Client::builder()
                .connect_timeout(Duration::from_secs(8))
                .timeout(Duration::from_secs(30))
                .build()
                .expect("http client"),
            device_id: device_id.into(),
            token: None,
            kind: Kind::Emby,
            plex_dur: Default::default(),
            plex_part: Default::default(),
        }
    }

    pub fn with_kind(mut self, kind: Kind) -> Self {
        self.kind = kind;
        self
    }

    /// Emby serves its API under /emby; Jellyfin serves it at the root.
    fn pfx(&self) -> &'static str {
        if self.kind == Kind::Jellyfin { "" } else { "/emby" }
    }

    /// Makes a server-relative path (as delivered in media sources) absolute.
    fn abs(&self, rel: String) -> String {
        if rel.starts_with("http") {
            rel
        } else if rel.starts_with("/emby") {
            format!("{}{}", self.base, rel)
        } else {
            format!("{}{}{}", self.base, self.pfx(), rel)
        }
    }

    /// `abs` plus the access token, which is only added for this server: delivery and live TV URLs
    /// can point at third parties (an IPTV provider, say).
    fn authed(&self, rel: String, token: &str) -> String {
        let mut url = self.abs(rel);
        let ours = matches!((reqwest::Url::parse(&self.base), reqwest::Url::parse(&url)), (Ok(a), Ok(b)) if a.origin() == b.origin());
        if ours && !url.contains("api_key=") {
            url.push_str(if url.contains('?') { "&" } else { "?" });
            url.push_str(&format!("api_key={token}"));
        }
        url
    }

    pub fn kind(&self) -> Kind {
        self.kind
    }

    pub fn base(&self) -> &str {
        &self.base
    }

    pub fn with_token(mut self, token: impl Into<String>) -> Self {
        self.token = Some(token.into());
        self
    }

    pub fn token(&self) -> Option<&str> {
        self.token.as_deref()
    }

    fn auth_header(&self) -> String {
        let device = device_name();
        let mut h = format!(
            "MediaBrowser Client=\"{CLIENT_NAME}\", Device=\"{device}\", DeviceId=\"{}\", Version=\"{CLIENT_VERSION}\"",
            self.device_id
        );
        if let Some(t) = &self.token {
            h.push_str(&format!(", Token=\"{t}\""));
        }
        h
    }

    fn req(&self, m: reqwest::Method, path: &str) -> reqwest::RequestBuilder {
        let mut r = self
            .http
            .request(m, format!("{}{}{}", self.base, self.pfx(), path))
            .header("X-Emby-Authorization", self.auth_header())
            .header("Accept", "application/json");
        if let Some(t) = &self.token {
            r = r.header("X-Emby-Token", t);
        }
        r
    }

    async fn get<T: serde::de::DeserializeOwned>(&self, path: &str, q: &[(&str, &str)]) -> Result<T> {
        let started = std::time::Instant::now();
        let resp = self.req(reqwest::Method::GET, path).query(q).send().await;
        let keys: Vec<&str> = q.iter().map(|(k, _)| *k).collect();
        match resp {
            Ok(r) => {
                let status = r.status();
                log(&format!("GET {path} [{}] -> {} in {} ms", keys.join(","), status.as_u16(), started.elapsed().as_millis()));
                Ok(r.error_for_status()?.json().await?)
            }
            Err(e) => {
                let msg = e.to_string();
                log(&format!("GET {path} failed after {} ms: {msg}", started.elapsed().as_millis()));
                Err(e.into())
            }
        }
    }

    pub async fn login(&mut self, user: &str, password: &str) -> Result<User> {
        if self.kind == Kind::Plex {
            return self.plex_login(user, password).await;
        }
        let r: AuthResult = self
            .req(reqwest::Method::POST, "/Users/AuthenticateByName")
            .json(&serde_json::json!({ "Username": user, "Pw": password }))
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        self.token = Some(r.access_token);
        Ok(r.user)
    }

    /// Changes the signed-in user's password on Emby or Jellyfin. `current` may be empty: Emby lets an
    /// administrator (and an account with no password) skip it; otherwise the server asks for it. A Plex
    /// password belongs to the plex.tv account and is changed there.
    pub async fn change_password(&self, uid: &str, current: &str, new: &str) -> Result<()> {
        if self.kind == Kind::Plex {
            return Err(Error::Other("A Plex password is changed on plex.tv.".into()));
        }
        let resp = self
            .req(reqwest::Method::POST, &format!("/Users/{uid}/Password"))
            .json(&serde_json::json!({ "CurrentPw": current, "NewPw": new, "ResetPassword": false }))
            .send()
            .await?;
        let code = resp.status();
        log(&format!("POST /Users/{{id}}/Password -> {}", code.as_u16()));
        match code.as_u16() {
            200..=299 => Ok(()),
            // Emby answers 500 ("Invalid user or password entered") and Jellyfin 403 when the current one is wrong.
            401 | 403 | 500 if !current.is_empty() => Err(Error::Other("The current password isn't right.".into())),
            401 | 403 | 500 => Err(Error::Other("The server wants your current password to change it.".into())),
            _ => {
                let body = resp.text().await.unwrap_or_default();
                let body = body.trim();
                Err(Error::Other(if body.is_empty() || body.len() > 200 { format!("The server answered {code}.") } else { body.to_string() }))
            }
        }
    }

    /// Checks a saved token is still accepted.
    pub async fn validate(&self, user_id: &str) -> Result<User> {
        if self.kind == Kind::Plex {
            return self.plex_validate(user_id).await;
        }
        self.get(&format!("/Users/{user_id}"), &[]).await
    }

    /// Tells the server this client can be remote-controlled (enables Pause/Stop/Message
    /// buttons on the dashboard).
    pub async fn post_capabilities(&self) -> Result<()> {
        if self.kind == Kind::Plex {
            return Ok(());
        }
        self.req(reqwest::Method::POST, "/Sessions/Capabilities/Full")
            .json(&serde_json::json!({
                "PlayableMediaTypes": ["Audio", "Video"],
                "SupportedCommands": ["DisplayMessage", "SetVolume", "Mute", "Unmute", "ToggleMute", "SetAudioStreamIndex", "SetSubtitleStreamIndex", "GoHome", "DisplayContent"],
                "SupportsMediaControl": true,
                "SupportsPersistentIdentifier": true,
            }))
            .send()
            .await?
            .error_for_status()?;
        Ok(())
    }

    /// The address the server really answers on. One saved as http:// may send every request on to https:// (Caddy does
    /// so even on the same port); ordinary requests follow that by themselves, a WebSocket does not.
    pub(crate) async fn reached_base(&self) -> String {
        if !self.base.starts_with("http://") {
            return self.base.clone();
        }
        let path = format!("{}/System/Info/Public", self.pfx());
        match self.http.get(format!("{}{path}", self.base)).send().await {
            Ok(r) => r.url().as_str().strip_suffix(&path).map_or_else(|| self.base.clone(), str::to_string),
            Err(_) => self.base.clone(),
        }
    }

    /// `base`: from `reached_base`.
    pub(crate) fn websocket_url(&self, base: &str) -> Option<String> {
        let token = self.token.as_deref()?;
        let base = base.replacen("https://", "wss://", 1).replacen("http://", "ws://", 1);
        Some(format!("{base}/{}?api_key={token}&deviceId={}", if self.kind == Kind::Jellyfin { "socket" } else { "embywebsocket" }, self.device_id))
    }

    pub async fn set_played(&self, uid: &str, item: &str, played: bool) -> Result<()> {
        if self.kind == Kind::Plex {
            return self.plex_set_played(item, played).await;
        }
        let m = if played { reqwest::Method::POST } else { reqwest::Method::DELETE };
        self.req(m, &format!("/Users/{uid}/PlayedItems/{item}")).send().await?.error_for_status()?;
        Ok(())
    }

    pub async fn set_favorite(&self, uid: &str, item: &str, fav: bool) -> Result<()> {
        if self.kind == Kind::Plex {
            return self.plex_set_favorite(item, fav).await;
        }
        let m = if fav { reqwest::Method::POST } else { reqwest::Method::DELETE };
        self.req(m, &format!("/Users/{uid}/FavoriteItems/{item}")).send().await?.error_for_status()?;
        Ok(())
    }

    pub async fn logout(&self) {
        if self.kind == Kind::Plex {
            return; // the Plex token is the user's account token: never revoke it
        }
        let _ = self.req(reqwest::Method::POST, "/Sessions/Logout").send().await;
    }

    pub async fn views(&self, uid: &str) -> Result<Vec<Item>> {
        if self.kind == Kind::Plex {
            return self.plex_views().await;
        }
        Ok(self.get::<ItemList>(&format!("/Users/{uid}/Views"), &[]).await?.items)
    }

    /// The message an Emby administrator set for the home screen (Settings > General, Emby 4.10 and later), as plain
    /// text. None when it is empty, and on servers without one. The setting itself is in the server's configuration;
    /// everyone gets it as one of their home sections.
    pub async fn home_banner(&self, uid: &str) -> Result<Option<String>> {
        if self.kind != Kind::Emby {
            return Ok(None);
        }
        Ok(banner_in(&self.get(&format!("/Users/{uid}/HomeSections"), &[]).await?))
    }

    pub async fn resume(&self, uid: &str) -> Result<Vec<Item>> {
        if self.kind == Kind::Plex {
            return self.plex_on_deck(true).await;
        }
        Ok(self
            .get::<ItemList>(
                &format!("/Users/{uid}/Items/Resume"),
                &[("Limit", "16"), ("Recursive", "true"), ("MediaTypes", "Video"), ("Fields", LIST_FIELDS)],
            )
            .await?
            .items)
    }

    pub async fn next_up(&self, uid: &str) -> Result<Vec<Item>> {
        if self.kind == Kind::Plex {
            return self.plex_on_deck(false).await;
        }
        Ok(self
            .get::<ItemList>("/Shows/NextUp", &[("UserId", uid), ("Limit", "60"), ("EnableTotalRecordCount", "false"), ("Fields", LIST_FIELDS)])
            .await?
            .items)
    }

    pub async fn latest(&self, uid: &str, parent: &str) -> Result<Vec<Item>> {
        if self.kind == Kind::Plex {
            return self.plex_latest(parent).await;
        }
        self.get(
            &format!("/Users/{uid}/Items/Latest"),
            &[("ParentId", parent), ("Limit", "20"), ("Fields", LIST_FIELDS)],
        )
        .await
    }

    /// The newest movies and episodes on the server, newest first, each with its `date_created`.
    pub async fn recently_added(&self, uid: &str) -> Result<Vec<Item>> {
        if self.kind == Kind::Plex {
            return self.plex_recently_added().await;
        }
        let fields = format!("{LIST_FIELDS},DateCreated");
        Ok(self
            .get::<ItemList>(
                &format!("/Users/{uid}/Items"),
                &[
                    ("IncludeItemTypes", "Movie,Episode"),
                    ("Recursive", "true"),
                    ("ExcludeLocationTypes", "Virtual"),
                    ("SortBy", "DateCreated"),
                    ("SortOrder", "Descending"),
                    ("Limit", "100"),
                    ("Fields", &fields),
                ],
            )
            .await?
            .items)
    }

    pub async fn children(&self, uid: &str, parent: &str, limit: u32) -> Result<Vec<Item>> {
        if self.kind == Kind::Plex {
            return self.plex_children(parent, limit).await;
        }
        let limit = limit.to_string();
        Ok(self
            .get::<ItemList>(
                &format!("/Users/{uid}/Items"),
                &[
                    ("ParentId", parent),
                    ("SortBy", "SortName"),
                    ("SortOrder", "Ascending"),
                    ("Limit", &limit),
                    ("Fields", LIST_FIELDS),
                ],
            )
            .await?
            .items)
    }

    /// Everything the user has favourited.
    pub async fn favorites(&self, uid: &str, limit: u32) -> Result<Vec<Item>> {
        if self.kind == Kind::Plex {
            return self.plex_favorites(limit).await;
        }
        let limit = limit.to_string();
        Ok(self
            .get::<ItemList>(
                &format!("/Users/{uid}/Items"),
                &[("Filters", "IsFavorite"), ("Recursive", "true"), ("SortBy", "SortName"), ("SortOrder", "Ascending"), ("Limit", &limit), ("Fields", LIST_FIELDS)],
            )
            .await?
            .items)
    }

    pub async fn item(&self, uid: &str, id: &str) -> Result<Item> {
        if self.kind == Kind::Plex {
            return self.plex_item(id).await;
        }
        self.get(&format!("/Users/{uid}/Items/{id}"), &[("Fields", FIELDS)]).await
    }

    /// The item exactly as the server sends it, so a download can keep it for offline browsing.
    pub async fn item_raw(&self, uid: &str, id: &str) -> Result<serde_json::Value> {
        self.get(&format!("/Users/{uid}/Items/{id}"), &[("Fields", FIELDS)]).await
    }

    /// URL of the original file (Emby / Jellyfin only).
    pub fn download_url(&self, item_id: &str) -> Option<String> {
        if self.kind == Kind::Plex {
            return None;
        }
        Some(format!("{}{}/Items/{}/Download?api_key={}&DeviceId={}", self.base, self.pfx(), item_id, self.token.as_deref()?, self.device_id))
    }

    /// Streams `url` into `path`, calling `progress(done, total)` as it goes. Stops early (and
    /// removes the partial file) when `cancelled()` turns true.
    pub async fn download_to(&self, url: &str, path: &std::path::Path, progress: impl Fn(u64, u64), cancelled: impl Fn() -> bool) -> Result<bool> {
        use std::io::Write;
        // Resume a partial file left by a dropped connection; a server that ignores Range sends it all again.
        let have = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
        let mut req = self.http.get(url).timeout(Duration::from_secs(12 * 3600));
        if have > 0 {
            req = req.header(reqwest::header::RANGE, format!("bytes={have}-"));
        }
        // Wait in short slices so Cancel works even while a slow server sends nothing. A connection that goes quiet
        // (a network switch, a sleeping laptop) is given up after STALL, so the caller's retry resumes it.
        const STALL: Duration = Duration::from_secs(60);
        let send = req.send();
        tokio::pin!(send);
        let asked = std::time::Instant::now();
        let resp = loop {
            tokio::select! {
                r = &mut send => break r?,
                _ = tokio::time::sleep(Duration::from_secs(1)) => {
                    if cancelled() { return Ok(false) }
                    if asked.elapsed() > STALL * 5 { return Err(Error::Other("the server didn't start sending the file".into())) }
                }
            }
        };
        if resp.status() == reqwest::StatusCode::RANGE_NOT_SATISFIABLE && have > 0 {
            // The partial file doesn't fit what the server has now: drop it so the retry starts fresh.
            let _ = std::fs::remove_file(path);
            return Err(Error::Other("the partial download no longer matches the file; starting again".into()));
        }
        let mut resp = resp.error_for_status()?;
        let resumed = have > 0 && resp.status() == reqwest::StatusCode::PARTIAL_CONTENT;
        let mut done = if resumed { have } else { 0 };
        let total = resp.content_length().map(|l| l + done).unwrap_or(0);
        let raw = if resumed { std::fs::OpenOptions::new().append(true).open(path)? } else { std::fs::File::create(path)? };
        // Fewer, larger writes; what is buffered is still written out if the connection drops, so resuming stays exact.
        let mut file = std::io::BufWriter::with_capacity(1 << 20, raw);
        let mut last_data = std::time::Instant::now();
        let mut reported = done;
        loop {
            let chunk = tokio::select! {
                c = resp.chunk() => c?,
                _ = tokio::time::sleep(Duration::from_secs(1)) => {
                    if cancelled() {
                        drop(file);
                        let _ = std::fs::remove_file(path);
                        return Ok(false);
                    }
                    if last_data.elapsed() > STALL {
                        file.flush()?;
                        return Err(Error::Other("the connection stopped sending data".into()));
                    }
                    continue;
                }
            };
            let Some(chunk) = chunk else { break };
            if cancelled() {
                drop(file);
                let _ = std::fs::remove_file(path);
                return Ok(false);
            }
            last_data = std::time::Instant::now();
            file.write_all(&chunk)?;
            done += chunk.len() as u64;
            if done - reported >= 256 * 1024 {
                reported = done;
                progress(done, total);
            }
        }
        file.flush()?;
        progress(done, total);
        Ok(true)
    }

    // ---- server administration (admin users)

    pub async fn system_info(&self) -> Result<SystemInfo> {
        if self.kind == Kind::Plex {
            return self.plex_system_info().await;
        }
        self.get("/System/Info", &[]).await
    }

    pub async fn sessions(&self) -> Result<Vec<Session>> {
        if self.kind == Kind::Plex {
            return self.plex_sessions().await;
        }
        self.get("/Sessions", &[("ActiveWithinSeconds", "960")]).await
    }

    /// This device as the server knows it (more than once if it signed in under another app name).
    pub(crate) async fn own_sessions(&self) -> Result<Vec<Session>> {
        self.get("/Sessions", &[("DeviceId", &self.device_id)]).await
    }

    /// command: Pause | Unpause | Stop
    pub async fn session_playstate(&self, session: &str, command: &str) -> Result<()> {
        if self.kind == Kind::Plex {
            return if command == "Stop" { self.plex_terminate(session).await } else { Ok(()) };
        }
        self.req(reqwest::Method::POST, &format!("/Sessions/{session}/Playing/{command}"))
            .send()
            .await?
            .error_for_status()?;
        Ok(())
    }

    /// Starts an item on another signed-in app ("cast" to it) at a position.
    pub async fn session_play(&self, session: &str, item: &str, start_ticks: i64) -> Result<()> {
        self.req(reqwest::Method::POST, &format!("/Sessions/{session}/Playing?PlayCommand=PlayNow&ItemIds={item}&StartPositionTicks={start_ticks}"))
            .send()
            .await?
            .error_for_status()?;
        Ok(())
    }

    pub fn device_id(&self) -> &str {
        &self.device_id
    }

    /// Seek a remote session to a position.
    pub async fn session_seek(&self, session: &str, ticks: i64) -> Result<()> {
        self.req(reqwest::Method::POST, &format!("/Sessions/{session}/Playing/Seek?SeekPositionTicks={ticks}"))
            .send()
            .await?
            .error_for_status()?;
        Ok(())
    }

    pub async fn session_message(&self, session: &str, header: &str, text: &str) -> Result<()> {
        self.req(reqwest::Method::POST, &format!("/Sessions/{session}/Message"))
            .json(&serde_json::json!({ "Header": header, "Text": text, "TimeoutMs": 15000 }))
            .send()
            .await?
            .error_for_status()?;
        Ok(())
    }

    pub async fn scheduled_tasks(&self) -> Result<Vec<Task>> {
        if self.kind == Kind::Plex {
            return self.plex_tasks().await;
        }
        self.get("/ScheduledTasks", &[("IsHidden", "false")]).await
    }

    pub async fn start_task(&self, id: &str) -> Result<()> {
        if self.kind == Kind::Plex {
            return self.plex_task(id, true).await;
        }
        self.req(reqwest::Method::POST, &format!("/ScheduledTasks/Running/{id}")).send().await?.error_for_status()?;
        Ok(())
    }

    pub async fn stop_task(&self, id: &str) -> Result<()> {
        if self.kind == Kind::Plex {
            return self.plex_task(id, false).await;
        }
        self.req(reqwest::Method::DELETE, &format!("/ScheduledTasks/Running/{id}")).send().await?.error_for_status()?;
        Ok(())
    }

    pub async fn library_refresh(&self) -> Result<()> {
        if self.kind == Kind::Plex {
            return self.plex_refresh_all().await;
        }
        self.req(reqwest::Method::POST, "/Library/Refresh").send().await?.error_for_status()?;
        Ok(())
    }

    pub async fn virtual_folders(&self) -> Result<Vec<VirtualFolder>> {
        if self.kind == Kind::Plex {
            return self.plex_folders().await;
        }
        self.get("/Library/VirtualFolders", &[]).await
    }

    pub async fn activity(&self, limit: u32) -> Result<Vec<ActivityEntry>> {
        if self.kind == Kind::Plex {
            return self.plex_activity(limit).await;
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "PascalCase")]
        struct L {
            #[serde(default)]
            items: Vec<ActivityEntry>,
        }
        let limit = limit.to_string();
        Ok(self.get::<L>("/System/ActivityLog/Entries", &[("StartIndex", "0"), ("Limit", &limit)]).await?.items)
    }

    /// kind: Restart | Shutdown
    pub async fn server_power(&self, kind: &str) -> Result<()> {
        self.req(reqwest::Method::POST, &format!("/System/{kind}")).send().await?.error_for_status()?;
        Ok(())
    }

    // ---- subtitles

    /// Searches the server's subtitle providers. `lang` is an ISO 639-2 code such as "eng".
    pub async fn search_subtitles(&self, item_id: &str, lang: &str) -> Result<Vec<RemoteSubtitle>> {
        if self.kind == Kind::Plex {
            return self.plex_search_subs(item_id, lang).await;
        }
        self.get(&format!("/Items/{item_id}/RemoteSearch/Subtitles/{lang}"), &[("IsPerfectMatch", "false")]).await
    }

    /// Downloads a provider subtitle onto the item (stored by the server).
    pub async fn download_subtitle(&self, item_id: &str, subtitle_id: &str) -> Result<()> {
        if self.kind == Kind::Plex {
            return self.plex_download_sub(item_id, subtitle_id).await;
        }
        self.req(reqwest::Method::POST, &format!("/Items/{item_id}/RemoteSearch/Subtitles/{}", encode_segment(subtitle_id)))
            .send()
            .await?
            .error_for_status()?;
        Ok(())
    }

    /// URL mpv can load for an external subtitle stream of an item.
    pub fn subtitle_url(&self, item_id: &str, source_id: &str, st: &MediaStream) -> Option<String> {
        if self.kind == Kind::Plex {
            return self.plex_subtitle_url(st);
        }
        let token = self.token.as_deref()?;
        let ext = match st.codec.as_deref().unwrap_or("srt") {
            "subrip" | "srt" => "srt",
            "ass" | "ssa" => "ass",
            "webvtt" | "vtt" => "vtt",
            other if st.is_external => other,
            _ => "srt", // the server converts embedded text subtitles on request
        };
        let rel = st
            .delivery_url
            .clone()
            .unwrap_or_else(|| format!("/Videos/{item_id}/{source_id}/Subtitles/{}/Stream.{ext}", st.index));
        Some(self.authed(rel, token))
    }

    // ---- Live TV

    pub async fn live_channels(&self, uid: &str, limit: u32) -> Result<Vec<Item>> {
        if self.kind == Kind::Plex {
            return Ok(vec![]);
        }
        let limit = limit.to_string();
        Ok(self
            .get::<ItemList>("/LiveTv/Channels", &[("UserId", uid), ("Limit", &limit), ("AddCurrentProgram", "false")])
            .await?
            .items)
    }

    /// Programs overlapping [from, to] (RFC 3339 UTC) for the given channels.
    pub async fn live_programs(&self, uid: &str, channels: &[String], from: &str, to: &str) -> Result<Vec<Item>> {
        if self.kind == Kind::Plex {
            return Ok(vec![]);
        }
        let ids = channels.join(",");
        Ok(self
            .get::<ItemList>(
                "/LiveTv/Programs",
                &[
                    ("UserId", uid),
                    ("ChannelIds", &ids),
                    ("MinEndDate", from),
                    ("MaxStartDate", to),
                    ("SortBy", "StartDate"),
                    ("EnableTotalRecordCount", "false"),
                    ("Limit", "4000"),
                ],
            )
            .await?
            .items)
    }

    /// Asks the server for the item's playback info. For a file it has not analysed yet this makes it analyse the
    /// file now, which the server's own apps do before every play; its transcoder stalls on such a file otherwise.
    /// Returns the sources with their streams filled in (empty on Plex, or if the server can't say).
    pub async fn probe_sources(&self, uid: &str, id: &str) -> Vec<MediaSource> {
        if self.kind == Kind::Plex {
            return Vec::new();
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "PascalCase")]
        struct Info {
            #[serde(default)]
            media_sources: Vec<MediaSource>,
        }
        let r = self
            .req(reqwest::Method::POST, &format!("/Items/{id}/PlaybackInfo"))
            .query(&[("UserId", uid), ("StartTimeTicks", "0"), ("IsPlayback", "true"), ("MaxStreamingBitrate", "200000000")])
            .json(&serde_json::json!({ "DeviceProfile": { "Name": CLIENT_NAME, "MaxStreamingBitrate": 200000000, "DirectPlayProfiles": [], "TranscodingProfiles": [{ "Container": "ts", "Type": "Video", "Protocol": "hls", "Context": "Streaming", "VideoCodec": "h264", "AudioCodec": "aac,mp3" }], "SubtitleProfiles": [] } }))
            .send()
            .await;
        match r {
            Ok(r) => match r.error_for_status() {
                Ok(r) => r.json::<Info>().await.map(|i| i.media_sources).unwrap_or_default(),
                Err(_) => Vec::new(),
            },
            Err(_) => Vec::new(),
        }
    }

    /// The server's own transcode (or stream) URL for a source from `probe_sources`, with our token on it.
    pub fn server_stream_url(&self, src: &MediaSource) -> Option<String> {
        let token = self.token.as_deref()?;
        let rel = src.transcoding_url.clone().or_else(|| src.direct_stream_url.clone())?;
        Some(self.authed(rel, token))
    }

    /// Opens a live channel and returns a playable URL (direct stream, else the server's HLS).
    pub async fn open_live(&self, uid: &str, channel_id: &str) -> Result<LiveStream> {
        if self.kind == Kind::Plex {
            return Err(Error::Other("Live TV isn't supported on Plex.".into()));
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "PascalCase")]
        struct Info {
            #[serde(default)]
            media_sources: Vec<MediaSource>,
        }
        let info: Info = self
            .req(reqwest::Method::POST, &format!("/Items/{channel_id}/PlaybackInfo"))
            .query(&[
                ("UserId", uid),
                ("StartTimeTicks", "0"),
                ("IsPlayback", "true"),
                ("AutoOpenLiveStream", "true"),
                ("MaxStreamingBitrate", "200000000"),
            ])
            .json(&serde_json::json!({
                "DeviceProfile": {
                    "Name": CLIENT_NAME,
                    "MaxStreamingBitrate": 200000000,
                    "DirectPlayProfiles": [{ "Type": "Video" }, { "Type": "Audio" }],
                    "TranscodingProfiles": [{
                        "Container": "ts", "Type": "Video", "Protocol": "hls", "Context": "Streaming",
                        "VideoCodec": "h264,hevc", "AudioCodec": "aac,ac3,eac3,mp3"
                    }],
                    "SubtitleProfiles": [],
                }
            }))
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        let src = info.media_sources.into_iter().next().ok_or_else(|| Error::Other("channel returned no stream".into()))?;
        let token = self.token.as_deref().ok_or(Error::NoSession)?;
        let rel = src
            .direct_stream_url
            .clone()
            .or_else(|| src.transcoding_url.clone())
            .ok_or_else(|| Error::Other("server offered no stream URL".into()))?;
        let url = self.authed(rel, token);
        Ok(LiveStream { url, source_id: src.id, live_stream_id: src.live_stream_id })
    }

    pub async fn close_live(&self, live_stream_id: &str) {
        let _ = self
            .req(reqwest::Method::POST, "/LiveStreams/Close")
            .json(&serde_json::json!({ "LiveStreamId": live_stream_id }))
            .send()
            .await;
    }

    /// A sorted/filtered page of a library. Returns the items and the total match count.
    pub async fn browse(&self, uid: &str, parent: &str, b: &Browse) -> Result<(Vec<Item>, usize)> {
        if self.kind == Kind::Plex {
            return self.plex_browse(parent, b).await;
        }
        let (start, limit) = (b.start.to_string(), b.limit.to_string());
        let mut q: Vec<(&str, &str)> = vec![
            ("ParentId", parent),
            ("SortBy", &b.sort_by),
            ("SortOrder", if b.descending { "Descending" } else { "Ascending" }),
            ("StartIndex", &start),
            ("Limit", &limit),
            ("Fields", LIST_FIELDS),
        ];
        if let Some(g) = &b.genre {
            q.push(("Genres", g));
        }
        if let Some(t) = b.search.as_deref().filter(|t| !t.is_empty()) {
            // Without Recursive the server lists the library's own folder and pays no attention to the search text.
            q.push(("SearchTerm", t));
            q.push(("Recursive", "true"));
            q.push(("IncludeItemTypes", BROWSE_SEARCH_TYPES));
        }
        match b.letter.as_deref() {
            Some("#") => q.push(("NameLessThan", "A")),
            Some(l) => q.push(("NameStartsWith", l)),
            None => {}
        }
        let r = self.get::<ItemList>(&format!("/Users/{uid}/Items"), &q).await?;
        let total = r.total_record_count.max(r.items.len());
        Ok((r.items, total))
    }

    /// Genre names present in a library.
    pub async fn genres(&self, uid: &str, parent: &str) -> Result<Vec<String>> {
        if self.kind == Kind::Plex {
            return self.plex_genres(parent).await;
        }
        Ok(self
            .get::<ItemList>("/Genres", &[("UserId", uid), ("ParentId", parent), ("SortBy", "SortName"), ("SortOrder", "Ascending")])
            .await?
            .items
            .into_iter()
            .map(|g| g.name)
            .collect())
    }

    /// Saved position in ticks. Cross-checks the Continue Watching list in case the item
    /// response doesn't carry the position.
    pub async fn saved_position(&self, uid: &str, item: &Item) -> i64 {
        let p = item.resume_ticks();
        if p > 0 {
            return p;
        }
        match self.resume(uid).await {
            Ok(list) => list.into_iter().find(|r| r.id == item.id).map_or(0, |r| r.resume_ticks()),
            Err(_) => 0,
        }
    }

    /// Random Movies and Series that have a poster (for the login backdrop).
    pub async fn random_items(&self, uid: &str, limit: u32) -> Result<Vec<Item>> {
        if self.kind == Kind::Plex {
            return self.plex_random(limit).await;
        }
        let limit = limit.to_string();
        Ok(self
            .get::<ItemList>(
                &format!("/Users/{uid}/Items"),
                &[
                    ("Recursive", "true"),
                    ("IncludeItemTypes", "Movie,Series"),
                    ("SortBy", "Random"),
                    ("Limit", &limit),
                    ("ImageTypes", "Primary"),
                    ("Fields", "ProductionYear"),
                ],
            )
            .await?
            .items)
    }

    /// Random movies and series of one genre.
    pub async fn random_in_genre(&self, uid: &str, genre: &str, limit: u32) -> Result<Vec<Item>> {
        if self.kind == Kind::Plex {
            return self.plex_random_in_genre(genre, limit).await;
        }
        let limit = limit.to_string();
        let q = [("Recursive", "true"), ("IncludeItemTypes", "Movie,Series"), ("Genres", genre), ("SortBy", "Random"), ("Limit", &limit), ("Fields", LIST_FIELDS)];
        Ok(self.get::<ItemList>(&format!("/Users/{uid}/Items"), &q).await?.items)
    }

    /// The movies and series the user has watched (any episode of a series counts) or favourited, with their genres.
    pub async fn watched_and_favourites(&self, uid: &str) -> Result<Vec<Item>> {
        const EACH: usize = 40;
        let title = |i: &Item| matches!(i.kind.as_str(), "Movie" | "Series");
        if self.kind == Kind::Plex {
            let (favs, watched) = tokio::join!(self.plex_favorites(EACH as u32), self.plex_watched(EACH as u32));
            let mut out = favs?;
            for i in watched? {
                if !out.iter().any(|o| o.id == i.id) {
                    out.push(i);
                }
            }
            out.retain(title);
            return Ok(out);
        }
        let path = format!("/Users/{uid}/Items");
        let played = |kind: &'static str, limit: &'static str| {
            let path = path.clone();
            async move {
                let q = [("Recursive", "true"), ("Filters", "IsPlayed"), ("IncludeItemTypes", kind), ("SortBy", "DatePlayed"), ("SortOrder", "Descending"), ("Limit", limit), ("Fields", "SeriesId")];
                self.get::<ItemList>(&path, &q).await
            }
        };
        // Many episodes: a few evenings of one series would otherwise be all there is.
        let (favs, movies, episodes) = tokio::join!(self.favorites(uid, 200), played("Movie", "40"), played("Episode", "300"));
        let mut ids: Vec<String> = Vec::new();
        for list in [favs?, movies?.items, episodes?.items] {
            let mut new = 0;
            for i in list {
                let id = if title(&i) { Some(i.id) } else { i.series_id };
                if let Some(id) = id.filter(|id| new < EACH && !ids.contains(id)) {
                    ids.push(id);
                    new += 1;
                }
            }
        }
        let mut out = Vec::new();
        for some in ids.chunks(EACH) {
            let some = some.join(",");
            let fields = format!("{LIST_FIELDS},Genres");
            out.extend(self.get::<ItemList>(&path, &[("Ids", &some), ("Fields", &fields)]).await?.items);
        }
        out.retain(title);
        Ok(out)
    }

    /// Movies and series a person appears in.
    pub async fn person_items(&self, uid: &str, person: &str) -> Result<Vec<Item>> {
        if self.kind == Kind::Plex {
            return self.plex_person_items(person).await;
        }
        Ok(self
            .get::<ItemList>(
                &format!("/Users/{uid}/Items"),
                &[("PersonIds", person), ("Recursive", "true"), ("IncludeItemTypes", "Movie,Series"), ("SortBy", "ProductionYear,SortName"), ("SortOrder", "Descending"), ("Limit", "300"), ("Fields", LIST_FIELDS)],
            )
            .await?
            .items)
    }

    /// Items similar to this one (for "More like this").
    pub async fn similar(&self, uid: &str, id: &str, limit: u32) -> Result<Vec<Item>> {
        if self.kind == Kind::Plex {
            return self.plex_similar(id, limit).await;
        }
        let limit = limit.to_string();
        Ok(self
            .get::<ItemList>(&format!("/Items/{id}/Similar"), &[("UserId", uid), ("Limit", &limit), ("Fields", LIST_FIELDS)])
            .await?
            .items)
    }

    /// The episode that follows `episode_id` in its series (crossing into the next season).
    pub async fn episode_after(&self, uid: &str, series: &str, season: Option<&str>, episode_id: &str) -> Option<Item> {
        if self.kind == Kind::Plex {
            let eps = self.plex_series_episodes(series).await.ok()?;
            let pos = eps.iter().position(|e| e.id == episode_id)?;
            return eps.into_iter().nth(pos + 1);
        }
        let pick = |list: Vec<Item>| -> Option<Item> {
            let pos = list.iter().position(|e| e.id == episode_id)?;
            list.into_iter().skip(pos + 1).find(|e| !e.is_missing())
        };
        if let Ok(r) = self
            .get::<ItemList>(
                &format!("/Shows/{series}/Episodes"),
                &[("UserId", uid), ("StartItemId", episode_id), ("IsMissing", "false"), ("Limit", "2"), ("Fields", LIST_FIELDS)],
            )
            .await
        {
            if let Some(next) = pick(r.items) {
                return Some(next);
            }
        }
        // Fallback: the rest of the same season.
        let season = season?;
        pick(self.episodes(uid, series, season).await.ok()?)
    }

    /// Finds a movie / series in the library by its TMDB id (for "open in library").
    pub async fn find_by_tmdb(&self, uid: &str, kind: &str, tmdb: i64) -> Option<String> {
        if self.kind == Kind::Plex {
            return self.plex_find_by_tmdb(kind, tmdb).await;
        }
        let types = if kind == "tv" { "Series" } else { "Movie" };
        let pid = format!("tmdb.{tmdb}");
        let r = self
            .get::<ItemList>(
                &format!("/Users/{uid}/Items"),
                &[("AnyProviderIdEquals", pid.as_str()), ("Recursive", "true"), ("IncludeItemTypes", types), ("Limit", "1")],
            )
            .await
            .ok()?;
        r.items.into_iter().next().map(|i| i.id)
    }

    /// Every episode of a series, across all seasons.
    pub async fn series_episodes(&self, uid: &str, series: &str) -> Result<Vec<Item>> {
        if self.kind == Kind::Plex {
            return self.plex_series_episodes(series).await;
        }
        Ok(self
            .get::<ItemList>(&format!("/Shows/{series}/Episodes"), &[("UserId", uid), ("IsMissing", "false"), ("Fields", LIST_FIELDS)])
            .await?
            .items
            .into_iter()
            .filter(|i| !i.is_missing())
            .collect())
    }

    pub async fn seasons(&self, uid: &str, series: &str) -> Result<Vec<Item>> {
        if self.kind == Kind::Plex {
            return self.plex_children_of(series).await;
        }
        Ok(self
            .get::<ItemList>(&format!("/Shows/{series}/Seasons"), &[("UserId", uid), ("Fields", LIST_FIELDS)])
            .await?
            .items)
    }

    pub async fn episodes(&self, uid: &str, series: &str, season: &str) -> Result<Vec<Item>> {
        if self.kind == Kind::Plex {
            return self.plex_children_of(season).await;
        }
        Ok(self
            .get::<ItemList>(
                &format!("/Shows/{series}/Episodes"),
                &[("UserId", uid), ("SeasonId", season), ("Fields", &format!("{LIST_FIELDS},Overview"))],
            )
            .await?
            .items)
    }

    /// One page of a genre across the libraries, and how many there are in all.
    pub async fn genre_page(&self, uid: &str, genre: &str, kind: &str, start: usize, limit: usize) -> Result<(Vec<Item>, usize)> {
        if self.kind == Kind::Plex {
            // Plex is asked section by section (already capped per section): it all comes in the first page.
            if start > 0 {
                return Ok((Vec::new(), start));
            }
            let all = self.plex_by_genre(genre, kind).await?;
            let n = all.len();
            return Ok((all, n));
        }
        let (start, limit) = (start.to_string(), limit.to_string());
        let r = self
            .get::<ItemList>(
                &format!("/Users/{uid}/Items"),
                &[("Recursive", "true"), ("IncludeItemTypes", kind), ("Genres", genre), ("SortBy", "SortName"), ("StartIndex", &start), ("Limit", &limit), ("Fields", LIST_FIELDS)],
            )
            .await?;
        let total = r.total_record_count.max(r.items.len());
        Ok((r.items, total))
    }

    /// Newest by air / release date (not by when it reached the server). `today` is YYYY-MM-DD.
    pub async fn recently_released(&self, uid: &str, today: &str) -> Result<Vec<Item>> {
        if self.kind == Kind::Plex {
            return self.plex_recently_released(today).await;
        }
        Ok(self
            .get::<ItemList>(
                &format!("/Users/{uid}/Items"),
                &[
                    ("Recursive", "true"),
                    ("IncludeItemTypes", "Movie,Series"),
                    ("SortBy", "PremiereDate"),
                    ("SortOrder", "Descending"),
                    ("MaxPremiereDate", today),
                    ("Limit", "24"),
                    ("Fields", LIST_FIELDS),
                ],
            )
            .await?
            .items)
    }

    pub async fn search(&self, uid: &str, term: &str) -> Result<Vec<Item>> {
        if self.kind == Kind::Plex {
            return self.plex_search(term).await;
        }
        Ok(self
            .get::<ItemList>(
                &format!("/Users/{uid}/Items"),
                &[
                    ("SearchTerm", term),
                    ("Recursive", "true"),
                    ("IncludeItemTypes", "Movie,Series,Episode,BoxSet,Audio,MusicAlbum,MusicArtist"),
                    ("Limit", "60"),
                    ("Fields", LIST_FIELDS),
                ],
            )
            .await?
            .items)
    }

    /// Image URL sized server-side. Returns None if the item has no such image. A missing
    /// backdrop falls back to the parent's (an episode uses its series' backdrop).
    pub fn image_url(&self, item: &Item, kind: ImageKind, max_width: u32) -> Option<String> {
        if self.kind == Kind::Plex {
            return self.plex_image_url(item, kind, max_width);
        }
        let (owner, path, tag) = match kind {
            ImageKind::Primary => (item.id.clone(), "Primary", item.image_tags.get("Primary")?.clone()),
            ImageKind::Thumb => (item.id.clone(), "Thumb", item.image_tags.get("Thumb")?.clone()),
            ImageKind::Logo => match item.image_tags.get("Logo") {
                Some(t) => (item.id.clone(), "Logo", t.clone()),
                None => (item.parent_logo_item_id.clone()?, "Logo", item.parent_logo_image_tag.clone()?),
            },
            ImageKind::Backdrop => match item.backdrop_image_tags.first() {
                Some(t) => (item.id.clone(), "Backdrop/0", t.clone()),
                None => (item.parent_backdrop_item_id.clone()?, "Backdrop/0", item.parent_backdrop_image_tags.first()?.clone()),
            },
        };
        Some(format!("{}{}/Items/{}/Images/{}?maxWidth={}&quality=90&tag={}", self.base, self.pfx(), owner, path, max_width, tag))
    }

    /// The series' poster for a season or episode that has no picture of its own (Emby/Jellyfin only).
    pub fn series_poster_url(&self, item: &Item, max_width: u32) -> Option<String> {
        if self.kind == Kind::Plex || !matches!(item.kind.as_str(), "Season" | "Episode") {
            return None;
        }
        let series = item.series_id.as_ref()?;
        let tag = item.series_primary_image_tag.as_ref().map(|t| format!("&tag={t}")).unwrap_or_default();
        Some(format!("{}{}/Items/{}/Images/Primary?maxWidth={}&quality=90{tag}", self.base, self.pfx(), series, max_width))
    }

    pub fn person_image_url(&self, p: &Person, max_width: u32) -> Option<String> {
        if self.kind == Kind::Plex {
            return self.plex_person_image(p, max_width);
        }
        let tag = p.primary_image_tag.as_ref()?;
        Some(format!("{}{}/Items/{}/Images/Primary?maxWidth={}&quality=90&tag={}", self.base, self.pfx(), p.id, max_width, tag))
    }

    /// Jellyfin's tile sheets for this source, the narrowest of at least 320 pixels. Plain data it already
    /// holds: asking never makes the server generate anything.
    pub async fn trickplay(&self, uid: &str, item_id: &str, source_id: &str) -> Option<Trickplay> {
        if self.kind != Kind::Jellyfin {
            return None;
        }
        let item: Item = self.get(&format!("/Users/{uid}/Items/{item_id}"), &[("Fields", "Trickplay")]).await.ok()?;
        let mut all = item.trickplay?;
        let widths = match all.remove(source_id) {
            Some(w) => w,
            None => all.into_values().next()?,
        };
        widths.values().filter(|t| t.width >= 320).min_by_key(|t| t.width).or_else(|| widths.values().max_by_key(|t| t.width)).cloned()
    }

    pub fn trickplay_url(&self, item_id: &str, source_id: &str, width: u32, sheet: u32) -> Option<String> {
        let token = self.token.as_deref()?;
        Some(format!("{}/Videos/{item_id}/Trickplay/{width}/{sheet}.jpg?MediaSourceId={source_id}&api_key={token}", self.base))
    }

    /// Emby's seek-bar thumbnails (a BIF file). Only asked for when the server has already taken pictures
    /// from the file: some versions build the BIF on request, which would use the server's disk.
    pub async fn bif(&self, item: &Item) -> Option<Vec<u8>> {
        if self.kind != Kind::Emby || !item.chapters.iter().any(|c| c.image_tag.is_some()) {
            return None;
        }
        let r = self.req(reqwest::Method::GET, &format!("/Videos/{}/index.bif", item.id)).query(&[("Width", "320")]).send().await.ok()?;
        let bytes = r.error_for_status().ok()?.bytes().await.ok()?;
        // Anything bigger than this isn't a thumbnail index.
        (bytes.len() < 64 * 1024 * 1024).then(|| bytes.to_vec())
    }

    /// The user's playlists (Emby and Jellyfin).
    pub async fn playlists(&self, uid: &str) -> Result<Vec<Item>> {
        Ok(self.get::<ItemList>(&format!("/Users/{uid}/Items"), &[("IncludeItemTypes", "Playlist"), ("Recursive", "true"), ("SortBy", "SortName")]).await?.items)
    }

    pub async fn playlist_add(&self, uid: &str, playlist: &str, item: &str) -> Result<()> {
        self.req(reqwest::Method::POST, &format!("/Playlists/{playlist}/Items")).query(&[("Ids", item), ("UserId", uid)]).send().await?.error_for_status()?;
        Ok(())
    }

    pub async fn playlist_new(&self, uid: &str, name: &str, item: &str) -> Result<()> {
        let r = self.req(reqwest::Method::POST, "/Playlists");
        // Jellyfin takes a body, Emby the same things in the address.
        let r = if self.kind == Kind::Jellyfin {
            r.json(&serde_json::json!({ "Name": name, "Ids": [item], "UserId": uid }))
        } else {
            r.query(&[("Name", name), ("Ids", item), ("UserId", uid)])
        };
        r.send().await?.error_for_status()?;
        Ok(())
    }

    pub async fn fetch_bytes(&self, url: &str) -> Result<Vec<u8>> {
        Ok(self.http.get(url).send().await?.error_for_status()?.bytes().await?.to_vec())
    }

    /// Direct-play URL (the server sends the original file; mpv plays nearly anything) when
    /// `transcode` is None, otherwise an HLS transcode capped at (bits per second, height).
    pub fn stream_url(&self, item_id: &str, source_id: &str, play_session: &str, transcode: Option<(u32, u32)>, audio_index: Option<i32>, burn_sub: Option<i32>) -> Result<String> {
        if self.kind == Kind::Plex {
            return self.plex_stream_url(item_id, source_id, play_session, transcode, audio_index);
        }
        let token = self.token.as_deref().ok_or(Error::NoSession)?;
        Ok(match transcode {
            Some((bps, height)) => format!(
                "{}{}/Videos/{}/master.m3u8?MediaSourceId={}&PlaySessionId={}&VideoCodec=h264&AudioCodec=aac&MaxStreamingBitrate={}&MaxHeight={}&TranscodingMaxAudioChannels=6&SegmentContainer=ts&api_key={}&DeviceId={}{}",
                self.base, self.pfx(), item_id, source_id, play_session, bps, height, token, self.device_id,
                format!(
                    "{}{}",
                    audio_index.map(|i| format!("&AudioStreamIndex={i}")).unwrap_or_default(),
                    // Subtitles burned into the picture: works for every kind of subtitle on any receiver.
                    burn_sub.map(|i| format!("&SubtitleStreamIndex={i}&SubtitleMethod=Encode")).unwrap_or_default()
                )
            ),
            None => format!(
                "{}{}/Videos/{}/stream?Static=true&MediaSourceId={}&PlaySessionId={}&api_key={}&DeviceId={}",
                self.base, self.pfx(), item_id, source_id, play_session, token, self.device_id
            ),
        })
    }

    /// Rough download throughput in bits per second, from the server's bitrate-test endpoint.
    /// Skips the first fifth of the data (TCP slow start). None if the test fails.
    pub async fn measure_bandwidth(&self, bytes: usize, cap: Duration) -> Option<f64> {
        let size = bytes.to_string();
        let req = if self.kind == Kind::Plex {
            self.plex_bandwidth_request(bytes)?
        } else {
            self.req(reqwest::Method::GET, "/Playback/BitrateTest").query(&[("Size", size.as_str())])
        };
        let mut resp = req.send().await.ok()?.error_for_status().ok()?;
        let start = std::time::Instant::now();
        let mut total = 0usize;
        let mut mark: Option<(std::time::Instant, usize)> = None;
        let _ = tokio::time::timeout(cap, async {
            while let Ok(Some(chunk)) = resp.chunk().await {
                total += chunk.len();
                if mark.is_none() && total >= bytes / 5 {
                    mark = Some((std::time::Instant::now(), total));
                }
            }
        })
        .await;
        let (t0, b0) = mark.unwrap_or((start, 0));
        let secs = t0.elapsed().as_secs_f64().max(0.001);
        let got = total.saturating_sub(b0);
        if got < 200_000 {
            return None;
        }
        Some(got as f64 * 8.0 / secs)
    }

    #[allow(clippy::too_many_arguments)]
    async fn report(&self, path: &str, item_id: &str, source_id: &str, session: &str, ticks: i64, paused: bool, method: &str) -> Result<()> {
        self.req(reqwest::Method::POST, path)
            .json(&serde_json::json!({
                "ItemId": item_id,
                "MediaSourceId": source_id,
                "PlaySessionId": session,
                "PositionTicks": ticks,
                "IsPaused": paused,
                "CanSeek": true,
                "PlayMethod": method,
            }))
            .send()
            .await?
            .error_for_status()?;
        Ok(())
    }

    /// `method`: DirectPlay | DirectStream | Transcode
    pub async fn report_start(&self, item: &str, src: &str, sess: &str, ticks: i64, method: &str) -> Result<()> {
        if self.kind == Kind::Plex {
            return self.plex_timeline(item, sess, ticks, "playing").await;
        }
        self.report("/Sessions/Playing", item, src, sess, ticks, false, method).await
    }
    pub async fn report_progress(&self, item: &str, src: &str, sess: &str, ticks: i64, paused: bool, method: &str) -> Result<()> {
        if self.kind == Kind::Plex {
            return self.plex_timeline(item, sess, ticks, if paused { "paused" } else { "playing" }).await;
        }
        self.report("/Sessions/Playing/Progress", item, src, sess, ticks, paused, method).await
    }
    pub async fn report_stopped(&self, item: &str, src: &str, sess: &str, ticks: i64, method: &str) -> Result<()> {
        if self.kind == Kind::Plex {
            return self.plex_timeline(item, sess, ticks, "stopped").await;
        }
        self.report("/Sessions/Playing/Stopped", item, src, sess, ticks, false, method).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn devices_go_by_their_own_name() {
        assert_eq!(model_name("samsung", "SM-S921B"), "samsung-SM-S921B");
        assert_eq!(model_name("Google", "Chromecast"), "Google-Chromecast");
        assert_eq!(model_name("Google", "Pixel 9 Pro"), "Google-Pixel-9-Pro");
        assert_eq!(model_name("OnePlus", "OnePlus 12"), "OnePlus-12");
        assert_eq!(model_name("", ""), "");
        assert_eq!(header_safe("Zoë's \"PC\",\n"), "Zo's PC");
        let h = Client::new("http://nas:8096", "dev").auth_header();
        assert!(h.starts_with("MediaBrowser Client=\"Emby Theater\", Device=\"") && !h.contains("Device=\"\""), "{h}");
    }

    #[test]
    fn token_only_goes_to_our_own_server() {
        let c = Client::new("http://nas:8096", "dev");
        assert_eq!(c.authed("/Videos/1/s.srt".into(), "T"), "http://nas:8096/emby/Videos/1/s.srt?api_key=T");
        assert_eq!(c.authed("http://nas:8096/x?a=1".into(), "T"), "http://nas:8096/x?a=1&api_key=T");
        for other in ["http://iptv.example/live.ts", "http://nas:9999/x", "https://nas:8096/x", "http://nas:8096.evil.example/x"] {
            assert_eq!(c.authed(other.into(), "T"), other);
        }
    }

    #[test]
    fn reads_intro_and_credits_markers() {
        let item: Item = serde_json::from_str(r#"{"Id":"1","Name":"x","Chapters":[
            {"StartPositionTicks":0,"Name":"Chapter 1"},
            {"StartPositionTicks":300000000,"Name":"Intro Start","MarkerType":"IntroStart"},
            {"StartPositionTicks":900000000,"Name":"Intro End","MarkerType":"IntroEnd"},
            {"StartPositionTicks":12000000000,"MarkerType":"CreditsStart"}]}"#).unwrap();
        assert_eq!(item.intro(), Some((30.0, 90.0)));
        assert_eq!(item.credits_start(), Some(1200.0));
        assert_eq!(Item::default().intro(), None);
    }

    #[test]
    fn normalizes_servers() {
        assert_eq!(normalize_server("nas"), "http://nas:8096");
        assert_eq!(normalize_server("nas:9000"), "http://nas:9000");
        assert_eq!(normalize_server("http://nas/"), "http://nas");
        assert_eq!(normalize_server("https://emby.example.com/emby"), "https://emby.example.com");
        assert_eq!(normalize_server(" 192.168.1.5:8096/ "), "http://192.168.1.5:8096");
    }

    #[test]
    fn parses_numeric_and_string_ids() {
        let i: Item = serde_json::from_str(r#"{"Id":123,"Name":"x","Type":"Movie","SeriesId":"9"}"#).unwrap();
        assert_eq!(i.id, "123");
        assert_eq!(i.series_id.as_deref(), Some("9"));
    }
}
