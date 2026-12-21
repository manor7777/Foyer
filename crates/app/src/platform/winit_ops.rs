//! Window operations that go through winit, shared by the Windows and desktop backends.
//! Android has no cursor, window frame or movable window, so it supplies no-ops instead.
use slint::winit_030::{winit, EventResult, WinitWindowAccessor};

/// Haptic feedback (0 tick, 1 confirm, 2 heavy): only phones have it; see android.rs.
pub fn haptic(_kind: i32) {}

/// Only phones have camera notches; see android.rs.
pub fn draw_into_cutout() {}

pub fn set_cursor_visible(w: &slint::Window, visible: bool) {
    w.with_winit_window(|win| win.set_cursor_visible(visible));
    // A pinned (always-on-top) fullscreen window can miss the cursor-enter notification winit relies on to
    // apply the change, which left the cursor invisible. Put a real cursor back directly as well.
    #[cfg(windows)]
    if visible {
        use windows_sys::Win32::UI::WindowsAndMessaging::{LoadCursorW, SetCursor, IDC_ARROW};
        unsafe { SetCursor(LoadCursorW(std::ptr::null_mut(), IDC_ARROW)) };
    }
}

pub fn drag_window(w: &slint::Window) {
    w.with_winit_window(|win| {
        let _ = win.drag_window();
    });
}

pub fn set_decorations(w: &slint::Window, on: bool) {
    w.with_winit_window(|win| win.set_decorations(on));
}

/// Position and size of the monitor the window is on, in physical pixels.
pub fn monitor_area(w: &slint::Window) -> Option<(i32, i32, u32, u32)> {
    w.with_winit_window(|win| win.current_monitor().map(|m| (m.position().x, m.position().y, m.size().width, m.size().height))).flatten()
}

/// Un-minimises and focuses the window.
pub fn bring_to_front(w: &slint::Window) {
    w.with_winit_window(|win| {
        win.set_minimized(false);
        win.focus_window();
    });
}

/// `on_back` runs for the mouse's Back thumb button and the keyboard's Browser Back key;
/// `on_cursor_left` when the pointer leaves the window.
pub fn watch_window_events(w: &slint::Window, on_back: impl Fn() + 'static, on_cursor_left: impl Fn() + 'static) {
    use winit::event::{ElementState, MouseButton, WindowEvent};
    use winit::keyboard::{Key, NamedKey};
    w.on_winit_window_event(move |_, ev| {
        let back = match ev {
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Back, .. } => true,
            WindowEvent::KeyboardInput { event, .. } => event.state == ElementState::Pressed && event.logical_key == Key::Named(NamedKey::BrowserBack),
            _ => false,
        };
        if back {
            on_back();
            return EventResult::PreventDefault;
        }
        if matches!(ev, WindowEvent::CursorLeft { .. }) {
            on_cursor_left();
        }
        EventResult::Propagate
    });
}

/// Starts a resize drag from an edge or corner of a frameless window (picture-in-picture).
/// `dir`: 0 north, 1 south, 2 east, 3 west, 4 north-east, 5 north-west, 6 south-east, 7 south-west.
pub fn drag_resize(w: &slint::Window, dir: i32) {
    use winit::window::ResizeDirection as R;
    let d = match dir {
        0 => R::North,
        1 => R::South,
        2 => R::East,
        3 => R::West,
        4 => R::NorthEast,
        5 => R::NorthWest,
        6 => R::SouthEast,
        7 => R::SouthWest,
        _ => return,
    };
    w.with_winit_window(|win| {
        let _ = win.drag_resize_window(d);
    });
}

/// `name` in `dir`, or `name (2)` and so on if that is taken: a download never replaces a file.
fn free_path(dir: &std::path::Path, name: &str) -> std::path::PathBuf {
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s, format!(".{e}")),
        _ => (name, String::new()),
    };
    let mut path = dir.join(name);
    let mut n = 2;
    while path.exists() {
        path = dir.join(format!("{stem} ({n}){ext}"));
        n += 1;
    }
    path
}

/// Moves a finished download into the user's Downloads\Foyer folder. Returns where it went.
pub fn save_to_downloads(src: &std::path::Path, name: &str, custom_dir: &str) -> Result<String, String> {
    let dir = if custom_dir.trim().is_empty() {
        let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).ok_or("no home folder")?;
        std::path::PathBuf::from(home).join("Downloads").join("Foyer")
    } else {
        std::path::PathBuf::from(custom_dir.trim())
    };
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let dest = free_path(&dir, name);
    if std::fs::rename(src, &dest).is_err() {
        std::fs::copy(src, &dest).map_err(|e| e.to_string())?;
        let _ = std::fs::remove_file(src);
    }
    Ok(dest.to_string_lossy().into_owned())
}

// Resizing the frameless picture-in-picture window by hand: asking Windows to resize it and then correcting the
// shape afterwards made it judder, so on Windows Foyer follows the mouse itself and moves + resizes in one call.

/// True where `cursor_pos`, `left_button_down` and `set_window_rect` work.
pub const CUSTOM_RESIZE: bool = cfg!(windows);

/// Mouse position on screen in physical pixels.
#[cfg(windows)]
pub fn cursor_pos() -> Option<(i32, i32)> {
    use windows_sys::Win32::{Foundation::POINT, UI::WindowsAndMessaging::GetCursorPos};
    let mut p = POINT { x: 0, y: 0 };
    // SAFETY: plain out-parameter call.
    (unsafe { GetCursorPos(&mut p) } != 0).then_some((p.x, p.y))
}

#[cfg(windows)]
pub fn left_button_down() -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
    // SAFETY: plain call.
    unsafe { GetAsyncKeyState(VK_LBUTTON as i32) as u16 & 0x8000 != 0 }
}

/// Moves and resizes the window (outer rectangle, physical pixels) in one step.
#[cfg(windows)]
pub fn set_window_rect(w: &slint::Window, x: i32, y: i32, width: i32, height: i32) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{SetWindowPos, SWP_NOACTIVATE, SWP_NOZORDER};
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    w.with_winit_window(|win| {
        if let Ok(RawWindowHandle::Win32(h)) = win.window_handle().map(|h| h.as_raw()) {
            // SAFETY: the handle belongs to this live window.
            unsafe { SetWindowPos(h.hwnd.get() as _, std::ptr::null_mut(), x, y, width, height, SWP_NOZORDER | SWP_NOACTIVATE) };
        }
    });
}

#[cfg(not(windows))]
pub fn cursor_pos() -> Option<(i32, i32)> {
    None
}
#[cfg(not(windows))]
pub fn left_button_down() -> bool {
    false
}
#[cfg(not(windows))]
pub fn set_window_rect(_w: &slint::Window, _x: i32, _y: i32, _width: i32, _height: i32) {}

/// Windows has its own display scaling, which the window already follows.
pub fn font_scale() -> f32 {
    1.0
}

/// Desktop windows can be made wider, so the interface size needs no limit.
pub fn short_side() -> Option<f32> {
    None
}

/// The system's "reduce motion" / "no animations" setting. Gnome and most Linux desktops keep it in
/// gsettings; Windows has "Show animations in Windows" (stored as MinAnimate).
pub fn reduce_motion() -> bool {
    use std::process::Command;
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let out = Command::new("reg")
            .args(["query", r"HKCU\Control Panel\Desktop\WindowMetrics", "/v", "MinAnimate"])
            .creation_flags(0x0800_0000)
            .output();
        return out.map(|o| String::from_utf8_lossy(&o.stdout).contains("REG_SZ    0")).unwrap_or(false);
    }
    #[cfg(not(windows))]
    {
        Command::new("gsettings")
            .args(["get", "org.gnome.desktop.interface", "enable-animations"])
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim() == "false")
            .unwrap_or(false)
    }
}

/// Android only: lets Wi-Fi multicast through while searching for Cast devices.
pub fn multicast_lock(_on: bool) {}

/// Android only (Back with nowhere to go hides the app); desktops have no Back key.
pub fn move_to_back() {}

#[cfg(test)]
mod tests {
    #[test]
    fn a_taken_name_gets_a_number() {
        let dir = std::env::temp_dir().join(format!("foyer-free-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(super::free_path(&dir, "Dune.mkv"), dir.join("Dune.mkv"));
        std::fs::write(dir.join("Dune.mkv"), b"a").unwrap();
        std::fs::write(dir.join("Dune (2).mkv"), b"b").unwrap();
        assert_eq!(super::free_path(&dir, "Dune.mkv"), dir.join("Dune (3).mkv"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
