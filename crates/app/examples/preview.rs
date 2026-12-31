//! Renders a screen of the UI to a PNG with the software renderer, for checking layouts without a
//! device: `cargo run -p foyer --example preview -- <page> <width_px> <height_px> <scale> <touch|tv|desktop> <out.png>`
use slint::platform::software_renderer::{MinimalSoftwareWindow, PremultipliedRgbaColor, RepaintBufferType};
use slint::platform::{Platform, WindowAdapter, WindowEvent};
use slint::{ComponentHandle, PhysicalSize, PlatformError};
use std::rc::Rc;

struct P(Rc<MinimalSoftwareWindow>);
impl Platform for P {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        Ok(self.0.clone())
    }
}

/// A synthetic 16:9 still (warm light on the left, a dark figure shape) so the fade can be judged without artwork.
fn sample_still() -> slint::Image {
    let (w, h) = (640u32, 360u32);
    let mut buf = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(w, h);
    for (i, px) in buf.make_mut_slice().iter_mut().enumerate() {
        let (x, y) = ((i as u32 % w) as f32 / w as f32, (i as u32 / w) as f32 / h as f32);
        let glow = (1.0 - ((x - 0.3).powi(2) + (y - 0.35).powi(2)).sqrt() * 1.6).clamp(0.0, 1.0);
        let figure = if (x - 0.62).abs() < 0.12 && y > 0.25 { 0.55 } else { 1.0 };
        *px = slint::Rgba8Pixel { r: (60.0 + 170.0 * glow * figure) as u8, g: (45.0 + 120.0 * glow * figure) as u8, b: (35.0 + 70.0 * glow) as u8, a: 255 };
    }
    slint::Image::from_rgba8(buf)
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let page = a.get(1).cloned().unwrap_or_else(|| "settings".into());
    let (w, h): (u32, u32) = (a.get(2).and_then(|s| s.parse().ok()).unwrap_or(900), a.get(3).and_then(|s| s.parse().ok()).unwrap_or(2000));
    let scale: f32 = a.get(4).and_then(|s| s.parse().ok()).unwrap_or(2.5);
    let kind = a.get(5).cloned().unwrap_or_else(|| "touch".into());
    let out = a.get(6).cloned().unwrap_or_else(|| "preview.png".into());

    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(P(window.clone()))).unwrap();
    let ui = foyer::AppWindow::new().unwrap();
    window.dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor: scale });
    window.set_size(PhysicalSize::new(w, h));
    let device = ui.global::<foyer::Device>();
    device.set_touch(kind == "touch");
    device.set_tv(kind == "tv");
    device.set_linux(kind == "linux");
    // A computer with Settings > Appearance > TV mode on.
    if kind == "tvmode" {
        foyer::show_tv_mode(&ui, true);
    }
    // PREVIEW_ACROSS=<5, 6 or 7>: posters side by side on a TV.
    if let Some(n) = std::env::var("PREVIEW_ACROSS").ok().and_then(|n| n.parse().ok()) {
        ui.global::<foyer::Scale>().set_across(n);
    }
    if let Ok(t) = std::env::var("PREVIEW_TEXT") {
        ui.global::<foyer::Scale>().set_text_scale(t.parse().unwrap_or(1.0));
    }
    if std::env::var("PREVIEW_MENU").is_ok() {
        let lib = |t: &str, k: &str| foyer::Card { id: t.into(), kind: "CollectionFolder".into(), title: t.into(), subtitle: k.into(), ..Default::default() };
        foyer::show_libraries(&ui, vec![lib("TV shows", "tvshows"), lib("Movies", "movies"), lib("Collections", ""), lib("Live TV", "livetv"), lib("Playlists", "")]);
        ui.set_is_admin(true);
        ui.set_nav_open(kind != "tv" && kind != "tvmode");
        if page == "grid" && std::env::var("PREVIEW_FAVS").is_err() {
            ui.set_current_lib("Movies".into());
        }
    }
    if page == "home" {
        ui.set_hero_slides(slint::ModelRc::new(slint::VecModel::from(vec![foyer::HeroSlide { row: 1, label: "Continue Watching".into() }, foyer::HeroSlide { row: 2, label: "Newly added".into() }])));
        let card = |title: &str, sub: &str, progress: f32| foyer::Card { id: title.into(), kind: "Movie".into(), title: title.into(), subtitle: sub.into(), progress, ..Default::default() };
        let row = |title: &str, cards: Vec<foyer::Card>| foyer::Row { title: title.into(), wide: false, cards: slint::ModelRc::new(slint::VecModel::from(cards)) };
        ui.set_rows(slint::ModelRc::new(slint::VecModel::from(vec![
            row("My Media", vec![card("TV shows", "", 0.0), card("Movies", "", 0.0)]),
            row("Continue Watching", vec![card("Metropolis", "1h 29m remaining", 0.42), card("Safety Last!", "1923", 0.15)]),
            row("Recently Added", vec![card("Nosferatu", "1922", 0.0), card("The General", "1926", 0.0), card("Sunrise", "1927", 0.0), card("The Kid", "1921", 0.0)]),
        ])));
    }
    if let Ok(t) = std::env::var("PREVIEW_BANNER") {
        ui.set_home_banner(t.into());
    }
    // PREVIEW_CALM: the system asks for reduced motion.
    if std::env::var("PREVIEW_CALM").is_ok() {
        ui.global::<foyer::Scale>().set_reduce_motion(true);
    }
    // PREVIEW_SEASON=<name in foyer_core::season::SEASONS>: seasonal effects, with PREVIEW_DAY and PREVIEW_HOUR (PREVIEW_AT=<seconds> waits, so the snow has fallen a little).
    if let Ok(name) = std::env::var("PREVIEW_SEASON") {
        let num = |key: &str, or: u32| std::env::var(key).ok().and_then(|v| v.parse().ok()).unwrap_or(or);
        foyer::show_season(&ui, foyer_core::season::Season::from_name(&name), num("PREVIEW_DAY", 24), num("PREVIEW_HOUR", 23), 55);
    }
    // PREVIEW_ROULETTE=<number of posters>: the roulette slide.
    if let Some(n) = std::env::var("PREVIEW_ROULETTE").ok().and_then(|n| n.parse().ok()) {
        let (wall, wheel) = foyer::roulette_sample(n);
        ui.global::<foyer::Roulette>().set_wall(wall);
        ui.global::<foyer::Roulette>().set_wheel(wheel);
        ui.set_hero_slides(slint::ModelRc::new(slint::VecModel::from(vec![foyer::HeroSlide { row: 1, label: "Continue Watching".into() }, foyer::HeroSlide { row: 2, label: "Next Up".into() }, foyer::HeroSlide { row: 3, label: "Newly added".into() }, foyer::HeroSlide { row: -2, label: "Roulette".into() }])));
        ui.set_hero_i(3);
    }
    if page == "server" {
        ui.set_server_info(foyer::ServerInfo { name: "Media server".into(), detail: "Version 4.9 · running".into(), update: false, restart_pending: false });
        ui.set_can_go_back(true);
    }
    if page == "grid" {
        let card = |t: &str, s: &str| foyer::Card { id: t.into(), kind: "Movie".into(), title: t.into(), subtitle: s.into(), ..Default::default() };
        ui.set_grid_title("Movies".into());
        ui.set_lib_controls(true);
        ui.set_lib_total(8);
        ui.set_lib_genres(slint::ModelRc::new(slint::VecModel::from(vec![slint::SharedString::from("All genres"), slint::SharedString::from("Comedy")])));
        let mut cards = vec![card("Metropolis", "1927"), card("Nosferatu", "1922"), card("The General", "1926"), card("Safety Last!", "1923"), card("Sunrise", "1927"), card("The Kid", "1921")];
        if std::env::var("PREVIEW_MANY").is_ok() {
            cards = (0..60).map(|i| card(&format!("Film {i}"), "1930")).collect();
        }
        // PREVIEW_FAVS=<how many are watched>: Favourites, in its two sections.
        if let Some(n) = std::env::var("PREVIEW_FAVS").ok().and_then(|n| n.parse::<usize>().ok()) {
            ui.set_grid_title("Favourites".into());
            ui.set_lib_controls(false);
            ui.set_fav_tabs(slint::ModelRc::new(slint::VecModel::from(vec![slint::SharedString::from("TV"), slint::SharedString::from("Movies")])));
            ui.set_fav_tab(1);
            ui.set_fav_watched(n as i32);
            cards.iter_mut().take(n).for_each(|c| c.played = true);
        }
        ui.set_cards(slint::ModelRc::new(slint::VecModel::from(cards)));
    }
    // PREVIEW_COLOUR=<RRGGBB>: the accent, used exactly with PREVIEW_EXACT.
    if let Some(rgb) = std::env::var("PREVIEW_COLOUR").ok().and_then(|c| foyer_core::color::parse_hex(&c)) {
        let exact = std::env::var("PREVIEW_EXACT").is_ok();
        ui.set_accent_exact(exact);
        foyer::apply_accent(&ui, rgb, exact, true);
    }
    // PREVIEW_PROMPT=1 or 2: the player's "Skip intro" or "Play next".
    // PREVIEW_OFFER=1: the offer to switch to Auto, over the player.
    if std::env::var("PREVIEW_OFFER").is_ok() {
        ui.set_auto_offer_lower(std::env::var("PREVIEW_OFFER").is_ok_and(|v| v == "lower"));
        ui.set_auto_offer(true);
    }
    if let Some(k) = std::env::var("PREVIEW_PROMPT").ok().and_then(|k| k.parse().ok()) {
        ui.set_next_title("S1:E8 Si Vis Pacem, Para Bellum".into());
        ui.set_skip_kind(k);
    }
    if page == "detail" {
        ui.set_detail(foyer::Detail {
            poster: if std::env::var("PREVIEW_IMG").is_ok() { sample_still() } else { Default::default() },
            id: "1".into(),
            kind: "Episode".into(),
            title: "Lethe".into(),
            subtitle: "Star Trek: Discovery S1:E6".into(),
            meta: "7.3 · 21 Oct 2017 · 44m".into(),
            summary: "1080p H264 · English EAC3 5.1 (Default) · 2 subtitle tracks".into(),
            overview: "Burnham and Sarek are stranded after a mission goes wrong; Lorca discovers a connection with a stranger who knows far more about the ship than he lets on, and tensions across the crew boil over as the Discovery races to reach them in time.".repeat(if std::env::var("PREVIEW_LONG").is_ok() { 5 } else { 1 }).into(),
            playable: true,
            can_resume: true,
            progress: 0.3,
            remaining: "31m remaining".into(),
            ..Default::default()
        });
        let genres: Vec<slint::SharedString> = vec!["Drama".into(), "Science Fiction".into(), "Adventure".into()];
        ui.set_detail_genres(slint::ModelRc::new(slint::VecModel::from(genres)));
        ui.set_audio_options(slint::ModelRc::new(slint::VecModel::from(vec![slint::SharedString::from("English - EAC3 5.1 (Default)")])));
        ui.set_sub_options(slint::ModelRc::new(slint::VecModel::from(vec![slint::SharedString::from("Off"), slint::SharedString::from("English - SubRip")])));
        ui.set_sub_index(1);
        ui.set_version_options(slint::ModelRc::new(slint::VecModel::from(vec![slint::SharedString::from("Colour · 1080p"), slint::SharedString::from("Black & White · 1080p")])));
        ui.set_can_go_back(true);
        // PREVIEW_AIR=1: when the next episode airs.
        if std::env::var("PREVIEW_AIR").is_ok() {
            ui.set_next_air("Next episode (S2:E4): Tue 5 Jan at 02:00, in 3 days".into());
            ui.set_next_air_note("Your time. Airs Mon 4 Jan in the United States. Schedule from TVmaze".into());
        }
        // PREVIEW_RELATED=1: an episode with no overview, cast or genres, so the page is shorter than the window.
        if std::env::var("PREVIEW_RELATED").is_ok() {
            let mut d = ui.get_detail();
            d.overview = "".into();
            ui.set_detail(d);
            ui.set_detail_genres(Default::default());
            let eps: Vec<foyer::Card> = (1..=9).map(|i| foyer::Card { id: format!("e{i}").into(), kind: "Episode".into(), title: format!("S1:E{i}  Episode {i}").into(), subtitle: "44m".into(), ..Default::default() }).collect();
            ui.set_related(slint::ModelRc::new(slint::VecModel::from(eps)));
        }
        // PREVIEW_EPISODES=1: a season's page, with its list of episodes.
        if std::env::var("PREVIEW_EPISODES").is_ok() {
            let mut d = ui.get_detail();
            (d.kind, d.title, d.subtitle, d.playable) = ("Season".into(), "Season 1".into(), "Star Trek: Discovery".into(), false);
            ui.set_detail(d);
            let eps: Vec<foyer::Card> = ["The Vulcan Hello", "Battle at the Binary Stars", "Context Is for Kings", "The Butcher's Knife Cares Not for the Lamb's Cry"]
                .iter()
                .enumerate()
                .map(|(i, t)| foyer::Card {
                    id: if i == 2 { "x".into() } else { format!("e{i}").into() },
                    kind: "Episode".into(),
                    title: format!("S01E{:02} - {t}", i + 1).into(),
                    subtitle: "44m".into(),
                    played: i == 0,
                    progress: if i == 1 { 0.4 } else { 0.0 },
                    overview: "While patrolling Federation space, the U.S.S. Shenzhou encounters an object of unknown origin, putting the crew to the test.".into(),
                    ..Default::default()
                })
                .collect();
            ui.set_episodes(slint::ModelRc::new(slint::VecModel::from(eps)));
        }
        // The buttons of a season's page, or with PREVIEW_SERIES=1 of a series'.
        ui.set_season_play(0);
        ui.set_season_play_label("Play S1:E1".into());
        if std::env::var("PREVIEW_SERIES").is_ok() {
            let mut d = ui.get_detail();
            (d.kind, d.title, d.subtitle, d.playable) = ("Series".into(), "Star Trek: Discovery".into(), "".into(), false);
            ui.set_detail(d);
            ui.set_series_play_id("e1".into());
            ui.set_series_play_label("Resume S12:E10".into());
        }
        // PREVIEW_PEOPLE=1: a cast.
        if std::env::var("PREVIEW_PEOPLE").is_ok() {
            let cast: Vec<foyer::Card> = (1..=9).map(|i| foyer::Card { id: format!("p{i}").into(), kind: "Person".into(), title: format!("Actor {i}").into(), subtitle: "Role".into(), ..Default::default() }).collect();
            ui.set_detail_cast(slint::ModelRc::new(slint::VecModel::from(cast)));
        }
    }
    // PREVIEW_MINI=<titles queued>: a film playing in the mini player over the page (use PREVIEW_AT=1, for its animation).
    if let Some(n) = std::env::var("PREVIEW_MINI").ok().and_then(|n| n.parse().ok()) {
        ui.set_playing(true);
        ui.set_player_started(true);
        ui.set_player_title("Metropolis".into());
        ui.set_player_has_next(n > 0);
        ui.set_mini_frame(sample_still());
        ui.set_mini(true);
        let q = ui.global::<foyer::QueueUi>();
        q.set_on(true);
        q.set_now_id("x".into());
        q.set_count(n);
        q.set_next_title(if n > 0 { "The Cabinet of Dr. Caligari".into() } else { "".into() });
        q.on_has(move |_, _| std::env::var("PREVIEW_QUEUED").is_ok());
        if std::env::var("PREVIEW_TOAST").is_ok() {
            ui.set_toast("Plays next: The Cabinet of Dr. Caligari".into());
        }
    }
    if std::env::var("PREVIEW_ACCENT").is_ok() {
        ui.set_accent_mode(1);
    }
    if page == "detail" {
        ui.set_detail_ends("Ends at 3:29pm".into());
    }
    if page == "player" {
        ui.set_playing(true);
        ui.set_player_started(true);
        ui.set_controls_shown(std::env::var("PREVIEW_HIDE").is_err());
        ui.set_player_paused(std::env::var("PREVIEW_PAUSED").is_ok());
        ui.set_player_title("Star Trek: Discovery S1:E7 Magic to Make the Sanest Man Go Mad".into());
        ui.set_clock_text("12:00am".into());
        ui.set_player_pos(1680.0);
        ui.set_player_dur(2849.0);
        ui.set_player_ends("Ends at 12:19am".into());
        // PREVIEW_FILM=1: hours on the clock, and the buttons of an episode in a series.
        if std::env::var("PREVIEW_FILM").is_ok() {
            ui.set_player_pos(5280.0);
            ui.set_player_dur(8249.0);
            ui.set_player_has_prev(true);
            ui.set_player_has_next(true);
        }
    }
    if page == "player" && std::env::var("PREVIEW_SUBS").is_ok() {
        let row = |t: &str, d: &str| foyer::SubResult { id: "x".into(), title: t.into(), detail: d.into() };
        ui.set_sub_results(slint::ModelRc::new(slint::VecModel::from(vec![
            row("Star.Trek.Discovery.S01E07.1080p.WEB.H264-GROUP", "OpenSubtitles · srt · 12,431 downloads"),
            row("Star Trek Discovery 1x07", "OpenSubtitles · srt · 2,004 downloads"),
        ])));
        ui.set_sub_status("2 subtitles found".into());
        ui.set_sub_dialog_open(true);
    }
    if page == "player" && std::env::var("PREVIEW_CAST").is_ok() {
        use foyer::CastUi;
        let g = ui.global::<CastUi>();
        let t = |n: &str| foyer::CastTarget { name: n.into(), kind: "App on your server".into() };
        g.set_targets(slint::ModelRc::new(slint::VecModel::from(vec![
            t("Mandy - Chromecast (Emby for Android)"),
            t("Windows PC (Emby Theater)"),
            t("Chrome Windows (Emby Web)"),
            t("DESKTOP-P7NMGHA (Emby Theater)"),
            t("Arlo - iPad 2 (Emby for iOS)"),
            t("XBOX (Emby Xbox)"),
            t("Living room TV (Emby for Android TV)"),
        ])));
        g.set_open(true);
    }
    if page == "downloads" {
        use foyer::DownloadsUi;
        let row = |t: &str, st: &str, p: f32, state: i32, off: bool| foyer::DownloadRow { id: "x".into(), title: t.into(), status: st.into(), progress: p, state, offline: off };
        let g = ui.global::<DownloadsUi>();
        g.set_allowed(true);
        g.set_any(true);
        g.set_rows(slint::ModelRc::new(slint::VecModel::from(vec![
            row("Star Trek: Discovery S1:E7 Magic to Make the Sanest Man Go Mad", "42% · 610 MB of 1.4 GB", 0.42, 1, true),
            row("Avengers: Doomsday", "Ready to watch offline · 3.2 GB", 1.0, 2, true),
            row("Dune: Part Two", "Saved to Downloads/Foyer/Dune.mkv", 1.0, 2, false),
            row("Severance S2:E3 Who Is Alive?", "Failed: Interrupted", 0.0, 3, true),
        ])));
        if std::env::var("PREVIEW_OFFLINE").is_ok() {
            ui.set_offline(true);
        }
    }
    if page == "notifications" {
        let mk = |id: &str, title: &str, body: &str, read: bool| foyer::NoteRow { id: id.into(), title: title.into(), body: body.into(), item: "x".into(), when: "Today 17:29".into(), read, ..Default::default() };
        // A stand-in poster: a gradient block.
        let poster = || {
            let (w, h) = (92u32, 138u32);
            let mut buf = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(w, h);
            for (i, px) in buf.make_mut_slice().iter_mut().enumerate() {
                let (x, y) = ((i as u32 % w) as u8, (i as u32 / w) as u8);
                *px = slint::Rgba8Pixel { r: 40 + x, g: 90 + y / 2, b: 180, a: 255 };
            }
            slint::Image::from_rgba8(buf)
        };
        if std::env::var("PREVIEW_NOTE").is_ok() {
            ui.set_note_title("New episode of Star Trek: Discovery".into());
            ui.set_note_body("S1 E7 is ready to watch.".into());
            ui.set_note_item("x".into());
            ui.set_note_play("x".into());
            ui.set_note_image(poster());
            ui.set_note_open(true);
        }
        let rows = vec![
            mk("1", "Update available", "Foyer 0.26.3 is ready to install (Settings → About).", false),
            { let mut r = mk("2", "New episode", "Star Trek: Discovery S1:E7 is available.", false); r.image = poster(); r },
            mk("3", "Request ready", "Avengers: Doomsday is now in your library.", true),
        ];
        ui.set_notes(slint::ModelRc::new(slint::VecModel::from(rows)));
        ui.set_unread_count(2);
    }
    if page == "manage-alerts" {
        use foyer::{AlertRow, AlertsUi};
        ui.set_seerr_on(true);
        let g = ui.global::<AlertsUi>();
        g.set_can_others(true);
        g.set_selecting(std::env::var("PREVIEW_SELECT").is_ok());
        let row = |name: &str, detail: &str, choice: &str, picked: bool| AlertRow {
            key: name.into(),
            name: name.into(),
            detail: detail.into(),
            choices: slint::ModelRc::new(slint::VecModel::from(vec![slint::SharedString::from(choice)])),
            choice: 0,
            picked,
        };
        g.set_rows(slint::ModelRc::new(slint::VecModel::from(vec![
            row("Star Trek: Strange New Worlds", "Series · you requested it", "Once, when it starts", true),
            row("The Mentalist", "Series · requested by Sam", "Season complete", false),
            row("Severance", "Series", "Every episode", false),
            row("Avengers: Doomsday", "Movie · you requested it", "When it arrives", true),
        ])));
    }
    if page == "recordings" || std::env::var("PREVIEW_PROGRAM").is_ok() {
        use foyer::{DvrRow, DvrUi};
        let g = ui.global::<DvrUi>();
        g.set_can_record(true);
        let row = |t: &str, d: &str, kind: i32| DvrRow { id: "x".into(), title: t.into(), detail: d.into(), kind };
        g.set_rows(slint::ModelRc::new(slint::VecModel::from(vec![
            row("Doctor Who: The Star Beast", "BBC One · 29 Nov 18:30 – 19:30", 0),
            row("Match of the Day", "BBC One · 29 Nov 22:30 – 23:50", 1),
            row("Taskmaster", "Channel 4", 2),
            row("Planet Earth III: Oceans", "BBC One · 24 Nov 18:15", 3),
        ])));
        if std::env::var("PREVIEW_PROGRAM").is_ok() {
            g.set_program(foyer::Prog { id: "p".into(), title: "Doctor Who: The Star Beast".into(), sub: "6:30 PM – 7:30 PM".into(), now: true, channel: "c".into(), timer: "t".into(), ..Default::default() });
            g.set_channel_name("BBC One HD".into());
            g.set_sheet(true);
        }
    }
    // PREVIEW_SETUP=<state>: the code for signing in from a phone.
    if let Some(state) = std::env::var("PREVIEW_SETUP").ok().and_then(|s| s.parse().ok()) {
        let g = ui.global::<foyer::SetupUi>();
        g.set_on(true);
        g.set_state(state);
        g.set_code(foyer::code_image(&format!("https://foyer-setup.example.workers.dev/#{}", "BqK7xZ0".repeat(12))).unwrap());
    }
    if page == "login" && std::env::var("PREVIEW_CONNECT").is_ok() {
        ui.set_login_kind(3);
    }
    if let Some(tab) = std::env::var("PREVIEW_TAB").ok().and_then(|t| t.parse().ok()) {
        ui.global::<foyer::SettingsUi>().set_tab(tab);
    }
    if page == "sr-detail" {
        ui.set_sr_detail(foyer::SDetail {
            kind: "movie".into(),
            id: "27205".into(),
            title: "Inception".into(),
            meta: "2010  ·  2h 28m  ·  ★ 8.4  ·  Action, Science Fiction, Adventure".into(),
            tagline: "Your mind is the scene of the crime.".into(),
            overview: "Cobb, a skilled thief who commits corporate espionage by infiltrating the subconscious of his targets, is offered a chance to regain his old life.".into(),
            status_text: "Requested".into(),
            status_kind: 1,
            request_label: "Request".into(),
            requested_by: "Requested by Sam and you".into(),
            requested_4k: "4K requested by Ann".into(),
            ..Default::default()
        });
        let row = |l: &str, v: &str| foyer::InfoRow { head: false, label: l.into(), value: v.into() };
        let facts = vec![row("Status", "Released"), row("In cinemas", "16 Jul 2010"), row("Digital", "7 Dec 2010"), row("Physical", "7 Dec 2010"), row("Budget", "$160,000,000"), row("Revenue", "$836,800,000"), row("Original language", "English"), row("Country", "United Kingdom, United States of America")];
        ui.set_sr_facts(slint::ModelRc::new(slint::VecModel::from(facts)));
        let link = |k: &str, n: &str| foyer::SLink { kind: k.into(), id: "1".into(), name: n.into() };
        let links = vec![
            foyer::SLinkRow { label: "Genres".into(), links: slint::ModelRc::new(slint::VecModel::from(vec![link("mgenre", "Action"), link("mgenre", "Science Fiction"), link("mgenre", "Adventure")])) },
            foyer::SLinkRow { label: "Studios".into(), links: slint::ModelRc::new(slint::VecModel::from(vec![link("studio", "Legendary Pictures"), link("studio", "Syncopy"), link("studio", "Warner Bros. Pictures")])) },
        ];
        ui.set_sr_links(slint::ModelRc::new(slint::VecModel::from(links)));
    }
    if std::env::var("PREVIEW_PW").is_ok() {
        ui.global::<foyer::Prefs>().set_pw_open(true);
        ui.global::<foyer::Prefs>().set_pw_error("The current password isn't right.".into());
    }
    if page == "sr-discover" {
        ui.set_sr_quota("Movies: unlimited  ·  Series: unlimited".into());
        {
            use foyer::SrQuota;
            let g = ui.global::<SrQuota>();
            g.set_shown(true);
            g.set_movie_text("Movie: 3 of 5 left".into());
            g.set_movie_frac(0.6);
            g.set_movie_limited(true);
            g.set_tv_text("Series: 0 of 3 left".into());
            g.set_tv_frac(0.0);
            g.set_tv_limited(true);
        }
        ui.set_sr_user("Norman".into());
        ui.set_sr_manage_users(true);
        let tile = |k: &str, n: &str| foyer::Card { id: "1".into(), kind: k.into(), title: n.into(), ..Default::default() };
        let poster = |n: &str| foyer::Card { id: "1".into(), kind: "movie".into(), title: n.into(), subtitle: "2024 · Movie".into(), ..Default::default() };
        let row = |t: &str, wide: bool, cards: Vec<foyer::Card>| foyer::Row { title: t.into(), wide, cards: slint::ModelRc::new(slint::VecModel::from(cards)) };
        let rows = vec![
            row("Trending", false, ["Dune", "Wicked", "Alien", "Moana 2", "Gladiator II"].iter().map(|n| poster(n)).collect()),
            row("Movie genres", true, ["Action", "Adventure", "Animation", "Comedy", "Crime"].iter().map(|n| tile("mgenre", n)).collect()),
            row("Studios", true, ["Disney", "20th Century Studios", "Sony Pictures", "Warner Bros. Pictures"].iter().map(|n| tile("studio", n)).collect()),
            row("Networks", true, ["Netflix", "Disney+", "Prime Video", "Apple TV+"].iter().map(|n| tile("network", n)).collect()),
        ];
        ui.set_sr_rows(slint::ModelRc::new(slint::VecModel::from(rows)));
    }
    if page == "sr-browse" {
        ui.set_sr_browse_title("Marvel Studios".into());
        ui.set_sr_browse_more(true);
        let poster = |n: &str| foyer::Card { id: "1".into(), kind: "movie".into(), title: n.into(), subtitle: "2019 · Movie".into(), ..Default::default() };
        let cards: Vec<foyer::Card> = ["Avengers: Endgame", "Iron Man", "Thor", "Black Panther", "Loki", "Eternals"].iter().map(|n| poster(n)).collect();
        ui.set_sr_cards(slint::ModelRc::new(slint::VecModel::from(cards)));
    }
    if std::env::var("PREVIEW_DESC_ICON").is_ok() {
        ui.set_desc_icon(true);
        ui.set_desc_open(true);
    }
    if std::env::var("PREVIEW_CAST").is_ok() {
        let card = |n: &str| foyer::Card { id: "x".into(), kind: "Person".into(), title: n.into(), subtitle: "Actor".into(), ..Default::default() };
        let cards: Vec<foyer::Card> = ["Ann", "Bo", "Cy", "Di", "Ed", "Flo", "Gus"].iter().map(|n| card(n)).collect();
        ui.set_detail_cast(slint::ModelRc::new(slint::VecModel::from(cards)));
    }
    if std::env::var("PREVIEW_REPORT").is_ok() {
        use foyer::PickRow;
        let rows = |v: &[(&str, bool)]| slint::ModelRc::new(slint::VecModel::from(v.iter().map(|(l, on)| PickRow { label: (*l).into(), on: *on }).collect::<Vec<_>>()));
        ui.set_sr_report_title("Star Trek: Discovery".into());
        ui.set_sr_report_tv(true);
        ui.set_sr_report_kinds(rows(&[("Video", true), ("Audio", true), ("Subtitles", false), ("Other", false)]));
        ui.set_sr_report_kinds_text("Video, Audio".into());
        ui.set_sr_report_seasons(slint::ModelRc::new(slint::VecModel::from(vec![slint::SharedString::from("All seasons"), "Season 1".into(), "Season 2".into()])));
        ui.set_sr_report_season_index(1);
        ui.set_sr_report_eps(rows(&[("Episode 1", false), ("Episode 2", true), ("Episode 3", true), ("Episode 4", false)]));
        ui.set_sr_report_eps_text("Episodes 2-3".into());
        ui.set_sr_report_open(true);
    }
    if std::env::var("PREVIEW_NAV_OPEN").is_ok() {
        ui.set_nav_open(true);
    }
    // TV: the remote's focus is in the navigation rail (it opens with its labels).
    if std::env::var("PREVIEW_NAV_FOCUS").is_ok() {
        ui.global::<foyer::DpadNav>().set_in_nav(true);
    }
    // The app turns pull to refresh on per page through this; without it the patched touch path is never exercised.
    ui.global::<foyer::Pull>().on_enable(i_slint_core::items::set_pull_enabled);
    ui.set_page(page.into());
    ui.show().unwrap();
    slint::platform::update_timers_and_animations();
    let mut buf = vec![PremultipliedRgbaColor::default(); (w * h) as usize];
    for _ in 0..3 {
        slint::platform::update_timers_and_animations();
        window.draw_if_needed(|r| {
            r.render(&mut buf, w as usize);
        });
    }
    // PREVIEW_PRESS=UDLRSB: a remote's Up, Down, Left, Right, Select and Back, one after the other.
    if let Ok(keys) = std::env::var("PREVIEW_PRESS") {
        use slint::platform::Key;
        foyer::wire_dpad(&ui);
        for k in keys.chars() {
            let key = match k {
                'U' => Key::UpArrow,
                'D' => Key::DownArrow,
                'L' => Key::LeftArrow,
                'R' => Key::RightArrow,
                'S' => Key::Return,
                _ => Key::Back,
            };
            let text: slint::SharedString = key.into();
            window.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
            window.dispatch_event(WindowEvent::KeyReleased { text });
            for _ in 0..12 {
                std::thread::sleep(std::time::Duration::from_millis(15));
                slint::platform::update_timers_and_animations();
            }
            window.request_redraw();
            window.draw_if_needed(|r| {
                r.render(&mut buf, w as usize);
            });
        }
    }
    if let Some(secs) = std::env::var("PREVIEW_AT").ok().and_then(|s| s.parse::<f32>().ok()) {
        let until = std::time::Instant::now() + std::time::Duration::from_secs_f32(secs);
        while std::time::Instant::now() < until {
            std::thread::sleep(std::time::Duration::from_millis(16));
            slint::platform::update_timers_and_animations();
        }
        window.request_redraw();
        window.draw_if_needed(|r| {
            r.render(&mut buf, w as usize);
        });
    }
    // PREVIEW_HOVER=x,y (logical pixels): rest the mouse there, with a stand-in seek-bar still.
    if let Some((x, y)) = std::env::var("PREVIEW_HOVER").ok().and_then(|v| v.split_once(',').and_then(|(x, y)| Some((x.parse().ok()?, y.parse().ok()?)))) {
        let mut still = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(320, 180);
        for (i, p) in still.make_mut_slice().iter_mut().enumerate() {
            *p = slint::Rgba8Pixel { r: (i % 320 * 255 / 320) as u8, g: (i / 320) as u8, b: 160, a: 255 };
        }
        ui.set_preview_image(slint::Image::from_rgba8(still));
        ui.window().dispatch_event(slint::platform::WindowEvent::PointerMoved { position: slint::LogicalPosition::new(x, y) });
        for _ in 0..3 {
            slint::platform::update_timers_and_animations();
            window.request_redraw();
            window.draw_if_needed(|r| {
                r.render(&mut buf, w as usize);
            });
        }
    }
    // PREVIEW_DRAG=x,y,dx,dy (logical px): swipe from (x,y) by (dx,dy); prints how many pixels changed.
    if let Some(v) = std::env::var("PREVIEW_DRAG").ok().map(|v| v.split(',').filter_map(|n| n.parse::<f32>().ok()).collect::<Vec<_>>()).filter(|v| v.len() == 4) {
        let before: Vec<u32> = buf.iter().map(|p| u32::from_le_bytes([p.red, p.green, p.blue, p.alpha])).collect();
        let pos = |t: f32| slint::LogicalPosition::new(v[0] + v[2] * t, v[1] + v[3] * t);
        let frame = |buf: &mut Vec<PremultipliedRgbaColor>| {
            slint::platform::update_timers_and_animations();
            window.request_redraw();
            window.draw_if_needed(|r| {
                r.render(buf, w as usize);
            });
        };
        ui.window().dispatch_event(WindowEvent::PointerPressed { position: pos(0.0), button: slint::platform::PointerEventButton::Left });
        for i in 1..=12 {
            ui.window().dispatch_event(WindowEvent::PointerMoved { position: pos(i as f32 / 12.0) });
            std::thread::sleep(std::time::Duration::from_millis(16));
            frame(&mut buf);
        }
        ui.window().dispatch_event(WindowEvent::PointerReleased { position: pos(1.0), button: slint::platform::PointerEventButton::Left });
        for _ in 0..4 {
            std::thread::sleep(std::time::Duration::from_millis(60));
            frame(&mut buf);
        }
        let changed = buf.iter().zip(&before).filter(|(p, b)| u32::from_le_bytes([p.red, p.green, p.blue, p.alpha]) != **b).count();
        println!("drag changed {changed} pixels");
    }
    let mut img = image::RgbaImage::new(w, h);
    for (i, p) in buf.iter().enumerate() {
        img.put_pixel((i as u32) % w, (i as u32) / w, image::Rgba([p.red, p.green, p.blue, 255]));
    }
    img.save(&out).unwrap();
    println!("wrote {out}");
}
