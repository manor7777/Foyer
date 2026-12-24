//! Seasonal effects (Settings > Appearance > Seasonal effects, offered only during one). The dates are in
//! `foyer_core::season`; the drawing is in main.slint.

use super::*;
use std::sync::OnceLock;
use chrono::{Datelike, Timelike};
use foyer_core::season::{clock_svg, Season as Holiday};

/// `FOYER_SEASON=christmas` (or `newyear`, or `none`) pretends it is that season, for trying one out.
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

/// Follows the date and, at New Year, the time (called every few seconds; does nothing unless one changed).
pub fn refresh(ui: &AppWindow) {
    let now = chrono::Local::now();
    let event = pretend().unwrap_or_else(|| Holiday::on(now.month(), now.day()));
    show(ui, event, now.hour(), now.minute());
}

pub fn show(ui: &AppWindow, event: Option<Holiday>, hour: u32, minute: u32) {
    let g = ui.global::<Seasonal>();
    g.set_event(event.map_or(0, Holiday::id));
    let minutes = (hour * 60 + minute) as i32;
    if event == Some(Holiday::NewYear) && g.get_minutes() != minutes {
        if let Ok(face) = slint::Image::load_from_svg_data(clock_svg(hour, minute).as_bytes()) {
            g.set_clock(face);
        }
        g.set_minutes(minutes);
    }
}
