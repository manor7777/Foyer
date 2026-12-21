# Foyer's patch to i-slint-backend-android-activity 1.18.1

This is `i-slint-backend-android-activity` 1.18.1 from crates.io with a few small changes in
`androidwindowadapter.rs` and `javahelper.rs`, used through `[patch.crates-io]` in the workspace `Cargo.toml`. Slint is used
under its Royalty-free 2.0 licence (see `LICENSES/`), which allows modifying and distributing it as part
of an application.

## What changed

1. Motion events from a **joystick** (a game controller's sticks and D-pad hat) are returned to Android as
   unhandled. Upstream treats them as finger touches. Left alone, Android turns them into D-pad key
   presses, which Foyer already navigates with.
2. **Mouse wheel / trackpad scrolling** scrolls. Upstream has `todo!()` there, which crashes the app on a
   Chromebook or any device with a wheel mouse.
3. The **scale factor** checks allow for the app's UI scale (`i_slint_core::api::ui_scale`, see `vendor/i-slint-core/FOYER_PATCH.md`), which
   is part of the window's scale factor but not of the display density.
4. **Keyboard suggestions** (`javahelper.rs`): `TYPE_TEXT_FLAG_AUTO_COMPLETE` is no longer set. It tells the keyboard that the app shows
   its own completions, so SwiftKey and others hid their suggestion bar. A field with `auto-complete: false` gets
   `TYPE_TEXT_FLAG_NO_SUGGESTIONS` instead.
5. **Words being composed** (`javahelper.rs`, `callback_update_text`) are put in the field as ordinary text, not as preedit text, so
   `text` and `edited` include them.

## Updating Slint

When bumping the `slint` version, take the new crate from crates.io, re-apply the changes (look for
`FOYER PATCH`), and check whether upstream has fixed them (then delete this folder and the patch entry).
