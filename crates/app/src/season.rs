//! Seasonal effects (Settings > Appearance > Seasonal effects, offered only during one). The dates are in
//! `foyer_core::season`; this picks each holiday's artwork (ui/seasons), and main.slint draws it.

use super::*;
use chrono::{Datelike, Timelike};
use foyer_core::season::{clock_svg, drizzle, Season as Holiday};
use std::sync::OnceLock;

macro_rules! art {
    ($name:literal) => {
        include_bytes!(concat!("../ui/seasons/", $name, ".svg")).as_slice()
    };
}

/// What moves behind Home (`Seasonal.motion` in main.slint).
#[derive(Clone, Copy, PartialEq)]
enum Motion {
    None = 0,
    Snow = 1,
    Fireworks = 2,
    /// The holiday's own pieces, drifting down or up.
    Falling = 3,
    Rising = 4,
    Bats = 5,
    Drizzle = 6,
    Sun = 7,
    /// Fireworks with embers rising.
    Bonfire = 8,
}

struct Look {
    /// The seek bar's handle, facing right (80 x 64); none = the usual square.
    knob: Option<&'static [u8]>,
    /// How far it turns while dragged, in degrees.
    tilt: i32,
    /// Drawn on the logo: the picture, its width and the offset of its centre from the centre of the O, in ems.
    logo: Option<(&'static [u8], f32, f32, f32)>,
    /// The logo picture stands in for the O (otherwise it is worn on it).
    no_o: bool,
    /// Hung under the logo; the two take turns while something moves on Home.
    under: Option<[&'static [u8]; 2]>,
    pieces: [&'static [u8]; 2],
    /// Pieces drawn in one colour that suits the theme.
    tint: bool,
    motion: Motion,
}

fn look(event: Holiday, day: u32, hour: u32) -> Look {
    let plain = Look { knob: None, tilt: -10, logo: None, no_o: false, under: None, pieces: [&[], &[]], tint: false, motion: Motion::None };
    let falling = |piece| Look { pieces: [piece, piece], motion: Motion::Falling, ..plain };
    match event {
        Holiday::Christmas => Look { knob: Some(art!("sleigh")), logo: Some((art!("hat"), 0.86, 0.034, -0.59)), under: Some([art!("lights-a"), art!("lights-b")]), motion: Motion::Snow, ..plain },
        // the logo's clock is drawn by `show`
        Holiday::NewYear => Look { knob: Some(art!("popper")), no_o: true, motion: Motion::Fireworks, ..plain },
        Holiday::BurnsNight => Look { knob: Some(art!("haggis")), logo: Some((art!("tam"), 0.95, 0.0, -0.5)), tint: true, ..falling(art!("down")) },
        Holiday::Valentines => Look { knob: Some(art!("heart")), logo: Some((art!("heart-o"), 1.05, 0.0, 0.0)), no_o: true, motion: Motion::Rising, ..falling(art!("heart-bit")) },
        Holiday::PancakeDay => Look { knob: Some(art!("pancake")), tilt: -180, logo: Some((art!("pan"), 1.3, 0.055, -0.055)), no_o: true, ..plain },
        Holiday::StDavid => Look { knob: Some(art!("daffodil")), tilt: -60, logo: Some((art!("daffodil-o"), 1.05, 0.0, 0.0)), no_o: true, ..falling(art!("petal-yellow")) },
        Holiday::MothersDay => Look { knob: Some(art!("flower")), tilt: -45, logo: Some((art!("bouquet"), 1.0, 0.0, 0.06)), ..falling(art!("petal-pink")) },
        Holiday::StPatrick => Look { knob: Some(art!("shamrock")), logo: Some((art!("shamrock-o"), 1.1, 0.0, 0.0)), no_o: true, ..falling(art!("leaf")) },
        // and one letter of the logo is upside down
        Holiday::AprilFools => Look { knob: Some(art!("banana")), tilt: -90, ..plain },
        Holiday::Easter => Look { knob: Some(art!("egg")), tilt: -20, logo: Some((art!("ears"), 0.72, 0.0, -0.64)), ..falling(art!("blossom")) },
        Holiday::StGeorge => Look { knob: Some(art!("dragon")), logo: Some((art!("shield"), 0.95, 0.0, 0.0)), no_o: true, ..falling(art!("petal-red")) },
        Holiday::MayDay => Look { knob: Some(art!("rosette")), under: Some([art!("bunting"); 2]), pieces: [art!("ribbon"), art!("ribbon-b")], motion: Motion::Falling, ..plain },
        Holiday::FathersDay => Look { knob: Some(art!("tea")), logo: Some((art!("cap"), 1.0, 0.04, -0.47)), ..plain },
        Holiday::SummerBankHoliday if drizzle(day, hour) => Look { knob: Some(art!("icecream")), logo: Some((art!("brolly"), 1.1, 0.03, -0.42)), motion: Motion::Drizzle, ..plain },
        Holiday::SummerBankHoliday => Look { knob: Some(art!("icecream")), logo: Some((art!("sunglasses"), 1.0, 0.0, -0.06)), pieces: [art!("sun"); 2], motion: Motion::Sun, ..plain },
        Holiday::Halloween => Look { knob: Some(art!("pumpkin")), logo: Some((art!("skeleton"), 1.0, 0.0, -0.58)), pieces: [art!("bat"); 2], motion: Motion::Bats, ..plain },
        Holiday::BonfireNight => Look { knob: Some(art!("sparkler")), logo: Some((art!("rocket"), 0.62, 0.0, -0.08)), motion: Motion::Bonfire, ..plain },
        // it grows through the month
        Holiday::Movember => {
            let knob = match day {
                ..=7 => art!("tache-1"),
                8..=14 => art!("tache-2"),
                15..=22 => art!("tache-3"),
                _ => art!("tache-4"),
            };
            Look { knob: Some(knob), logo: Some((art!("moustache"), 1.1, 0.0, 0.12)), ..plain }
        }
        Holiday::Remembrance => Look { logo: Some((art!("poppy"), 1.0, 0.0, 0.0)), no_o: true, ..plain },
        Holiday::StAndrew => Look { knob: Some(art!("thistle")), logo: Some((art!("saltire"), 0.95, 0.0, 0.0)), no_o: true, tint: true, ..falling(art!("down")) },
    }
}

fn picture(svg: &[u8]) -> slint::Image {
    if svg.is_empty() {
        return Default::default();
    }
    slint::Image::load_from_svg_data(svg).unwrap_or_default()
}

/// `FOYER_SEASON=christmas` (any name in `foyer_core::season::SEASONS`, or `none`) pretends it is that season, for
/// trying one out.
fn pretend() -> Option<Option<Holiday>> {
    static ASKED: OnceLock<Option<Option<Holiday>>> = OnceLock::new();
    *ASKED.get_or_init(|| std::env::var("FOYER_SEASON").ok().map(|v| Holiday::from_name(&v)))
}

pub fn init(ui: &AppWindow, ctx: &Ctx) {
    let g = ui.global::<Seasonal>();
    g.set_on(ctx.st.lock().unwrap().cfg.seasonal);
    let c = ctx.clone();
    g.on_set_on(move |v| c.update_cfg(|cfg| cfg.seasonal = v));
    refresh(ui);
}

/// Follows the date and time (called every few seconds; does nothing unless what is shown changes).
pub fn refresh(ui: &AppWindow) {
    let now = chrono::Local::now();
    let event = pretend().unwrap_or_else(|| Holiday::on(now.year(), now.month(), now.day(), now.hour()));
    show(ui, event, now.day(), now.hour(), now.minute());
}

pub fn show(ui: &AppWindow, event: Option<Holiday>, day: u32, hour: u32, minute: u32) {
    let g = ui.global::<Seasonal>();
    // Some looks change with the day (Movember) or the hour (August's weather).
    let stamp = (event.map_or(0, Holiday::id) as u32 * 10_000 + day * 100 + hour) as i32;
    if let Some(event) = event.filter(|_| g.get_stamp() != stamp) {
        let l = look(event, day, hour);
        g.set_knob(picture(l.knob.unwrap_or_default()));
        g.set_tilt(l.tilt as f32);
        let (logo, width, dx, dy) = l.logo.unwrap_or((&[], 0.9, 0.0, 0.0));
        // New Year's clock is drawn below, when the minute changes.
        if event != Holiday::NewYear {
            g.set_logo(picture(logo));
        }
        g.set_no_o(l.no_o);
        g.set_logo_width(width);
        g.set_logo_dx(dx);
        g.set_logo_dy(dy);
        let [a, b] = l.under.unwrap_or([&[], &[]]);
        g.set_under_a(picture(a));
        g.set_under_b(picture(b));
        g.set_piece_a(picture(l.pieces[0]));
        g.set_piece_b(picture(l.pieces[1]));
        g.set_tint(l.tint);
        g.set_flip(event == Holiday::AprilFools);
        g.set_motion(l.motion as i32);
    }
    g.set_stamp(stamp);
    let minutes = if event == Some(Holiday::NewYear) { (hour * 60 + minute) as i32 } else { -1 };
    if g.get_minutes() != minutes {
        if minutes >= 0 {
            g.set_logo(picture(clock_svg(hour, minute).as_bytes()));
        }
        g.set_minutes(minutes);
    }
    g.set_event(event.map_or(0, Holiday::id));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_picture_loads() {
        for (event, name) in foyer_core::season::SEASONS {
            for (day, hour) in (1..=31).zip((0..24).cycle()) {
                let l = look(event, day, hour);
                let pictures = l.knob.into_iter().chain(l.logo.map(|l| l.0)).chain(l.under.into_iter().flatten()).chain(l.pieces);
                for svg in pictures.filter(|p| !p.is_empty()) {
                    assert!(slint::Image::load_from_svg_data(svg).is_ok_and(|i| i.size().width > 0), "{name}");
                }
            }
            assert!(name == "remembrance" || look(event, 1, 1).knob.is_some(), "{name}");
        }
        assert!(slint::Image::load_from_svg_data(clock_svg(23, 59).as_bytes()).is_ok());
    }
}
