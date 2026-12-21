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

fn dropdown(tv: bool) {
    let rig = Rig::new(1280, 720, tv, 12);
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

#[test]
fn drop_downs_work_with_a_controller() {
    dropdown(false);
}

#[test]
fn drop_downs_work_with_a_tv_remote() {
    dropdown(true);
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
