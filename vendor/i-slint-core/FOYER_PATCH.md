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
