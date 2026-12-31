//! Drives the real library page with a game controller's presses, without a screen.

use super::*;
use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, WindowAdapter};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

struct P(Rc<MinimalSoftwareWindow>);
impl Platform for P {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(self.0.clone())
    }
}

struct Rig {
    ui: AppWindow,
    window: Rc<MinimalSoftwareWindow>,
    opened: Rc<RefCell<String>>,
}

impl Rig {
    /// A window of `w` x `h` logical pixels, showing `cards` films.
    fn new(w: u32, h: u32, tv: bool, cards: usize) -> Rig {
        let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        slint::platform::set_platform(Box::new(P(window.clone()))).unwrap();
        let ui = AppWindow::new().unwrap();
        window.set_size(slint::PhysicalSize::new(w, h));
        ui.global::<Device>().set_tv(tv);
        ui.global::<DpadNav>().set_pad(!tv);
        wire_dpad(&ui);
        let opened = Rc::new(RefCell::new(String::new()));
        let o = opened.clone();
        ui.on_open_item(move |id, _| *o.borrow_mut() = id.to_string());
        ui.set_lib_controls(true);
        ui.set_lib_genres(ModelRc::new(VecModel::from((0..30).map(|i| SharedString::from(format!("Genre {i}"))).collect::<Vec<_>>())));
        ui.set_cards(films(0, cards));
        ui.set_page("grid".into());
        ui.show().unwrap();
        let rig = Rig { ui, window, opened };
        rig.wait(60);
        rig
    }

    /// Lets the page draw and its timers run.
    fn wait(&self, ms: u64) {
        let size = self.window.size();
        let mut buf = vec![slint::platform::software_renderer::Rgb565Pixel(0); (size.width * size.height) as usize];
        let until = Instant::now() + Duration::from_millis(ms);
        // By frames as well as by time: an unoptimised build can spend all of a short wait drawing once.
        let mut frames = ms / 16;
        while Instant::now() < until || frames > 0 {
            frames = frames.saturating_sub(1);
            slint::platform::update_timers_and_animations();
            self.window.draw_if_needed(|r| {
                r.render(&mut buf, size.width as usize);
            });
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn press(&self, a: Action) {
        remote_action(&self.ui, a);
        self.wait(20);
    }

    /// The film that Select would open now ("" when the focus is not on one).
    fn film(&self) -> String {
        self.opened.borrow_mut().clear();
        self.press(Action::Select);
        self.opened.borrow().clone()
    }

    fn dump(&self, what: &str) {
        let all = tvnav::reachable(self.ui.window());
        println!("{what}: {} controls, scroll {}", all.len(), self.scroll());
        for (i, r) in all.iter().enumerate().filter(|(i, r)| r.4 || *i + 3 > all.len()) {
            println!("  {i} {r:?}");
        }
    }

    fn scroll(&self) -> f32 {
        self.ui.global::<PageScroll>().get_y()
    }

    fn focus_at(&self, at: (f32, f32)) {
        assert!(tvnav::focus_at(self.ui.window(), at, true));
        self.wait(20);
    }
}

fn film(i: usize) -> Card {
    Card { id: format!("{i}").into(), kind: "Movie".into(), title: format!("Film {i}").into(), subtitle: "1930".into(), ..Default::default() }
}

fn films(from: usize, to: usize) -> ModelRc<Card> {
    ModelRc::new(VecModel::from((from..to).map(film).collect::<Vec<_>>()))
}

fn add(ui: &AppWindow, from: usize, to: usize, more: bool) {
    let model = ui.get_cards();
    let m = model.as_any().downcast_ref::<VecModel<Card>>().unwrap();
    (from..to).for_each(|i| m.push(film(i)));
    ui.set_lib_can_more(more);
}

/// Load more, with the button staying (`more`) or going away, then Down.
fn load_more(more: bool) {
    let rig = Rig::new(1280, 720, false, 119);
    rig.ui.set_lib_can_more(true);
    rig.wait(40);
    let pressed = Rc::new(Cell::new(0));
    let p = pressed.clone();
    rig.ui.on_lib_more(move || p.set(p.get() + 1));
    for _ in 0..60 {
        rig.press(Action::Down);
    }
    rig.press(Action::Select);
    assert_eq!(pressed.get(), 1, "Down reaches Load more");
    let at = rig.scroll();
    assert!(at < -1000.0);
    rig.dump("pressed");
    rig.wait(120); // the server takes a moment
    add(&rig.ui, 119, 239, more);
    rig.wait(150);
    rig.dump("added");
    assert_eq!(rig.film(), "119", "the focus is on the first new film");
    rig.press(Action::Down);
    let next: usize = rig.film().parse().unwrap();
    assert!(next > 119, "Down carries on into the new films, not at {next}");
    assert!(rig.scroll() <= at, "and the page stays down there");
}

#[test]
fn load_more_carries_on_when_more_remain() {
    load_more(true);
}

#[test]
fn load_more_carries_on_at_the_end_of_the_list() {
    load_more(false);
}

#[test]
fn every_letter_can_be_picked() {
    // Narrow enough that the letters scroll and the mouse arrows show over them.
    let rig = Rig::new(900, 700, false, 12);
    let picked = Rc::new(RefCell::new(String::new()));
    let p = picked.clone();
    rig.ui.on_lib_letter_picked(move |l| *p.borrow_mut() = l.to_string());
    // Find the row of letters: Select on "All" reports it.
    rig.focus_at((250.0, 0.0));
    for _ in 0..6 {
        rig.press(Action::Select);
        if picked.borrow().as_str() != "" {
            break;
        }
        rig.press(Action::Back);
        rig.press(Action::Down);
    }
    for _ in 0..40 {
        rig.press(Action::Left);
        rig.press(Action::Select);
        if picked.borrow().as_str() == "All" {
            break;
        }
    }
    for want in ["All", "#"].into_iter().map(String::from).chain(('A'..='Z').map(String::from)) {
        picked.borrow_mut().clear();
        rig.press(Action::Select);
        assert_eq!(*picked.borrow(), want);
        rig.press(Action::Right);
    }
}

#[test]
fn drop_downs_work_with_a_controller() {
    let rig = Rig::new(1280, 720, false, 12);
    let picked = Rc::new(Cell::new(-1));
    let (p, w) = (picked.clone(), rig.ui.as_weak());
    rig.ui.on_lib_genre_changed(move |i| {
        p.set(i);
        w.unwrap().set_lib_genre_index(i);
    });
    rig.ui.set_lib_genre_index(3);
    // The genre list is the control right of the sort list, above the letters.
    rig.focus_at((478.0, 112.0));
    rig.dump("genre");
    rig.press(Action::Select);
    rig.wait(60);
    rig.dump("open");
    rig.press(Action::Down);
    rig.press(Action::Down);
    rig.press(Action::Select);
    assert_eq!(picked.get(), 5, "opens on the current choice and moves from there");
    // Closed again, with the focus back where it was: Back leaves the choice alone when reopened.
    picked.set(-1);
    rig.press(Action::Select);
    rig.wait(60);
    rig.press(Action::Back);
    assert_eq!(picked.get(), -1);
    rig.press(Action::Select);
    rig.wait(60);
    rig.press(Action::Up);
    rig.press(Action::Select);
    assert_eq!(picked.get(), 4);
}

/// Settings > Appearance > Posters across.
#[test]
fn drop_downs_work_with_a_tv_remote() {
    let rig = tv_rig(0);
    let picked = Rc::new(Cell::new(-1));
    let p = picked.clone();
    rig.ui.on_set_tv_across(move |i| p.set(i));
    rig.ui.global::<SettingsUi>().set_tab(2);
    rig.ui.set_page("settings".into());
    rig.wait(100);
    rig.focus_at((700.0, 110.0));
    rig.press(Action::Select);
    rig.wait(60);
    assert_eq!(tvnav::reachable(rig.ui.window()).len(), 3, "only the list can be reached");
    rig.press(Action::Down);
    rig.press(Action::Select);
    assert_eq!(picked.get(), 2, "opens on the current choice and moves from there");
    picked.set(-1);
    rig.press(Action::Select);
    rig.wait(60);
    rig.press(Action::Back);
    assert_eq!(picked.get(), -1, "Back leaves the choice alone");
    rig.press(Action::Select);
    rig.wait(60);
    rig.press(Action::Up);
    rig.press(Action::Select);
    assert_eq!(picked.get(), 1);
}

#[test]
fn going_back_returns_to_the_same_film() {
    let rig = Rig::new(1280, 720, false, 240);
    let rt = tokio::runtime::Runtime::new().unwrap();
    let ctx = Ctx::new(rig.ui.as_weak(), rt.handle().clone(), player::Surface::new(|| {}), Config::default(), true);
    for _ in 0..30 {
        rig.press(Action::Down);
    }
    let (film, at) = (rig.film(), rig.scroll());
    rig.dump("left");
    assert!(!film.is_empty() && at < -1000.0);
    {
        let mut s = ctx.st.lock().unwrap();
        s.nav = vec![Page::Library { id: "lib".into(), title: "Movies".into() }];
        s.lib = LibView { parent: "lib".into(), loaded: 240, letter: Some("T".into()), ..Default::default() };
    }
    ctx.navigate(Page::Detail { id: film.clone() }, true);
    rig.ui.set_page("detail".into());
    rig.wait(60);
    ctx.go_back();
    assert_eq!(ctx.st.lock().unwrap().lib.letter.as_deref(), Some("T"));
    assert_eq!(ctx.grid_count(false), 240, "asks for everything that was loaded");
    // What the server's answer does, a little later.
    rig.ui.set_busy(true);
    rig.ui.set_cards(films(0, 0));
    rig.ui.set_page("grid".into());
    rig.wait(200);
    rig.ui.set_cards(films(0, 240));
    rig.ui.set_busy(false);
    rig.wait(900);
    rig.dump("back");
    assert!((rig.scroll() - at).abs() < 2.0, "{} is not {at}", rig.scroll());
    assert_eq!(rig.film(), film);
}

#[test]
fn a_posters_menu_closes_when_a_row_is_chosen() {
    let rig = Rig::new(1280, 720, false, 12);
    let flagged = Rc::new(Cell::new(0));
    let f = flagged.clone();
    rig.ui.global::<CardMenu>().on_flag(move |_, _, _| f.set(f.get() + 1));
    // The first poster's menu: Play, Open details, Mark watched...
    rig.focus_at((268.0, 210.0));
    let page = tvnav::reachable(rig.ui.window()).len();
    let menu: SharedString = slint::platform::Key::Menu.into();
    rig.ui.window().dispatch_event(slint::platform::WindowEvent::KeyPressed { text: menu });
    rig.wait(80);
    let open = tvnav::reachable(rig.ui.window());
    assert!(open.len() < page && open[0].4, "the menu is open with its first row focused");
    rig.press(Action::Down);
    rig.press(Action::Down);
    rig.press(Action::Select);
    rig.wait(40);
    assert_eq!(flagged.get(), 1);
    assert_eq!(tvnav::reachable(rig.ui.window()).len(), page, "and closed again");
}

/// Settings > Interface size: same window, more or less room in it, and it survives a change of monitor.
#[test]
fn interface_size_scales_everything() {
    let rig = Rig::new(1280, 720, false, 40);
    let w = rig.ui.window();
    for _ in 0..12 {
        rig.press(Action::Down);
    }
    let film = rig.film();
    assert!(!film.is_empty());
    for (scale, logical) in [(0.75, 1706.67), (1.25, 1024.0), (1.0, 1280.0)] {
        apply_ui_scale(&rig.ui, scale);
        rig.wait(60);
        assert_eq!(w.size(), slint::PhysicalSize::new(1280, 720), "the window itself does not change");
        assert!((w.scale_factor() - scale).abs() < 0.001);
        assert!((system_scale(w) - 1.0).abs() < 0.001);
        assert!((rig.ui.global::<Scale>().get_window_w() - logical).abs() < 1.0, "the page is laid out for the new room");
        assert_eq!(rig.film(), film, "the focus stays on the same film");
    }
    apply_ui_scale(&rig.ui, 0.75);
    w.dispatch_event(slint::platform::WindowEvent::ScaleFactorChanged { scale_factor: 2.0 });
    assert!((w.scale_factor() - 1.5).abs() < 0.001, "a new monitor's scale keeps the interface size");
    assert!((system_scale(w) - 2.0).abs() < 0.001);
}

/// At startup the size is known before the system's scale factor is.
#[test]
fn interface_size_starts_with_the_saved_one() {
    i_slint_core::api::init_ui_scale(1.25);
    let rig = Rig::new(1280, 720, false, 10);
    rig.ui.window().dispatch_event(slint::platform::WindowEvent::ScaleFactorChanged { scale_factor: 1.0 });
    assert!((rig.ui.window().scale_factor() - 1.25).abs() < 0.001);
    assert!((system_scale(rig.ui.window()) - 1.0).abs() < 0.001);
}

fn click(rig: &Rig, x: f32, y: f32) {
    use slint::platform::{PointerEventButton, WindowEvent};
    let position = slint::LogicalPosition::new(x, y);
    rig.window.dispatch_event(WindowEvent::PointerMoved { position });
    rig.window.dispatch_event(WindowEvent::PointerPressed { position, button: PointerEventButton::Left });
    rig.wait(20);
    rig.window.dispatch_event(WindowEvent::PointerReleased { position, button: PointerEventButton::Left });
}

/// Home on a phone or TV: two banner slides and enough rows to scroll.
fn home(rig: &Rig) {
    let rows: Vec<Row> = (0..8).map(|i| Row { title: format!("Row {i}").into(), wide: false, cards: films(0, 3) }).collect();
    rig.ui.set_rows(ModelRc::new(VecModel::from(rows)));
    rig.ui.set_hero_slides(ModelRc::new(VecModel::from(vec![HeroSlide { row: 0, label: "Next Up".into() }, HeroSlide { row: roulette::ROW, label: "Roulette".into() }])));
    rig.ui.set_page("home".into());
    rig.wait(300);
}

#[test]
fn the_selected_tab_goes_back_to_the_top_first() {
    let rig = Rig::new(400, 800, false, 0);
    rig.ui.global::<Device>().set_touch(true);
    rig.ui.global::<DpadNav>().set_pad(false);
    let homes = Rc::new(Cell::new(0));
    let h = homes.clone();
    rig.ui.on_go_home(move || h.set(h.get() + 1));
    home(&rig);
    rig.ui.global::<PageScroll>().set_y(-900.0);
    rig.wait(60);
    assert!(rig.scroll() < -800.0);
    click(&rig, 40.0, 768.0);
    rig.wait(900);
    assert_eq!((rig.scroll(), homes.get()), (0.0, 0), "glides up without reloading");
    click(&rig, 40.0, 768.0);
    rig.wait(300);
    assert_eq!(homes.get(), 1, "at the top it opens Home as before");
}

#[test]
fn the_wordmark_counts_taps_and_the_last_slide_spins() {
    let rig = Rig::new(400, 800, false, 0);
    rig.ui.global::<Device>().set_touch(true);
    rig.ui.global::<DpadNav>().set_pad(false);
    let (taps, spins) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
    let (t, s) = (taps.clone(), spins.clone());
    rig.ui.global::<Roulette>().on_tapped(move || t.set(t.get() + 1));
    rig.ui.global::<Roulette>().on_spin(move || s.set(s.get() + 1));
    home(&rig);
    for _ in 0..7 {
        click(&rig, 60.0, 46.0);
        rig.wait(40);
    }
    assert_eq!(taps.get(), 7);
    rig.ui.set_hero_i(1);
    rig.wait(60);
    click(&rig, 100.0, 250.0);
    rig.wait(60);
    assert_eq!((spins.get(), rig.opened.borrow().as_str()), (1, ""));
}

#[test]
fn up_at_the_top_of_home_taps_the_wordmark_for_a_remote() {
    let rig = Rig::new(1280, 720, true, 0);
    let taps = Rc::new(Cell::new(0));
    let t = taps.clone();
    rig.ui.global::<Roulette>().on_tapped_by_remote(move || t.set(t.get() + 1));
    home(&rig);
    rig.focus_at((40.0, 70.0));
    // The banner, then the bar, then nothing further up.
    for _ in 0..3 {
        rig.press(Action::Up);
    }
    assert!(taps.get() >= 2, "{}", taps.get());
    let before = taps.get();
    rig.press(Action::Down);
    assert_eq!(taps.get(), before);
}

#[test]
fn the_wheel_ticks_once_for_each_segment_it_passes() {
    let rig = Rig::new(400, 800, false, 0);
    rig.ui.global::<Device>().set_touch(true);
    let pegs = Rc::new(Cell::new(0));
    let p = pegs.clone();
    rig.ui.global::<Roulette>().on_peg(move || p.set(p.get() + 1));
    home(&rig);
    rig.ui.set_hero_i(1);
    rig.wait(60);
    assert_eq!(pegs.get(), 0, "only while it spins");
    rig.ui.global::<Roulette>().set_spinning(true);
    rig.ui.global::<Roulette>().set_turn(120.0);
    rig.wait(2800);
    // Drawing slowly can pass two lines in one frame.
    assert!((2..=4).contains(&pegs.get()), "{}", pegs.get());
}

/// What the menus report, as "action id" lines.
fn menu_log(ui: &AppWindow) -> Rc<RefCell<Vec<String>>> {
    let log = Rc::new(RefCell::new(Vec::new()));
    let add = |l: &Rc<RefCell<Vec<String>>>| {
        let l = l.clone();
        move |s: String| l.borrow_mut().push(s)
    };
    ui.global::<DownloadsUi>().set_allowed(true);
    ui.global::<Prefs>().set_can_playlist(true);
    let (a, b) = (add(&log), add(&log));
    ui.global::<DownloadsUi>().on_start(move |id, offline| a(format!("download {id} {offline}")));
    ui.global::<DownloadsUi>().on_remove(move |id, offline| b(format!("remove {id} {offline}")));
    let (a, b, c, d) = (add(&log), add(&log), add(&log), add(&log));
    ui.global::<CardMenu>().on_play(move |id, resume| a(format!("play {id} {resume}")));
    ui.global::<CardMenu>().on_flag(move |id, fav, on| b(format!("flag {id} {fav} {on}")));
    ui.global::<CardMenu>().on_cw_hide(move |id, title| c(format!("cw {id} {title}")));
    ui.global::<Prefs>().on_playlist_open(move |id| d(format!("playlist {id}")));
    let (a, b, c, d, e) = (add(&log), add(&log), add(&log), add(&log), add(&log));
    ui.on_open_item(move |id, _| a(format!("open {id}")));
    ui.on_toggle_follow(move || b("follow".into()));
    ui.on_hide_item(move || c("hide".into()));
    ui.on_cw_hide(move |season| d(format!("cw season {season}")));
    ui.on_lib_report_issue(move || e("report".into()));
    log
}

/// Chooses each row of a menu in turn, with a remote (unless `taps_only`) and with the mouse or a finger:
/// every row must act on its own item, and close the menu.
fn every_row(rig: &Rig, log: &Rc<RefCell<Vec<String>>>, taps_only: bool, open: impl Fn(), want: &[&str]) {
    for tap in [false, true] {
        for (row, action) in want.iter().enumerate() {
            if taps_only && !tap {
                continue;
            }
            log.borrow_mut().clear();
            open();
            rig.wait(80);
            let rows = tvnav::reachable(rig.ui.window());
            assert_eq!(rows.len(), want.len(), "the menu is open, with only its rows in reach");
            if tap {
                let r = rows[row];
                click(rig, (r.0 + r.2) / 2.0, (r.1 + r.3) / 2.0);
            } else {
                assert!(rows[0].4, "the first row has the focus");
                (0..row).for_each(|_| rig.press(Action::Down));
                rig.press(Action::Select);
            }
            rig.wait(40);
            assert_eq!(*log.borrow(), [action.to_string()], "row {row}, tap {tap}");
            assert_ne!(tvnav::reachable(rig.ui.window()).len(), want.len(), "row {row} closes the menu, tap {tap}");
        }
    }
}

#[test]
fn a_posters_menu_acts_on_its_own_film() {
    let rig = Rig::new(1280, 720, false, 12);
    let cards: Vec<Card> = (0..12).map(|i| Card { progress: 0.5, ..film(i + 70) }).collect();
    rig.ui.set_cards(ModelRc::new(VecModel::from(cards)));
    rig.wait(40);
    let log = menu_log(&rig.ui);
    let open = || {
        rig.focus_at((268.0, 210.0));
        let menu: SharedString = slint::platform::Key::Menu.into();
        rig.ui.window().dispatch_event(slint::platform::WindowEvent::KeyPressed { text: menu });
    };
    let want = ["play 70 true", "open 70", "flag 70 false true", "flag 70 true true", "download 70 true", "playlist 70", "download 70 false", "cw 70 Film 70"];
    every_row(&rig, &log, false, open, &want);
}

/// `at` is the left top corner of Options on the detail page.
fn options_menu(w: u32, h: u32, touch: bool, at: (f32, f32)) {
    let rig = Rig::new(w, h, false, 0);
    rig.ui.global::<Device>().set_touch(touch);
    rig.ui.global::<DpadNav>().set_pad(!touch);
    let log = menu_log(&rig.ui);
    rig.ui.set_sr_connected(true);
    rig.ui.set_sr_can_report(true);
    rig.ui.set_detail(Detail { id: "713183".into(), kind: "Episode".into(), title: "The Time of Angels".into(), ..Default::default() });
    rig.ui.set_page("detail".into());
    rig.wait(200);
    let open = || {
        if touch {
            click(&rig, at.0 + 20.0, at.1 + 20.0);
        } else {
            rig.focus_at(at);
            rig.press(Action::Select);
        }
    };
    every_row(&rig, &log, touch, open, &["cw season false", "cw season true", "download 713183 true", "download 713183 false", "report"]);
}

#[test]
fn the_options_menu_acts_on_the_open_title() {
    options_menu(1280, 720, false, (612.0, 128.0));
}

#[test]
fn the_options_menu_acts_on_the_open_title_on_a_phone() {
    options_menu(400, 800, true, (24.0, 346.0));
}

#[test]
fn a_posters_menu_can_queue_it_while_something_plays() {
    let rig = Rig::new(1280, 720, false, 12);
    let log = menu_log(&rig.ui);
    let l = log.clone();
    let q = rig.ui.global::<QueueUi>();
    q.set_on(true);
    q.set_now_id("99".into());
    q.on_toggle(move |id, title| l.borrow_mut().push(format!("queue {id} {title}")));
    let open = || {
        rig.focus_at((268.0, 210.0));
        let menu: SharedString = slint::platform::Key::Menu.into();
        rig.ui.window().dispatch_event(slint::platform::WindowEvent::KeyPressed { text: menu });
    };
    let want = ["play 0 false", "queue 0 Film 0", "open 0", "flag 0 false true", "flag 0 true true", "download 0 true", "playlist 0", "download 0 false"];
    every_row(&rig, &log, false, open, &want);
}

/// A film in the mini player over the library.
fn mini_rig(w: u32, h: u32, touch: bool) -> (Rig, Rc<RefCell<Vec<String>>>) {
    let rig = Rig::new(w, h, !touch, 12);
    rig.ui.global::<Device>().set_touch(touch);
    rig.ui.set_playing(true);
    rig.ui.set_player_started(true);
    rig.wait(40);
    rig.ui.set_mini(true);
    rig.wait(700);
    let keys = Rc::new(RefCell::new(Vec::new()));
    let k = keys.clone();
    rig.ui.on_player_key(move |name| k.borrow_mut().push(name.to_string()));
    (rig, keys)
}

fn key(rig: &Rig, key: slint::platform::Key) {
    let text: SharedString = key.into();
    rig.ui.window().dispatch_event(slint::platform::WindowEvent::KeyPressed { text: text.clone() });
    rig.ui.window().dispatch_event(slint::platform::WindowEvent::KeyReleased { text });
    rig.wait(40);
}

#[test]
fn the_mini_players_buttons_are_big_enough_and_work_on_a_phone() {
    let (rig, keys) = mini_rig(360, 800, true);
    // The bar's controls: above the navigation bar (64 px), below the page.
    let bar: Vec<_> = tvnav::reachable(rig.ui.window()).into_iter().filter(|r| r.1 >= 650.0 && r.3 <= 736.0 && r.3 - r.1 <= 72.5).collect();
    assert_eq!(bar.len(), 3, "open, pause, close: {bar:?}");
    assert!(bar.iter().all(|r| r.2 - r.0 >= 44.0 && r.3 - r.1 >= 44.0 && r.0 >= 0.0 && r.2 <= 360.0), "{bar:?}");
    let mut bar = bar;
    bar.sort_by(|a, b| a.0.total_cmp(&b.0));
    let tap = |r: &(f32, f32, f32, f32, bool)| {
        click(&rig, (r.0 + r.2) / 2.0, (r.1 + r.3) / 2.0);
        rig.wait(40);
    };
    assert!(bar[0].2 <= bar[1].0, "the open button stays clear of pause: {bar:?}");
    tap(&bar[1]);
    tap(&bar[2]);
    assert_eq!(*keys.borrow(), ["pause", "quit"]);
    assert!(rig.ui.get_mini());
    tap(&bar[0]);
    assert!(!rig.ui.get_mini(), "the picture and title open the video");
}

#[test]
fn a_tv_remote_reaches_the_mini_player_and_back_opens_it() {
    let (rig, keys) = mini_rig(960, 540, false);
    // Its strip of buttons sits in the bottom right corner.
    let strip: Vec<_> = tvnav::reachable(rig.ui.window()).into_iter().filter(|r| r.0 > 636.0 && r.1 > 465.0 && r.3 <= 525.0).collect();
    assert_eq!(strip.len(), 3, "full screen, pause, close: {strip:?}");
    let in_strip = |rig: &Rig| tvnav::reachable(rig.ui.window()).into_iter().any(|r| r.4 && r.0 > 636.0 && r.1 > 465.0);
    rig.focus_at((170.0, 215.0));
    for _ in 0..12 {
        if in_strip(&rig) {
            break;
        }
        rig.press(Action::Right);
    }
    assert!(in_strip(&rig), "Right gets there from the page");
    rig.press(Action::Select);
    assert_eq!(keys.borrow().len(), 0, "the first button is full screen");
    assert!(!rig.ui.get_mini());

    rig.wait(500);
    rig.ui.set_mini(true);
    rig.wait(700);
    rig.focus_at((300.0, 200.0));
    key(&rig, slint::platform::Key::Back);
    rig.ui.global::<DpadNav>().set_in_nav(true);
    key(&rig, slint::platform::Key::Back);
    assert!(!rig.ui.get_mini(), "Back with nowhere left to go returns to the video");
}

#[test]
fn an_episodes_row_can_queue_it_while_something_plays() {
    let (rig, _) = mini_rig(360, 1000, true);
    rig.ui.set_detail(Detail { id: "s".into(), kind: "Season".into(), title: "Season 1".into(), ..Default::default() });
    rig.ui.set_episodes(films(0, 2));
    rig.ui.set_page("detail".into());
    let q = rig.ui.global::<QueueUi>();
    let (queued, played) = (Rc::new(RefCell::new(Vec::new())), Rc::new(RefCell::new(0)));
    let (a, b) = (queued.clone(), played.clone());
    q.on_toggle(move |id, _| a.borrow_mut().push(id.to_string()));
    rig.ui.on_play(move |_, _, _| *b.borrow_mut() += 1);
    rig.ui.on_open_item({
        let b = played.clone();
        move |_, _| *b.borrow_mut() += 1
    });
    // Each row's own buttons, at its right-hand end.
    let buttons = |rig: &Rig| {
        rig.wait(100);
        tvnav::reachable(rig.ui.window()).into_iter().filter(|r| r.3 < 850.0 && r.0 >= 230.0 && r.2 - r.0 <= 45.0 && r.3 - r.1 >= 44.0).collect::<Vec<_>>()
    };
    let before = buttons(&rig).len();
    q.set_now_id("other".into());
    q.set_on(true);
    let with = buttons(&rig);
    assert_eq!(with.len(), before + 2, "one more on each row: {with:?}");
    // A phone stacks them: Play, then Play next below it.
    let mut with = with;
    with.sort_by(|a, b| a.1.total_cmp(&b.1));
    assert!(with[0].3 <= with[1].1, "they don't overlap: {with:?}");
    let first = with[1];
    click(&rig, (first.0 + first.2) / 2.0, (first.1 + first.3) / 2.0);
    rig.wait(40);
    let id = films(0, 1).row_data(0).unwrap().id.to_string();
    assert_eq!((queued.borrow().clone(), *played.borrow()), (vec![id.clone()], 0), "it queues, and neither opens nor plays");
    // What is playing cannot follow itself.
    q.set_now_id(id.into());
    assert_eq!(buttons(&rig).len(), before + 1);
}

/// What tapping the middle of the "Play next" / "Skip intro" button does, on a touch screen of this size.
fn tap_prompt(rig: &Rig, keys: &RefCell<Vec<String>>, kind: i32, shown: bool, paused: bool) -> Vec<String> {
    let size = rig.window.size();
    rig.ui.set_skip_kind(kind);
    rig.ui.set_player_paused(paused);
    rig.ui.set_controls_shown(shown);
    rig.wait(60);
    // The button by its size: 200 (play next) or 140 (skip intro) by 44.
    let want = if kind == 2 { 200.0 } else { 140.0 };
    let b = tvnav::reachable(rig.ui.window()).into_iter().find(|r| (r.2 - r.0 - want).abs() < 1.0 && (r.3 - r.1 - 44.0).abs() < 1.0).expect("the prompt's button");
    assert!(b.0 >= 0.0 && b.1 >= 0.0 && b.2 <= size.width as f32, "{b:?}");
    let mut got = Vec::new();
    // Near its top, in the middle and near its bottom.
    for y in [b.1 + 3.0, (b.1 + b.3) / 2.0, b.3 - 3.0] {
        keys.borrow_mut().clear();
        click(rig, (b.0 + b.2) / 2.0, y);
        rig.wait(20);
        got.push(keys.borrow().join(","));
        rig.ui.set_controls_shown(shown);
    }
    got
}

fn prompts_take_taps(w: u32, h: u32) {
    let rig = Rig::new(w, h, false, 12);
    rig.ui.global::<Device>().set_touch(true);
    rig.ui.set_playing(true);
    rig.ui.set_player_started(true);
    rig.ui.set_player_has_next(true);
    rig.ui.set_player_dur(1000.0);
    let keys = Rc::new(RefCell::new(Vec::new()));
    let k = keys.clone();
    rig.ui.on_player_key(move |name| k.borrow_mut().push(name.to_string()));
    let mut bad = Vec::new();
    for kind in [2, 1] {
        for (shown, paused) in [(false, false), (true, false), (false, true)] {
            let got = tap_prompt(&rig, &keys, kind, shown, paused);
            if got != ["skip", "skip", "skip"] {
                bad.push(format!("kind {kind}, controls {shown}, paused {paused}: {got:?}"));
            }
        }
    }
    assert!(bad.is_empty(), "{w}x{h}: {bad:#?}");
}

// The control bar has a second row below 760 px, and its background takes taps: the prompts must sit above it.
#[test]
fn play_next_takes_taps_on_an_upright_phone() {
    prompts_take_taps(400, 900);
}

#[test]
fn play_next_takes_taps_on_an_unfolded_phone() {
    prompts_take_taps(700, 840);
}

#[test]
fn play_next_takes_taps_on_a_wide_screen() {
    prompts_take_taps(1000, 700);
}

/// Favourites in two sections: every card opens its own title, watched ones under the first heading.
#[test]
fn favourites_sections_open_the_right_titles() {
    let rig = Rig::new(1000, 1400, false, 7);
    rig.ui.set_lib_controls(false);
    rig.ui.set_fav_tabs(ModelRc::new(VecModel::from(vec![SharedString::from("TV"), "Movies".into()])));
    let cards = |rig: &Rig| {
        let mut c: Vec<_> = tvnav::reachable(rig.ui.window()).into_iter().filter(|r| r.3 - r.1 > 150.0).collect();
        c.sort_by(|a, b| (a.1, a.0).partial_cmp(&(b.1, b.0)).unwrap());
        c
    };
    for watched in [0, 2, 7] {
        rig.ui.set_fav_watched(watched);
        rig.wait(100);
        let at = cards(&rig);
        assert_eq!(at.len(), 7, "{watched} watched: {at:?}");
        let titles: Vec<String> = at
            .iter()
            .map(|r| {
                rig.focus_at(((r.0 + r.2) / 2.0, (r.1 + r.3) / 2.0));
                rig.film()
            })
            .collect();
        assert_eq!(titles, ["0", "1", "2", "3", "4", "5", "6"], "{watched} watched");
        if watched == 2 {
            assert!(at[2].1 > at[1].3, "the unwatched ones start on a row of their own");
            assert_eq!(at[2].0, at[0].0);
        }
    }
}

#[test]
fn favourites_put_watched_first_and_keep_their_order() {
    let item = |id: &str, kind: &str, played: bool| -> Item { serde_json::from_value(serde_json::json!({ "Id": id, "Name": id, "Type": kind, "UserData": { "Played": played } })).unwrap() };
    let ids = |v: &[Item]| v.iter().map(|i| i.id.clone()).collect::<Vec<_>>().join("");
    let (v, n) = split_watched(vec![item("a", "Movie", false), item("b", "Movie", true), item("c", "Series", false), item("d", "Series", true)]);
    assert_eq!((ids(&v).as_str(), n), ("bdac", 2));
    let (v, n) = split_watched(vec![item("a", "Person", false), item("b", "Movie", true)]);
    assert_eq!((ids(&v).as_str(), n), ("ab", -1), "people and channels can't be watched");
}

// ---- the TV layout

fn lib(title: &str, kind: &str) -> Card {
    Card { id: title.into(), title: title.into(), subtitle: kind.into(), ..Default::default() }
}

/// A TV (960 x 540, what a 4K Chromecast gives an app) with some libraries and an administrator signed in.
fn tv_rig(cards: usize) -> Rig {
    let rig = Rig::new(960, 540, true, cards);
    show_libraries(&rig.ui, vec![lib("Live TV", "livetv"), lib("Films", "movies"), lib("Music", "music"), lib("Series", "tvshows")]);
    rig.ui.set_is_admin(true);
    rig.ui.set_current_lib("Films".into());
    rig.ui.set_grid_title("Films".into());
    rig.wait(60);
    rig
}

fn focused(rig: &Rig) -> (f32, f32, f32, f32) {
    let r = tvnav::reachable(rig.ui.window()).into_iter().find(|r| r.4).expect("something has the focus");
    (r.0, r.1, r.2, r.3)
}

fn in_bar(rig: &Rig) -> bool {
    let (_, y0, _, y1) = focused(rig);
    rig.ui.global::<DpadNav>().get_in_nav() && y0 >= 0.0 && y1 <= tvnav::BAR
}

#[test]
fn a_tv_has_a_bar_instead_of_a_menu() {
    let rig = tv_rig(0);
    home(&rig);
    let titles = |m: ModelRc<Card>| m.iter().map(|c| c.title.to_string()).collect::<Vec<_>>();
    assert_eq!(titles(rig.ui.get_tv_libs()), ["Series", "Films"]);
    assert_eq!(titles(rig.ui.get_tv_more()), ["Live TV", "Music"]);
    let bar: Vec<_> = tvnav::reachable(rig.ui.window()).into_iter().filter(|r| r.3 <= tvnav::BAR).collect();
    // Search, Home, Series, Films, Favourites, More, Alerts, Settings
    assert_eq!(bar.len(), 8, "{bar:?}");
    assert!(bar.iter().all(|r| r.0 >= 0.0 && r.2 <= 960.0 && r.2 - r.0 >= 40.0 && r.3 - r.1 >= 44.0), "{bar:?}");
    // The banner no longer traps the focus: Left changes the slide, Up is the bar, on the open page's button.
    rig.focus_at((40.0, 70.0));
    rig.press(Action::Left);
    rig.press(Action::Up);
    assert!(in_bar(&rig));
    assert_eq!(rig.ui.get_tv_tab(), 1);
    // One press, one button, in order.
    for _ in 0..3 {
        rig.press(Action::Left);
    }
    let mut at = focused(&rig).0;
    for i in 1..8 {
        rig.press(Action::Right);
        assert_eq!(focused(&rig).0, bar[i].0, "button {i}");
        assert!(focused(&rig).0 > at);
        at = focused(&rig).0;
    }
    rig.press(Action::Right);
    assert_eq!(focused(&rig).0, at, "the end of the bar is the end");
    rig.press(Action::Down);
    assert!(!in_bar(&rig), "Down goes into the page");
}

#[test]
fn a_row_on_a_tv_is_entered_where_it_was_left() {
    let rig = tv_rig(0);
    let rows: Vec<Row> = (0..4).map(|i| Row { title: format!("Row {i}").into(), wide: false, cards: films(i * 20, i * 20 + 12) }).collect();
    rig.ui.set_rows(ModelRc::new(VecModel::from(rows)));
    rig.ui.set_hero_slides(ModelRc::new(VecModel::from(vec![HeroSlide { row: 0, label: "Next Up".into() }])));
    rig.ui.set_page("home".into());
    rig.wait(300);
    rig.focus_at((40.0, 70.0));
    rig.press(Action::Down);
    assert_eq!(rig.film(), "0", "from the banner to the first film, not the one under its middle");
    for want in ["1", "2", "3"] {
        rig.press(Action::Right);
        assert_eq!(rig.film(), want);
    }
    rig.press(Action::Down);
    assert_eq!(rig.film(), "20");
    rig.press(Action::Right);
    rig.press(Action::Down);
    assert_eq!(rig.film(), "40");
    rig.press(Action::Up);
    assert_eq!(rig.film(), "21");
    rig.press(Action::Up);
    assert_eq!(rig.film(), "3");
}

#[test]
fn posters_on_a_tv_fit_across() {
    let rig = tv_rig(30);
    for across in [5, 6, 7] {
        rig.ui.global::<PageScroll>().set_y(0.0);
        rig.ui.global::<Scale>().set_across(across);
        rig.wait(80);
        let first: Vec<_> = tvnav::reachable(rig.ui.window()).into_iter().filter(|r| r.3 - r.1 > 150.0 && r.1 < 200.0).collect();
        assert_eq!(first.len(), across as usize, "{first:?}");
        assert!(first.iter().all(|r| r.0 >= 35.0 && r.2 <= 925.0), "{first:?}");
        // Down keeps the column, all the way.
        rig.focus_at((first[2].0 + 20.0, first[2].1 + 50.0));
        rig.press(Action::Down);
        assert_eq!(rig.film(), format!("{}", 2 + across));
        rig.press(Action::Down);
        assert_eq!(rig.film(), format!("{}", 2 + 2 * across));
        let (_, y0, _, y1) = focused(&rig);
        assert!(y0 >= 0.0 && y1 <= 540.0, "the whole poster is on screen: {y0} to {y1}");
    }
}

#[test]
fn back_on_a_tv_goes_to_the_bar_then_leaves() {
    let rig = tv_rig(60);
    let left = Rc::new(Cell::new(0));
    let l = left.clone();
    rig.ui.on_app_background(move || l.set(l.get() + 1));
    rig.focus_at((100.0, 250.0));
    for _ in 0..4 {
        rig.press(Action::Down);
    }
    assert!(rig.scroll() < -300.0);
    rig.press(Action::Back);
    assert!(in_bar(&rig));
    assert_eq!((rig.scroll(), left.get()), (0.0, 0));
    assert_eq!(rig.ui.get_tv_tab(), 3);
    rig.press(Action::Back);
    assert_eq!(left.get(), 1);
}

#[test]
fn a_page_opened_from_the_bar_takes_the_focus() {
    let rig = tv_rig(30);
    let opened = Rc::new(RefCell::new(String::new()));
    let (o, w) = (opened.clone(), rig.ui.as_weak());
    rig.ui.on_open_library(move |id, _| {
        *o.borrow_mut() = id.to_string();
        let ui = w.unwrap();
        ui.set_busy(true);
        ui.set_current_lib(id);
        ui.set_cards(films(0, 0));
    });
    rig.focus_at((100.0, 250.0));
    rig.press(Action::Back);
    rig.press(Action::Left);
    rig.press(Action::Select);
    assert_eq!(*opened.borrow(), "Series");
    let nav = Cell::new(true);
    keep_focus(&rig.ui, &nav);
    assert!(in_bar(&rig), "waits while it loads");
    rig.ui.set_cards(films(0, 30));
    rig.ui.set_busy(false);
    rig.wait(40);
    keep_focus(&rig.ui, &nav);
    rig.wait(40);
    assert!(!in_bar(&rig));
    assert_eq!(rig.film(), "0");
}

#[test]
fn a_tv_filters_a_library_in_one_panel() {
    let rig = tv_rig(30);
    let (sorts, letters) = (Rc::new(Cell::new(-1)), Rc::new(RefCell::new(String::new())));
    let (s, l) = (sorts.clone(), letters.clone());
    rig.ui.on_lib_sort_changed(move |i| s.set(i));
    rig.ui.on_lib_letter_picked(move |x| *l.borrow_mut() = x.to_string());
    let page = tvnav::reachable(rig.ui.window());
    let button = *page.iter().filter(|r| r.1 >= tvnav::BAR && r.3 < 130.0).last().unwrap();
    rig.focus_at((button.0 + 5.0, button.1 + 5.0));
    rig.press(Action::Select);
    rig.wait(200);
    assert!(rig.ui.get_tv_filter());
    let panel = tvnav::reachable(rig.ui.window());
    assert_eq!(panel.len(), 6 + 28 + 30, "only the panel can be reached");
    assert!(panel[0].4 && panel.iter().all(|r| r.3 - r.1 >= 44.0));
    rig.press(Action::Right);
    rig.press(Action::Down);
    rig.press(Action::Select);
    assert_eq!(sorts.get(), 3);
    rig.press(Action::Down);
    rig.press(Action::Down);
    rig.press(Action::Right);
    rig.press(Action::Right);
    rig.press(Action::Select);
    assert_eq!(*letters.borrow(), "A");
    rig.press(Action::Back);
    rig.wait(200);
    assert!(!rig.ui.get_tv_filter());
    assert_eq!(focused(&rig).1, button.1, "back on the button that opened it");
}

#[test]
fn settings_on_a_tv_has_categories_beside_the_options() {
    let rig = tv_rig(0);
    rig.ui.set_page("settings".into());
    rig.wait(100);
    let tab = || rig.ui.global::<SettingsUi>().get_tab();
    rig.focus_at((60.0, 90.0));
    assert_eq!(tab(), 0);
    for want in 1..8 {
        rig.press(Action::Down);
        assert_eq!(tab(), want, "one press, one category");
    }
    for _ in 0..5 {
        rig.press(Action::Up);
    }
    assert_eq!(tab(), 2);
    let list = focused(&rig);
    rig.press(Action::Right);
    assert!(focused(&rig).0 > 250.0, "Right goes to the options");
    let first = focused(&rig);
    let mut y = first.1;
    for _ in 0..3 {
        rig.press(Action::Down);
        assert!(focused(&rig).1 > y || rig.scroll() < 0.0);
        y = focused(&rig).1;
    }
    rig.press(Action::Left);
    assert_eq!((focused(&rig).0, tab()), (list.0, 2), "Left goes back to the same category");
    rig.press(Action::Right);
    assert_eq!(focused(&rig).1, y, "and Right to the same option");
    for _ in 0..12 {
        if in_bar(&rig) {
            break;
        }
        rig.press(Action::Up);
    }
    assert!(in_bar(&rig));
    assert_eq!(rig.scroll(), 0.0);
}

#[test]
fn a_tv_does_not_offer_downloads_but_a_computer_in_tv_mode_does() {
    let rig = tv_rig(0);
    rig.ui.global::<DownloadsUi>().set_allowed(true);
    assert!(!rig.ui.global::<Device>().get_downloads() && !rig.ui.global::<Device>().get_desktop());
    show_tv_mode(&rig.ui, true);
    let d = rig.ui.global::<Device>();
    assert!(d.get_downloads() && d.get_desktop() && d.get_tv() && d.get_windows());
    show_tv_mode(&rig.ui, false);
    assert!(d.get_downloads() && d.get_desktop() && !d.get_tv());
}

/// TV mode on a computer: whatever the window's size, the page has the room it has on a TV.
#[test]
fn tv_mode_scales_with_the_window() {
    let rig = Rig::new(1920, 1080, false, 30);
    show_tv_mode(&rig.ui, true);
    let room = || (rig.ui.global::<Scale>().get_window_w(), rig.ui.global::<Scale>().get_window_h());
    for (w, h, want) in [(1920, 1080, (960.0, 540.0)), (3840, 2160, (960.0, 540.0)), (2560, 1080, (1280.0, 540.0)), (1280, 720, (960.0, 540.0))] {
        rig.window.set_size(slint::PhysicalSize::new(w, h));
        fit_tv_mode(&rig.ui, 2);
        rig.wait(60);
        assert!((room().0 - want.0).abs() < 1.0 && (room().1 - want.1).abs() < 1.0, "{w}x{h}: {:?}", room());
    }
    show_tv_mode(&rig.ui, false);
    fit_tv_mode(&rig.ui, 2);
    rig.wait(60);
    assert!((room().0 - 1280.0).abs() < 1.0, "off: as before");
}

/// Down a title's page: what there is to watch, then the people in it, then similar titles.
#[test]
fn episodes_and_seasons_come_before_the_cast() {
    let rig = tv_rig(0);
    let order = |kind: &str, seasons: usize, episodes: usize| {
        rig.ui.set_detail(Detail { id: "d".into(), kind: kind.into(), title: "Title".into(), ..Default::default() });
        rig.ui.set_season_cards(films(100, 100 + seasons));
        rig.ui.set_episodes(films(200, 200 + episodes));
        rig.ui.set_detail_cast(films(300, 303));
        rig.ui.set_related(films(400, 403));
        rig.ui.set_page("detail".into());
        rig.ui.global::<PageScroll>().set_y(0.0);
        rig.wait(100);
        let mut seen: Vec<usize> = Vec::new();
        tvnav::focus_start(rig.ui.window(), false);
        for _ in 0..14 {
            if let Ok(n) = rig.film().parse::<usize>() {
                if seen.last() != Some(&(n / 100)) {
                    seen.push(n / 100);
                }
            }
            rig.press(Action::Down);
        }
        seen
    };
    assert_eq!(order("Series", 3, 0), [1, 3, 4]);
    assert_eq!(order("Season", 0, 3), [2, 3, 4]);
    assert_eq!(order("Episode", 0, 0), [4, 3]);
}

fn wheel(rig: &Rig, notches: usize, dy: f32) {
    use slint::platform::WindowEvent;
    let position = slint::LogicalPosition::new(600.0, 400.0);
    rig.window.dispatch_event(WindowEvent::PointerMoved { position });
    for _ in 0..notches {
        rig.window.dispatch_event(WindowEvent::PointerScrolled { position, delta_x: 0.0, delta_y: dy });
        rig.wait(30);
    }
    rig.wait(400);
}

/// The bar changes the page's height as it comes and goes: with the wheel that was a crash.
#[test]
fn the_wheel_scrolls_every_page_in_tv_mode() {
    let rig = tv_rig(60);
    show_tv_mode(&rig.ui, true);
    let bar = || tvnav::reachable(rig.ui.window()).into_iter().filter(|r| r.1 >= 0.0 && r.3 <= tvnav::BAR && r.3 - r.1 == 44.0).count();
    let there_and_back = |page: &str| {
        rig.wait(200);
        wheel(&rig, 5, -60.0);
        assert!(rig.scroll() < -60.0, "{page} scrolls: {}", rig.scroll());
        assert!(!rig.ui.global::<PageScroll>().get_at_top(), "{page}: the bar goes");
        wheel(&rig, 14, 60.0);
        assert_eq!(rig.scroll(), 0.0, "{page}");
        assert!(rig.ui.global::<PageScroll>().get_at_top() && bar() >= 8, "{page}: the bar comes back");
    };
    there_and_back("grid");
    home(&rig);
    there_and_back("home");
    rig.ui.set_page("settings".into());
    there_and_back("settings");
    rig.ui.set_detail(Detail { id: "d".into(), kind: "Season".into(), title: "Season 1".into(), ..Default::default() });
    rig.ui.set_episodes(films(0, 12));
    rig.ui.set_page("detail".into());
    there_and_back("detail");
}

/// A page only a little longer than the screen can be scrolled to its end, and keeps the bar.
#[test]
fn a_page_that_hardly_scrolls_keeps_the_bar() {
    let rig = tv_rig(12);
    show_tv_mode(&rig.ui, true);
    rig.wait(100);
    let range = rig.ui.global::<PageScroll>().get_range();
    assert!(range > 10.0 && range < 140.0, "{range}");
    wheel(&rig, 5, -60.0);
    assert!((rig.scroll() + range).abs() < 2.0, "{} of {range}", rig.scroll());
    assert!(rig.ui.global::<PageScroll>().get_at_top());
}

/// Nothing on a title's page can be selected above its genres, but the name and poster are up there.
#[test]
fn up_shows_the_very_top_of_a_series() {
    let rig = tv_rig(0);
    rig.ui.set_can_go_back(true);
    rig.ui.set_detail(Detail { id: "d".into(), kind: "Series".into(), title: "Series".into(), meta: "1997".into(), overview: "Four boys in a small town. ".repeat(12).into(), ..Default::default() });
    rig.ui.set_detail_genres(ModelRc::new(VecModel::from(vec![SharedString::from("Comedy"), SharedString::from("Animation")])));
    rig.ui.set_season_cards(films(0, 9));
    rig.ui.set_detail_cast(films(300, 309));
    rig.ui.set_page("detail".into());
    rig.wait(100);
    tvnav::focus_start(rig.ui.window(), false);
    for _ in 0..8 {
        rig.press(Action::Down);
    }
    assert!(rig.scroll() < -200.0, "{}", rig.scroll());
    for _ in 0..8 {
        rig.press(Action::Up);
    }
    assert_eq!(rig.scroll(), 0.0);
}

/// Settings > Library > Home screen: the remote stays with the row it moves, in the same settings.
#[test]
fn moving_a_home_row_stays_in_the_library_settings() {
    let rig = tv_rig(0);
    let mut cfg = Config::default();
    rig.ui.set_home_rows(home_rows_model(&cfg));
    rig.ui.set_page("settings".into());
    rig.wait(100);
    let order = Rc::new(RefCell::new(home_order(&cfg)));
    let (o, w) = (order.clone(), rig.ui.as_weak());
    rig.ui.on_move_home_row(move |key, dir| {
        let mut o = o.borrow_mut();
        let i = o.iter().position(|k| k == key.as_str()).unwrap();
        o.swap(i, (i as i32 + dir) as usize);
        cfg.row_order = o.clone();
        home_row_moved(&w.unwrap(), &cfg, dir);
    });
    rig.focus_at((60.0, 90.0));
    rig.press(Action::Down);
    assert_eq!(rig.ui.global::<SettingsUi>().get_tab(), 1);
    rig.wait(60);
    // The first row has no way up; the second is the first with all three controls. So its "down" is the one above.
    let all: Vec<_> = tvnav::reachable(rig.ui.window()).into_iter().filter(|r| r.0 > 250.0).collect();
    let beside = |r: &(f32, f32, f32, f32, bool)| {
        let mut row: Vec<_> = all.iter().filter(|o| (o.1 - r.1).abs() < 12.0).map(|o| (o.0, o.1)).collect();
        row.sort_by(|a, b| a.0.total_cmp(&b.0));
        row
    };
    let second = all.iter().map(beside).filter(|row| row.len() == 3).min_by(|a, b| a[1].1.total_cmp(&b[1].1)).unwrap_or_else(|| panic!("no row with up, down and a switch: {all:?}"));
    let down = all.iter().filter(|r| (r.0 - second[1].0).abs() < 2.0 && r.1 < second[1].1 - 12.0).max_by(|a, b| a.1.total_cmp(&b.1)).expect("the first row's down");
    rig.focus_at((down.0, down.1));
    let moved = order.borrow()[0].clone();
    for want in 1..4 {
        rig.press(Action::Select);
        rig.wait(60);
        assert_eq!(order.borrow().iter().position(|k| *k == moved), Some(want), "the same row moves on");
        assert_eq!(rig.ui.global::<SettingsUi>().get_tab(), 1);
    }
    // Even when the whole list is made anew.
    let at = focused(&rig);
    rig.ui.set_home_rows(home_rows_model(&Config::default()));
    rig.wait(60);
    keep_focus(&rig.ui, &Cell::new(false));
    rig.wait(60);
    assert_eq!(rig.ui.global::<SettingsUi>().get_tab(), 1);
    assert!((focused(&rig).0 - at.0).abs() < 2.0 && (focused(&rig).1 - at.1).abs() < 2.0, "{:?} {at:?}", focused(&rig));
}

/// A player with everything a film offers.
fn player(rig: &Rig) {
    rig.ui.set_playing(true);
    rig.ui.set_player_started(true);
    rig.ui.set_player_dur(1000.0);
    rig.ui.set_quality_rows(ModelRc::new(VecModel::from(quality_rows(Quality::Direct, ""))));
    rig.wait(60);
}

/// Back out of a player menu: the controls may hide again (they used to stay up for good).
#[test]
fn a_menu_closed_with_back_lets_the_controls_hide() {
    let rig = tv_rig(0);
    player(&rig);
    rig.press(Action::Up);
    // Along the row until a button opens a menu.
    for _ in 0..12 {
        rig.press(Action::Right);
        rig.press(Action::Select);
        if rig.ui.get_menu_hold() {
            break;
        }
    }
    rig.wait(60);
    assert!(rig.ui.get_menu_hold() && tvnav::menu_open(rig.ui.window()), "a menu is open");
    assert!(!release_menu_hold(&rig.ui) && rig.ui.get_menu_hold(), "the controls stay while it is");
    rig.press(Action::Back);
    rig.wait(60);
    assert!(!tvnav::menu_open(rig.ui.window()) && rig.ui.get_playing(), "Back closed only the menu");
    assert!(release_menu_hold(&rig.ui) && !rig.ui.get_menu_hold(), "and the controls may hide");
}

/// A TV's own remote does the volume, a TV is what others cast to, and screenshots have nowhere to go from it. A
/// computer in TV mode keeps them.
#[test]
fn a_tv_player_has_no_cast_volume_or_screenshot() {
    let rig = tv_rig(0);
    player(&rig);
    rig.press(Action::Up);
    let on_tv = tvnav::reachable(rig.ui.window()).len();
    let d = rig.ui.global::<Device>();
    assert!(!d.get_cast_and_volume());
    d.set_tv(false);
    d.set_touch(true);
    rig.wait(60);
    assert!(d.get_cast_and_volume());
    d.set_touch(false);
    d.set_tv(true);
    d.set_tv_mode(true);
    rig.wait(60);
    let tv_mode = tvnav::reachable(rig.ui.window()).len();
    assert!(d.get_cast_and_volume() && tv_mode >= on_tv + 2);
    d.set_tv_mode(false);
    d.set_tv(false);
    rig.wait(60);
    assert_eq!(tvnav::reachable(rig.ui.window()).len(), tv_mode + 1, "only the window has a pin");
}

/// The sign-in screen, and how often it asked for a code (10 more for a fresh one) and for news from the phone.
fn sign_in(w: u32, h: u32, on: bool) -> (Rig, Rc<Cell<(i32, i32)>>) {
    let rig = Rig::new(w, h, w > 900, 0);
    let g = rig.ui.global::<SetupUi>();
    let asked = Rc::new(Cell::new((0, 0)));
    let a = asked.clone();
    g.on_start(move |fresh| a.set((a.get().0 + 1 + fresh as i32 * 10, a.get().1)));
    let a = asked.clone();
    g.on_poll(move || a.set((a.get().0, a.get().1 + 1)));
    g.set_on(on);
    rig.ui.set_page("login".into());
    rig.wait(3700);
    (rig, asked)
}

#[test]
fn the_sign_in_screen_shows_a_code_beside_the_form() {
    // Without a page on the web there is nothing to show or ask.
    let (rig, asked) = sign_in(960, 540, false);
    assert_eq!(asked.get(), (0, 0));
    let plain = tvnav::reachable(rig.ui.window()).len();
    let g = rig.ui.global::<SetupUi>();
    g.set_on(true);
    rig.wait(3500);
    assert_eq!(asked.get(), (1, 1));
    // Run out: the asking stops, and a remote can reach the button for a new code.
    g.set_state(2);
    rig.wait(3500);
    assert_eq!(asked.get(), (1, 1));
    let all = tvnav::reachable(rig.ui.window());
    assert_eq!(all.len(), plain + 1);
    let new = all.iter().max_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
    assert!(new.3 - new.1 >= 44.0);
    click(&rig, (new.0 + new.2) / 2.0, (new.1 + new.3) / 2.0);
    assert_eq!(asked.get().0, 12);
    // Signed in: nothing more is asked.
    g.set_state(0);
    rig.ui.set_page("home".into());
    rig.wait(100);
    let before = asked.get().1;
    rig.wait(3500);
    assert_eq!(asked.get().1, before);
}

/// A phone held upright has no room beside the form: the code comes in its place, once asked for.
#[test]
fn a_phone_shows_the_code_only_when_asked() {
    let (rig, asked) = sign_in(400, 800, true);
    assert_eq!(asked.get(), (0, 0));
    let last = tvnav::reachable(rig.ui.window()).into_iter().max_by(|a, b| a.1.total_cmp(&b.1)).unwrap();
    click(&rig, (last.0 + last.2) / 2.0, (last.1 + last.3) / 2.0);
    rig.wait(200);
    assert_eq!((asked.get().0, tvnav::reachable(rig.ui.window()).len()), (1, 1), "the code and the way back");
}

/// One tap or click on an episode opens it (the first used to do nothing but focus the row).
fn one_press_opens_an_episode(touch: bool) {
    let rig = Rig::new(800, 720, false, 0);
    rig.ui.global::<Device>().set_touch(touch);
    rig.ui.global::<DpadNav>().set_pad(false);
    rig.ui.set_page("detail".into());
    rig.ui.set_detail(Detail { id: "s".into(), kind: "Season".into(), title: "Season 1".into(), ..Default::default() });
    let episode = |i: usize| Card { id: format!("e{i}").into(), kind: "Episode".into(), title: format!("Episode {i}").into(), ..Default::default() };
    rig.ui.set_episodes(ModelRc::new(VecModel::from((1..4).map(episode).collect::<Vec<_>>())));
    rig.wait(400);
    let rows: Vec<_> = tvnav::reachable(rig.ui.window()).into_iter().filter(|r| (r.3 - r.1 - 64.0).abs() < 1.0 && r.2 - r.0 > 400.0).collect();
    assert_eq!(rows.len(), 3, "the episodes' rows");
    for (i, r) in rows.iter().enumerate() {
        rig.opened.borrow_mut().clear();
        click(&rig, r.0 + 200.0, (r.1 + r.3) / 2.0);
        rig.wait(200);
        assert_eq!(*rig.opened.borrow(), format!("e{}", i + 1), "one press opens it");
    }
    // The keyboard and a remote still reach the rows. (Not as a phone: that takes the focus back every 300 ms, for Back.)
    rig.ui.global::<Device>().set_touch(false);
    rig.wait(60);
    rig.focus_at((rows[1].0, rows[1].1));
    assert_eq!(rig.film(), "e2");
}

#[test]
fn one_tap_opens_an_episode() {
    one_press_opens_an_episode(true);
}

#[test]
fn one_click_opens_an_episode() {
    one_press_opens_an_episode(false);
}

/// Runs what the app runs every 250 ms in the TV layout.
fn keeper(rig: &Rig) -> slint::Timer {
    let (weak, was_in_nav) = (rig.ui.as_weak(), Cell::new(false));
    let t = slint::Timer::default();
    t.start(slint::TimerMode::Repeated, Duration::from_millis(250), move || {
        if let Some(ui) = weak.upgrade() {
            fit_tv_mode(&ui, 2);
            keep_focus(&ui, &was_in_nav);
        }
    });
    t
}

/// Scrolled down with the wheel, a page stays there, wherever the focus was and whatever happens to it.
#[test]
fn tv_mode_stays_where_the_wheel_left_it() {
    let rig = tv_rig(60);
    show_tv_mode(&rig.ui, true);
    let _keep = keeper(&rig);
    let bad = RefCell::new(Vec::new());
    let check = |what: &str, from: f32| {
        rig.wait(700);
        println!("{what}: {from} -> {}", rig.scroll());
        if from > -60.0 || (rig.scroll() - from).abs() > 1.0 {
            bad.borrow_mut().push(format!("{what}: {from} -> {}", rig.scroll()));
        }
    };
    let top = |bar: bool| {
        rig.ui.global::<PageScroll>().set_y(0.0);
        rig.wait(100);
        tvnav::focus_start(rig.ui.window(), bar);
        rig.ui.global::<PageScroll>().set_y(0.0);
        rig.wait(400);
    };
    rig.wait(400);
    for page in ["grid", "home", "settings"] {
        if page == "home" {
            home(&rig);
        } else {
            rig.ui.set_page(page.into());
        }
        rig.wait(300);
        for bar in [false, true] {
            top(bar);
            // Never back up on the way down.
            let mut at = rig.scroll();
            for n in 0..6 {
                wheel(&rig, 1, -60.0);
                if rig.scroll() > at + 1.0 {
                    bad.borrow_mut().push(format!("{page}, bar {bar}, notch {n}: {at} -> {}", rig.scroll()));
                }
                at = rig.scroll();
            }
            check(&format!("{page}, bar {bar}"), at);
            // The focused control goes away, as when a list is made anew.
            let w = i_slint_core::window::WindowInner::from_pub(rig.ui.window());
            let had = w.focus_item.borrow().upgrade();
            if let Some(i) = had {
                w.set_focus_item(&i, false, i_slint_core::items::FocusReason::Programmatic);
            }
            assert!(!tvnav::has_focus(rig.ui.window()));
            check(&format!("{page}, bar {bar}, focus lost"), at);
            assert!(page == "settings" || tvnav::has_focus(rig.ui.window()), "{page}: a remote still has somewhere to go on from");
        }
    }
    assert!(bad.borrow().is_empty(), "{:#?}", bad.borrow());
}

/// The Server page asks again every 5 s. With the focus on a task's button and the page scrolled away from it, that
/// must not move the page or the focus.
#[test]
fn the_server_page_stays_put_while_it_refreshes() {
    let rig = tv_rig(0);
    show_tv_mode(&rig.ui, true);
    let _keep = keeper(&rig);
    let tasks = |step: usize| (0..12).map(|i| TaskRow { id: format!("{i}").into(), name: format!("Task {i}").into(), status: format!("Running {step}%").into(), progress: 0.1, running: i == 0 }).collect::<Vec<_>>();
    rig.ui.set_tasks(ModelRc::new(VecModel::from(tasks(0))));
    rig.ui.set_page("server".into());
    rig.wait(500);
    tvnav::focus_start(rig.ui.window(), false);
    for _ in 0..3 {
        rig.press(Action::Down);
    }
    wheel(&rig, 6, -60.0);
    let (at, had) = (rig.scroll(), tvnav::anchor(rig.ui.window()));
    assert!(at < -60.0 && had.is_some(), "{at} {had:?}");
    for step in 1..4 {
        assert!(in_place(&rig.ui.get_tasks(), tasks(step)).is_none());
        rig.wait(350);
        assert_eq!((rig.scroll(), tvnav::anchor(rig.ui.window())), (at, had));
    }
    // Even a list made anew, which takes the focus with it, leaves the page where it is.
    rig.ui.set_tasks(ModelRc::new(VecModel::from(tasks(9))));
    rig.wait(700);
    assert_eq!(rig.scroll(), at);
    assert!(tvnav::has_focus(rig.ui.window()));
}

#[test]
fn a_list_is_changed_in_place() {
    let list = ModelRc::new(VecModel::from(vec![1, 2, 3]));
    let now = |m: &ModelRc<i32>| m.iter().collect::<Vec<_>>();
    for want in [vec![1, 5], vec![4, 5, 6, 7], vec![], vec![8]] {
        assert!(in_place(&list, want.clone()).is_none());
        assert_eq!(now(&list), want);
    }
    assert_eq!(in_place(&ModelRc::default(), vec![1]).map(|m| now(&m)), Some(vec![1]));
}

/// The banner's slides fade into each other; with less motion asked for they change at once.
#[test]
fn the_banner_fades_between_slides() {
    let rig = Rig::new(400, 300, false, 0);
    rig.ui.global::<Device>().set_touch(true);
    let flat = |r, g, b| {
        let mut buf = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(8, 8);
        buf.make_mut_slice().fill(slint::Rgba8Pixel { r, g, b, a: 255 });
        Image::from_rgba8(buf)
    };
    let row = |i: usize, image: Image| Row { title: format!("Row {i}").into(), wide: false, cards: ModelRc::new(VecModel::from(vec![Card { image, ..film(i) }])) };
    rig.ui.set_rows(ModelRc::new(VecModel::from(vec![row(0, flat(255, 0, 0)), row(1, flat(0, 0, 255))])));
    rig.ui.set_hero_slides(ModelRc::new(VecModel::from(vec![HeroSlide { row: 0, label: "A".into() }, HeroSlide { row: 1, label: "B".into() }])));
    rig.ui.set_page("home".into());
    rig.wait(900);
    let look = || {
        let p = rig.ui.window().take_snapshot().unwrap();
        let c = p.as_slice()[(130 * p.width() + 200) as usize];
        (c.r, c.b)
    };
    let red = look();
    assert!(red.0 > 150 && red.1 < 40, "{red:?}");
    rig.ui.set_hero_i(1);
    let until = Instant::now() + Duration::from_secs(5);
    let mut mixed = false;
    loop {
        rig.wait(16);
        let c = look();
        mixed |= c.0 > 30 && c.1 > 30;
        if (c.0 < 10 && c.1 > 150) || Instant::now() > until {
            break;
        }
    }
    let blue = look();
    assert!(mixed && blue.1 > 150 && blue.0 < 10, "{mixed} {blue:?}");
    rig.ui.global::<Scale>().set_reduce_motion(true);
    rig.ui.set_hero_i(0);
    rig.wait(16);
    let red = look();
    assert!(red.0 > 150 && red.1 < 10, "at once: {red:?}");
}

/// A film in the mini player: a strip under the bar leads back to it, without a trip to the bottom of the page.
#[test]
fn a_tv_shows_the_way_back_to_the_player() {
    let (rig, _) = mini_rig(960, 540, false);
    rig.ui.set_player_title("Metropolis".into());
    home(&rig);
    let _keep = keeper(&rig);
    rig.wait(300);
    let strip = |rig: &Rig| tvnav::reachable(rig.ui.window()).into_iter().find(|r| r.1 >= tvnav::BAR && r.3 <= tvnav::BAR + 52.0 && r.2 - r.0 > 700.0);
    assert!(strip(&rig).is_some_and(|r| r.3 - r.1 >= 44.0));
    // A page that opens starts in the page, not on the strip.
    tvnav::focus_start(rig.ui.window(), false);
    rig.wait(60);
    assert!(!strip(&rig).unwrap().4);
    // From the page: up to the strip, then the bar; down from the bar stops at the strip, then goes on.
    for _ in 0..6 {
        if strip(&rig).is_some_and(|r| r.4) {
            break;
        }
        rig.press(Action::Up);
    }
    assert!(strip(&rig).unwrap().4, "Up reaches it");
    rig.press(Action::Up);
    assert!(in_bar(&rig));
    rig.press(Action::Down);
    assert!(strip(&rig).unwrap().4, "Down from the bar stops at it");
    rig.press(Action::Down);
    assert!(!strip(&rig).unwrap().4 && !in_bar(&rig), "and carries on into the page");
    // Down the page it goes with the bar, and comes back with it.
    for _ in 0..4 {
        rig.press(Action::Down);
    }
    assert!(rig.scroll() < -100.0 && strip(&rig).is_none(), "{}", rig.scroll());
    for _ in 0..12 {
        rig.press(Action::Up);
    }
    assert!(rig.scroll() == 0.0 && in_bar(&rig));
    // From anywhere: Back, Down, Select.
    rig.press(Action::Down);
    rig.press(Action::Down);
    rig.press(Action::Down);
    key(&rig, slint::platform::Key::Back);
    rig.wait(60);
    assert!(in_bar(&rig));
    rig.press(Action::Down);
    rig.press(Action::Select);
    assert!(!rig.ui.get_mini() && rig.ui.get_playing(), "Select opens the player");
    // Gone once nothing plays; never on a phone.
    rig.wait(400);
    rig.ui.set_mini(true);
    rig.wait(700);
    assert!(strip(&rig).is_some());
    rig.ui.set_playing(false);
    rig.wait(300);
    assert!(strip(&rig).is_none() && rig.ui.get_tv_now_room() == 0.0);
}

/// The strip changes the page's height as it comes and goes with the bar, like the bar itself.
#[test]
fn the_wheel_scrolls_with_a_film_in_the_mini_player() {
    let (rig, _) = mini_rig(960, 540, false);
    show_tv_mode(&rig.ui, true);
    let _keep = keeper(&rig);
    home(&rig);
    for _ in 0..2 {
        wheel(&rig, 5, -60.0);
        assert!(rig.scroll() < -200.0, "{}", rig.scroll());
        wheel(&rig, 14, 60.0);
        assert!(rig.scroll() == 0.0 && rig.ui.global::<PageScroll>().get_at_top());
    }
}

/// Wheel notches at a person's pace: the page only goes the way the wheel turns, every notch counts, and once at the top
/// it stays there. The highlight waits until the page is still.
#[test]
fn tv_mode_leaves_the_page_alone_while_the_wheel_turns() {
    let rig = tv_rig(60);
    show_tv_mode(&rig.ui, true);
    let glide = |keep: bool, page: &str| {
        let _keep = keep.then(|| keeper(&rig));
        if page == "home" {
            home(&rig);
        }
        rig.ui.global::<PageScroll>().set_y(0.0);
        rig.wait(600);
        tvnav::focus_start(rig.ui.window(), false);
        rig.wait(300);
        let mut seen = vec![rig.scroll()];
        let mut moved = 0;
        for (n, dy) in [(9, -60.0), (14, 60.0)] {
            for _ in 0..n {
                let position = slint::LogicalPosition::new(600.0, 400.0);
                rig.window.dispatch_event(slint::platform::WindowEvent::PointerScrolled { position, delta_x: 0.0, delta_y: dy });
                // The focused card scrolls out of the page and is gone, as with long lists.
                let w = i_slint_core::window::WindowInner::from_pub(rig.ui.window());
                let had = w.focus_item.borrow().upgrade();
                if let Some(i) = had {
                    moved += 1;
                    w.set_focus_item(&i, false, i_slint_core::items::FocusReason::Programmatic);
                }
                rig.wait(110);
                seen.push(rig.scroll());
            }
        }
        rig.wait(900);
        seen.push(rig.scroll());
        assert!(!keep || tvnav::has_focus(rig.ui.window()), "{page}: a remote has somewhere to go on from");
        (seen, moved)
    };
    for page in ["grid", "home"] {
        let (alone, _) = glide(false, page);
        let (kept, moved) = glide(true, page);
        println!("{page}: {alone:?}\n{kept:?} {moved}");
        let off = alone.iter().zip(&kept).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
        assert!(off < 25.0, "{page}: {off} px off\n{alone:?}\n{kept:?}");
        assert_eq!(kept.last(), Some(&0.0), "{page}");
        assert!(moved <= 2, "{page}: the highlight jumped {moved} times");
    }
}

/// The player with the offer to switch to Auto over it, and what was answered.
fn offered(w: u32, h: u32, tv: bool, touch: bool) -> (Rig, Rc<RefCell<Vec<bool>>>, Rc<RefCell<Vec<String>>>) {
    let rig = Rig::new(w, h, tv, 0);
    rig.ui.global::<Device>().set_touch(touch);
    rig.ui.global::<DpadNav>().set_pad(false);
    player(&rig);
    let (answers, keys) = (Rc::new(RefCell::new(Vec::new())), Rc::new(RefCell::new(Vec::new())));
    let a = answers.clone();
    rig.ui.on_auto_answer(move |yes| a.borrow_mut().push(yes));
    let k = keys.clone();
    rig.ui.on_player_key(move |name| k.borrow_mut().push(name.to_string()));
    rig.ui.set_auto_offer(true);
    rig.wait(60);
    assert!(rig.ui.get_auto_offer_shown());
    (rig, answers, keys)
}

#[test]
fn a_remote_answers_the_offer_to_switch_to_auto() {
    use slint::platform::Key;
    let (rig, answers, keys) = offered(960, 540, true, false);
    // A press that was meant for the player, just as it appeared.
    key(&rig, Key::Return);
    assert!(rig.ui.get_auto_offer() && answers.borrow().is_empty() && keys.borrow().is_empty());
    rig.wait(800);
    key(&rig, Key::Return);
    assert_eq!(*answers.borrow(), [true], "the first button is the chosen one");
    assert!(!rig.ui.get_auto_offer_shown() && keys.borrow().is_empty());
    // Along to "No thanks".
    rig.ui.set_auto_offer(true);
    rig.wait(900);
    key(&rig, Key::RightArrow);
    assert_eq!(rig.ui.get_auto_choice(), 1);
    key(&rig, Key::Return);
    // Back closes it, not the player.
    rig.ui.set_auto_offer(true);
    rig.wait(900);
    assert_eq!(rig.ui.get_auto_choice(), 0);
    key(&rig, Key::Escape);
    assert_eq!(*answers.borrow(), [true, false, false]);
    assert!(rig.ui.get_playing() && keys.borrow().is_empty());
    // Not over the mini player, nor with "Play next".
    rig.ui.set_auto_offer(true);
    rig.ui.set_skip_kind(2);
    rig.wait(60);
    assert!(!rig.ui.get_auto_offer_shown());
    rig.ui.set_skip_kind(0);
    rig.ui.set_mini(true);
    rig.wait(700);
    assert!(!rig.ui.get_auto_offer_shown());
}

#[test]
fn the_keyboard_keeps_its_keys_beside_the_offer() {
    use slint::platform::Key;
    let (rig, answers, keys) = offered(1200, 800, false, false);
    rig.wait(800);
    key(&rig, Key::Space);
    key(&rig, Key::RightArrow);
    assert_eq!(*keys.borrow(), ["pause", "fwd30"]);
    assert!(rig.ui.get_auto_offer_shown() && answers.borrow().is_empty());
    key(&rig, Key::Return);
    assert_eq!(*answers.borrow(), [true]);
    // Left alone, it goes by itself and nothing is changed.
    rig.ui.set_auto_offer(true);
    rig.wait(30_500);
    assert!(!rig.ui.get_auto_offer() && answers.borrow().len() == 1);
}

#[test]
fn a_phone_can_tap_the_offer() {
    let (rig, answers, _) = offered(360, 760, false, true);
    for (label_right, want) in [(false, true), (true, false)] {
        rig.ui.set_auto_offer(true);
        rig.wait(60);
        let mut two: Vec<_> = tvnav::reachable(rig.ui.window()).into_iter().filter(|r| (r.3 - r.1 - 44.0).abs() < 0.5 && r.0 >= 24.0 && r.2 <= 336.0 && r.2 - r.0 > 90.0).collect();
        two.sort_by(|a, b| (a.1, a.0).partial_cmp(&(b.1, b.0)).unwrap());
        assert_eq!(two.len(), 2, "{two:?}");
        let b = two[label_right as usize];
        click(&rig, (b.0 + b.2) / 2.0, (b.1 + b.3) / 2.0);
        rig.wait(60);
        assert_eq!(answers.borrow().last(), Some(&want));
        assert!(!rig.ui.get_auto_offer_shown());
    }
}

/// The player says when the video ends, and goes on doing so while it is paused.
#[test]
fn the_player_shows_when_the_video_ends() {
    let rig = tv_rig(0);
    player(&rig);
    rig.ui.set_clock_24h(true);
    let after = |secs: i64| format!("Ends at {}", prefs::time_of_day(chrono::Local::now() + chrono::Duration::seconds(secs), true));
    let shown = |pos: f32, secs: i64| {
        rig.ui.set_player_pos(pos);
        // A minute can turn between the two looks at the clock.
        let before = after(secs);
        prefs::refresh_ends(&rig.ui);
        let text = rig.ui.get_player_ends().to_string();
        assert!(text == before || text == after(secs), "{text} {before}");
    };
    shown(0.0, 1000);
    shown(700.0, 300);
    rig.ui.set_clock_24h(false);
    prefs::refresh_ends(&rig.ui);
    assert!(rig.ui.get_player_ends().ends_with('m'), "{}", rig.ui.get_player_ends());
    rig.ui.set_player_live(true);
    prefs::refresh_ends(&rig.ui);
    assert_eq!(rig.ui.get_player_ends(), "");
}

/// So does the page of a film or episode, for as long as it is open.
#[test]
fn a_page_keeps_its_end_time_right() {
    let rig = Rig::new(1200, 800, false, 0);
    rig.ui.set_clock_24h(true);
    let after = |secs: i64| format!("Ends at {}", prefs::time_of_day(chrono::Local::now() + chrono::Duration::seconds(secs), true));
    let before = after(3000);
    prefs::show_detail_ends(&rig.ui, Some(3000));
    let text = rig.ui.get_detail_ends().to_string();
    assert!(text == before || text == after(3000), "{text} {before}");
    // What the clock does once time has gone by.
    rig.ui.set_detail_ends("Ends at 00:00 yesterday".into());
    prefs::refresh_detail_ends(&rig.ui);
    assert!(rig.ui.get_detail_ends() != "Ends at 00:00 yesterday");
    prefs::show_detail_ends(&rig.ui, None);
    assert_eq!(rig.ui.get_detail_ends(), "", "a series, or something else that is not played itself");
}

/// On a touch screen the big buttons make way for the offer, and still work.
#[test]
fn the_offer_does_not_cover_the_phones_big_buttons() {
    let (rig, answers, keys) = offered(360, 800, false, true);
    for (w, h, scale) in [(360, 800, 1.0), (360, 640, 1.0), (360, 800, 1.5), (412, 915, 1.0), (800, 360, 1.0), (915, 412, 1.0), (700, 800, 1.0), (1280, 800, 1.0)] {
        rig.window.set_size(slint::PhysicalSize::new(w, h));
        rig.ui.global::<Scale>().set_text_scale(scale);
        rig.ui.set_auto_offer(true);
        rig.ui.set_controls_shown(true);
        rig.wait(400);
        let (x, y) = (rig.ui.get_pads_x(), rig.ui.get_pads_y());
        let (left, top) = (rig.ui.get_offer_left(), rig.ui.get_offer_top());
        assert!(x + 40.0 <= left || y + 40.0 <= top || y - 40.0 >= top + rig.ui.get_auto_height(), "{w}x{h} {scale}: buttons at {x},{y}, offer from {left},{top}");
        assert!(x >= 128.0 && y >= 100.0, "{w}x{h} {scale}: {x},{y}");
        keys.borrow_mut().clear();
        click(&rig, x, y);
        rig.wait(60);
        assert_eq!(*keys.borrow(), ["pause"], "{w}x{h} {scale}");
        assert!(rig.ui.get_auto_offer_shown() && answers.borrow().is_empty());
    }
}
