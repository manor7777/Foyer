//! Seerr (Overseerr / Jellyseerr) integration: discover, request, manage requests, issues.
//! Everything here is behind the "Enable Seerr" setting and stays inert until it is on.

use super::*;
use foyer_core::alerts::{announces_batch, Alert};
use seerr_api as sr;
use seerr_api::{perm, status, Discover, RequestAction, Seerr};
use std::collections::HashMap;
use std::path::PathBuf;

#[derive(Clone, Default)]
pub struct TitleInfo {
    pub title: String,
    pub poster: Option<String>,
    pub year: String,
}

/// What the Seerr detail page (or a library item being reported) refers to.
#[derive(Clone, Default)]
pub struct DetailCtx {
    pub kind: String,
    pub tmdb: i64,
    pub media_id: i64,
    pub title: String,
    /// (season number, episode count) for a series, so the report dialog can list them.
    pub seasons: Vec<(i32, i32)>,
}

/// The Report a problem dialog: which kinds of problem, which season, which episodes.
#[derive(Default)]
pub struct ReportState {
    pub kinds: [bool; 4],
    pub season_idx: usize,
    pub eps: Vec<bool>,
}


// Slint structs with an `image` field can't be sent between threads, so rows are built as plain
// data on the worker and converted on the UI thread.
struct DetailData {
    kind: SharedString,
    id: SharedString,
    title: SharedString,
    meta: SharedString,
    tagline: SharedString,
    overview: SharedString,
    status_text: SharedString,
    status_kind: i32,
    request_label: SharedString,
    can_request: bool,
    requested_by: SharedString,
    requested_4k: SharedString,
    can_report: bool,
    in_library: bool,
    watchlisted: bool,
}

impl DetailData {
    fn into_ui(self) -> SDetail {
        SDetail {
            kind: self.kind,
            id: self.id,
            title: self.title,
            meta: self.meta,
            tagline: self.tagline,
            overview: self.overview,
            backdrop: Image::default(),
            poster: Image::default(),
            status_text: self.status_text,
            status_kind: self.status_kind,
            request_label: self.request_label,
            can_request: self.can_request,
            requested_by: self.requested_by,
            requested_4k: self.requested_4k,
            can_report: self.can_report,
            in_library: self.in_library,
            watchlisted: self.watchlisted,
        }
    }
}

struct ReqData {
    id: SharedString,
    title: SharedString,
    subtitle: SharedString,
    status_text: SharedString,
    status_kind: i32,
    requester: SharedString,
    date: SharedString,
    can_act: bool,
    pending: bool,
    available: bool,
    tmdb: SharedString,
    kind: SharedString,
}

impl ReqData {
    fn into_ui(self) -> SReq {
        SReq {
            letter: letter_of(&self.title).into(),
            id: self.id,
            title: self.title,
            subtitle: self.subtitle,
            poster: Image::default(),
            status_text: self.status_text,
            status_kind: self.status_kind,
            requester: self.requester,
            date: self.date,
            can_act: self.can_act,
            pending: self.pending,
            available: self.available,
            tmdb: self.tmdb,
            kind: self.kind,
        }
    }
}

struct IssueData {
    id: SharedString,
    title: SharedString,
    subtitle: SharedString,
    status_text: SharedString,
    open: bool,
}

impl IssueData {
    fn into_ui(self) -> SIssue {
        SIssue { id: self.id, title: self.title, subtitle: self.subtitle, poster: Image::default(), status_text: self.status_text, open: self.open }
    }
}

struct IssueDetailData {
    id: SharedString,
    title: SharedString,
    subtitle: SharedString,
    status_text: SharedString,
    open: bool,
    can_manage: bool,
}

impl IssueDetailData {
    fn into_ui(self) -> SIssueDetail {
        SIssueDetail {
            id: self.id,
            title: self.title,
            subtitle: self.subtitle,
            status_text: self.status_text,
            open: self.open,
            poster: Image::default(),
            can_manage: self.can_manage,
        }
    }
}

/// The Seerr user being edited on the admin screen, as the server last reported them.
#[derive(Clone)]
pub struct UserEdit {
    pub id: i64,
    pub settings: serde_json::Value,
    pub perms: i64,
}

/// Permission bits the editor can switch (admin is shown but never changed here).
const EDIT_BITS: [i64; 7] = [32, 128, 16, 1024, 16384, 4_194_304, 1_048_576];

#[derive(Default)]
pub struct SeerrState {
    pub req_scope: usize,
    pub user_edit: Option<UserEdit>,
    pub client: Option<Seerr>,
    pub user: Option<sr::User>,
    pub req_filter: usize,
    /// Watchlist: everything fetched, and the A-Z filter shown over it.
    pub watch_all: Vec<CardData>,
    pub watch_letter: String,
    /// The search typed on the Discover page, so going back from a result shows the results again.
    pub search: String,
    pub req_loaded: usize,
    pub issue_filter: usize,
    pub issue_loaded: usize,
    pub issue_open: i64,
    pub detail: Option<DetailCtx>,
    pub report: ReportState,
    pub library_id: Option<String>,
    pub titles: HashMap<(String, i64), TitleInfo>,
    /// "View all" page: which discover list, last page loaded, total pages.
    pub browse: Option<(Discover, u32, u32)>,
    /// Everything loaded on the "view all" page; the filter box and dropdown pick from it.
    pub browse_items: Vec<sr::Media>,
    /// Studio / network names and logos for the home rows, fetched once per session: (is network, id).
    pub logos: HashMap<(bool, i64), (String, Option<String>)>,
    /// A cast member's acting credits (the page filters these).
    pub person_credits: Vec<sr::Media>,
}

pub const REQ_FILTERS: [&str; 6] = ["all", "pending", "approved", "processing", "available", "unavailable"];
pub const ISSUE_FILTERS: [&str; 3] = ["open", "resolved", "all"];

/// The studios Seerr's home page offers (TMDB company id, name).
pub const STUDIOS: [(i64, &str); 11] = [
    (2, "Disney"),
    (127928, "20th Century Studios"),
    (34, "Sony Pictures"),
    (174, "Warner Bros. Pictures"),
    (33, "Universal"),
    (4, "Paramount"),
    (3, "Pixar"),
    (521, "DreamWorks"),
    (420, "Marvel Studios"),
    (9993, "DC"),
    (41077, "A24"),
];

/// The networks Seerr's home page offers (TMDB network id, name).
pub const NETWORKS: [(i64, &str); 22] = [
    (213, "Netflix"),
    (2739, "Disney+"),
    (1024, "Prime Video"),
    (2552, "Apple TV+"),
    (453, "Hulu"),
    (49, "HBO"),
    (3186, "HBO Max"),
    (4330, "Paramount+"),
    (3353, "Peacock"),
    (64, "Discovery"),
    (2, "ABC"),
    (19, "FOX"),
    (6, "NBC"),
    (16, "CBS"),
    (71, "The CW"),
    (174, "AMC"),
    (67, "Showtime"),
    (318, "Starz"),
    (4, "BBC One"),
    (56, "Cartoon Network"),
    (80, "Adult Swim"),
    (13, "Nickelodeon"),
];

/// A studio or network logo, whitened like Seerr shows it (the tiles are dark in both themes).
fn logo_url(path: &str) -> String {
    format!("https://image.tmdb.org/t/p/w500_filter(duotone,ffffff,bababa){path}")
}

/// A tile on the home page or a link on a title page: a studio, network or genre to browse.
fn tile(kind: &str, id: i64, name: &str, image: Option<String>) -> CardData {
    CardData {
        id: id.to_string(),
        kind: kind.to_string(),
        title: name.to_string(),
        subtitle: String::new(),
        progress: 0.0,
        played: false,
        favorite: false,
        image,
        current: false,
        next_season: false,
        badge: String::new(),
        badge_kind: 0,
        overview: String::new(),
    }
}

/// What a tile or link opens: "studio", "network", "mgenre" (movies) or "tgenre" (series).
pub fn collection(kind: &str, id: i64) -> Option<Discover> {
    match kind {
        "studio" => Some(Discover::Studio(id)),
        "network" => Some(Discover::Network(id)),
        "mgenre" => Some(Discover::MovieGenre(id)),
        "tgenre" => Some(Discover::TvGenre(id)),
        _ => None,
    }
}

/// The clickable rows on a title page: genres, and the studios (movies) or networks (series).
fn detail_links(d: &sr::Detail, kind: &str) -> Vec<(String, Vec<(String, i64, String)>)> {
    let mut out = Vec::new();
    let genre_kind = if kind == "tv" { "tgenre" } else { "mgenre" };
    let genres: Vec<_> = d.genres.iter().filter(|g| g.id > 0).map(|g| (genre_kind.to_string(), g.id, g.name.clone())).collect();
    if !genres.is_empty() {
        out.push(("Genres".to_string(), genres));
    }
    let (label, link_kind, list) = if kind == "tv" { ("Network", "network", &d.networks) } else { ("Studios", "studio", &d.production_companies) };
    let list: Vec<_> = list.iter().filter(|c| c.id > 0).map(|c| (link_kind.to_string(), c.id, c.name.clone())).collect();
    if !list.is_empty() {
        out.push((label.to_string(), list));
    }
    out
}

fn media_badge(info: &Option<sr::MediaInfo>) -> (String, i32) {
    let Some(i) = info else { return (String::new(), 0) };
    match i.status {
        status::MEDIA_AVAILABLE => ("In Library".into(), 4),
        status::MEDIA_PARTIAL => ("Partial".into(), 3),
        // "Processing" in Seerr only means the request was handed to Radarr / Sonarr. It is only
        // shown while a download is actually running; otherwise it is simply requested.
        status::MEDIA_PROCESSING => {
            if i.downloads().is_empty() {
                ("Requested".into(), 1)
            } else {
                ("Processing".into(), 2)
            }
        }
        status::MEDIA_PENDING => ("Requested".into(), 1),
        _ => (String::new(), 0),
    }
}

fn media_card(m: &sr::Media) -> CardData {
    let (badge, badge_kind) = media_badge(&m.media_info);
    let year = m.year();
    let what = if m.media_type == "tv" { "Series" } else { "Movie" };
    CardData {
        id: m.id.to_string(),
        kind: m.media_type.clone(),
        title: m.display_title(),
        subtitle: if year.is_empty() { what.to_string() } else { format!("{year} · {what}") },
        progress: 0.0,
        played: false,
        favorite: false,
        image: m.poster_path.as_ref().map(|p| sr::image_url(p, "w342")),
        current: false,
        next_season: false,
        badge,
        badge_kind,
        overview: m.overview.clone().unwrap_or_default(),
    }
}

/// The "view all" filter: typed text matches the title; 1 not requested, 2 requested, 3 in the library.
fn browse_keep(c: &CardData, q: &str, filter: i32) -> bool {
    let state = match c.badge_kind {
        0 => 1,
        1 | 2 => 2,
        _ => 3,
    };
    (q.is_empty() || c.title.to_lowercase().contains(q)) && (filter == 0 || filter == state)
}

fn nice_date(s: &Option<String>) -> String {
    s.as_deref()
        .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        .map(|d| d.with_timezone(&chrono::Local).format("%-d %b %Y").to_string())
        .unwrap_or_default()
}

/// Who asked for a title (or one season of it): "Sam", "Sam and you", "Sam and 2 others". Declined requests
/// don't count; empty when Seerr didn't say.
fn requesters(reqs: &[sr::Request], me: i64, want_4k: bool, season: Option<i32>) -> String {
    let mut names: Vec<String> = Vec::new();
    for r in reqs.iter().filter(|r| r.is4k == want_4k && r.status != status::REQ_DECLINED) {
        if season.is_some_and(|n| !r.seasons.is_empty() && !r.seasons.iter().any(|x| x.season_number == n)) {
            continue;
        }
        let Some(u) = &r.requested_by else { continue };
        let name = if u.id == me { "you".to_string() } else { u.name() };
        if !names.contains(&name) {
            names.push(name);
        }
    }
    // "you" reads better last.
    names.sort_by_key(|n| n == "you");
    match names.len() {
        0 => String::new(),
        1 => names.remove(0),
        2 => format!("{} and {}", names[0], names[1]),
        n => format!("{} and {} others", names[0], n - 1),
    }
}

/// "2024-03-01" or "2024-03-01T00:00:00.000Z" as "1 Mar 2024".
fn day_label(s: &str) -> String {
    let day = s.get(..10).unwrap_or(s);
    chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").map(|d| d.format("%-d %b %Y").to_string()).unwrap_or_default()
}

/// "$165,000,000".
fn money(n: i64) -> String {
    let digits = n.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    format!("{}${out}", if n < 0 { "-" } else { "" })
}

/// The facts Seerr shows beside a title: status, cinema / digital / physical release dates, budget,
/// revenue, language, studios; for a series its air dates, networks and creators.
fn detail_facts(d: &sr::Detail, kind: &str, region: Option<&str>) -> Vec<(String, String)> {
    use sr::release;
    let mut out: Vec<(String, String)> = Vec::new();
    let mut add = |l: &str, v: String| {
        if !v.is_empty() {
            out.push((l.to_string(), v));
        }
    };
    add("Status", d.status.clone().unwrap_or_default());
    if kind == "movie" {
        let countries = d.releases.as_ref().map(|r| r.results.as_slice()).unwrap_or_default();
        // The server's region first, then the US (TMDB's most complete), then anywhere.
        let here = region.filter(|r| !r.is_empty()).unwrap_or("US");
        let pick = |types: &[i32]| -> Option<(String, String)> {
            let dated = |c: &sr::CountryReleases| {
                c.release_dates.iter().filter(|x| types.contains(&x.kind)).filter_map(|x| x.release_date.get(..10).map(|d| d.to_string())).min()
            };
            let mine = countries.iter().find(|c| c.iso_3166_1 == here).and_then(dated);
            let us = || countries.iter().find(|c| c.iso_3166_1 == "US").and_then(dated);
            let anywhere = || countries.iter().filter_map(|c| dated(c).map(|d| (d, c.iso_3166_1.clone()))).min();
            match mine.or_else(us) {
                Some(day) => Some((day_label(&day), String::new())),
                None => anywhere().map(|(day, cc)| (day_label(&day), cc)),
            }
        };
        let show = |(day, cc): (String, String)| if cc.is_empty() { day } else { format!("{day} ({cc})") };
        let cinema = pick(&[release::THEATRICAL]).or_else(|| pick(&[release::LIMITED, release::PREMIERE]));
        match cinema {
            Some(c) => add("In cinemas", show(c)),
            None => add("Released", day_label(d.release_date.as_deref().unwrap_or_default())),
        }
        if let Some(c) = pick(&[release::DIGITAL]) {
            add("Digital", show(c));
        }
        if let Some(c) = pick(&[release::PHYSICAL]) {
            add("Physical", show(c));
        }
        if let Some(c) = pick(&[release::TV]) {
            add("On TV", show(c));
        }
        add("Budget", d.budget.filter(|b| *b > 0).map(money).unwrap_or_default());
        add("Revenue", d.revenue.filter(|b| *b > 0).map(money).unwrap_or_default());
    } else {
        add("First aired", day_label(d.first_air_date.as_deref().unwrap_or_default()));
        add("Last aired", day_label(d.last_air_date.as_deref().unwrap_or_default()));
        if let Some(n) = &d.next_episode_to_air {
            let when = day_label(n.air_date.as_deref().unwrap_or_default());
            add("Next episode", format!("S{:02}E{:02}{}", n.season_number, n.episode_number, if when.is_empty() { String::new() } else { format!(" · {when}") }));
        }
        add("Episodes", d.number_of_episodes.filter(|n| *n > 0).map(|n| n.to_string()).unwrap_or_default());
        add("Episode length", d.episode_run_time.first().filter(|m| **m > 0).map(|m| runtime_label(*m)).unwrap_or_default());
        add("Created by", d.created_by.iter().take(3).map(|n| n.name.clone()).collect::<Vec<_>>().join(", "));
    }
    let lang = d.original_language.clone().unwrap_or_default();
    let lang_name = d.spoken_languages.iter().find(|l| l.iso_639_1 == lang).map(|l| if l.english_name.is_empty() { l.name.clone() } else { l.english_name.clone() });
    add("Original language", lang_name.unwrap_or_else(|| lang.to_uppercase()));
    add("Country", d.production_countries.iter().take(3).map(|c| c.name.clone()).collect::<Vec<_>>().join(", "));
    // A movie's studios are links (detail_links); a series' studios stay text beside its network links.
    if kind == "tv" {
        add("Studios", d.production_companies.iter().take(3).map(|c| c.name.clone()).collect::<Vec<_>>().join(", "));
    }
    out
}

pub fn links_model(links: Vec<(String, Vec<(String, i64, String)>)>) -> ModelRc<SLinkRow> {
    let rows: Vec<SLinkRow> = links
        .into_iter()
        .map(|(label, l)| SLinkRow {
            label: label.into(),
            links: ModelRc::new(VecModel::from(l.into_iter().map(|(kind, id, name)| SLink { kind: kind.into(), id: id.to_string().into(), name: name.into() }).collect::<Vec<_>>())),
        })
        .collect();
    ModelRc::new(VecModel::from(rows))
}

fn runtime_label(mins: i32) -> String {
    if mins >= 60 {
        format!("{}h {}m", mins / 60, mins % 60)
    } else {
        format!("{mins}m")
    }
}

impl Ctx {
    // ---------------------------------------------------------------- session helpers

    pub(crate) fn sr_session(&self) -> Option<(Seerr, sr::User)> {
        let s = self.st.lock().unwrap();
        Some((s.sr.client.clone()?, s.sr.user.clone()?))
    }

    pub(crate) fn sr_notify(&self, header: &str, text: &str) {
        let (header, text) = (header.to_string(), text.to_string());
        let weak = self.ui.clone();
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(ui) = weak.upgrade() {
                ui.set_message_header(header.into());
                ui.set_message_text(text.into());
                ui.set_message_open(true);
            }
        });
    }

    pub(crate) fn sr_apply_user(&self, ui: &AppWindow) {
        let (user, connected) = {
            let s = self.st.lock().unwrap();
            (s.sr.user.clone(), s.sr.client.is_some())
        };
        ui.set_sr_connected(connected);
        if let Some(u) = user {
            ui.set_sr_user(u.name().into());
            ui.set_sr_manage_requests(u.has(perm::MANAGE_REQUESTS));
            ui.set_sr_manage_issues(u.has(perm::MANAGE_ISSUES));
            ui.set_sr_can_report(u.has(perm::CREATE_ISSUES) || u.has(perm::MANAGE_ISSUES));
            ui.set_sr_manage_users(u.has(perm::MANAGE_USERS));
        } else {
            ui.set_sr_user("".into());
            ui.set_sr_manage_requests(false);
            ui.set_sr_manage_issues(false);
            ui.set_sr_can_report(false);
            ui.set_sr_manage_users(false);
        }
    }

    /// Session ended (or never existed): back to the connect screen.
    fn sr_signed_out(&self, message: &str) {
        {
            let mut s = self.st.lock().unwrap();
            s.sr.client = None;
            s.sr.user = None;
            s.cfg.seerr_cookie.clear();
            save_config(&s.cfg);
        }
        if let Some(ui) = self.ui.upgrade() {
            self.sr_apply_user(&ui);
            ui.set_sr_error(message.into());
        }
        self.show_sr_connect();
    }

    pub(crate) fn sr_error(&self, my: u64, e: sr::Error) {
        let ctx = self.clone();
        self.post(my, move |ui| {
            ui.set_busy(false);
            ui.set_sr_connecting(false);
            match e {
                sr::Error::NotSignedIn => ctx.sr_signed_out("Your session expired. Sign in again."),
                other => ctx.sr_notify("Requests", &other.to_string()),
            }
        });
    }

    // ---------------------------------------------------------------- connect / disconnect

    /// Nav entry: straight to Discover when connected, otherwise the connect screen.
    pub fn sr_enter(&self) {
        if !self.st.lock().unwrap().cfg.seerr_enabled {
            return;
        }
        if self.sr_session().is_some() {
            self.navigate(Page::SeerrDiscover, true);
        } else {
            self.navigate(Page::SeerrConnect, true);
        }
    }

    /// Re-establishes a saved session at startup.
    pub fn sr_restore(&self) {
        let (enabled, url, cookie) = {
            let s = self.st.lock().unwrap();
            (s.cfg.seerr_enabled, s.cfg.seerr_url.clone(), s.cfg.seerr_cookie.clone())
        };
        if !enabled || url.is_empty() || cookie.is_empty() {
            return;
        }
        let client = Seerr::new(&url).with_cookie(cookie);
        let ctx = self.clone();
        self.rt.spawn(async move {
            match client.me().await {
                Ok(user) => {
                    let _ = slint::invoke_from_event_loop(move || {
                        {
                            let mut s = ctx.st.lock().unwrap();
                            s.sr.client = Some(client);
                            s.sr.user = Some(user);
                        }
                        if let Some(ui) = ctx.ui.upgrade() {
                            ctx.sr_apply_user(&ui);
                        }
                    });
                }
                Err(sr::Error::NotSignedIn) => {
                    ctx.update_cfg(|c| c.seerr_cookie.clear());
                }
                Err(e) => applog(&format!("seerr restore failed: {e}")),
            }
        });
    }

    /// The saved Seerr session, restored in place (a background check has no window to wait for).
    #[cfg(target_os = "android")]
    pub async fn sr_restore_now(&self) {
        let (enabled, url, cookie) = {
            let s = self.st.lock().unwrap();
            (s.cfg.seerr_enabled, s.cfg.seerr_url.clone(), s.cfg.seerr_cookie.clone())
        };
        if !enabled || url.is_empty() || cookie.is_empty() {
            return;
        }
        let client = Seerr::new(&url).with_cookie(cookie);
        if let Ok(user) = client.me().await {
            let mut s = self.st.lock().unwrap();
            s.sr.client = Some(client);
            s.sr.user = Some(user);
        }
    }

    pub fn show_sr_connect(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let (url, emby) = {
            let s = self.st.lock().unwrap();
            (s.cfg.seerr_url.clone(), s.cfg.server.clone())
        };
        // Suggest the media server's host on Seerr's default port.
        let guess = if url.is_empty() {
            let host = emby.split("://").last().unwrap_or("").split('/').next().unwrap_or("").split(':').next().unwrap_or("").to_string();
            if host.is_empty() { String::new() } else { format!("{host}:5055") }
        } else {
            url
        };
        if ui.get_sr_url().is_empty() {
            ui.set_sr_url(guess.into());
        }
        ui.set_sr_connecting(false);
        ui.set_busy(false);
        ui.set_page("sr-connect".into());
    }

    pub fn sr_connect(&self, url: String, kind: i32, login: String, pass: String) {
        // On a Plex server the current Plex sign-in is used: no separate user name or password.
        let plex_token = {
            let s = self.st.lock().unwrap();
            (kind == 0 && s.cfg.kind == emby_api::Kind::Plex).then(|| s.cfg.token.clone())
        };
        if url.trim().is_empty() || (login.trim().is_empty() && plex_token.is_none()) {
            if let Some(ui) = self.ui.upgrade() {
                ui.set_sr_error("Enter the Seerr address and your sign-in.".into());
            }
            return;
        }
        if let Some(ui) = self.ui.upgrade() {
            ui.set_sr_connecting(true);
            ui.set_sr_error("".into());
        }
        let ctx = self.clone();
        self.rt.spawn(async move {
            let mut client = Seerr::new(&url);
            let res = match &plex_token {
                Some(t) => client.login_plex(t).await,
                None if kind == 0 => client.login_media_server(login.trim(), &pass).await,
                None => client.login_local(login.trim(), &pass).await,
            };
            let _ = slint::invoke_from_event_loop(move || {
                let Some(ui) = ctx.ui.upgrade() else { return };
                ui.set_sr_connecting(false);
                match res {
                    Ok(user) => {
                        {
                            let mut s = ctx.st.lock().unwrap();
                            s.cfg.seerr_url = client.base().to_string();
                            s.cfg.seerr_cookie = client.cookie().unwrap_or_default().to_string();
                            save_config(&s.cfg);
                            s.sr.client = Some(client);
                            s.sr.user = Some(user);
                        }
                        ui.set_sr_pass("".into());
                        ctx.sr_apply_user(&ui);
                        // Came here from Settings -> go back there so it shows the signed-in state.
                        let from_settings = {
                            let mut s = ctx.st.lock().unwrap();
                            let n = s.nav.len();
                            let yes = n >= 2 && matches!(s.nav[n - 1], Page::SeerrConnect) && matches!(s.nav[n - 2], Page::Settings);
                            if yes {
                                s.nav.pop();
                            }
                            yes
                        };
                        if from_settings {
                            ctx.navigate(Page::Settings, false);
                        } else {
                            ctx.navigate(Page::SeerrDiscover, true);
                        }
                    }
                    Err(e) => ui.set_sr_error(e.to_string().into()),
                }
            });
        });
    }

    pub fn sr_disconnect(&self) {
        let client = {
            let mut s = self.st.lock().unwrap();
            let c = s.sr.client.take();
            s.sr.user = None;
            s.cfg.seerr_cookie.clear();
            save_config(&s.cfg);
            c
        };
        if let Some(c) = client {
            self.rt.spawn(async move { c.logout().await });
        }
        if let Some(ui) = self.ui.upgrade() {
            self.sr_apply_user(&ui);
        }
    }

    // ---------------------------------------------------------------- discover + search

    /// How many requests the signed-in user has left per category: the slim pills under the tabs
    /// of every Requests page.
    pub(crate) fn load_sr_quota(&self) {
        let Some((seerr, user)) = self.sr_session() else { return };
        let ctx = self.clone();
        self.rt.spawn(async move {
            let Ok(q) = seerr.user_quota(user.id).await else { return };
            // (text, fraction left, has a limit)
            let part = |name: &str, p: &sr::QuotaPart| match (p.limit, p.remaining) {
                (Some(l), Some(r)) if l > 0 => {
                    let r = r.clamp(0, l);
                    let text = format!("{name}: {r} of {l} left");
                    (text, r as f32 / l as f32, true)
                }
                _ => (format!("{name}: unlimited"), 1.0, false),
            };
            let tv_left = match (q.tv.limit, q.tv.remaining) {
                (Some(l), Some(r)) if l > 0 => r.max(0) as i32,
                _ => -1,
            };
            let (m, t) = (part("Movie", &q.movie), part("Series", &q.tv));
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(ui) = ctx.ui.upgrade() {
                    ui.set_sr_quota(format!("{}  ·  {}", m.0, t.0).into());
                    let g = ui.global::<SrQuota>();
                    g.set_movie_text(m.0.into());
                    g.set_movie_frac(m.1);
                    g.set_movie_limited(m.2);
                    g.set_tv_text(t.0.into());
                    g.set_tv_frac(t.1);
                    g.set_tv_limited(t.2);
                    g.set_shown(true);
                    ui.set_sr_tv_left(tv_left);
                }
            });
        });
    }

    pub fn show_sr_discover(&self) {
        let Some((seerr, _)) = self.sr_session() else { return self.show_sr_connect() };
        self.load_sr_quota();
        let Some((client, _)) = self.session() else { return };
        let my = self.begin();
        if let Some(ui) = self.ui.upgrade() {
            ui.set_sr_rows(ModelRc::new(VecModel::<Row>::default()));
            ui.set_sr_cards(ModelRc::new(VecModel::<Card>::default()));
            ui.set_sr_searching(false);
            ui.set_sr_query("".into());
            ui.set_page("sr-discover".into());
        }
        // Back from a result: the search that was showing comes back with its results.
        let kept = self.st.lock().unwrap().sr.search.clone();
        if !kept.is_empty() {
            if let Some(ui) = self.ui.upgrade() {
                ui.set_sr_query(kept.clone().into());
            }
            self.sr_search_with(kept, my);
        }
        let ctx = self.clone();
        self.rt.spawn(async move {
            let (a, b, c, d, e, mg, tg, logos) = tokio::join!(
                seerr.discover(Discover::Trending, 1),
                seerr.discover(Discover::Movies, 1),
                seerr.discover(Discover::Tv, 1),
                seerr.discover(Discover::UpcomingMovies, 1),
                seerr.discover(Discover::UpcomingTv, 1),
                seerr.genre_slider("movie"),
                seerr.genre_slider("tv"),
                ctx.sr_logos(&seerr)
            );
            if let (Err(sr::Error::NotSignedIn), _) = (&a, &b) {
                return ctx.sr_error(my, sr::Error::NotSignedIn);
            }
            let posters = |p: Option<sr::Page<sr::Media>>| -> Vec<CardData> {
                p.map(|p| p.results.iter().filter(|m| m.media_type == "movie" || m.media_type == "tv").map(media_card).collect()).unwrap_or_default()
            };
            let genres = |g: sr::Result<Vec<sr::GenreSlide>>, kind: &str| -> Vec<CardData> {
                g.unwrap_or_default().iter().map(|g| tile(kind, g.id, &g.name, g.backdrops.first().map(|b| sr::image_url(b, "w300")))).collect()
            };
            let places = |network: bool| -> Vec<CardData> {
                let list: &[(i64, &str)] = if network { &NETWORKS } else { &STUDIOS };
                list.iter()
                    .map(|(id, name)| {
                        let (n, logo) = logos.get(&(network, *id)).cloned().unwrap_or_else(|| (name.to_string(), None));
                        tile(if network { "network" } else { "studio" }, *id, &n, logo.as_deref().map(logo_url))
                    })
                    .collect()
            };
            // Seerr's own home page order. Tile rows (wide) open a studio, network or genre.
            let sets: Vec<(&str, bool, Vec<CardData>)> = vec![
                ("Trending", false, posters(a.ok())),
                ("Popular movies", false, posters(b.ok())),
                ("Movie genres", true, genres(mg, "mgenre")),
                ("Upcoming movies", false, posters(d.ok())),
                ("Studios", true, places(false)),
                ("Popular series", false, posters(c.ok())),
                ("Series genres", true, genres(tg, "tgenre")),
                ("Upcoming series", false, posters(e.ok())),
                ("Networks", true, places(true)),
            ];
            if sets.iter().all(|(_, wide, cards)| *wide || cards.is_empty()) {
                return ctx.sr_error(my, sr::Error::Server("Seerr returned nothing to show. Is it set up and connected to a media server?".into()));
            }
            let rows: Vec<(String, bool, Vec<CardData>)> = sets.into_iter().filter(|(_, _, c)| !c.is_empty()).map(|(t, w, c)| (t.to_string(), w, c)).collect();
            let mut jobs: Vec<(Slot, String)> = Vec::new();
            for (r, (_, _, cards)) in rows.iter().enumerate() {
                for (i, c) in cards.iter().enumerate() {
                    if let Some(u) = &c.image {
                        jobs.push((Slot::SRow(r, i), u.clone()));
                    }
                }
            }
            ctx.post(my, move |ui| {
                ui.set_busy(false);
                let rows: Vec<Row> = rows.into_iter().map(|(t, wide, cards)| Row { title: t.into(), wide, cards: cards_model(&cards) }).collect();
                ui.set_sr_rows(ModelRc::new(VecModel::from(rows)));
            });
            ctx.spawn_images(&client, my, jobs);
        });
    }

    /// Names and logos of the home page's studios and networks, looked up once per session (all at once).
    async fn sr_logos(&self, seerr: &Seerr) -> HashMap<(bool, i64), (String, Option<String>)> {
        let known = self.st.lock().unwrap().sr.logos.clone();
        if !known.is_empty() {
            return known;
        }
        let mut jobs = Vec::new();
        for (network, list) in [(false, &STUDIOS[..]), (true, &NETWORKS[..])] {
            for (id, _) in list {
                let (seerr, id) = (seerr.clone(), *id);
                jobs.push(tokio::spawn(async move {
                    let got = if network { seerr.network(id).await } else { seerr.studio(id).await };
                    ((network, id), got.ok())
                }));
            }
        }
        let mut out = HashMap::new();
        for j in jobs {
            if let Ok((key, Some(c))) = j.await {
                if !c.name.is_empty() {
                    out.insert(key, (c.name, c.logo_path.filter(|p| !p.is_empty())));
                }
            }
        }
        // Only keep a complete answer, so a hiccup is retried next time.
        if out.len() == STUDIOS.len() + NETWORKS.len() {
            self.st.lock().unwrap().sr.logos = out.clone();
        }
        out
    }

    pub fn show_sr_watchlist(&self) {
        let Some((seerr, user)) = self.sr_session() else { return self.show_sr_connect() };
        let Some((client, _)) = self.session() else { return };
        let my = self.begin();
        if let Some(ui) = self.ui.upgrade() {
            ui.set_sr_cards(ModelRc::new(VecModel::<Card>::default()));
            ui.set_sr_letter("".into());
            ui.set_page("sr-watchlist".into());
        }
        self.st.lock().unwrap().sr.watch_letter.clear();
        let ctx = self.clone();
        self.rt.spawn(async move {
            let list = match seerr.watchlist_all(user.id).await {
                Ok(p) => p,
                Err(e) => return ctx.sr_error(my, e),
            };
            let list: Vec<_> = list.into_iter().filter(|w| w.tmdb_id > 0 && (w.media_type == "movie" || w.media_type == "tv")).collect();
            ctx.sr_fill_titles(&seerr, list.iter().map(|w| (w.media_type.clone(), w.tmdb_id)).collect()).await;
            let cards: Vec<CardData> = {
                let s = ctx.st.lock().unwrap();
                list.iter()
                    .map(|w| {
                        let t = s.sr.titles.get(&(w.media_type.clone(), w.tmdb_id)).cloned().unwrap_or_default();
                        let what = if w.media_type == "tv" { "Series" } else { "Movie" };
                        CardData {
                            id: w.tmdb_id.to_string(),
                            kind: w.media_type.clone(),
                            title: if t.title.is_empty() { w.title.clone() } else { t.title.clone() },
                            subtitle: if t.year.is_empty() { what.to_string() } else { format!("{} · {what}", t.year) },
                            progress: 0.0,
                            played: false,
                            favorite: false,
                            image: t.poster.as_ref().map(|p| sr::image_url(p, "w342")),
                            current: false,
                            next_season: false,
                            badge: String::new(),
                            badge_kind: 0,
                            overview: String::new(),
                        }
                    })
                    .collect()
            };
            ctx.st.lock().unwrap().sr.watch_all = cards;
            ctx.watchlist_view(my, &client);
        });
    }

    /// Shows the watchlist through the A-Z filter.
    fn watchlist_view(&self, my: u64, client: &Client) {
        let cards: Vec<CardData> = {
            let s = self.st.lock().unwrap();
            s.sr.watch_all.iter().filter(|c| letter_ok(&c.title, &s.sr.watch_letter)).cloned().collect()
        };
        let jobs = cards.iter().enumerate().filter_map(|(i, c)| c.image.clone().map(|u| (Slot::SCard(i), u))).collect();
        self.post(my, move |ui| {
            ui.set_busy(false);
            ui.set_sr_cards(cards_model(&cards));
        });
        self.spawn_images(client, my, jobs);
    }

    pub fn sr_letter_picked(&self, l: String) {
        let Some((client, _)) = self.session() else { return };
        let chosen = {
            let mut s = self.st.lock().unwrap();
            s.sr.watch_letter = if l == "All" || s.sr.watch_letter == l { String::new() } else { l };
            s.sr.watch_letter.clone()
        };
        if let Some(ui) = self.ui.upgrade() {
            ui.set_sr_letter(chosen.into());
        }
        let my = self.begin();
        self.watchlist_view(my, &client);
    }

    pub fn sr_search(&self, q: String) {
        let my = self.begin();
        self.sr_search_with(q, my);
    }

    fn sr_search_with(&self, q: String, my: u64) {
        let q = q.trim().to_string();
        let Some(ui) = self.ui.upgrade() else { return };
        self.st.lock().unwrap().sr.search = q.clone();
        if q.is_empty() {
            ui.set_sr_searching(false);
            return;
        }
        let Some((seerr, _)) = self.sr_session() else { return };
        let Some((client, _)) = self.session() else { return };
        ui.set_sr_searching(true);
        ui.set_sr_cards(ModelRc::new(VecModel::<Card>::default()));
        let ctx = self.clone();
        self.rt.spawn(async move {
            match seerr.search(&q, 1).await {
                Ok(p) => {
                    let cards: Vec<CardData> = p.results.iter().filter(|m| m.media_type == "movie" || m.media_type == "tv").map(media_card).collect();
                    let jobs = cards.iter().enumerate().filter_map(|(i, c)| c.image.clone().map(|u| (Slot::SCard(i), u))).collect();
                    ctx.post(my, move |ui| {
                        ui.set_busy(false);
                        ui.set_sr_cards(cards_model(&cards));
                    });
                    ctx.spawn_images(&client, my, jobs);
                }
                Err(e) => ctx.sr_error(my, e),
            }
        });
    }

    // ---------------------------------------------------------------- title page

    pub fn show_sr_detail(&self, kind: String, id: i64) {
        self.load_sr_quota();
        let Some((seerr, user)) = self.sr_session() else { return self.show_sr_connect() };
        let Some((client, uid)) = self.session() else { return };
        let my = self.begin();
        if let Some(ui) = self.ui.upgrade() {
            ui.set_sr_detail(SDetail::default());
            ui.global::<Prefs>().set_can_4k(false);
            ui.set_sr_cast(ModelRc::new(VecModel::<Card>::default()));
            ui.set_sr_seasons(ModelRc::new(VecModel::<SSeason>::default()));
            ui.set_sr_facts(ModelRc::new(VecModel::<InfoRow>::default()));
            ui.set_sr_links(ModelRc::new(VecModel::<SLinkRow>::default()));
            ui.set_page("sr-detail".into());
        }
        let ctx = self.clone();
        self.rt.spawn(async move {
            let (d, settings) = tokio::join!(async { if kind == "tv" { seerr.tv(id).await } else { seerr.movie(id).await } }, seerr.public_settings());
            let settings = settings.unwrap_or_default();
            let d = match d {
                Ok(d) => d,
                Err(e) => return ctx.sr_error(my, e),
            };
            let info = d.media_info.clone().unwrap_or_default();
            // Already in the library? Then the page can open it directly.
            let library_id = if info.status >= status::MEDIA_PARTIAL { client.find_by_tmdb(&uid, &kind, id).await } else { None };

            let year: String = d.release_date.clone().or(d.first_air_date.clone()).unwrap_or_default().chars().take(4).collect();
            let mut meta: Vec<String> = Vec::new();
            if !year.is_empty() {
                meta.push(year);
            }
            if let Some(rt) = d.runtime.filter(|r| *r > 0) {
                meta.push(runtime_label(rt));
            }
            if kind == "tv" {
                if let Some(n) = d.number_of_seasons.filter(|n| *n > 0) {
                    meta.push(format!("{n} season{}", if n == 1 { "" } else { "s" }));
                }
            }
            if let Some(r) = d.vote_average.filter(|r| *r > 0.0) {
                meta.push(format!("★ {r:.1}"));
            }
            if !d.genres.is_empty() {
                meta.push(d.genres.iter().take(3).map(|g| g.name.clone()).collect::<Vec<_>>().join(", "));
            }

            let downloads = info.downloads();
            let (status_text, status_kind): (String, i32) = match info.status {
                status::MEDIA_AVAILABLE => ("Available".into(), 4),
                status::MEDIA_PARTIAL => ("Partially available".into(), 3),
                status::MEDIA_PROCESSING => match sr::downloads_label(&downloads) {
                    Some(l) => (l, 2),
                    None => ("Requested".into(), 1),
                },
                status::MEDIA_PENDING => ("Requested".into(), 1),
                _ => ("Not requested".into(), 0),
            };
            let may_request = user.has(perm::REQUEST);

            // Seasons the person can still ask for.
            let mut seasons: Vec<SSeason> = Vec::new();
            if kind == "tv" {
                for s in d.seasons.iter().filter(|s| s.season_number > 0) {
                    let st = info.seasons.iter().find(|x| x.season_number == s.season_number).map(|x| x.status).unwrap_or(0);
                    let by = requesters(&info.requests, user.id, false, Some(s.season_number));
                    let asked = if by.is_empty() { "Requested".to_string() } else { format!("Requested by {by}") };
                    let (text, requestable) = match st {
                        status::MEDIA_AVAILABLE => ("Available".to_string(), false),
                        status::MEDIA_PARTIAL => ("Partially available".to_string(), true),
                        status::MEDIA_PROCESSING => (
                            if downloads.iter().any(|dl| dl.episode.as_ref().is_some_and(|e| e.season_number == s.season_number)) { "Processing".to_string() } else { asked },
                            false,
                        ),
                        status::MEDIA_PENDING => (asked, false),
                        _ => ("Not requested".to_string(), true),
                    };
                    let eps = s.episode_count.map(|n| format!(" · {n} episodes")).unwrap_or_default();
                    seasons.push(SSeason {
                        number: s.season_number,
                        name: format!("{}{eps}", s.name.clone().unwrap_or_else(|| format!("Season {}", s.season_number))).into(),
                        status: text.into(),
                        requestable,
                        selected: false,
                    });
                }
            }
            // 4K is offered for films the user may request in 4K, on a server set up for it.
            let can_4k = kind == "movie"
                && (user.has(perm::REQUEST_4K) || user.has(perm::ADMIN))
                && !matches!(info.status4k, status::MEDIA_PENDING | status::MEDIA_PROCESSING | status::MEDIA_AVAILABLE)
                && settings.movie_4k_enabled;
            // The button only shows when there is something left to ask for: a series with a season
            // nobody has requested, or a film that is not requested, processing or available yet.
            let can_request = may_request
                && if kind == "tv" {
                    seasons.iter().any(|x| x.requestable)
                } else {
                    !matches!(info.status, status::MEDIA_PENDING | status::MEDIA_PROCESSING | status::MEDIA_PARTIAL | status::MEDIA_AVAILABLE)
                };
            // Already asked for and nothing left to request: a greyed-out button says who asked, so nobody asks again.
            let waiting = |st: i32| matches!(st, status::MEDIA_PENDING | status::MEDIA_PROCESSING);
            let requested_by = if can_request {
                String::new()
            } else if waiting(info.status) || (kind == "tv" && seasons.iter().any(|x| !x.requestable && x.status.starts_with("Requested"))) {
                match requesters(&info.requests, user.id, false, None) {
                    by if by.is_empty() => "Already requested".to_string(),
                    by => format!("Requested by {by}"),
                }
            } else {
                String::new()
            };
            let requested_4k = if kind == "movie" && waiting(info.status4k) {
                match requesters(&info.requests, user.id, true, None) {
                    by if by.is_empty() => "4K already requested".to_string(),
                    by => format!("4K requested by {by}"),
                }
            } else {
                String::new()
            };
            let facts = detail_facts(&d, &kind, settings.region.as_deref());
            let links = detail_links(&d, &kind);

            let cast: Vec<CardData> = d
                .credits
                .as_ref()
                .map(|c| c.cast.iter().take(20).collect::<Vec<_>>())
                .unwrap_or_default()
                .into_iter()
                .map(|c| CardData {
                    id: c.id.to_string(),
                    kind: "person".into(),
                    title: c.name.clone(),
                    subtitle: c.character.clone().unwrap_or_default(),
                    progress: 0.0,
                    played: false,
                    favorite: false,
                    image: c.profile_path.as_ref().map(|p| sr::image_url(p, "w185")),
                    current: false,
                    next_season: false,
                    badge: String::new(),
                    badge_kind: 0,
                    overview: String::new(),
                })
                .collect();

            let mut jobs: Vec<(Slot, String)> = Vec::new();
            if let Some(p) = &d.backdrop_path {
                jobs.push((Slot::SBackdrop, sr::image_url(p, "w1280")));
            }
            if let Some(p) = &d.poster_path {
                jobs.push((Slot::SPoster, sr::image_url(p, "w500")));
            }
            jobs.extend(cast.iter().enumerate().filter_map(|(i, c)| c.image.clone().map(|u| (Slot::SCast(i), u))));

            let title = d.display_title();
            {
                let mut s = ctx.st.lock().unwrap();
                s.sr.detail = Some(DetailCtx { kind: kind.clone(), tmdb: id, media_id: info.id, title: title.clone(), seasons: d.seasons.iter().map(|x| (x.season_number, x.episode_count.unwrap_or(0))).collect() });
                s.sr.library_id = library_id.clone();
            }
            let detail = DetailData {
                kind: kind.clone().into(),
                id: id.to_string().into(),
                title: title.into(),
                meta: meta.join("  ·  ").into(),
                tagline: d.tagline.clone().unwrap_or_default().into(),
                overview: d.overview.clone().unwrap_or_default().into(),
                status_text: status_text.into(),
                status_kind,
                request_label: if kind == "tv" { "Request seasons" } else { "Request" }.into(),
                can_request,
                requested_by: requested_by.into(),
                requested_4k: requested_4k.into(),
                can_report: info.id > 0,
                in_library: library_id.is_some() || info.status == status::MEDIA_AVAILABLE,
                watchlisted: d.on_user_watchlist.unwrap_or(false),
            };
            ctx.post(my, move |ui| {
                ui.set_busy(false);
                ui.global::<Prefs>().set_can_4k(can_4k);
                ui.set_sr_detail(detail.into_ui());
                ui.set_sr_cast(cards_model(&cast));
                ui.set_sr_seasons(ModelRc::new(VecModel::from(seasons)));
                let rows: Vec<InfoRow> = facts.into_iter().map(|(l, v)| InfoRow { head: false, label: l.into(), value: v.into() }).collect();
                ui.set_sr_facts(ModelRc::new(VecModel::from(rows)));
                ui.set_sr_links(links_model(links));
            });
            ctx.spawn_images(&client, my, jobs);
        });
    }

    /// Opens a title that is in the library on the connected media server, to play it.
    pub fn open_in_library(&self, kind: String, tmdb: i64) {
        let Some((client, uid)) = self.session() else { return };
        // Take the lock in its own statement: `navigate` locks state again, so holding it across the call deadlocks.
        let known = {
            let s = self.st.lock().unwrap();
            s.sr.library_id.clone().filter(|_| s.sr.detail.as_ref().is_some_and(|d| d.tmdb == tmdb))
        };
        if let Some(id) = known {
            self.navigate(Page::Detail { id }, true);
            return;
        }
        let ctx = self.clone();
        self.rt.spawn(async move {
            let found = client.find_by_tmdb(&uid, &kind, tmdb).await;
            let _ = slint::invoke_from_event_loop(move || match found {
                Some(id) => ctx.navigate(Page::Detail { id }, true),
                None => ctx.sr_notify("Not in your library yet", "It's marked available, but your media server hasn't indexed it yet. Try again after its next library scan."),
            });
        });
    }

    // ---------------------------------------------------------------- requesting

    pub fn sr_request_start(&self) {
        let (Some(ui), Some(d)) = (self.ui.upgrade(), self.st.lock().unwrap().sr.detail.clone()) else { return };
        if d.kind == "tv" {
            ui.set_sr_request_open(true);
        } else {
            self.sr_request_submit();
        }
    }

    /// Request button on a hovered card: movies are requested straight away; a series needs its seasons picked, so open it.
    pub fn sr_request_quick(&self, kind: String, tmdb: i64) {
        if kind == "tv" {
            self.navigate(Page::SeerrDetail { kind, id: tmdb }, true);
            return;
        }
        let Some((seerr, _)) = self.sr_session() else { return };
        let ctx = self.clone();
        self.rt.spawn(async move {
            let res = seerr.request(&kind, tmdb, None, false).await;
            let _ = slint::invoke_from_event_loop(move || match res {
                Ok(()) => {
                    ctx.sr_notify("Requested", "Your request has been sent.");
                    ctx.load_sr_quota();
                }
                Err(e) if e.to_string().contains("already exists") => ctx.sr_notify("Already requested", "This title has already been requested."),
                Err(e) => ctx.sr_notify("Couldn't request", &e.to_string()),
            });
        });
    }

    pub fn sr_season_toggled(&self, i: i32, v: bool) {
        if let Some(ui) = self.ui.upgrade() {
            let m = ui.get_sr_seasons();
            if let Some(mut s) = m.row_data(i.max(0) as usize) {
                let left = ui.get_sr_tv_left();
                let others = m.iter().filter(|x| x.selected).count() as i32 - s.selected as i32;
                if s.requestable && (!v || left < 0 || others < left) {
                    s.selected = v;
                    m.set_row_data(i as usize, s);
                }
            }
        }
    }

    pub fn sr_request_4k(&self) {
        let (Some((seerr, _)), Some(d), Some(ui)) = (self.sr_session(), self.st.lock().unwrap().sr.detail.clone(), self.ui.upgrade()) else { return };
        ui.global::<Prefs>().set_can_4k(false);
        let ctx = self.clone();
        self.rt.spawn(async move {
            let res = seerr.request(&d.kind, d.tmdb, None, true).await;
            let _ = slint::invoke_from_event_loop(move || match res {
                Ok(()) => {
                    ctx.sr_notify("Requested in 4K", &format!("{} has been requested.", d.title));
                    ctx.load_sr_quota();
                }
                Err(e) => ctx.sr_notify("Couldn't request", &e.to_string()),
            });
        });
    }

    pub fn sr_request_submit(&self) {
        let Some((seerr, _)) = self.sr_session() else { return };
        let Some(d) = self.st.lock().unwrap().sr.detail.clone() else { return };
        let Some(ui) = self.ui.upgrade() else { return };
        let seasons: Option<Vec<i32>> = if d.kind == "tv" {
            let picked: Vec<i32> = ui.get_sr_seasons().iter().filter(|s| s.selected && s.requestable).map(|s| s.number).collect();
            if picked.is_empty() {
                self.sr_notify("Pick a season", "Select at least one season to request.");
                return;
            }
            let left = ui.get_sr_tv_left();
            if left >= 0 && picked.len() as i32 > left {
                self.sr_notify("Over your limit", &format!("You can request {left} more season(s)."));
                return;
            }
            Some(picked)
        } else {
            None
        };
        ui.set_sr_request_open(false);
        ui.set_sr_busy(true);
        let ctx = self.clone();
        self.rt.spawn(async move {
            let res = seerr.request(&d.kind, d.tmdb, seasons, false).await;
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(ui) = ctx.ui.upgrade() {
                    ui.set_sr_busy(false);
                }
                match res {
                    Ok(()) => {
                        ctx.sr_notify("Requested", &format!("{} has been requested.", d.title));
                        ctx.show_sr_detail(d.kind.clone(), d.tmdb);
                    }
                    Err(e) if e.to_string().contains("already exists") => {
                        ctx.sr_notify("Already requested", "This title has already been requested.");
                        ctx.show_sr_detail(d.kind.clone(), d.tmdb);
                    }
                    Err(e) => ctx.sr_notify("Couldn't request", &e.to_string()),
                }
            });
        });
    }

    // ---------------------------------------------------------------- request list (and admin)

    pub fn show_sr_requests(&self) {
        let Some(_) = self.sr_session() else { return self.show_sr_connect() };
        let filter = self.st.lock().unwrap().sr.req_filter;
        if let Some(ui) = self.ui.upgrade() {
            ui.set_sr_requests(ModelRc::new(VecModel::<SReq>::default()));
            ui.set_sr_req_filter(filter as i32);
            ui.set_sr_req_letter("".into());
            ui.set_sr_req_scope(self.st.lock().unwrap().sr.req_scope as i32);
            ui.set_sr_req_more(false);
            ui.set_page("sr-requests".into());
        }
        self.st.lock().unwrap().sr.req_loaded = 0;
        self.load_sr_requests(false);
    }

    pub fn sr_req_filter(&self, i: i32) {
        self.st.lock().unwrap().sr.req_filter = i.max(0) as usize;
        self.show_sr_requests();
    }

    pub fn load_sr_requests(&self, append: bool) {
        let Some((seerr, user)) = self.sr_session() else { return };
        let Some((client, _)) = self.session() else { return };
        let my = if append { self.gen.load(Ordering::SeqCst) } else { self.begin() };
        let (filter, offset) = {
            let s = self.st.lock().unwrap();
            (REQ_FILTERS[s.sr.req_filter.min(REQ_FILTERS.len() - 1)], if append { s.sr.req_loaded } else { 0 })
        };
        let scope = self.st.lock().unwrap().sr.req_scope;
        let can_see_all = user.has(perm::MANAGE_REQUESTS) || user.has(perm::REQUEST_VIEW);
        let mine = if scope == 1 || !can_see_all { Some(user.id) } else { None };
        dlog(&format!(
            "requests: user {} permissions {} admin={} can_see_all={can_see_all} scope={scope} filter={filter}",
            user.id,
            user.permissions,
            user.is_admin()
        ));
        let scope_note: &'static str = if mine.is_none() {
            "Showing everyone's requests."
        } else if can_see_all {
            "Showing only your requests."
        } else {
            "Showing only your requests: your Seerr account can't see other people's."
        };
        let can_act = user.has(perm::MANAGE_REQUESTS);
        let ctx = self.clone();
        self.rt.spawn(async move {
            let (list, total) = match seerr.requests(filter, 30, offset as u32, mine).await {
                Ok(r) => r,
                Err(e) => return ctx.sr_error(my, e),
            };
            ctx.sr_fill_titles(&seerr, list.iter().filter_map(|r| r.media.as_ref().map(|m| (m.media_type.clone(), m.tmdb_id.unwrap_or(0)))).collect()).await;

            let rows: Vec<(ReqData, Option<String>)> = {
                let s = ctx.st.lock().unwrap();
                list.iter()
                    .map(|r| {
                        let media = r.media.clone().unwrap_or_default();
                        let kind = media.media_type.clone();
                        let tmdb = media.tmdb_id.unwrap_or(0);
                        let t = s.sr.titles.get(&(kind.clone(), tmdb)).cloned().unwrap_or_default();
                        let (stext, skind) = req_status(r);
                        let who = r.requested_by.as_ref().map(|u| u.name()).unwrap_or_default();
                        let seasons = if kind == "tv" && !r.seasons.is_empty() {
                            format!(" · S{}", r.seasons.iter().map(|s| s.season_number.to_string()).collect::<Vec<_>>().join(", S"))
                        } else {
                            String::new()
                        };
                        let when = nice_date(&r.created_at);
                        let row = ReqData {
                            id: r.id.to_string().into(),
                            title: if t.title.is_empty() { format!("{} #{tmdb}", if kind == "tv" { "Series" } else { "Movie" }) } else { t.title.clone() }.into(),
                            subtitle: format!("{who}{}{seasons}{}", if who.is_empty() { "" } else { " · " }, if when.is_empty() { String::new() } else { format!(" · {when}") }).into(),
                            status_text: stext.into(),
                            status_kind: skind,
                            requester: who.into(),
                            date: when.into(),
                            can_act: can_act && r.status == status::REQ_PENDING,
                            pending: r.status == status::REQ_PENDING,
                            available: media.status == status::MEDIA_AVAILABLE || media.status == status::MEDIA_PARTIAL,
                            tmdb: tmdb.to_string().into(),
                            kind: kind.into(),
                        };
                        (row, t.poster.map(|p| sr::image_url(&p, "w185")))
                    })
                    .collect()
            };
            ctx.st.lock().unwrap().sr.req_loaded = offset + rows.len();
            let jobs: Vec<(Slot, String)> = rows.iter().enumerate().filter_map(|(i, (_, p))| p.clone().map(|u| (Slot::SReq(offset + i), u))).collect();
            let loaded = offset + rows.len();
            ctx.post(my, move |ui| {
                ui.set_busy(false);
                ui.set_sr_scope_note(scope_note.into());
                ui.set_sr_req_total(total as i32);
                ui.set_sr_req_more((loaded as i64) < total);
                let new: Vec<SReq> = rows.into_iter().map(|(r, _)| r.into_ui()).collect();
                if append {
                    if let Some(m) = ui.get_sr_requests().as_any().downcast_ref::<VecModel<SReq>>() {
                        for r in new {
                            m.push(r);
                        }
                    }
                } else {
                    ui.set_sr_requests(ModelRc::new(VecModel::from(new)));
                }
            });
            ctx.spawn_images(&client, my, jobs);
        });
    }

    /// Looks up (and caches) titles and posters for a set of (kind, tmdb id).
    pub(crate) async fn sr_fill_titles(&self, seerr: &Seerr, keys: Vec<(String, i64)>) {
        let missing: Vec<(String, i64)> = {
            let s = self.st.lock().unwrap();
            let mut seen = std::collections::HashSet::new();
            keys.into_iter().filter(|k| k.1 > 0 && !s.sr.titles.contains_key(k) && seen.insert(k.clone())).collect()
        };
        // In batches, so a long watchlist doesn't open hundreds of connections at once.
        for batch in missing.chunks(12) {
            let mut tasks = Vec::new();
            for (kind, id) in batch.iter().cloned() {
                let s = seerr.clone();
                tasks.push(tokio::spawn(async move {
                    let d = if kind == "tv" { s.tv(id).await } else { s.movie(id).await };
                    (kind, id, d.ok())
                }));
            }
            for t in tasks {
                if let Ok((kind, id, Some(d))) = t.await {
                    let year: String = d.release_date.clone().or(d.first_air_date.clone()).unwrap_or_default().chars().take(4).collect();
                    let info = TitleInfo {
                        title: d.display_title(),
                        poster: d.poster_path.clone(),
                        year,
                    };
                    self.st.lock().unwrap().sr.titles.insert((kind, id), info);
                }
            }
        }
    }

    pub fn sr_req_action(&self, id: String, action: String) {
        let Some((seerr, _)) = self.sr_session() else { return };
        let Ok(id) = id.parse::<i64>() else { return };
        let act = match action.as_str() {
            "approve" => RequestAction::Approve,
            "decline" => RequestAction::Decline,
            "retry" => RequestAction::Retry,
            _ => RequestAction::Delete,
        };
        let ctx = self.clone();
        self.rt.spawn(async move {
            let res = seerr.request_action(id, act).await;
            let _ = slint::invoke_from_event_loop(move || match res {
                Ok(()) => ctx.show_sr_requests(),
                Err(e) => ctx.sr_notify("Couldn't update the request", &e.to_string()),
            });
        });
    }

    /// Click on a request / title: take you to it in your library if it's there, else its page.
    pub fn sr_open_target(&self, kind: String, tmdb: String, available: bool) {
        let Ok(id) = tmdb.parse::<i64>() else { return };
        if available {
            self.open_in_library(kind, id);
        } else {
            self.navigate(Page::SeerrDetail { kind, id }, true);
        }
    }

    // ---------------------------------------------------------------- issues

    pub fn show_sr_issues(&self) {
        let Some(_) = self.sr_session() else { return self.show_sr_connect() };
        let filter = self.st.lock().unwrap().sr.issue_filter;
        if let Some(ui) = self.ui.upgrade() {
            ui.set_sr_issues(ModelRc::new(VecModel::<SIssue>::default()));
            ui.set_sr_issue_filter(filter as i32);
            ui.set_sr_issue_more(false);
            ui.set_page("sr-issues".into());
        }
        self.st.lock().unwrap().sr.issue_loaded = 0;
        self.load_sr_issues(false);
    }

    pub fn sr_issue_filter(&self, i: i32) {
        self.st.lock().unwrap().sr.issue_filter = i.max(0) as usize;
        self.show_sr_issues();
    }

    pub fn load_sr_issues(&self, append: bool) {
        let Some((seerr, user)) = self.sr_session() else { return };
        let Some((client, _)) = self.session() else { return };
        let my = if append { self.gen.load(Ordering::SeqCst) } else { self.begin() };
        let (filter, offset) = {
            let s = self.st.lock().unwrap();
            (ISSUE_FILTERS[s.sr.issue_filter.min(ISSUE_FILTERS.len() - 1)], if append { s.sr.issue_loaded } else { 0 })
        };
        let mine = if user.has(perm::MANAGE_ISSUES) || user.has(perm::VIEW_ISSUES) { None } else { Some(user.id) };
        let ctx = self.clone();
        self.rt.spawn(async move {
            let (list, total) = match seerr.issues(filter, 20, offset as u32, mine).await {
                Ok(r) => r,
                Err(e) => return ctx.sr_error(my, e),
            };
            ctx.sr_fill_titles(&seerr, list.iter().filter_map(|i| i.media.as_ref().map(|m| (m.media_type.clone(), m.tmdb_id.unwrap_or(0)))).collect()).await;
            let rows: Vec<(IssueData, Option<String>)> = {
                let s = ctx.st.lock().unwrap();
                list.iter()
                    .map(|i| {
                        let media = i.media.clone().unwrap_or_default();
                        let t = s.sr.titles.get(&(media.media_type.clone(), media.tmdb_id.unwrap_or(0))).cloned().unwrap_or_default();
                        let who = i.created_by.as_ref().map(|u| u.name()).unwrap_or_default();
                        let place = if i.problem_season > 0 {
                            format!(" · S{}{}", i.problem_season, if i.problem_episode > 0 { format!("E{}", i.problem_episode) } else { String::new() })
                        } else {
                            String::new()
                        };
                        let row = IssueData {
                            id: i.id.to_string().into(),
                            title: if t.title.is_empty() { format!("Issue #{}", i.id) } else { t.title.clone() }.into(),
                            subtitle: format!("{}{place} · by {who} · {}", i.type_label(), nice_date(&i.created_at)).into(),
                            status_text: if i.status == status::ISSUE_RESOLVED { "Resolved" } else { "Open" }.into(),
                            open: i.status != status::ISSUE_RESOLVED,
                        };
                        (row, t.poster.map(|p| sr::image_url(&p, "w185")))
                    })
                    .collect()
            };
            ctx.st.lock().unwrap().sr.issue_loaded = offset + rows.len();
            let loaded = offset + rows.len();
            let jobs: Vec<(Slot, String)> = rows.iter().enumerate().filter_map(|(i, (_, p))| p.clone().map(|u| (Slot::SIssue(offset + i), u))).collect();
            ctx.post(my, move |ui| {
                ui.set_busy(false);
                ui.set_sr_issue_more((loaded as i64) < total);
                let new: Vec<SIssue> = rows.into_iter().map(|(r, _)| r.into_ui()).collect();
                if append {
                    if let Some(m) = ui.get_sr_issues().as_any().downcast_ref::<VecModel<SIssue>>() {
                        for r in new {
                            m.push(r);
                        }
                    }
                } else {
                    ui.set_sr_issues(ModelRc::new(VecModel::from(new)));
                }
            });
            ctx.spawn_images(&client, my, jobs);
        });
    }

    pub fn show_sr_issue(&self, id: i64) {
        let Some((seerr, user)) = self.sr_session() else { return self.show_sr_connect() };
        let Some((client, _)) = self.session() else { return };
        let my = self.begin();
        self.st.lock().unwrap().sr.issue_open = id;
        if let Some(ui) = self.ui.upgrade() {
            ui.set_sr_comments(ModelRc::new(VecModel::<SComment>::default()));
            ui.set_page("sr-issue".into());
        }
        let ctx = self.clone();
        self.rt.spawn(async move {
            let issue = match seerr.issue(id).await {
                Ok(i) => i,
                Err(e) => return ctx.sr_error(my, e),
            };
            let media = issue.media.clone().unwrap_or_default();
            ctx.sr_fill_titles(&seerr, vec![(media.media_type.clone(), media.tmdb_id.unwrap_or(0))]).await;
            let t = ctx.st.lock().unwrap().sr.titles.get(&(media.media_type.clone(), media.tmdb_id.unwrap_or(0))).cloned().unwrap_or_default();
            let who = issue.created_by.as_ref().map(|u| u.name()).unwrap_or_default();
            let place = if issue.problem_season > 0 {
                format!(" · S{}{}", issue.problem_season, if issue.problem_episode > 0 { format!("E{}", issue.problem_episode) } else { String::new() })
            } else {
                String::new()
            };
            let comments: Vec<SComment> = issue
                .comments
                .iter()
                .map(|c| SComment { who: c.user.as_ref().map(|u| u.name()).unwrap_or_default().into(), text: c.message.clone().into(), when: nice_date(&c.created_at).into() })
                .collect();
            let open = issue.status != status::ISSUE_RESOLVED;
            let detail = IssueDetailData {
                id: issue.id.to_string().into(),
                title: if t.title.is_empty() { format!("Issue #{}", issue.id) } else { t.title.clone() }.into(),
                subtitle: format!("{}{place} · reported by {who} · {}", issue.type_label(), nice_date(&issue.created_at)).into(),
                status_text: if open { "Open" } else { "Resolved" }.into(),
                open,
                can_manage: user.has(perm::MANAGE_ISSUES),
            };
            let jobs: Vec<(Slot, String)> = t.poster.map(|p| vec![(Slot::SIssuePoster, sr::image_url(&p, "w342"))]).unwrap_or_default();
            ctx.post(my, move |ui| {
                ui.set_busy(false);
                ui.set_sr_issue(detail.into_ui());
                ui.set_sr_comments(ModelRc::new(VecModel::from(comments)));
            });
            ctx.spawn_images(&client, my, jobs);
        });
    }

    pub fn sr_issue_comment(&self, text: String) {
        let text = text.trim().to_string();
        if text.is_empty() {
            return;
        }
        let Some((seerr, _)) = self.sr_session() else { return };
        let id = self.st.lock().unwrap().sr.issue_open;
        let ctx = self.clone();
        self.rt.spawn(async move {
            let res = seerr.issue_comment(id, &text).await;
            let _ = slint::invoke_from_event_loop(move || match res {
                Ok(()) => ctx.show_sr_issue(id),
                Err(e) => ctx.sr_notify("Couldn't comment", &e.to_string()),
            });
        });
    }

    pub fn sr_issue_resolve(&self, resolved: bool) {
        let Some((seerr, _)) = self.sr_session() else { return };
        let id = self.st.lock().unwrap().sr.issue_open;
        let ctx = self.clone();
        self.rt.spawn(async move {
            let res = seerr.issue_set_resolved(id, resolved).await;
            let _ = slint::invoke_from_event_loop(move || match res {
                Ok(()) => ctx.show_sr_issue(id),
                Err(e) => ctx.sr_notify("Couldn't update the issue", &e.to_string()),
            });
        });
    }

    pub fn sr_issue_delete(&self) {
        let Some((seerr, _)) = self.sr_session() else { return };
        let id = self.st.lock().unwrap().sr.issue_open;
        let ctx = self.clone();
        self.rt.spawn(async move {
            let res = seerr.issue_delete(id).await;
            let _ = slint::invoke_from_event_loop(move || match res {
                Ok(()) => {
                    ctx.go_back();
                    ctx.show_sr_issues();
                }
                Err(e) => ctx.sr_notify("Couldn't delete the issue", &e.to_string()),
            });
        });
    }

    // ---------------------------------------------------------------- view all / people / watchlist

    pub fn show_sr_browse(&self, title: String) {
        let kind = match title.as_str() {
            "Trending" => Discover::Trending,
            "Popular movies" => Discover::Movies,
            "Popular series" => Discover::Tv,
            "Upcoming movies" => Discover::UpcomingMovies,
            "Upcoming series" => Discover::UpcomingTv,
            _ => return,
        };
        self.show_sr_collection(kind, title);
    }

    /// A studio, network or genre (or a home row's "view all"): its titles, filterable as you type.
    pub fn show_sr_collection(&self, kind: Discover, title: String) {
        if self.sr_session().is_none() {
            return self.show_sr_connect();
        }
        {
            let mut s = self.st.lock().unwrap();
            s.sr.browse = Some((kind, 0, 1));
            s.sr.browse_items.clear();
        }
        if let Some(ui) = self.ui.upgrade() {
            ui.set_sr_cards(ModelRc::new(VecModel::<Card>::default()));
            ui.set_sr_browse_title(title.into());
            ui.set_sr_browse_more(false);
            ui.set_sr_browse_query("".into());
            ui.set_sr_browse_filter(0);
            ui.set_page("sr-browse".into());
        }
        self.load_sr_browse(false);
    }

    pub fn load_sr_browse(&self, append: bool) {
        let Some((seerr, _)) = self.sr_session() else { return };
        let Some((client, _)) = self.session() else { return };
        let Some((kind, last, _)) = self.st.lock().unwrap().sr.browse else { return };
        let page = if append { last + 1 } else { 1 };
        let my = if append { self.gen.load(Ordering::SeqCst) } else { self.begin() };
        let ctx = self.clone();
        self.rt.spawn(async move {
            let p = match seerr.discover(kind, page).await {
                Ok(p) => p,
                Err(e) => return ctx.sr_error(my, e),
            };
            if ctx.gen.load(Ordering::SeqCst) != my {
                return;
            }
            {
                let mut s = ctx.st.lock().unwrap();
                if s.sr.browse.map(|b| b.0) != Some(kind) {
                    return;
                }
                s.sr.browse = Some((kind, page, p.total_pages.max(1) as u32));
                // Pages can overlap as popularity shifts; show each title once.
                let items = &mut s.sr.browse_items;
                for m in p.results.into_iter().filter(|m| m.media_type == "movie" || m.media_type == "tv") {
                    if !items.iter().any(|x| x.id == m.id && x.media_type == m.media_type) {
                        items.push(m);
                    }
                }
            }
            let more = (page as i64) < p.total_pages;
            let c2 = ctx.clone();
            ctx.post(my, move |ui| {
                ui.set_busy(false);
                ui.set_sr_browse_more(more);
                c2.browse_view(ui, my, &client);
            });
        });
    }

    /// Re-shows the "view all" page through its filter box and dropdown.
    pub fn sr_browse_refilter(&self) {
        let Some((client, _)) = self.session() else { return };
        let Some(ui) = self.ui.upgrade() else { return };
        self.browse_view(&ui, self.gen.load(Ordering::SeqCst), &client);
    }

    fn browse_view(&self, ui: &AppWindow, my: u64, client: &Client) {
        let (q, filter) = (ui.get_sr_browse_query().trim().to_lowercase(), ui.get_sr_browse_filter());
        let cards: Vec<CardData> = self.st.lock().unwrap().sr.browse_items.iter().map(media_card).filter(|c| browse_keep(c, &q, filter)).collect();
        let jobs = cards.iter().enumerate().filter_map(|(i, c)| c.image.clone().map(|u| (Slot::SCard(i), u))).collect();
        ui.set_sr_cards(cards_model(&cards));
        self.spawn_images(client, my, jobs);
    }

    pub fn show_sr_person(&self, id: i64) {
        let Some((seerr, _)) = self.sr_session() else { return self.show_sr_connect() };
        let Some((client, _)) = self.session() else { return };
        let my = self.begin();
        self.st.lock().unwrap().sr.person_credits.clear();
        if let Some(ui) = self.ui.upgrade() {
            ui.set_sr_person(SPerson::default());
            ui.set_sr_cards(ModelRc::new(VecModel::<Card>::default()));
            ui.set_sr_person_query("".into());
            ui.set_sr_person_filter(0);
            ui.set_page("sr-person".into());
        }
        let ctx = self.clone();
        self.rt.spawn(async move {
            let (person, credits) = tokio::join!(seerr.person(id), seerr.person_credits(id));
            let person = match person {
                Ok(p) => p,
                Err(e) => return ctx.sr_error(my, e),
            };
            let mut list: Vec<sr::Media> = credits.map(|c| c.cast).unwrap_or_default().into_iter().filter(|m| m.media_type == "movie" || m.media_type == "tv").collect();
            list.sort_by(|a, b| b.vote_count.unwrap_or(0).cmp(&a.vote_count.unwrap_or(0)));
            let mut seen = std::collections::HashSet::new();
            list.retain(|m| seen.insert((m.media_type.clone(), m.id)));
            ctx.st.lock().unwrap().sr.person_credits = list;

            let mut meta: Vec<String> = Vec::new();
            if let Some(d) = person.known_for_department.clone().filter(|d| !d.is_empty()) {
                meta.push(d);
            }
            if let Some(b) = person.birthday.clone().filter(|b| !b.is_empty()) {
                meta.push(match person.deathday.clone().filter(|d| !d.is_empty()) {
                    Some(d) => format!("{b} – {d}"),
                    None => format!("Born {b}"),
                });
            }
            if let Some(p) = person.place_of_birth.clone().filter(|p| !p.is_empty()) {
                meta.push(p);
            }
            let (name, meta, bio) = (person.name.clone(), meta.join("  ·  "), person.biography.clone().unwrap_or_default());
            let jobs: Vec<(Slot, String)> = person.profile_path.as_ref().map(|p| vec![(Slot::SPersonPhoto, sr::image_url(p, "w300"))]).unwrap_or_default();
            ctx.post(my, move |ui| {
                ui.set_sr_person(SPerson { name: name.into(), meta: meta.into(), bio: bio.into(), photo: Image::default() });
            });
            ctx.spawn_images(&client, my, jobs);
            // Credits grid (also starts the poster downloads).
            let c2 = ctx.clone();
            let _ = slint::invoke_from_event_loop(move || c2.sr_person_refilter());
        });
    }

    /// Re-applies the search text and Movies / Series filter to the person's credits.
    pub fn sr_person_refilter(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let Some((client, _)) = self.session() else { return };
        let q = ui.get_sr_person_query().trim().to_lowercase();
        let want = match ui.get_sr_person_filter() {
            1 => "movie",
            2 => "tv",
            _ => "",
        };
        let mut cards: Vec<CardData> = self
            .st
            .lock()
            .unwrap()
            .sr
            .person_credits
            .iter()
            .filter(|m| (want.is_empty() || m.media_type == want) && (q.is_empty() || m.display_title().to_lowercase().contains(&q)))
            .map(media_card)
            .collect();
        cards.sort_by_key(|c| c.badge_kind != 4); // in-library titles first (stable)
        let jobs = cards.iter().enumerate().filter_map(|(i, c)| c.image.clone().map(|u| (Slot::SCard(i), u))).collect();
        let my = self.begin();
        ui.set_busy(false);
        ui.set_sr_cards(cards_model(&cards));
        self.spawn_images(&client, my, jobs);
    }

    /// Add / remove the open title on the signed-in user's Seerr watchlist (works even with no requests left).
    pub fn sr_watchlist_toggle(&self) {
        let Some((seerr, _)) = self.sr_session() else { return };
        let Some(d) = self.st.lock().unwrap().sr.detail.clone() else { return };
        let Some(ui) = self.ui.upgrade() else { return };
        let on = ui.get_sr_detail().watchlisted;
        let ctx = self.clone();
        self.rt.spawn(async move {
            let res = if on { seerr.watchlist_remove(&d.kind, d.tmdb).await } else { seerr.watchlist_add(&d.kind, d.tmdb, &d.title).await };
            let _ = slint::invoke_from_event_loop(move || {
                let Some(ui) = ctx.ui.upgrade() else { return };
                let set = |v: bool| {
                    let mut det = ui.get_sr_detail();
                    det.watchlisted = v;
                    ui.set_sr_detail(det);
                };
                match res {
                    Ok(()) => set(!on),
                    Err(e) if !on && e.to_string().to_lowercase().contains("already") => set(true),
                    Err(e) => ctx.sr_notify("Watchlist", &e.to_string()),
                }
            });
        });
    }

    /// Setting "remove from watchlist once watched": after playback, if the movie (or the whole
    /// series an episode belongs to) is now marked watched, take it off the Seerr watchlist.
    pub fn watchlist_prune(&self, item_id: &str) {
        if !self.st.lock().unwrap().cfg.watchlist_autoremove {
            return;
        }
        let (Some((seerr, _)), Some((client, uid))) = (self.sr_session(), self.session()) else { return };
        let id = item_id.to_string();
        self.rt.spawn(async move {
            tokio::time::sleep(Duration::from_secs(3)).await; // let the server record the stop
            let Ok(item) = client.item(&uid, &id).await else { return };
            let (target, kind) = match (item.kind.as_str(), item.series_id.clone()) {
                ("Movie", _) => (item, "movie"),
                ("Episode", Some(sid)) => match client.item(&uid, &sid).await {
                    Ok(series) => (series, "tv"),
                    Err(_) => return,
                },
                _ => return,
            };
            if !target.user_data.as_ref().is_some_and(|u| u.played) {
                return;
            }
            let Some(tmdb) = target.provider_ids.iter().find(|(k, _)| k.eq_ignore_ascii_case("tmdb")).and_then(|(_, v)| v.parse::<i64>().ok()) else { return };
            // Not on the list is an error we don't care about.
            let _ = seerr.watchlist_remove(kind, tmdb).await;
        });
    }

    // ---------------------------------------------------------------- reporting a problem

    /// From a Seerr title page.
    pub fn sr_report_start(&self) {
        let (Some(ui), Some(d)) = (self.ui.upgrade(), self.st.lock().unwrap().sr.detail.clone()) else { return };
        if d.media_id <= 0 {
            self.sr_notify("Can't report yet", "Seerr doesn't track this title yet. Request it first, or report it once it's available.");
            return;
        }
        ui.set_sr_report_title(d.title.clone().into());
        ui.set_sr_report_tv(d.kind == "tv");
        ui.set_sr_report_text("".into());
        self.report_reset(&d, 0, &[]);
        self.report_sync(&ui);
        ui.set_sr_report_open(true);
    }

    /// From an item page in the media library: finds the title in Seerr through its TMDB id.
    pub fn report_from_library(&self) {
        let Some((seerr, _)) = self.sr_session() else {
            self.sr_notify("Requests isn't connected", "Open Requests and sign in to Seerr first.");
            return;
        };
        let Some((client, uid)) = self.session() else { return };
        let Some(ui) = self.ui.upgrade() else { return };
        let id = ui.get_detail().id.to_string();
        let ctx = self.clone();
        self.rt.spawn(async move {
            let fail = |ctx: &Ctx, msg: &str| {
                let (ctx, msg) = (ctx.clone(), msg.to_string());
                let _ = slint::invoke_from_event_loop(move || ctx.sr_notify("Can't report this", &msg));
            };
            let Ok(item) = client.item(&uid, &id).await else { return fail(&ctx, "Couldn't read the item from your media server.") };
            let tmdb_of = |i: &Item| i.provider_ids.iter().find(|(k, _)| k.eq_ignore_ascii_case("tmdb")).and_then(|(_, v)| v.parse::<i64>().ok());
            let (kind, tmdb, season, episode) = match item.kind.as_str() {
                "Movie" => ("movie", tmdb_of(&item), 0, 0),
                "Series" => ("tv", tmdb_of(&item), 0, 0),
                "Season" => {
                    let series = match &item.series_id {
                        Some(s) => client.item(&uid, s).await.ok(),
                        None => None,
                    };
                    ("tv", series.as_ref().and_then(tmdb_of), item.index_number.unwrap_or(0), 0)
                }
                "Episode" => {
                    let series = match &item.series_id {
                        Some(s) => client.item(&uid, s).await.ok(),
                        None => None,
                    };
                    ("tv", series.as_ref().and_then(tmdb_of), item.parent_index_number.unwrap_or(0), item.index_number.unwrap_or(0))
                }
                _ => return fail(&ctx, "Only movies, series, seasons and episodes can be reported."),
            };
            let Some(tmdb) = tmdb else { return fail(&ctx, "This item has no TMDB id, so Seerr can't match it.") };
            let d = if kind == "tv" { seerr.tv(tmdb).await } else { seerr.movie(tmdb).await };
            let d = match d {
                Ok(d) => d,
                Err(e) => return fail(&ctx, &e.to_string()),
            };
            let media_id = d.media_info.as_ref().map(|m| m.id).unwrap_or(0);
            if media_id <= 0 {
                return fail(&ctx, "Seerr doesn't know this title yet.");
            }
            let title = d.display_title();
            ctx.st.lock().unwrap().sr.detail = Some(DetailCtx { kind: kind.to_string(), tmdb, media_id, title: title.clone(), seasons: d.seasons.iter().map(|x| (x.season_number, x.episode_count.unwrap_or(0))).collect() });
            let ctx2 = ctx.clone();
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(ui) = ctx2.ui.upgrade() {
                    ui.set_sr_report_title(title.clone().into());
                    ui.set_sr_report_tv(kind == "tv");
                    ui.set_sr_report_text("".into());
                    // Copy it out first: holding the lock across `report_reset` (which locks again) deadlocks the UI.
                    let detail = ctx2.st.lock().unwrap().sr.detail.clone();
                    if let Some(d) = detail {
                        ctx2.report_reset(&d, season, &if episode > 0 { vec![episode] } else { Vec::new() });
                    }
                    ctx2.report_sync(&ui);
                    ui.set_sr_report_open(true);
                }
            });
        });
    }

    /// Fills the dialog's choices for a title: nothing ticked except Video, and the season / episodes
    /// it was opened on (from a season or episode page) if any.
    fn report_reset(&self, d: &DetailCtx, season: i32, episodes: &[i32]) {
        let mut s = self.st.lock().unwrap();
        let r = &mut s.sr.report;
        r.kinds = [true, false, false, false];
        r.season_idx = d.seasons.iter().filter(|x| x.0 > 0).position(|x| x.0 == season).map_or(0, |p| p + 1);
        r.eps = Vec::new();
        if r.season_idx > 0 {
            let count = d.seasons.iter().filter(|x| x.0 > 0).nth(r.season_idx - 1).map_or(0, |x| x.1).max(0) as usize;
            r.eps = (1..=count).map(|e| episodes.contains(&(e as i32))).collect();
        }
    }

    /// Pushes the dialog state (choices, ticks and the summaries shown on the drop-downs) to the UI.
    fn report_sync(&self, ui: &AppWindow) {
        let s = self.st.lock().unwrap();
        let (Some(d), r) = (&s.sr.detail, &s.sr.report) else { return };
        const KINDS: [&str; 4] = ["Video", "Audio", "Subtitles", "Other"];
        let rows = |labels: Vec<String>, on: Vec<bool>| ModelRc::new(VecModel::from(labels.into_iter().zip(on).map(|(label, on)| PickRow { label: label.into(), on }).collect::<Vec<_>>()));
        ui.set_sr_report_kinds(rows(KINDS.iter().map(|k| k.to_string()).collect(), r.kinds.to_vec()));
        let picked: Vec<&str> = KINDS.iter().zip(r.kinds).filter(|(_, on)| *on).map(|(k, _)| *k).collect();
        ui.set_sr_report_kinds_text(if picked.is_empty() { "Choose a problem".to_string() } else { picked.join(", ") }.into());
        let seasons: Vec<&(i32, i32)> = d.seasons.iter().filter(|x| x.0 > 0).collect();
        let mut names = vec!["All seasons".to_string()];
        names.extend(seasons.iter().map(|x| format!("Season {}", x.0)));
        ui.set_sr_report_seasons(ModelRc::new(VecModel::from(names.into_iter().map(SharedString::from).collect::<Vec<_>>())));
        ui.set_sr_report_season_index(r.season_idx as i32);
        ui.set_sr_report_eps(rows((1..=r.eps.len()).map(|e| format!("Episode {e}")).collect(), r.eps.clone()));
        let chosen: Vec<i32> = r.eps.iter().enumerate().filter(|(_, on)| **on).map(|(i, _)| i as i32 + 1).collect();
        ui.set_sr_report_eps_text(episode_summary(&chosen).into());
    }

    pub fn report_toggle_kind(&self, i: usize) {
        {
            let mut s = self.st.lock().unwrap();
            if let Some(k) = s.sr.report.kinds.get_mut(i) {
                *k = !*k;
            }
        }
        if let Some(ui) = self.ui.upgrade() {
            self.report_sync(&ui);
        }
    }

    pub fn report_pick_season(&self, idx: usize) {
        {
            let mut s = self.st.lock().unwrap();
            let count = s.sr.detail.as_ref().and_then(|d| d.seasons.iter().filter(|x| x.0 > 0).nth(idx.wrapping_sub(1)).map(|x| x.1)).unwrap_or(0).max(0) as usize;
            let r = &mut s.sr.report;
            r.season_idx = idx;
            r.eps = if idx > 0 { vec![false; count] } else { Vec::new() };
        }
        if let Some(ui) = self.ui.upgrade() {
            self.report_sync(&ui);
        }
    }

    pub fn report_toggle_ep(&self, i: usize) {
        {
            let mut s = self.st.lock().unwrap();
            if let Some(e) = s.sr.report.eps.get_mut(i) {
                *e = !*e;
            }
        }
        if let Some(ui) = self.ui.upgrade() {
            self.report_sync(&ui);
        }
    }

    pub fn report_all_eps(&self, on: bool) {
        self.st.lock().unwrap().sr.report.eps.iter_mut().for_each(|e| *e = on);
        if let Some(ui) = self.ui.upgrade() {
            self.report_sync(&ui);
        }
    }

    /// One issue per chosen problem and episode (Seerr issues hold a single type and episode).
    pub fn sr_report_submit(&self) {
        let Some((seerr, _)) = self.sr_session() else { return };
        let Some(d) = self.st.lock().unwrap().sr.detail.clone() else { return };
        let Some(ui) = self.ui.upgrade() else { return };
        let text = ui.get_sr_report_text().trim().to_string();
        let (kinds, season, episodes) = {
            let s = self.st.lock().unwrap();
            let r = &s.sr.report;
            let kinds: Vec<i32> = r.kinds.iter().enumerate().filter(|(_, on)| **on).map(|(i, _)| i as i32 + 1).collect();
            let season = if r.season_idx > 0 { d.seasons.iter().filter(|x| x.0 > 0).nth(r.season_idx - 1).map_or(0, |x| x.0) } else { 0 };
            let episodes: Vec<i32> = r.eps.iter().enumerate().filter(|(_, on)| **on).map(|(i, _)| i as i32 + 1).collect();
            (kinds, season, episodes)
        };
        if kinds.is_empty() {
            self.sr_notify("Choose a problem", "Pick at least one kind of problem.");
            return;
        }
        if text.is_empty() {
            self.sr_notify("Add a description", "Tell the admins what's wrong.");
            return;
        }
        ui.set_sr_report_open(false);
        ui.set_sr_busy(true);
        let ctx = self.clone();
        self.rt.spawn(async move {
            let targets: Vec<i32> = if episodes.is_empty() { vec![0] } else { episodes };
            let (mut sent, mut failed) = (0, None);
            for kind in &kinds {
                for ep in &targets {
                    match seerr.create_issue(*kind, &text, d.media_id, season, *ep).await {
                        Ok(()) => sent += 1,
                        Err(e) => failed = Some(e.to_string()),
                    }
                }
            }
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(ui) = ctx.ui.upgrade() {
                    ui.set_sr_busy(false);
                }
                match (sent, failed) {
                    (0, Some(e)) => ctx.sr_notify("Couldn't report the issue", &e),
                    (n, Some(e)) => ctx.sr_notify("Some reports failed", &format!("{n} sent, then: {e}")),
                    (1, None) => ctx.sr_notify("Issue reported", &format!("Thanks. The admins can now see your report about {}.", d.title)),
                    (n, None) => ctx.sr_notify("Issues reported", &format!("Thanks. {n} reports about {} are with the admins.", d.title)),
                }
            });
        });
    }
}

/// "Whole season", "Episode 3" or "Episodes 1-4, 6".
fn episode_summary(eps: &[i32]) -> String {
    match eps {
        [] => "Whole season".to_string(),
        [e] => format!("Episode {e}"),
        _ => {
            let mut parts: Vec<String> = Vec::new();
            let mut i = 0;
            while i < eps.len() {
                let mut j = i;
                while j + 1 < eps.len() && eps[j + 1] == eps[j] + 1 {
                    j += 1;
                }
                parts.push(if j > i { format!("{}-{}", eps[i], eps[j]) } else { eps[i].to_string() });
                i = j + 1;
            }
            format!("Episodes {}", parts.join(", "))
        }
    }
}

// ====================================================================== home row + notifications

/// (label, tag colour kind) for a request, combining its own status with the media's.
pub fn req_status(r: &sr::Request) -> (String, i32) {
    let media = r.media.clone().unwrap_or_default();
    if r.status == status::REQ_DECLINED {
        return ("Declined".into(), 5);
    }
    match media.status {
        status::MEDIA_AVAILABLE => ("Available".into(), 4),
        status::MEDIA_PARTIAL => ("Partial".into(), 3),
        _ => match sr::downloads_label(&media.downloads()) {
            // e.g. "Processing S01E03": only when something is really downloading
            Some(label) if r.status != status::REQ_PENDING => (label, 2),
            _ => ("Requested".into(), 1),
        },
    }
}

#[derive(Default, Serialize, Deserialize, Clone)]
struct Seen {
    #[serde(default)]
    issues: Vec<i64>,
    #[serde(default)]
    issues_init: bool,
    /// my issue id -> (status, comment count) as last seen
    #[serde(default)]
    my_issues: HashMap<String, (i32, usize)>,
    #[serde(default)]
    movies: Vec<i64>,
    /// series tmdb id -> ids of episodes (and "season:N" markers) already announced
    #[serde(default)]
    series: HashMap<String, Vec<String>>,
}

fn seen_path() -> PathBuf {
    data_dir().join("seen.json")
}

/// What has been announced so far, and whether the record was missing or unreadable (then nothing is
/// announced this round, only recorded: an empty record used to replay every recent request as "ready").
fn load_seen() -> (Seen, bool) {
    match std::fs::read_to_string(seen_path()).ok().and_then(|s| serde_json::from_str::<Seen>(&s).ok()) {
        Some(s) => (s, false),
        None => (Seen::default(), true),
    }
}

/// Written to a temporary file and renamed, so a check killed mid-write (Android stops background jobs
/// freely) can never leave a half-written record behind.
fn save_seen(s: &Seen) {
    let _ = std::fs::create_dir_all(data_dir());
    let mut s = s.clone();
    // Far more than a check ever looks at (the newest requests and issues), so nothing announced comes back.
    keep_newest(&mut s.movies, SEEN_CAP);
    keep_newest(&mut s.issues, SEEN_CAP);
    if let Ok(t) = serde_json::to_string(&s) {
        let _ = foyer_core::write_atomic(&seen_path(), t.as_bytes());
    }
}

const SEEN_CAP: usize = 2000;

fn keep_newest<T>(v: &mut Vec<T>, cap: usize) {
    v.drain(..v.len().saturating_sub(cap));
}

/// How many of the newest requests are watched for alerts and listed on the Manage alerts page.
// shortcut: one page; page through the rest if people with more requests than this miss alerts.
pub const WATCHED_REQUESTS: u32 = 100;

pub const NOTIFY_INTERVALS: [u64; 4] = [5, 10, 30, 60];

/// Notifications still being put together, so a background check can wait for them.
static PENDING_NOTES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

#[cfg(target_os = "android")]
pub fn pending_notes() -> usize {
    PENDING_NOTES.load(Ordering::SeqCst)
}

struct PendingNote;

impl PendingNote {
    fn new() -> Self {
        PENDING_NOTES.fetch_add(1, Ordering::SeqCst);
        PendingNote
    }
}

impl Drop for PendingNote {
    fn drop(&mut self) {
        PENDING_NOTES.fetch_sub(1, Ordering::SeqCst);
    }
}

/// What the library holds of one requested title.
struct Looked {
    id: String,
    /// Movies: already played.
    watched: bool,
    /// Series: every episode; None when they couldn't be read.
    episodes: Option<Vec<Item>>,
}

/// Titles are looked up this many at a time: quick, without swamping a small server.
const LOOKUPS_AT_ONCE: usize = 8;

/// (is a series, TMDB id) -> what the library has. Titles it doesn't have are left out.
async fn look_up_titles(client: &Client, uid: &str, titles: Vec<(bool, i64)>) -> HashMap<(bool, i64), Looked> {
    let mut out = HashMap::new();
    for batch in titles.chunks(LOOKUPS_AT_ONCE) {
        let looks: Vec<_> = batch
            .iter()
            .map(|&(tv, tmdb)| {
                let (client, uid) = (client.clone(), uid.to_string());
                tokio::spawn(async move {
                    let id = client.find_by_tmdb(&uid, if tv { "tv" } else { "movie" }, tmdb).await?;
                    let episodes = if tv { client.series_episodes(&uid, &id).await.ok() } else { None };
                    let watched = !tv && client.item(&uid, &id).await.ok().and_then(|i| i.user_data).is_some_and(|u| u.played);
                    Some(((tv, tmdb), Looked { id, watched, episodes }))
                })
            })
            .collect();
        for look in looks {
            if let Ok(Some((key, found))) = look.await {
                out.insert(key, found);
            }
        }
    }
    out
}

/// "S1 E1-E3, E5" style summary of newly arrived episodes.
pub fn describe_eps(eps: &[&Item]) -> String {
    let mut by_season: std::collections::BTreeMap<i32, Vec<i32>> = std::collections::BTreeMap::new();
    for e in eps {
        by_season.entry(e.parent_index_number.unwrap_or(0)).or_default().push(e.index_number.unwrap_or(0));
    }
    let mut parts = Vec::new();
    for (season, mut list) in by_season {
        list.sort_unstable();
        list.dedup();
        let mut ranges: Vec<String> = Vec::new();
        let mut i = 0;
        while i < list.len() {
            let mut j = i;
            while j + 1 < list.len() && list[j + 1] == list[j] + 1 {
                j += 1;
            }
            ranges.push(if i == j { format!("E{}", list[i]) } else { format!("E{}–E{}", list[i], list[j]) });
            i = j + 1;
        }
        parts.push(format!("S{season} {}", ranges.join(", ")));
    }
    parts.join(" · ")
}

impl Ctx {
    /// Recent requests as cards for the home screen, tagged with their status.
    pub async fn sr_home_cards(&self) -> Vec<CardData> {
        let Some((seerr, user)) = self.sr_session() else { return Vec::new() };
        let Ok((list, _)) = seerr.requests("all", 14, 0, Some(user.id)).await else { return Vec::new() };
        self.sr_fill_titles(&seerr, list.iter().filter_map(|r| r.media.as_ref().map(|m| (m.media_type.clone(), m.tmdb_id.unwrap_or(0)))).collect()).await;
        let s = self.st.lock().unwrap();
        list.iter()
            .filter_map(|r| {
                let media = r.media.as_ref()?;
                let tmdb = media.tmdb_id?;
                let t = s.sr.titles.get(&(media.media_type.clone(), tmdb))?;
                let (badge, badge_kind) = req_status(r);
                let available = media.status == status::MEDIA_AVAILABLE || media.status == status::MEDIA_PARTIAL;
                let what = if media.media_type == "tv" { "Series" } else { "Movie" };
                Some(CardData {
                    id: tmdb.to_string(),
                    kind: format!("seerr:{}:{}", media.media_type, if available { 1 } else { 0 }),
                    title: t.title.clone(),
                    subtitle: if t.year.is_empty() { what.to_string() } else { format!("{} · {what}", t.year) },
                    progress: sr::downloads_fraction(&media.downloads()),
                    played: false,
                    favorite: false,
                    image: t.poster.as_ref().map(|p| sr::image_url(p, "w342")),
                    current: false,
                    next_season: false,
                    badge: badge.to_string(),
                    badge_kind,
                    overview: String::new(),
                })
            })
            .collect()
    }

    /// Starts the background check that announces when requested titles show up in the library.
    pub fn sr_start_notifier(&self) {
        let ctx = self.clone();
        self.rt.spawn(async move {
            tokio::time::sleep(Duration::from_secs(25)).await;
            loop {
                let (on, interval) = {
                    let s = ctx.st.lock().unwrap();
                    (s.cfg.seerr_enabled && s.cfg.notify_enabled, NOTIFY_INTERVALS[s.cfg.notify_interval.min(NOTIFY_INTERVALS.len() - 1)])
                };
                if on && ctx.sr_session().is_some() && ctx.session().is_some() {
                    {
                        let _one = notes::CHECKING.lock().await;
                        ctx.sr_check_available().await;
                    }
                    tokio::time::sleep(Duration::from_secs(interval * 60)).await;
                } else {
                    tokio::time::sleep(Duration::from_secs(30)).await;
                }
            }
        });
    }

    /// A requested title's setting and whether it was chosen for this title. Also notes the library id
    /// on a choice made before the title arrived.
    fn request_alert_for(&self, tv: bool, tmdb: i64, item: &str) -> (Alert, bool) {
        let (alert, chosen, unplaced) = {
            let s = self.st.lock().unwrap();
            let rule = s.cfg.title_rules.iter().find(|r| r.is(tv, tmdb, item));
            (rule.map_or_else(|| s.cfg.request_default(tv), |r| r.alert), rule.is_some(), rule.is_some_and(|r| r.item.is_empty()))
        };
        if unplaced {
            self.update_cfg(|c| c.title_rules.iter_mut().filter(|r| r.is(tv, tmdb, "")).for_each(|r| r.item = item.to_string()));
        }
        (alert, chosen)
    }

    /// Compares what is in the library with what the user has already been told about.
    /// Seerr only announces whole movies / seasons; a new series can have one or two episodes
    /// ready long before that, so this watches the library directly, episode by episode.
    pub(crate) async fn sr_check_available(&self) {
        let Some((seerr, user)) = self.sr_session() else { return };
        let Some((client, uid)) = self.session() else { return };
        let cfg = self.st.lock().unwrap().cfg.clone();
        let others = cfg.notify_others;
        let Ok((reqs, _)) = seerr.requests("all", WATCHED_REQUESTS, 0, (!others).then_some(user.id)).await else { return };
        self.sr_fill_titles(&seerr, reqs.iter().filter_map(|r| r.media.as_ref().map(|m| (m.media_type.clone(), m.tmdb_id.unwrap_or(0)))).collect()).await;
        let (mut seen, fresh_record) = load_seen();
        let mut notes: Vec<(String, String, Option<String>)> = Vec::new();
        dlog(&format!("notifier: checking {} requests", reqs.len()));

        // Seerr is asked for the right requests; check again so nobody else's can slip through.
        let approved = |r: &&sr::Request| matches!(r.status, status::REQ_APPROVED | status::REQ_COMPLETED);
        let mine = |r: &&sr::Request| others || r.requested_by.as_ref().is_none_or(|u| u.id == user.id);
        // The library is asked about every title first, several at a time: one after another took up to
        // two hundred round trips, long enough for Android to stop a background check part-way.
        let wanted_titles: std::collections::HashSet<(bool, i64)> = reqs
            .iter()
            .filter(approved)
            .filter(mine)
            .filter_map(|r| r.media.as_ref())
            .filter_map(|m| Some((m.media_type == "tv", m.tmdb_id?)))
            .filter(|(tv, tmdb)| *tv || !seen.movies.contains(tmdb))
            .collect();
        let mut library = look_up_titles(&client, &uid, wanted_titles.into_iter().collect()).await;
        for r in reqs.iter().filter(approved).filter(mine) {
            let Some(m) = &r.media else { continue };
            let Some(tmdb) = m.tmdb_id else { continue };
            let title = self.st.lock().unwrap().sr.titles.get(&(m.media_type.clone(), tmdb)).map(|t| t.title.clone()).unwrap_or_else(|| format!("#{tmdb}"));
            // Old requests are recorded silently the first time, so you are not flooded.
            let recent = r
                .created_at
                .as_deref()
                .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
                .is_some_and(|d| chrono::Utc::now().signed_duration_since(d).num_days() <= 14);
            // What is in the library is recorded whatever the setting, so changing it later replays nothing.
            if m.media_type == "movie" {
                if seen.movies.contains(&tmdb) {
                    continue;
                }
                if let Some(Looked { id: item_id, watched, .. }) = library.remove(&(false, tmdb)) {
                    seen.movies.push(tmdb);
                    let (alert, chosen) = self.request_alert_for(false, tmdb, &item_id);
                    // Already watched (or finished) in the library: nothing to announce.
                    if (recent || chosen) && alert != Alert::Never && !watched {
                        notes.push((format!("{title} is ready"), "Your requested movie is now available to watch.".into(), Some(item_id)));
                    }
                }
            } else if m.media_type == "tv" {
                let Some(found) = library.get(&(true, tmdb)) else { continue };
                let series_id = found.id.clone();
                let (alert, chosen) = self.request_alert_for(true, tmdb, &series_id);
                // A failed look must not be recorded as "no episodes yet".
                let Some(eps) = &found.episodes else { continue };
                let wanted: Vec<i32> = r.seasons.iter().map(|s| s.season_number).collect();
                let present: Vec<&Item> = eps
                    .iter()
                    .filter(|e| {
                        let sn = e.parent_index_number.unwrap_or(0);
                        sn != 0 && (wanted.is_empty() || wanted.contains(&sn))
                    })
                    .collect();
                let key = tmdb.to_string();
                let known = seen.series.get(&key).cloned();
                let new: Vec<&Item> = present.iter().copied().filter(|e| known.as_ref().is_none_or(|k| !k.contains(&e.id))).collect();
                // A title given its own setting is announced however old the request is.
                let baseline = known.is_none() && !chosen && (!recent || m.status == status::MEDIA_AVAILABLE);
                let mut ids = known.unwrap_or_default();
                ids.extend(new.iter().map(|e| e.id.clone()));
                // A followed series announces its own episodes.
                if !new.is_empty() && !baseline && !self.is_following(&series_id) {
                    if announces_batch(alert, new.len(), present.len()) {
                        notes.push((format!("New episodes of {title}"), describe_eps(&new), Some(new[0].id.clone())));
                    } else if alert == Alert::Season {
                        if let Ok(d) = seerr.tv(tmdb).await {
                            // Only a requested season that these episodes complete.
                            for s in d.seasons.iter().filter(|s| s.season_number > 0 && new.iter().any(|e| e.parent_index_number == Some(s.season_number))) {
                                let have = present.iter().filter(|e| e.parent_index_number == Some(s.season_number)).count() as i32;
                                let marker = format!("season:{}", s.season_number);
                                if s.episode_count.is_some_and(|t| t > 0 && have >= t) && !ids.contains(&marker) {
                                    ids.push(marker);
                                    let first = present.iter().find(|e| e.parent_index_number == Some(s.season_number)).map(|e| e.id.clone());
                                    notes.push((format!("{title}: season {} is ready", s.season_number), format!("All {have} episodes are available."), first));
                                }
                            }
                        }
                    }
                }
                seen.series.insert(key, ids);
            }
        }
        self.sr_check_issues(&seerr, &user, &mut seen, &mut notes).await;
        save_seen(&seen);
        if fresh_record {
            dlog("notifier: no readable record of what was announced; recorded this round silently");
            notes.clear();
        }

        // At most four separate notifications per check, then one summary.
        let total = notes.len();
        for (title, body, item) in notes.iter().take(4) {
            self.notify_user(title.clone(), body.clone(), item.clone());
        }
        if total > 4 {
            self.notify_user(format!("{} more titles are ready", total - 4), "Open Requests to see them.".into(), None);
        }
    }


    /// Notices about issues: new reports (for people who manage issues) and replies / resolution
    /// on the issues you reported yourself.
    async fn sr_check_issues(&self, seerr: &Seerr, user: &sr::User, seen: &mut Seen, notes: &mut Vec<(String, String, Option<String>)>) {
        let (mgr_on, mine_on) = {
            let s = self.st.lock().unwrap();
            (s.cfg.notify_issues, s.cfg.notify_my_issues)
        };
        let title_of = |ctx: &Ctx, m: &Option<sr::ReqMedia>| -> String {
            let m = m.clone().unwrap_or_default();
            ctx.st.lock().unwrap().sr.titles.get(&(m.media_type.clone(), m.tmdb_id.unwrap_or(0))).map(|t| t.title.clone()).unwrap_or_else(|| "a title".into())
        };
        let place = |i: &sr::Issue| {
            if i.problem_season > 0 {
                format!(" S{}{}", i.problem_season, if i.problem_episode > 0 { format!("E{}", i.problem_episode) } else { String::new() })
            } else {
                String::new()
            }
        };

        let mut open_all: Vec<sr::Issue> = Vec::new();
        if mgr_on && (user.has(perm::MANAGE_ISSUES) || user.has(perm::VIEW_ISSUES)) {
            if let Ok((list, _)) = seerr.issues("open", 30, 0, None).await {
                self.sr_fill_titles(seerr, list.iter().filter_map(|i| i.media.as_ref().map(|m| (m.media_type.clone(), m.tmdb_id.unwrap_or(0)))).collect()).await;
                open_all = list.clone();
                let baseline = !seen.issues_init; // the first look is recorded silently
                for i in &list {
                    if seen.issues.contains(&i.id) {
                        continue;
                    }
                    seen.issues.push(i.id);
                    let by_me = i.created_by.as_ref().is_some_and(|u| u.id == user.id);
                    if baseline || by_me {
                        continue;
                    }
                    let who = i.created_by.as_ref().map(|u| u.name()).unwrap_or_else(|| "someone".into());
                    // the first comment is the reporter's description
                    let text = seerr.issue(i.id).await.ok().and_then(|d| d.comments.first().map(|c| c.message.clone())).unwrap_or_default();
                    let snippet: String = text.chars().take(140).collect();
                    notes.push((
                        format!("New issue: {}{}", title_of(self, &i.media), place(i)),
                        format!("{} reported by {who}{}", i.type_label(), if snippet.is_empty() { String::new() } else { format!(": {snippet}") }),
                        Some(format!("issue:{}", i.id)),
                    ));
                }
                seen.issues_init = true;
            }
        }

        if mine_on {
            let mut list = seerr.issues("all", 30, 0, Some(user.id)).await.map(|r| r.0).unwrap_or_default();
            // Open issues others reported are watched too once you have replied on them.
            let extra: Vec<sr::Issue> = open_all.into_iter().filter(|i| !list.iter().any(|m| m.id == i.id)).collect();
            list.extend(extra);
            {
                self.sr_fill_titles(seerr, list.iter().filter_map(|i| i.media.as_ref().map(|m| (m.media_type.clone(), m.tmdb_id.unwrap_or(0)))).collect()).await;
                for i in &list {
                    let key = i.id.to_string();
                    let prev = seen.my_issues.get(&key).copied();
                    let own = i.created_by.as_ref().is_some_and(|u| u.id == user.id);
                    // The list may leave comments out, so open issues are read in full.
                    let (count, last_by_other, last_text) = if i.status != status::ISSUE_RESOLVED {
                        match seerr.issue(i.id).await {
                            Ok(d) => {
                                if !own && !d.comments.iter().any(|c| c.user.as_ref().is_some_and(|u| u.id == user.id)) {
                                    continue;
                                }
                                (
                                    d.comments.len(),
                                    d.comments.last().and_then(|c| c.user.as_ref().map(|u| u.id != user.id)).unwrap_or(false),
                                    d.comments.last().map(|c| c.message.clone()).unwrap_or_default(),
                                )
                            }
                            // Not recorded: the list's shorter count would make the next look announce old replies.
                            Err(_) => continue,
                        }
                    } else if own {
                        // The list may leave comments out: never lower the count, or reopening it would replay old replies.
                        (prev.map_or(0, |p| p.1).max(i.comments.len()), false, String::new())
                    } else {
                        continue;
                    };
                    if let Some((pstatus, pcount)) = prev {
                        let title = title_of(self, &i.media);
                        if i.status == status::ISSUE_RESOLVED && pstatus != status::ISSUE_RESOLVED {
                            notes.push((format!("Issue resolved: {title}"), "Your reported issue was marked as resolved.".into(), Some(format!("issue:{}", i.id))));
                        } else if count > pcount && last_by_other {
                            let snippet: String = last_text.chars().take(140).collect();
                            notes.push((format!("New reply on your issue: {title}"), snippet, Some(format!("issue:{}", i.id))));
                        }
                    }
                    seen.my_issues.insert(key, (i.status, count));
                }
            }
        }
    }

    // ---------------------------------------------------------------- admin: users

    pub fn sr_req_scope(&self, i: i32) {
        self.st.lock().unwrap().sr.req_scope = i.max(0) as usize;
        self.show_sr_requests();
    }

    pub fn show_sr_users(&self) {
        let Some((seerr, user)) = self.sr_session() else { return self.show_sr_connect() };
        if !user.has(perm::MANAGE_USERS) {
            self.sr_notify("Not allowed", "Your Seerr account doesn't have the Manage Users permission.");
            return;
        }
        let my = self.begin();
        if let Some(ui) = self.ui.upgrade() {
            ui.set_sr_users(ModelRc::new(VecModel::<SUser>::default()));
            ui.set_page("sr-users".into());
        }
        let ctx = self.clone();
        self.rt.spawn(async move {
            let (list, _) = match seerr.users(60, 0).await {
                Ok(r) => r,
                Err(e) => return ctx.sr_error(my, e),
            };
            let quota = |limit: Option<i64>, days: Option<i64>| match limit {
                Some(l) if l > 0 => format!("{l} per {} day{}", days.unwrap_or(7), if days.unwrap_or(7) == 1 { "" } else { "s" }),
                _ => "server default".to_string(),
            };
            let rows: Vec<SUser> = list
                .iter()
                .map(|u| {
                    let name = u.name();
                    SUser {
                        id: u.id.to_string().into(),
                        initial: name.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default().into(),
                        name: name.into(),
                        subtitle: format!(
                            "{} · {} requests · movies {} · series {}",
                            u.email.clone().unwrap_or_default(),
                            u.request_count,
                            quota(u.movie_quota_limit, u.movie_quota_days),
                            quota(u.tv_quota_limit, u.tv_quota_days)
                        )
                        .into(),
                        tag: if u.is_admin() { "Admin" } else { "" }.into(),
                    }
                })
                .collect();
            ctx.post(my, move |ui| {
                ui.set_busy(false);
                ui.set_sr_users(ModelRc::new(VecModel::from(rows)));
            });
        });
    }

    pub fn show_sr_user(&self, id: i64) {
        let Some((seerr, _)) = self.sr_session() else { return self.show_sr_connect() };
        let my = self.begin();
        if let Some(ui) = self.ui.upgrade() {
            ui.set_page("sr-user".into());
        }
        let ctx = self.clone();
        self.rt.spawn(async move {
            let (user, quota, settings, perms) = tokio::join!(seerr.user(id), seerr.user_quota(id), seerr.user_settings(id), seerr.user_permissions(id));
            let user = match user {
                Ok(u) => u,
                Err(e) => return ctx.sr_error(my, e),
            };
            let settings = match settings {
                Ok(s) => s,
                Err(e) => return ctx.sr_error(my, e),
            };
            let perms = perms.unwrap_or(user.permissions);
            let usage = match quota {
                Ok(q) => {
                    let part = |name: &str, p: &sr::QuotaPart| match p.limit {
                        Some(l) if l > 0 => format!("{name}: {} of {l} used in the last {} days", p.used, p.days.unwrap_or(7)),
                        _ => format!("{name}: {} used (no limit)", p.used),
                    };
                    format!("{}\n{}", part("Movies", &q.movie), part("Series", &q.tv))
                }
                Err(_) => "Usage isn't available.".to_string(),
            };
            let num = |k: &str| settings.get(k).and_then(|v| v.as_i64()).map(|n| n.to_string()).unwrap_or_default();
            let (ml, md, tl, td) = (num("movieQuotaLimit"), num("movieQuotaDays"), num("tvQuotaLimit"), num("tvQuotaDays"));
            let name = user.name();
            let email = user.email.clone().unwrap_or_default();
            ctx.st.lock().unwrap().sr.user_edit = Some(UserEdit { id, settings, perms });
            ctx.post(my, move |ui| {
                ui.set_busy(false);
                ui.set_sr_ud_name(name.into());
                ui.set_sr_ud_email(email.into());
                ui.set_sr_ud_usage(usage.into());
                ui.set_sr_q_movie_limit(ml.into());
                ui.set_sr_q_movie_days(md.into());
                ui.set_sr_q_tv_limit(tl.into());
                ui.set_sr_q_tv_days(td.into());
                ui.set_sr_p_admin(perms & perm::ADMIN != 0);
                ui.set_sr_p_request(perms & 32 != 0);
                ui.set_sr_p_auto(perms & 128 != 0);
                ui.set_sr_p_manage_requests(perms & 16 != 0);
                ui.set_sr_p_4k(perms & 1024 != 0);
                ui.set_sr_p_view(perms & 16384 != 0);
                ui.set_sr_p_create_issues(perms & 4_194_304 != 0);
                ui.set_sr_p_manage_issues(perms & 1_048_576 != 0);
            });
        });
    }

    pub fn sr_user_save(&self) {
        let Some((seerr, _)) = self.sr_session() else { return };
        let Some(edit) = self.st.lock().unwrap().sr.user_edit.clone() else { return };
        let Some(ui) = self.ui.upgrade() else { return };
        // blank = server default
        let q = |s: SharedString| -> serde_json::Value {
            match s.trim().parse::<i64>() {
                Ok(n) if n > 0 => serde_json::json!(n),
                _ => serde_json::Value::Null,
            }
        };
        let mut settings = edit.settings.clone();
        if let Some(o) = settings.as_object_mut() {
            o.insert("movieQuotaLimit".into(), q(ui.get_sr_q_movie_limit()));
            o.insert("movieQuotaDays".into(), q(ui.get_sr_q_movie_days()));
            o.insert("tvQuotaLimit".into(), q(ui.get_sr_q_tv_limit()));
            o.insert("tvQuotaDays".into(), q(ui.get_sr_q_tv_days()));
        }
        // Keep every permission bit the editor doesn't show; replace the ones it does.
        let wanted = [
            (32, ui.get_sr_p_request()),
            (128, ui.get_sr_p_auto()),
            (16, ui.get_sr_p_manage_requests()),
            (1024, ui.get_sr_p_4k()),
            (16384, ui.get_sr_p_view()),
            (4_194_304, ui.get_sr_p_create_issues()),
            (1_048_576, ui.get_sr_p_manage_issues()),
        ];
        let mut perms = edit.perms & !EDIT_BITS.iter().fold(0, |a, b| a | b);
        for (bit, on) in wanted {
            if on {
                perms |= bit;
            }
        }
        ui.set_sr_busy(true);
        let ctx = self.clone();
        self.rt.spawn(async move {
            let r1 = seerr.save_user_settings(edit.id, &settings).await;
            let r2 = if edit.perms & perm::ADMIN != 0 { Ok(()) } else { seerr.set_user_permissions(edit.id, perms).await };
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(ui) = ctx.ui.upgrade() {
                    ui.set_sr_busy(false);
                }
                match (r1, r2) {
                    (Ok(()), Ok(())) => {
                        ctx.sr_notify("Saved", "The user's limits and permissions were updated.");
                        ctx.show_sr_user(edit.id);
                    }
                    (Err(e), _) | (_, Err(e)) => ctx.sr_notify("Couldn't save", &e.to_string()),
                }
            });
        });
    }

    /// In-app banner plus (optionally) a system notification, both with the title's poster and, for
    /// something you can watch, a Play button. `item` is a library item id, "issue:N" or "settings".
    pub fn notify_user(&self, title: String, body: String, item: Option<String>) {
        dlog(&format!("notification: {title} / {body}"));
        let target = item.clone().unwrap_or_default();
        // Something new is in the library: show it on Home too.
        if !target.is_empty() && target != "settings" && !target.starts_with("issue:") {
            self.refresh_home_soon();
        }
        let note_id = self.record_note(&title, &body, &target);
        {
            let ctx = self.clone();
            let (title, body, target) = (title.clone(), body.clone(), target.clone());
            let _ = slint::invoke_from_event_loop(move || {
                let Some(ui) = ctx.ui.upgrade() else { return };
                ui.set_note_title(title.clone().into());
                ui.set_note_body(body.into());
                ui.set_note_item(target.into());
                ui.set_note_play("".into());
                ui.set_note_image(Image::default());
                ui.set_note_open(true);
                let weak = ui.as_weak();
                slint::Timer::single_shot(Duration::from_secs(12), move || {
                    if let Some(ui) = weak.upgrade() {
                        if ui.get_note_title().as_str() == title {
                            ui.set_note_open(false);
                        }
                    }
                });
            });
        }
        // Look up the poster and whether it can be played, then show the picture and the system
        // notification (which needs the picture).
        let ctx = self.clone();
        let pending = PendingNote::new();
        self.rt.spawn(async move {
            let _pending = pending;
            let (image_url, play) = ctx.note_look_up(&target).await;
            let bytes = match (&image_url, ctx.session()) {
                (Some(u), Some((client, _))) => cached_image(&client, u).await.ok(),
                _ => None,
            };
            ctx.note_set_rich(note_id, image_url.clone().unwrap_or_default(), play.clone().unwrap_or_default());
            if let Some(b) = bytes.clone() {
                let ctx2 = ctx.clone();
                let (title2, play2) = (title.clone(), play.clone().unwrap_or_default());
                let decoded = tokio::task::spawn_blocking(move || {
                    let rgba = image::load_from_memory(&b).ok()?.to_rgba8();
                    let (w, h) = rgba.dimensions();
                    Some(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(rgba.as_raw(), w, h))
                })
                .await
                .ok()
                .flatten();
                let _ = slint::invoke_from_event_loop(move || {
                    let Some(ui) = ctx2.ui.upgrade() else { return };
                    if ui.get_note_title().as_str() == title2 {
                        if let Some(buf) = decoded {
                            ui.set_note_image(Image::from_rgba8(buf));
                        }
                        ui.set_note_play(play2.into());
                    }
                });
            }
            if !ctx.st.lock().unwrap().cfg.notify_windows {
                return;
            }
            // The picture as a file (Windows toasts take a path) and the buttons.
            let image = bytes.as_ref().and_then(|b| {
                let dir = data_dir().join("toast");
                std::fs::create_dir_all(&dir).ok()?;
                let ext = if b.starts_with(&[0x89, b'P', b'N', b'G']) { "png" } else { "jpg" };
                let path = dir.join(format!("{note_id}.{ext}"));
                std::fs::write(&path, b).ok()?;
                Some(path)
            });
            let mut actions: Vec<(String, String)> = Vec::new();
            if let Some(id) = &play {
                actions.push(("Play".into(), format!("play:{id}")));
            }
            if !target.is_empty() {
                actions.push((if target.starts_with("issue:") { "View issue" } else if target == "settings" { "Open settings" } else { "Open in library" }.into(), if target == "settings" { target.clone() } else { format!("open:{target}") }));
            }
            let rich = crate::platform::RichNote { id: note_id, title, body, image, image_bytes: bytes, target: if target.is_empty() { String::new() } else if target == "settings" { target.clone() } else { format!("open:{target}") }, actions };
            let _ = tokio::task::spawn_blocking(move || crate::platform::system_notify_rich(&rich)).await;
            // Old pictures are not needed once shown.
            if let Ok(rd) = std::fs::read_dir(data_dir().join("toast")) {
                let cutoff = std::time::SystemTime::now() - Duration::from_secs(3 * 86400);
                for e in rd.flatten() {
                    if e.metadata().and_then(|m| m.modified()).is_ok_and(|t| t < cutoff) {
                        let _ = std::fs::remove_file(e.path());
                    }
                }
            }
        });
    }

    /// The poster URL for a notification's target, and the item to play (movies and episodes).
    async fn note_look_up(&self, target: &str) -> (Option<String>, Option<String>) {
        if target.is_empty() || target == "settings" || target.starts_with("issue:") {
            return (None, None);
        }
        let Some((client, uid)) = self.session() else { return (None, None) };
        let Ok(item) = client.item(&uid, target).await else { return (None, None) };
        // An episode or season is announced with its series' poster, which is what you recognise.
        let url = client.series_poster_url(&item, 400).or_else(|| client.image_url(&item, ImageKind::Primary, 400));
        let play = matches!(item.kind.as_str(), "Movie" | "Episode").then(|| item.id.clone());
        (url, play)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ep(season: i32, episode: i32) -> Item {
        Item { parent_index_number: Some(season), index_number: Some(episode), ..Default::default() }
    }

    #[test]
    fn summarises_new_episodes_in_ranges() {
        let eps = [ep(1, 1), ep(1, 2), ep(1, 3), ep(1, 5), ep(2, 1)];
        let refs: Vec<&Item> = eps.iter().collect();
        assert_eq!(describe_eps(&refs), "S1 E1–E3, E5 · S2 E1");
        let one = [ep(3, 7)];
        let r: Vec<&Item> = one.iter().collect();
        assert_eq!(describe_eps(&r), "S3 E7");
    }

    #[test]
    fn names_who_requested() {
        let req = |uid: i64, name: &str, is4k: bool, st: i32, seasons: &[i32]| sr::Request {
            status: st,
            is4k,
            requested_by: Some(sr::User { id: uid, display_name: Some(name.into()), ..Default::default() }),
            seasons: seasons.iter().map(|n| sr::ReqSeason { season_number: *n }).collect(),
            ..Default::default()
        };
        let reqs = vec![req(1, "Me", false, status::REQ_APPROVED, &[1]), req(2, "Sam", false, status::REQ_PENDING, &[2]), req(3, "Ann", true, status::REQ_PENDING, &[]), req(4, "Bo", false, status::REQ_DECLINED, &[])];
        assert_eq!(requesters(&reqs, 1, false, None), "Sam and you");
        assert_eq!(requesters(&reqs, 1, false, Some(2)), "Sam");
        assert_eq!(requesters(&reqs, 1, false, Some(1)), "you");
        assert_eq!(requesters(&reqs, 1, true, None), "Ann");
        assert_eq!(requesters(&[], 1, false, None), "");
    }

    #[test]
    fn links_studios_networks_and_genres() {
        let m: sr::Detail = serde_json::from_str(r#"{"id":1,"genres":[{"id":28,"name":"Action"}],
            "productionCompanies":[{"id":420,"name":"Marvel Studios","logoPath":"/a.png"},{"id":0,"name":"Nobody"}]}"#).unwrap();
        let l = detail_links(&m, "movie");
        assert_eq!(l[0], ("Genres".to_string(), vec![("mgenre".to_string(), 28, "Action".to_string())]));
        assert_eq!(l[1], ("Studios".to_string(), vec![("studio".to_string(), 420, "Marvel Studios".to_string())]));
        assert!(detail_facts(&m, "movie", None).iter().all(|f| f.0 != "Studios"));
        let t: sr::Detail = serde_json::from_str(r#"{"id":2,"genres":[{"id":18,"name":"Drama"}],"networks":[{"id":213,"name":"Netflix"}]}"#).unwrap();
        let l = detail_links(&t, "tv");
        assert_eq!(l[0].1[0].0, "tgenre");
        assert_eq!(l[1], ("Network".to_string(), vec![("network".to_string(), 213, "Netflix".to_string())]));
        assert_eq!(collection("network", 213), Some(Discover::Network(213)));
        assert_eq!(collection("movie", 1), None);
    }

    #[test]
    fn filters_browse_titles() {
        let card = |t: &str, k: i32| CardData { title: t.into(), badge_kind: k, ..tile("x", 1, t, None) };
        assert!(browse_keep(&card("Iron Man", 0), "iron", 0));
        assert!(!browse_keep(&card("Thor", 0), "iron", 0));
        assert!(browse_keep(&card("Thor", 0), "", 1));
        assert!(!browse_keep(&card("Thor", 4), "", 1));
        assert!(browse_keep(&card("Thor", 2), "", 2));
        assert!(browse_keep(&card("Thor", 3), "", 3));
    }

    #[test]
    fn lists_release_dates_and_money() {
        assert_eq!(money(165_000_000), "$165,000,000");
        assert_eq!(money(999), "$999");
        let d: sr::Detail = serde_json::from_str(r#"{"id":1,"status":"Released","budget":160000000,"revenue":836800000,"originalLanguage":"en",
            "spokenLanguages":[{"english_name":"English","iso_639_1":"en","name":"English"}],
            "releases":{"results":[{"iso_3166_1":"GB","release_dates":[{"type":3,"release_date":"2010-07-16T00:00:00.000Z"}]},
              {"iso_3166_1":"US","release_dates":[{"type":3,"release_date":"2010-07-15T00:00:00.000Z"},{"type":4,"release_date":"2010-12-07T00:00:00.000Z"},{"type":5,"release_date":"2010-12-07T00:00:00.000Z"}]}]}}"#).unwrap();
        let f = detail_facts(&d, "movie", Some("GB"));
        let get = |l: &str| f.iter().find(|x| x.0 == l).map(|x| x.1.clone()).unwrap_or_default();
        assert_eq!(get("In cinemas"), "16 Jul 2010");
        assert_eq!(get("Digital"), "7 Dec 2010");
        assert_eq!(get("Physical"), "7 Dec 2010");
        assert_eq!(get("Budget"), "$160,000,000");
        assert_eq!(get("Revenue"), "$836,800,000");
        assert_eq!(get("Original language"), "English");
        assert_eq!(get("Status"), "Released");
    }

    #[test]
    fn labels_request_status() {
        let mk = |status, media, downloads: Vec<sr::Download>| sr::Request {
            status,
            media: Some(sr::ReqMedia { status: media, download_status: downloads, ..Default::default() }),
            ..Default::default()
        };
        let dl = vec![sr::Download { episode: Some(sr::DownloadEp { season_number: 1, episode_number: 1 }), ..Default::default() }];
        let lab = |r: &sr::Request| {
            let (t, k) = req_status(r);
            (t, k)
        };
        assert_eq!(lab(&mk(status::REQ_PENDING, 0, vec![])), ("Requested".to_string(), 1));
        assert_eq!(lab(&mk(status::REQ_APPROVED, status::MEDIA_AVAILABLE, vec![])), ("Available".to_string(), 4));
        assert_eq!(lab(&mk(status::REQ_APPROVED, status::MEDIA_PARTIAL, vec![])), ("Partial".to_string(), 3));
        // approved and "processing" with nothing downloading is just requested
        assert_eq!(lab(&mk(status::REQ_APPROVED, status::MEDIA_PROCESSING, vec![])), ("Requested".to_string(), 1));
        // processing only while a download is running, with the episode
        assert_eq!(lab(&mk(status::REQ_APPROVED, status::MEDIA_PROCESSING, dl)), ("Processing S01E01".to_string(), 2));
        assert_eq!(lab(&mk(status::REQ_DECLINED, 0, vec![])), ("Declined".to_string(), 5));
    }
}
