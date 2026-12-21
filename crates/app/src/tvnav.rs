//! TV remote: the D-pad moves focus to the nearest control in the pressed direction.
//!
//! Slint only knows Tab order, which on a page of rows means Down walks every card in the row before
//! reaching the next one. This collects the focusable items with their window positions and picks the
//! best one in the pressed direction, the way Android TV apps behave. Focusing an item scrolls it into
//! view (Slint does that on focus), so rows and pages follow the focus.

use i_slint_core::item_tree::ItemRc;
use i_slint_core::item_tree::ParentItemTraversalMode;
use i_slint_core::items::{Flickable, FocusReason, FocusScope, TextInput, TouchArea};
use i_slint_core::window::WindowInner;

/// Directions as sent from the UI's `dpad(int)` callback.
pub const UP: i32 = 0;
pub const RIGHT: i32 = 1;
pub const DOWN: i32 = 2;
pub const LEFT: i32 = 3;

/// Anything starting left of this (logical px) is in the navigation rail (collapsed it is 10..66).
const NAV_EDGE: f32 = 70.0;

#[derive(Clone, Copy, Debug)]
struct R {
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
}

impl R {
    fn cx(&self) -> f32 {
        (self.x0 + self.x1) / 2.0
    }
    fn cy(&self) -> f32 {
        (self.y0 + self.y1) / 2.0
    }
    fn in_nav(&self) -> bool {
        self.x0 < NAV_EDGE
    }
}

fn rect(item: &ItemRc) -> R {
    let g = item.geometry();
    let p = item.map_to_native_window(g.origin);
    R { x0: p.x, y0: p.y, x1: p.x + g.size.width, y1: p.y + g.size.height }
}

/// Root of what the remote can reach: the topmost open popup menu, else the window.
fn root(win: &WindowInner) -> Option<ItemRc> {
    if let Some(p) = win.active_popups().last() {
        return Some(ItemRc::new_root(p.component.clone()));
    }
    win.try_component().map(ItemRc::new_root)
}

fn focusable(item: &ItemRc) -> bool {
    if let Some(fs) = item.downcast::<FocusScope>() {
        let fs = fs.as_pin_ref();
        if !fs.enabled() || !fs.focus_on_tab_navigation() {
            return false;
        }
    } else if let Some(ti) = item.downcast::<TextInput>() {
        if !ti.as_pin_ref().enabled() {
            return false;
        }
    } else {
        return false;
    }
    item.is_visible_or_clipped_by_flickable()
}

/// Every focusable item with its window rectangle (skipping full-window catch-all scopes).
fn candidates(win: &WindowInner, size: (f32, f32)) -> Vec<(ItemRc, R)> {
    let mut out = Vec::new();
    let Some(start) = root(win) else { return out };
    let mut cur = start.clone();
    for _ in 0..50_000 {
        // A visible window-sized touch area is a dialog's backdrop (or the video under the player's
        // controls): everything before it is underneath, so the remote stays inside the dialog.
        if cur.downcast::<TouchArea>().is_some() && cur.is_visible() {
            let r = rect(&cur);
            if r.x1 - r.x0 >= size.0 * 0.9 && r.y1 - r.y0 >= size.1 * 0.9 {
                out.clear();
            }
        }
        if focusable(&cur) {
            let r = rect(&cur);
            let big = r.x1 - r.x0 >= size.0 * 0.9 && r.y1 - r.y0 >= size.1 * 0.9;
            if !big && r.x1 > r.x0 && r.y1 > r.y0 {
                out.push((cur.clone(), r));
            }
        }
        cur = cur.next_focus_item();
        if cur == start {
            break;
        }
    }
    out
}

fn window_size(window: &slint::Window) -> (f32, f32) {
    let s = window.size().to_logical(window.scale_factor());
    (s.width, s.height)
}

/// The focused item and its rectangle, unless nothing (or only a full-window catch-all) has focus.
fn current(window: &slint::Window) -> Option<(ItemRc, R)> {
    let win = WindowInner::from_pub(window);
    let item = win.focus_item.borrow().upgrade()?;
    // Scrolled out of view still counts: the next press carries on from there (and scrolls back to it) instead of
    // starting over at the top of the page, which is what happened after "Load more" pushed its button off screen.
    if !item.is_visible_or_clipped_by_flickable() {
        return None;
    }
    let r = rect(&item);
    let (w, h) = window_size(window);
    (!(r.x1 - r.x0 >= w * 0.9 && r.y1 - r.y0 >= h * 0.9)).then_some((item, r))
}

fn focus(window: &slint::Window, item: &ItemRc) {
    WindowInner::from_pub(window).set_focus_item(item, true, FocusReason::TabNavigation);
    if let Some(now) = WindowInner::from_pub(window).focus_item.borrow().upgrade() {
        keep_clear(&now);
    }
}

/// Slint scrolls a focused item just into view, flush with the edge, which cuts off the heading
/// above a row and hides that there is more beside it. Scroll a little further: room above for the
/// row's heading, and a bit of the next card showing at the sides.
fn keep_clear(item: &ItemRc) {
    const ABOVE: f32 = 64.0;
    const BELOW: f32 = 24.0;
    const SIDE: f32 = 48.0;
    let mut parent = item.parent_item(ParentItemTraversalMode::StopAtPopups);
    while let Some(p) = parent {
        if let Some(f) = p.downcast::<Flickable>() {
            let f = f.as_pin_ref();
            // positions are read fresh for each scroll area, since scrolling an inner one moves the item
            let (r, area) = (rect(item), rect(&p));
            let fit = |pos: f32, lo: f32, hi: f32, a0: f32, a1: f32, before: f32, after: f32, content: f32| {
                let visible = a1 - a0;
                if content <= visible + 1.0 {
                    return None;
                }
                let shift = if lo < a0 + before {
                    a0 + before - lo
                } else if hi > a1 - after {
                    a1 - after - hi
                } else {
                    return None;
                };
                Some((pos + shift).clamp(-(content - visible), 0.0))
            };
            let y = Flickable::FIELD_OFFSETS.content_y().apply_pin(f);
            let h = Flickable::FIELD_OFFSETS.content_height().apply_pin(f).get().0;
            if let Some(ny) = fit(y.get().0, r.y0, r.y1, area.y0, area.y1, ABOVE, BELOW, h) {
                y.set(i_slint_core::lengths::LogicalLength::new(ny));
            }
            let (r, area) = (rect(item), rect(&p));
            let x = Flickable::FIELD_OFFSETS.content_x().apply_pin(f);
            let w = Flickable::FIELD_OFFSETS.content_width().apply_pin(f).get().0;
            if let Some(nx) = fit(x.get().0, r.x0, r.x1, area.x0, area.x1, SIDE, SIDE, w) {
                x.set(i_slint_core::lengths::LogicalLength::new(nx));
            }
        }
        parent = p.parent_item(ParentItemTraversalMode::StopAtPopups);
    }
}

/// True when a real control (not the window's catch-all key handler) has focus.
pub fn has_focus(window: &slint::Window) -> bool {
    current(window).is_some()
}

/// True when the focused control sits in the navigation rail.
pub fn focus_in_nav(window: &slint::Window) -> bool {
    current(window).is_some_and(|(_, r)| r.in_nav())
}

/// Moves focus one step in `dir`. Returns false when there is nothing that way.
/// With nothing focused, focuses a starting point instead (see `focus_start`).
pub fn step(window: &slint::Window, dir: i32) -> bool {
    let Some((cur_item, r)) = current(window) else {
        return focus_start(window, false);
    };
    let win = WindowInner::from_pub(window);
    let all = candidates(win, window_size(window));
    // Focus is outside what the remote can reach now (a menu just opened over it): start in the menu.
    if !all.iter().any(|(i, _)| *i == cur_item) {
        return focus_start(window, false);
    }
    let in_nav = r.in_nav() && win.active_popups().is_empty();
    // `in_beam`: the candidate lines up with the current control (their ranges overlap across the
    // direction of travel), so Down in a grid reaches the card below, not one diagonally close by.
    let mut best: Option<(bool, f32, &ItemRc)> = None;
    for (item, c) in &all {
        if *item == cur_item {
            continue;
        }
        // Up / Down inside the navigation rail stays in the rail.
        if in_nav && (dir == UP || dir == DOWN) && !c.in_nav() {
            continue;
        }
        // Up / Down skip controls sharing the current one's row (a card's own corner button, the
        // other buttons of a row). Left / Right may enter a control nested in the current one.
        if (dir == UP || dir == DOWN) && span(c.y0, c.y1, r.y0, r.y1) > (c.y1 - c.y0).min(r.y1 - r.y0) * 0.5 {
            continue;
        }
        // distance along the pressed direction, and how far off to the side
        let (along, side, centre) = match dir {
            UP if c.cy() < r.cy() - 1.0 && c.y1 <= r.y1 => ((r.y0 - c.y1).max(0.0), gap(c.x0, c.x1, r.x0, r.x1), (c.cx() - r.cx()).abs()),
            DOWN if c.cy() > r.cy() + 1.0 && c.y0 >= r.y0 => ((c.y0 - r.y1).max(0.0), gap(c.x0, c.x1, r.x0, r.x1), (c.cx() - r.cx()).abs()),
            LEFT if c.cx() < r.cx() - 1.0 && c.x1 <= r.x1 => ((r.x0 - c.x1).max(0.0), gap(c.y0, c.y1, r.y0, r.y1), (c.cy() - r.cy()).abs()),
            RIGHT if c.cx() > r.cx() + 1.0 && c.x0 >= r.x0 => ((c.x0 - r.x1).max(0.0), gap(c.y0, c.y1, r.y0, r.y1), (c.cy() - r.cy()).abs()),
            _ => continue,
        };
        // Something in line always beats something off to the side; among those in line the nearest
        // wins, then the most centred. With nothing in line, the closest overall.
        let in_beam = side <= 0.5;
        let score = if in_beam { along + centre * 0.1 } else { along + side * 4.0 + centre * 0.1 };
        let better = match best {
            None => true,
            Some((b_beam, b_score, _)) => (in_beam && !b_beam) || (in_beam == b_beam && score < b_score),
        };
        if better {
            best = Some((in_beam, score, item));
        }
    }
    match best {
        Some((_, _, item)) => {
            focus(window, item);
            true
        }
        None => false,
    }
}

/// How far two ranges overlap (0 when they do not).
fn span(a0: f32, a1: f32, b0: f32, b1: f32) -> f32 {
    (a1.min(b1) - a0.max(b0)).max(0.0)
}

/// Gap between two ranges (0 when they overlap).
fn gap(a0: f32, a1: f32, b0: f32, b1: f32) -> f32 {
    (a0 - b1).max(b0 - a1).max(0.0)
}

/// After a dialog opened or closed: if the focus is not somewhere the remote can reach (under the
/// dialog, or gone), move it to the start of what is reachable.
pub fn settle(window: &slint::Window) {
    let reachable = current(window).is_some_and(|(item, _)| {
        let win = WindowInner::from_pub(window);
        candidates(win, window_size(window)).iter().any(|(i, _)| *i == item)
    });
    if !reachable {
        focus_start(window, false);
    }
}

/// Focuses a starting point: the top of the navigation rail when `nav`, else the first control of the
/// page (top-left), falling back to whatever exists.
pub fn focus_start(window: &slint::Window, nav: bool) -> bool {
    let win = WindowInner::from_pub(window);
    let all = candidates(win, window_size(window));
    let key = |r: &R| (r.y0 / 8.0).floor() * 10_000.0 + r.x0;
    let pick = |want_nav: bool| {
        all.iter().filter(|(_, r)| r.in_nav() == want_nav).min_by(|a, b| key(&a.1).total_cmp(&key(&b.1)))
    };
    let first = pick(nav).or_else(|| pick(!nav));
    match first {
        Some((item, _)) => {
            focus(window, item);
            true
        }
        None => false,
    }
}

/// Where the focused control is on screen, to find the same one again after going back to this page.
pub fn anchor(window: &slint::Window) -> Option<(f32, f32)> {
    current(window).map(|(_, r)| (r.x0, r.y0))
}

/// Focuses the control at `at` (from `anchor`); with `nearest`, the closest one if none is exactly there.
pub fn focus_at(window: &slint::Window, at: (f32, f32), nearest: bool) -> bool {
    let off = |r: &R| (r.x0 - at.0).abs() + (r.y0 - at.1).abs();
    let all = candidates(WindowInner::from_pub(window), window_size(window));
    match all.iter().min_by(|a, b| off(&a.1).total_cmp(&off(&b.1))) {
        Some((item, r)) if nearest || off(r) < 6.0 => {
            focus(window, item);
            true
        }
        _ => false,
    }
}

/// Focuses the `n`-th control of what is on top (the rows of a menu that just opened).
pub fn focus_nth(window: &slint::Window, n: usize) {
    let all = candidates(WindowInner::from_pub(window), window_size(window));
    if let Some((item, _)) = all.get(n).or(all.first()) {
        focus(window, item);
    }
}

/// The "Load more" button being followed, and how many controls come before it.
pub struct More {
    button: ItemRc,
    before: usize,
}

/// Call when "Load more" is pressed with the focus on it.
pub fn more_start(window: &slint::Window) -> Option<More> {
    let (button, _) = current(window)?;
    let all = candidates(WindowInner::from_pub(window), window_size(window));
    let before = all.iter().position(|(i, _)| *i == button)?;
    Some(More { button, before })
}

/// Moves the focus to the first entry that was added where the button was. True when there is nothing left to wait for.
pub fn more_step(window: &slint::Window, more: &More) -> bool {
    // The person moved on by themselves: leave the focus with them.
    if current(window).is_some_and(|(i, _)| i != more.button) {
        return true;
    }
    let all = candidates(WindowInner::from_pub(window), window_size(window));
    match all.get(more.before) {
        Some((item, _)) if *item != more.button => {
            focus(window, item);
            true
        }
        _ => false,
    }
}

/// What the remote can reach, for the tests: (left, top, right, bottom, focused).
#[cfg(test)]
pub fn reachable(window: &slint::Window) -> Vec<(f32, f32, f32, f32, bool)> {
    let now = current(window).map(|(i, _)| i);
    candidates(WindowInner::from_pub(window), window_size(window)).into_iter().map(|(i, r)| (r.x0, r.y0, r.x1, r.y1, now.as_ref() == Some(&i))).collect()
}
