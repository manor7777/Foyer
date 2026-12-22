//! The roulette at the end of Home's banner. Seven taps on the wordmark show it, seven more hide it.
//!
//! Its pictures are drawn here, from the posters of what this user has watched and favourited and nothing else, so
//! everyone's wheel is their own.

use super::*;
use foyer_core::roulette::{genre_weights, land_on, spin_genre, Rng};
use image::{imageops::FilterType, RgbaImage};

/// `HeroSlide::row` of the roulette's slide.
pub const ROW: i32 = -2;
const TAPS: u32 = 7;
/// Taps further apart than this start counting again.
const TAP_GAP: Duration = Duration::from_millis(1500);
/// Presses closer together than this are a button held down, not presses.
const HELD: Duration = Duration::from_millis(130);
/// As long as the wheel takes to stop (main.slint).
const SPIN: Duration = Duration::from_millis(2700);
const SEGMENTS: usize = 12;

static SHOWN: AtomicBool = AtomicBool::new(false);
static TAPPED: Mutex<(u32, Option<Instant>)> = Mutex::new((0, None));
static STATE: Mutex<State> = Mutex::new(State { user: String::new(), art: String::new(), at: None, genres: Vec::new(), recent: Vec::new() });

struct State {
    /// Whose wheel this is (server and user).
    user: String,
    /// What the pictures on screen were drawn from.
    art: String,
    at: Option<Instant>,
    genres: Vec<(String, usize)>,
    /// What the last spins landed on.
    recent: Vec<String>,
}

pub fn shown() -> bool {
    SHOWN.load(Ordering::Relaxed)
}

/// Counts one tap at `now`; true when it completes the seven.
fn count_tap(t: &mut (u32, Option<Instant>), now: Instant, remote: bool) -> bool {
    let gap = t.1.map(|at| now.duration_since(at));
    t.1 = Some(now);
    t.0 = match gap {
        Some(g) if remote && g < HELD => 0,
        Some(g) if g <= TAP_GAP => t.0 + 1,
        _ => 1,
    };
    if t.0 < TAPS {
        return false;
    }
    *t = (0, None);
    true
}

pub fn init(ui: &AppWindow, ctx: &Ctx) {
    SHOWN.store(ctx.st.lock().unwrap().cfg.roulette, Ordering::Relaxed);
    let g = ui.global::<Roulette>();
    let c = ctx.clone();
    g.on_tapped(move || c.roulette_tap(false));
    let c = ctx.clone();
    g.on_tapped_by_remote(move || c.roulette_tap(true));
    let c = ctx.clone();
    g.on_spin(move || c.roulette_spin());
    let weak = ui.as_weak();
    let last = std::cell::Cell::new(None);
    g.on_peg(move || {
        if let (Some(kind), Some(ui)) = (peg_tick(&last, Instant::now()), weak.upgrade()) {
            ui.global::<Haptic>().invoke_fire(kind);
        }
    });
}

/// The tick for a segment passing the pointer: soft ones while the wheel is fast, no closer than a phone can keep
/// apart, then a crisper one for each as it slows down.
fn peg_tick(last: &std::cell::Cell<Option<Instant>>, now: Instant) -> Option<i32> {
    let gap = last.get().map(|at| now.duration_since(at));
    if gap.is_some_and(|g| g < Duration::from_millis(40)) {
        return None;
    }
    last.set(Some(now));
    Some(if gap.is_some_and(|g| g < Duration::from_millis(100)) { 3 } else { 4 })
}

impl Ctx {
    fn roulette_tap(&self, remote: bool) {
        if !count_tap(&mut TAPPED.lock().unwrap(), Instant::now(), remote) {
            return;
        }
        let Some(ui) = self.ui.upgrade() else { return };
        let on = !shown();
        SHOWN.store(on, Ordering::Relaxed);
        self.update_cfg(|c| c.roulette = on);
        ui.global::<Haptic>().invoke_fire(2);
        set_hero_row(&ui, true);
        if on {
            self.roulette_art();
            ui.set_hero_i(ui.get_hero_slides().row_count() as i32 - 1);
            self.show_toast(&ui, "Roulette unlocked. It's the last card in the banner on Home.".into());
        } else {
            self.show_toast(&ui, "Roulette hidden.".into());
        }
    }

    /// Looks up what the user watches and likes, and draws the wheel from it. Called whenever Home loads.
    pub fn roulette_art(&self) {
        if !shown() {
            return;
        }
        let (Some((client, uid)), Some(ui)) = (self.session(), self.ui.upgrade()) else { return };
        let user = format!("{}|{uid}", client.base());
        {
            let mut s = STATE.lock().unwrap();
            if s.user != user {
                // Never someone else's posters.
                *s = State { user: user.clone(), art: String::new(), at: None, genres: Vec::new(), recent: Vec::new() };
                ui.global::<Roulette>().set_wall(Image::default());
                ui.global::<Roulette>().set_wheel(Image::default());
            }
            if s.at.is_some_and(|t| t.elapsed() < Duration::from_secs(600)) {
                return;
            }
            s.at = Some(Instant::now());
        }
        let accent = ui.global::<Palette>().get_accent_on_image().to_argb_u8();
        let accent = [accent.red, accent.green, accent.blue];
        let ctx = self.clone();
        self.rt.spawn(async move {
            let loaded = client.watched_and_favourites(&uid).await;
            if loaded.is_err() {
                // Look again the next time Home loads.
                STATE.lock().unwrap().at = None;
            }
            let titles = ctx.visible(loaded.unwrap_or_default());
            let favourite = |i: &Item| i.user_data.as_ref().is_some_and(|u| u.is_favorite);
            let genres = genre_weights(titles.iter().map(|i| (i.genres.as_slice(), favourite(i))));
            let mut urls: Vec<String> = titles.iter().filter_map(|i| client.image_url(i, ImageKind::Primary, 300)).collect();
            Rng::from_text(&user).shuffle(&mut urls);
            urls.truncate(24);
            let key = format!("{accent:?} {}", urls.join(" "));
            {
                let mut s = STATE.lock().unwrap();
                if s.user != user {
                    return;
                }
                if !genres.is_empty() {
                    s.genres = genres;
                }
                if s.art == key {
                    return;
                }
            }
            let mut files = Vec::new();
            for url in &urls {
                let Ok(_permit) = ctx.sem.clone().acquire_owned().await else { return };
                if let Ok(b) = cached_image(&client, url).await {
                    files.push(b);
                }
            }
            let complete = files.len() == urls.len();
            let Ok((wall, wheel)) = tokio::task::spawn_blocking(move || {
                let posters: Vec<RgbaImage> = files.iter().filter_map(|b| Some(image::load_from_memory(b).ok()?.resize_to_fill(POSTER.0, POSTER.1, FilterType::Triangle).to_rgba8())).collect();
                (draw_wall(&posters), draw_wheel(&posters, accent))
            })
            .await
            else {
                return;
            };
            let _ = slint::invoke_from_event_loop(move || {
                let Some(ui) = ctx.ui.upgrade() else { return };
                let mut s = STATE.lock().unwrap();
                if s.user != user {
                    return;
                }
                if complete {
                    s.art = key;
                }
                let g = ui.global::<Roulette>();
                let picture = |i: RgbaImage| Image::from_rgba8(SharedPixelBuffer::clone_from_slice(i.as_raw(), i.width(), i.height()));
                g.set_wall(wall.map(picture).unwrap_or_default());
                g.set_wheel(picture(wheel));
            });
        });
    }

    fn roulette_spin(&self) {
        let (Some((client, uid)), Some(ui)) = (self.session(), self.ui.upgrade()) else { return };
        let g = ui.global::<Roulette>();
        if g.get_spinning() {
            return;
        }
        g.set_spinning(true);
        let calm = ui.global::<Scale>().get_reduce_motion();
        if !calm {
            g.set_turn(g.get_turn() + 1440.0 + Rng::random().below(360) as f32);
        }
        ui.global::<Haptic>().invoke_fire(1);
        let ctx = self.clone();
        self.rt.spawn(async move {
            let wait = if calm { Duration::from_millis(300) } else { SPIN };
            let (picked, _) = tokio::join!(tokio::time::timeout(Duration::from_secs(20), ctx.roulette_pick(&client, &uid)), tokio::time::sleep(wait));
            let _ = slint::invoke_from_event_loop(move || {
                let Some(ui) = ctx.ui.upgrade() else { return };
                ui.global::<Roulette>().set_spinning(false);
                // Gone elsewhere, or signed in as someone else, while it was turning.
                let here = {
                    let s = ctx.st.lock().unwrap();
                    matches!(s.nav.last(), Some(Page::Home)) && !s.playing && s.user.as_ref().is_some_and(|u| u.id == uid)
                };
                if !here || !shown() {
                    return;
                }
                match picked.ok().flatten() {
                    Some(item) => {
                        ui.global::<Haptic>().invoke_fire(1);
                        ctx.open_item(item.id, item.kind);
                    }
                    None => ctx.show_toast(&ui, "The wheel didn't land on anything. Try again.".into()),
                }
            });
        });
    }

    async fn roulette_pick(&self, client: &Client, uid: &str) -> Option<Item> {
        let mut rng = Rng::random();
        let (genre, recent) = {
            let s = STATE.lock().unwrap();
            (spin_genre(&s.genres, &mut rng), s.recent.clone())
        };
        let mut found = match &genre {
            Some(g) => self.visible(client.random_in_genre(uid, g, 20).await.unwrap_or_default()),
            None => Vec::new(),
        };
        if found.is_empty() {
            found = self.visible(client.random_items(uid, 20).await.ok()?);
        }
        let seen: Vec<(bool, bool)> = found.iter().map(|i| (i.user_data.as_ref().is_some_and(|u| u.played), recent.contains(&i.id))).collect();
        let item = found.swap_remove(land_on(&seen, &mut rng)?);
        let mut s = STATE.lock().unwrap();
        s.recent.push(item.id.clone());
        if s.recent.len() > 20 {
            s.recent.remove(0);
        }
        Some(item)
    }
}

// ---------------------------------------------------------------- drawing

/// Posters are brought to this size first.
const POSTER: (u32, u32) = (200, 300);
const WALL: (u32, u32) = (1200, 520);
const WHEEL: u32 = 720;

/// The colour at (x, y) in pixels, blended from the four around it.
fn sample(img: &RgbaImage, x: f32, y: f32) -> [f32; 3] {
    let (x, y) = (x.clamp(0.0, img.width() as f32 - 1.0), y.clamp(0.0, img.height() as f32 - 1.0));
    let (x0, y0) = (x as u32, y as u32);
    let (x1, y1) = ((x0 + 1).min(img.width() - 1), (y0 + 1).min(img.height() - 1));
    let (fx, fy) = (x.fract(), y.fract());
    let (a, b, c, d) = (img.get_pixel(x0, y0), img.get_pixel(x1, y0), img.get_pixel(x0, y1), img.get_pixel(x1, y1));
    std::array::from_fn(|i| (a[i] as f32 * (1.0 - fx) + b[i] as f32 * fx) * (1.0 - fy) + (c[i] as f32 * (1.0 - fx) + d[i] as f32 * fx) * fy)
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    let t = t.clamp(0.0, 1.0);
    std::array::from_fn(|i| a[i] * (1.0 - t) + b[i] * t)
}

/// A leaning wall of dimmed posters. None without any: the banner has its own plain background.
fn draw_wall(posters: &[RgbaImage]) -> Option<RgbaImage> {
    if posters.is_empty() {
        return None;
    }
    let (pw, ph) = (POSTER.0 as f32, POSTER.1 as f32);
    const GAP: f32 = 8.0;
    let (sin, cos) = (-0.14f32).sin_cos();
    Some(RgbaImage::from_fn(WALL.0, WALL.1, |x, y| {
        let (x, y) = (x as f32, y as f32);
        let (u, v) = (x * cos - y * sin, x * sin + y * cos);
        let col = (u / (pw + GAP)).floor();
        // every other column hangs half a poster lower
        let v = v + 1000.0 + if col as i32 % 2 == 0 { 0.0 } else { ph / 2.0 };
        let row = (v / (ph + GAP)).floor();
        let (px, py) = (u - col * (pw + GAP), v - row * (ph + GAP));
        let n = (col as i32 * 5 + row as i32 * 3).rem_euclid(posters.len() as i32) as usize;
        let c = if px < pw && py < ph { mix([0.0; 3], sample(&posters[n], px, py), 0.42) } else { [10.0, 9.0, 8.0] };
        image::Rgba([c[0] as u8, c[1] as u8, c[2] as u8, 255])
    }))
}

/// A wheel with a poster in every segment, their tops at the rim. Plain segments when there are none.
fn draw_wheel(posters: &[RgbaImage], accent: [u8; 3]) -> RgbaImage {
    use std::f32::consts::TAU;
    let accent = accent.map(|c| c as f32);
    let dark = [16.0, 14.0, 12.0];
    let centre = WHEEL as f32 / 2.0;
    let outer = centre - 1.0;
    let rim = outer * 0.95;
    let hub = outer * 0.2;
    let step = TAU / SEGMENTS as f32;
    let widest = 2.0 * rim * (step / 2.0).tan();
    // 1 inside the edge, 0 outside, one pixel of blending
    let inside = |edge: f32, r: f32| (edge - r + 0.5).clamp(0.0, 1.0);
    RgbaImage::from_fn(WHEEL, WHEEL, |x, y| {
        let (dx, dy) = (x as f32 + 0.5 - centre, y as f32 + 0.5 - centre);
        let r = dx.hypot(dy);
        // clockwise from the top, with the first segment centred there
        let turn = (dx.atan2(-dy) + step / 2.0).rem_euclid(TAU);
        let seg = (turn / step) as usize % SEGMENTS;
        let off = turn - (seg as f32 + 0.5) * step;
        let (across, out) = (r * off.sin(), r * off.cos());
        let mut c = if posters.is_empty() {
            if seg % 2 == 0 { mix(dark, accent, 0.55) } else { mix(dark, accent, 0.12) }
        } else {
            let scale = POSTER.0 as f32 / widest;
            sample(&posters[seg % posters.len()], (across / widest + 0.5) * POSTER.0 as f32, (rim - out) * scale)
        };
        // lines between the segments, then the rim and the hub
        let to_line = r * (step / 2.0 - off.abs()).sin();
        c = mix(c, accent, inside(2.0, to_line));
        c = mix(accent, c, inside(rim, r));
        c = mix(dark, c, inside(outer * 0.985, r));
        c = mix(c, accent, inside(hub, r));
        c = mix(c, dark, inside(hub * 0.9, r));
        c = mix(c, accent, inside(hub * 0.28, r));
        image::Rgba([c[0] as u8, c[1] as u8, c[2] as u8, (inside(outer, r) * 255.0) as u8])
    })
}

/// Pictures for the layout preview, from made-up posters.
#[doc(hidden)]
pub fn sample_art(n: u32) -> (Image, Image) {
    let posters: Vec<RgbaImage> = (0..n)
        .map(|i| {
            let hue = [(i * 67 % 200) as u8 + 40, (i * 113 % 180) as u8 + 30, (i * 29 % 190) as u8 + 40];
            RgbaImage::from_fn(POSTER.0, POSTER.1, |x, y| {
                let head = (x as f32 - 100.0).hypot(y as f32 - 120.0) < 50.0 || (y > 180 && (x as i32 - 100).abs() < 70);
                let title = y > 250 && y < 275 && x > 30 && x < 170;
                let k = if title { 2.0 } else if head { 0.4 } else { 1.0 - y as f32 / 600.0 };
                image::Rgba([(hue[0] as f32 * k) as u8, (hue[1] as f32 * k) as u8, (hue[2] as f32 * k) as u8, 255])
            })
        })
        .collect();
    let picture = |i: RgbaImage| Image::from_rgba8(SharedPixelBuffer::clone_from_slice(i.as_raw(), i.width(), i.height()));
    (draw_wall(&posters).map(picture).unwrap_or_default(), picture(draw_wheel(&posters, [214, 180, 112])))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seven_quick_taps_and_no_fewer() {
        let start = Instant::now();
        let run = |gaps: &[u64], remote: bool| {
            let (mut t, mut at) = ((0, None), start);
            gaps.iter().filter(|g| {
                at += Duration::from_millis(**g);
                count_tap(&mut t, at, remote)
            }).count()
        };
        assert_eq!(run(&[200; 6], false), 0);
        assert_eq!(run(&[200; 7], false), 1);
        assert_eq!(run(&[200; 14], false), 2, "seven more turn it off again");
        assert_eq!(run(&[200, 200, 200, 200, 5000, 200, 200, 200], false), 0, "a pause starts over");
        assert_eq!(run(&[50; 60], true), 0, "holding Up on a remote is not tapping");
        assert_eq!(run(&[200; 7], true), 1);
    }

    #[test]
    fn ticks_run_soft_while_fast_and_crisp_when_slow() {
        let (last, mut at) = (std::cell::Cell::new(None), Instant::now());
        let mut tick = |ms: u64| {
            at += Duration::from_millis(ms);
            peg_tick(&last, at)
        };
        assert_eq!(tick(0), Some(4));
        assert_eq!([tick(16), tick(16), tick(16), tick(16)], [None, None, Some(3), None], "never a solid buzz");
        assert_eq!([tick(50), tick(200), tick(400)], [Some(3), Some(4), Some(4)]);
    }

    #[test]
    fn the_wheel_shows_only_the_posters_it_is_given() {
        let red = RgbaImage::from_pixel(POSTER.0, POSTER.1, image::Rgba([200, 0, 0, 255]));
        let wheel = draw_wheel(&[red.clone()], [0, 0, 255]);
        assert_eq!(wheel.get_pixel(WHEEL / 2, WHEEL / 5).0, [200, 0, 0, 255]);
        assert_eq!(wheel.get_pixel(0, 0).0[3], 0, "round");
        let wall = draw_wall(&[red]).unwrap();
        assert!(wall.pixels().any(|p| p.0 == [84, 0, 0, 255]));
        assert!(draw_wall(&[]).is_none());
        assert_eq!(draw_wheel(&[], [0, 0, 255]).get_pixel(WHEEL / 2, WHEEL / 5).0[3], 255);
    }
}
