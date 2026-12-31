//! TV remote: the D-pad moves focus to the nearest control in the pressed direction.
//!
//! Slint only knows Tab order, which on a page of rows means Down walks every card in the row before
//! reaching the next one. This collects the focusable items with their window positions and picks the
//! best one in the pressed direction, the way Android TV apps behave. Focusing an item scrolls it into
//! view (Slint does that on focus), so rows and pages follow the focus.

use i_slint_core::item_tree::ParentItemTraversalMode;
use i_slint_core::item_tree::{ItemRc, ItemWeak};
use i_slint_core::items::{Flickable, FocusReason, FocusScope, TextInput, TouchArea};
use i_slint_core::window::WindowInner;
use std::cell::{Cell, RefCell};

/// Directions as sent from the UI's `dpad(int)` callback.
pub const UP: i32 = 0;
pub const RIGHT: i32 = 1;
pub const DOWN: i32 = 2;
pub const LEFT: i32 = 3;

/// Anything starting left of this (logical px) is in the navigation rail (collapsed it is 10..66).
const NAV_EDGE: f32 = 70.0;
/// The TV layout has a bar across the top instead: anything ending above this that does not scroll with the page.
pub const BAR: f32 = 64.0;

thread_local! {
    /// The TV layout is showing, and which button of its bar (from the left) belongs to the open page (None: no bar).
    static LAYOUT: Cell<(bool, Option<usize>)> = const { Cell::new((false, None)) };
    /// The height of the "Now playing" strip under the bar; 0 without one.
    static STRIP: Cell<f32> = const { Cell::new(0.0) };
    /// Controls that had the focus, the latest last: Down and Up go back to where you were in a row.
    static RECENT: RefCell<Vec<ItemWeak>> = const { RefCell::new(Vec::new()) };
}

/// Call before anything else here when the layout or the page may have changed.
pub fn set_layout(tv: bool, tab: Option<usize>, strip: f32) {
    STRIP.set(strip);
    LAYOUT.with(|l| l.set((tv, tab)));
}

fn tv() -> bool {
    LAYOUT.with(|l| l.get().0)
}

fn remember(item: &ItemRc) {
    RECENT.with(|r| {
        let mut r = r.borrow_mut();
        r.retain(|w| w.upgrade().is_some_and(|i| i != *item));
        r.push(item.downgrade());
        let extra = r.len().saturating_sub(80);
        r.drain(..extra);
    });
}

/// The one of `from` that had the focus last.
fn latest<'a>(from: &[&'a (ItemRc, R)]) -> Option<&'a (ItemRc, R)> {
    RECENT.with(|r| r.borrow().iter().rev().filter_map(ItemWeak::upgrade).find_map(|i| from.iter().find(|c| c.0 == i).copied()))
}

/// The scroll areas around an item, the innermost first.
fn scrollers(item: &ItemRc) -> Vec<ItemRc> {
    let mut out = Vec::new();
    let mut parent = item.parent_item(ParentItemTraversalMode::StopAtPopups);
    while let Some(p) = parent {
        parent = p.parent_item(ParentItemTraversalMode::StopAtPopups);
        if p.downcast::<Flickable>().is_some() {
            out.push(p);
        }
    }
    out
}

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
}

/// In the navigation: the rail at the left, or the TV layout's bar along the top.
fn in_nav(item: &ItemRc, r: &R) -> bool {
    if tv() { LAYOUT.with(|l| l.get().1.is_some()) && r.y1 <= BAR && scrollers(item).is_empty() } else { r.x0 < NAV_EDGE }
}

/// The "Now playing" strip: neither in the bar nor part of the page.
fn in_strip(item: &ItemRc, r: &R) -> bool {
    STRIP.get() > 0.0 && r.y1 <= BAR + STRIP.get() && !in_nav(item, r) && scrollers(item).is_empty()
}

fn rect(item: &ItemRc) -> R {
    let g = item.geometry();
    let p = item.map_to_native_window(g.origin);
    R { x0: p.x, y0: p.y, x1: p.x + g.size.width, y1: p.y + g.size.height }
}

/// A popup menu is open.
pub fn menu_open(w: &slint::Window) -> bool {
    !WindowInner::from_pub(w).active_popups().is_empty()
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
    remember(item);
    WindowInner::from_pub(window).set_focus_item(item, true, FocusReason::TabNavigation);
    if let Some(now) = WindowInner::from_pub(window).focus_item.borrow().upgrade() {
        keep_clear(&now, window_size(window).1);
    }
}

/// Slint scrolls a focused item just into view, flush with the edge, which cuts off the heading
/// above a row and hides that there is more beside it. Scroll a little further: room above for the
/// row's heading, and a bit of the next card showing at the sides.
fn keep_clear(item: &ItemRc, window_h: f32) {
    const ABOVE: f32 = 64.0;
    const BELOW: f32 = 24.0;
    const SIDE: f32 = 48.0;
    let around = scrollers(item);
    for p in &around {
        if let Some(f) = p.downcast::<Flickable>() {
            let f = f.as_pin_ref();
            // positions are read fresh for each scroll area, since scrolling an inner one moves the item
            let (r, area) = (rect(item), rect(p));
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
            // TV: a row of posters stops at the same place every time, its heading at the top of the screen; the first
            // rows show the top of the page, bar included.
            let (tall, page) = (r.y1 - r.y0 > 150.0, area.y1 - area.y0 > window_h * 0.6);
            if tv() && tall && page {
                let top = r.y0 - area.y0 - y.get().0;
                let head = if around.len() > 1 { 48.0 } else { 14.0 };
                let shown = window_h - BAR - STRIP.get() - 8.0;
                let ny = if top + r.y1 - r.y0 <= shown { 0.0 } else { (head - top).clamp((area.y1 - area.y0 - h).min(0.0), 0.0) };
                y.set(i_slint_core::lengths::LogicalLength::new(ny));
            } else if let Some(ny) = fit(y.get().0, r.y0, r.y1, area.y0, area.y1, ABOVE, BELOW, h) {
                y.set(i_slint_core::lengths::LogicalLength::new(ny));
            }
            let (r, area) = (rect(item), rect(p));
            let x = Flickable::FIELD_OFFSETS.content_x().apply_pin(f);
            let w = Flickable::FIELD_OFFSETS.content_width().apply_pin(f).get().0;
            if let Some(nx) = fit(x.get().0, r.x0, r.x1, area.x0, area.x1, SIDE, SIDE, w) {
                x.set(i_slint_core::lengths::LogicalLength::new(nx));
            }
        }
    }
}

/// True when a real control (not the window's catch-all key handler) has focus.
pub fn has_focus(window: &slint::Window) -> bool {
    current(window).is_some()
}

/// Where the focused control is, for the settings row around it to light up.
pub fn mark(window: &slint::Window) -> Option<(f32, f32)> {
    current(window).map(|(_, r)| (r.cx(), r.cy()))
}

/// The focus is on the first row of its page, and that row still shows with the page scrolled to its top. There may be
/// more above it that cannot be selected, such as a title, so the page should go all the way up.
pub fn at_first_row(window: &slint::Window, scroll: f32) -> bool {
    let win = WindowInner::from_pub(window);
    if !win.active_popups().is_empty() {
        return false;
    }
    let Some((item, r)) = current(window) else { return false };
    let Some(page) = scrollers(&item).pop() else { return false };
    let size = window_size(window);
    let above = candidates(win, size).iter().any(|(i, c)| ahead(&r, c, UP) && scrollers(i).last() == Some(&page));
    !above && r.y1 - scroll <= size.1 - BAR - STRIP.get()
}

/// True when the focused control sits in the navigation (the rail, or the bar of the TV layout).
pub fn focus_in_nav(window: &slint::Window) -> bool {
    current(window).is_some_and(|(i, r)| in_nav(&i, &r))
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
    remember(&cur_item);
    let popup = !win.active_popups().is_empty();
    let nav = !popup && in_nav(&cur_item, &r);
    let around = scrollers(&cur_item);
    let page = around.last();
    let near: Vec<&(ItemRc, R)> = all.iter().filter(|(i, c)| *i != cur_item && ahead(&r, c, dir)).collect();
    let is_nav = |c: &&(ItemRc, R)| !popup && in_nav(&c.0, &c.1);
    if dir == UP || dir == DOWN {
        // In the bar: up goes nowhere, down goes into the page.
        if nav && tv() {
            return dir == DOWN && focus_page(window, true);
        }
        // Up / Down inside the navigation rail stays in the rail.
        if nav {
            let rail: Vec<_> = near.into_iter().filter(is_nav).collect();
            return best(&r, &rail, dir).inspect(|c| focus(window, &c.0)).is_some();
        }
        let (rail, rest): (Vec<_>, Vec<_>) = near.into_iter().partition(|c| is_nav(c));
        // What scrolls with the current control first: beside it can be another list, below it a bar.
        let same: Vec<_> = rest.iter().copied().filter(|c| page.is_some() && scrollers(&c.0).last() == page).collect();
        let from = if same.is_empty() { rest } else { same };
        if let Some(to) = best(&r, &from, dir) {
            focus(window, &enter_row(&all, to, &r, around.first()).0);
            return true;
        }
        if tv() && dir == UP && !rail.is_empty() {
            return focus_start(window, true);
        }
        return false;
    }
    if !tv() || popup {
        return best(&r, &near, dir).inspect(|c| focus(window, &c.0)).is_some();
    }
    let in_line = |c: &&&(ItemRc, R)| gap(c.1.y0, c.1.y1, r.y0, r.y1) <= 0.5;
    let same: Vec<_> = near.iter().filter(in_line).copied().filter(|c| is_nav(c) == nav && scrollers(&c.0).last() == page).collect();
    if let Some(to) = best(&r, &same, dir) {
        focus(window, &to.0);
        return true;
    }
    // Into the list beside this one (Settings): where it was left, else its first entry. Otherwise what is there, such as
    // the mini player's buttons.
    let other: Vec<_> = near.into_iter().filter(|c| !nav && !is_nav(c) && scrollers(&c.0).last() != page).collect();
    // The mini player floats over the end of a row, so Right at that end reaches it wherever exactly it is.
    let floats = |c: &&(ItemRc, R)| c.0 != cur_item && scrollers(&c.0).is_empty() && !is_nav(c) && c.1.y0 > window_size(window).1 / 2.0;
    let float = || (dir == RIGHT && page.is_some()).then(|| all.iter().filter(floats).min_by(|a, b| a.1.x0.total_cmp(&b.1.x0))).flatten();
    let Some(to) = best(&r, &other, dir).or_else(float) else { return false };
    let area = scrollers(&to.0);
    let to = match area.last() {
        Some(list) => {
            let list: Vec<_> = all.iter().filter(|c| scrollers(&c.0).last() == Some(list)).collect();
            latest(&list).or_else(|| list.iter().copied().min_by(|a, b| order(&a.1).total_cmp(&order(&b.1)))).unwrap_or(to)
        }
        None => to,
    };
    focus(window, &to.0);
    true
}

/// Whether `c` lies in the pressed direction from `r`.
fn ahead(r: &R, c: &R, dir: i32) -> bool {
    // Up / Down skip controls sharing the current one's row (a card's own corner button, the other buttons of a
    // row). Left / Right may enter a control nested in the current one.
    if (dir == UP || dir == DOWN) && span(c.y0, c.y1, r.y0, r.y1) > (c.y1 - c.y0).min(r.y1 - r.y0) * 0.5 {
        return false;
    }
    match dir {
        UP => c.cy() < r.cy() - 1.0 && c.y1 <= r.y1,
        DOWN => c.cy() > r.cy() + 1.0 && c.y0 >= r.y0,
        LEFT => c.cx() < r.cx() - 1.0 && c.x1 <= r.x1,
        RIGHT => c.cx() > r.cx() + 1.0 && c.x0 >= r.x0,
        _ => false,
    }
}

/// The best of `from` (all of them `ahead`) in the pressed direction.
fn best<'a>(r: &R, from: &[&'a (ItemRc, R)], dir: i32) -> Option<&'a (ItemRc, R)> {
    // distance along the pressed direction, and how far off to the side
    let measure = |c: &R| match dir {
        UP => ((r.y0 - c.y1).max(0.0), gap(c.x0, c.x1, r.x0, r.x1), (c.cx() - r.cx()).abs()),
        DOWN => ((c.y0 - r.y1).max(0.0), gap(c.x0, c.x1, r.x0, r.x1), (c.cx() - r.cx()).abs()),
        LEFT => ((r.x0 - c.x1).max(0.0), gap(c.y0, c.y1, r.y0, r.y1), (c.cy() - r.cy()).abs()),
        _ => ((c.x0 - r.x1).max(0.0), gap(c.y0, c.y1, r.y0, r.y1), (c.cy() - r.cy()).abs()),
    };
    // Up / Down go to the next row, even when it is shorter than this one and has nothing straight ahead.
    let next = from.iter().map(|c| measure(&c.1).0).fold(f32::MAX, f32::min);
    let row = if dir == UP || dir == DOWN { next + 24.0 } else { f32::MAX };
    // Something in line always beats something off to the side; among those in line the nearest wins, then the most
    // centred. With nothing in line, the closest overall.
    let score = |c: &R| {
        let (along, side, centre) = measure(c);
        let beside = side > 0.5;
        (beside, if beside { along + side * 4.0 + centre * 0.1 } else { along + centre * 0.1 })
    };
    let less = |a: (bool, f32), b: (bool, f32)| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1));
    from.iter().copied().filter(|c| measure(&c.1).0 <= row).min_by(|a, b| less(score(&a.1), score(&b.1)))
}

/// Up or Down reached `to`: in the same grid or list that is the place; another row is entered where it was left, else
/// at its first entry.
fn enter_row<'a>(all: &'a [(ItemRc, R)], to: &'a (ItemRc, R), from: &R, list: Option<&ItemRc>) -> &'a (ItemRc, R) {
    let own = scrollers(&to.0);
    if own.first() == list && ((to.1.x0 - from.x0).abs() < 2.0 || to.1.y1 - to.1.y0 > 150.0 && from.y1 - from.y0 > 150.0) {
        return to;
    }
    let row: Vec<_> = all
        .iter()
        .filter(|(i, c)| span(c.y0, c.y1, to.1.y0, to.1.y1) > (c.y1 - c.y0).min(to.1.y1 - to.1.y0) * 0.5 && scrollers(i).first() == own.first())
        .collect();
    latest(&row).or_else(|| row.iter().copied().min_by(|a, b| a.1.x0.total_cmp(&b.1.x0))).unwrap_or(to)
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
/// dialog, or gone), move it to where it was before, else to the start of what is reachable.
pub fn settle(window: &slint::Window) {
    let win = WindowInner::from_pub(window);
    let all = candidates(win, window_size(window));
    if current(window).is_some_and(|(item, _)| all.iter().any(|(i, _)| *i == item)) {
        return;
    }
    match latest(&all.iter().collect::<Vec<_>>()) {
        Some((item, _)) => focus(window, item),
        None => {
            focus_start(window, false);
        }
    }
}

/// Reading order: by lines, then from the left.
fn order(r: &R) -> f32 {
    (r.y0 / 8.0).floor() * 10_000.0 + r.x0
}

/// The open page's button in the bar (TV), else the first entry of the navigation. False without one.
fn focus_nav(window: &slint::Window) -> bool {
    let all = candidates(WindowInner::from_pub(window), window_size(window));
    let mut nav: Vec<_> = all.iter().filter(|(i, r)| in_nav(i, r)).collect();
    nav.sort_by(|a, b| if tv() { a.1.x0.total_cmp(&b.1.x0) } else { order(&a.1).total_cmp(&order(&b.1)) });
    let at = if tv() { LAYOUT.with(|l| l.get().1).unwrap_or(0).min(nav.len().saturating_sub(1)) } else { 0 };
    nav.get(at).inspect(|c| focus(window, &c.0)).is_some()
}

/// Into the page (not the navigation). From the bar (`down`) that is the nearest control, or where you were if it is
/// still on screen; a page that just opened starts at its first card or button on the left, past the Filter button (and
/// past the "Now playing" strip, which Down from the bar does stop at).
pub fn focus_page(window: &slint::Window, down: bool) -> bool {
    let size = window_size(window);
    let all = candidates(WindowInner::from_pub(window), size);
    let mut page: Vec<_> = all.iter().filter(|(i, r)| !in_nav(i, r)).collect();
    if !down && page.iter().any(|(i, r)| !in_strip(i, r)) {
        page.retain(|(i, r)| !in_strip(i, r));
    }
    let Some(mut first) = page.iter().copied().min_by(|a, b| order(&a.1).total_cmp(&order(&b.1))) else { return false };
    if down {
        let list = scrollers(&first.0);
        // Two lists side by side (Settings): the left one keeps its place. Elsewhere the top is the top.
        let side: Vec<_> = page.iter().copied().filter(|c| !list.is_empty() && scrollers(&c.0).last() == list.last()).collect();
        if side.len() < page.len() && side.iter().all(|c| c.1.x1 < size.0 * 0.4) {
            first = latest(&side).unwrap_or(first);
        }
    } else if let Some(left) = page.iter().copied().filter(|c| c.1.x0 < size.0 * 0.4).min_by(|a, b| order(&a.1).total_cmp(&order(&b.1))) {
        first = left;
    }
    focus(window, &first.0);
    true
}

/// Focuses a starting point: the navigation when `nav`, else the first control of the
/// page (top-left), falling back to whatever exists.
pub fn focus_start(window: &slint::Window, nav: bool) -> bool {
    if nav { focus_nav(window) || focus_page(window, false) } else { focus_page(window, false) || focus_nav(window) }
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

/// Focuses the page's control nearest to `at` among those on screen, without scrolling anything. False if none is.
/// `scroll` is the page's position: a list beside it that did not scroll (Settings' categories, which open as the focus
/// reaches them) is left alone.
pub fn focus_in_view(window: &slint::Window, at: (f32, f32), scroll: f32) -> bool {
    let (w, h) = window_size(window);
    let at = (at.0.clamp(0.0, w), at.1.clamp(0.0, h));
    let off = |r: &R| (r.x0 - at.0).abs() + (r.y0 - at.1).abs();
    let all = candidates(WindowInner::from_pub(window), (w, h));
    let with_page = |i: &ItemRc| {
        let page = scrollers(i).pop();
        page.and_then(|p| p.downcast::<Flickable>()).is_some_and(|f| (Flickable::FIELD_OFFSETS.content_y().apply_pin(f.as_pin_ref()).get().0 - scroll).abs() < 1.0)
    };
    let seen = all.iter().filter(|(i, r)| !in_nav(i, r) && with_page(i) && r.x0 >= 0.0 && r.y0 >= 0.0 && r.x1 <= w && r.y1 <= h && i.is_visible());
    let Some((item, _)) = seen.min_by(|a, b| off(&a.1).total_cmp(&off(&b.1))) else { return false };
    remember(item);
    WindowInner::from_pub(window).set_focus_item(item, true, FocusReason::TabNavigation);
    true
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
