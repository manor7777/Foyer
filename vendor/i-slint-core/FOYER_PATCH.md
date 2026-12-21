# Foyer's patch to i-slint-core 1.18.1

This is `i-slint-core` 1.18.1 from crates.io with two small changes, used through `[patch.crates-io]` in the
workspace `Cargo.toml`. Slint is used under its Royalty-free 2.0 licence (see `LICENSES/`), which allows
modifying and distributing it as part of an application.

## What changed

`items/flickable.rs`, `Flickable::should_capture_mouse_direction`: a Flickable now takes over a drag only
along the axis the pointer has mostly moved in (horizontal on ties, vertical when clearly vertical).

Upstream checks each axis independently, so a vertically scrolling page stole any drag that moved more
than 8 px vertically, even a clearly sideways swipe started on a horizontally scrolling row. On a phone
that made rows hard to swipe and the page drift down; with a mouse it made dragging a row unreliable.

`item_tree.rs`, `ItemRc::is_visible_or_clipped_by_flickable`: made `pub` (was `pub(crate)`). The TV
remote's directional focus (`crates/app/src/tvnav.rs`) uses it to find controls that are scrolled out
of view in a row or page, so the arrow keys can reach them (focusing one scrolls it into view).

## Updating Slint

When bumping the `slint` version, take the new `i-slint-core` from crates.io, re-apply the change (look
for `FOYER PATCH`), and check whether upstream has fixed this (then delete `vendor/` and the patch entry).

## Touch scrolling changes (0.36.0-beta.6)

All in `items/flickable.rs`, marked `FOYER PATCH`: (1) the press is stored as the first velocity sample, so a flick with
only one move event still glides; (2) a vertical drag is captured when it is more vertical than horizontal (was 1.25x);
(3) a fast diagonal first move no longer gives up the gesture (only clearly unsupported directions do);
(4) a fling is still started when the last touch sample is up to 150 ms old (was 100).

## Fling velocity (0.36.0-beta.8)

`items/flickable/data_ringbuffer.rs`, `mean_velocity`: the velocity is computed over at least 24 ms and capped at
6000 px/s per axis, and samples with identical timestamps no longer give zero. Android delivers batched touch events
back to back, so two samples could be ~1 ms apart: the same swipe then flung absurdly far, or not at all.

## Pull to refresh (beta.12)

`items/flickable.rs` gains an opt-in overscroll for the page ScrollViews: `set_pull_enabled(bool)` (the app turns it on for Home, Library, Alerts and Requests) and `set_pull_hook(fn(f32))`. While enabled and the content is at the top, a downward vertical drag moves `content_y` positive with a rubber-band curve (`pull_rubber`, max 160 px) instead of clamping; on release the hook receives the offset and the content springs back over 380 ms. Statics are used because the Slint compiler (builtins) is not vendored, so Flickable cannot get new properties. Re-apply when updating Slint.

The pull only applies to a flickable that scrolls vertically (`content_height > height`), so sideways rows, the letter bar and menu lists are untouched; the app also switches it off while the More menu or player is open.

A press while the page is springing back from a pull carries on the spring-back (the press used to remove the animation and freeze the page past the top), and changing the enabled state clears the stuck `active` flag.

## UI scale (0.36.4)

`api.rs`: `init_ui_scale`, `set_ui_scale` and `ui_scale`, for Settings > Appearance > Interface size. `ScaleFactorChanged` multiplies the
system's scale factor by the app's own scale, so every backend, and every later change of monitor or density, gets it.
`Window::scale_factor()` includes it. The Android backend compares against it (see its `FOYER_PATCH.md`). The scale is per thread, which
is the UI thread (and keeps tests apart).
