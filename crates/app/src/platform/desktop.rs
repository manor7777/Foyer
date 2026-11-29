//! Linux and macOS: enough to build and run the shared code for development and tests.
use std::path::{Path, PathBuf};

pub fn form_factor() -> super::FormFactor {
    super::FormFactor::Desktop
}

pub const SUPPORTS_MATERIAL: bool = false;

pub fn data_base() -> PathBuf {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .unwrap_or_else(std::env::temp_dir)
}

pub fn os_version() -> String {
    String::new()
}

pub fn gpu_names() -> Vec<String> {
    Vec::new()
}

pub fn system_accent() -> Option<u32> {
    None
}

pub fn set_material(_window: &slint::Window, _idx: usize) {}

pub fn open_folder(_dir: &Path) {}

pub fn system_notify(title: &str, body: &str) {
    let _ = notify_rust::Notification::new().appname("Foyer").summary(title).body(body).show();
}

/// Linux (development only): a plain notification, no picture or buttons.
pub fn system_notify_rich(n: &super::RichNote) {
    system_notify(&n.title, &n.body);
}

/// Phones turn to landscape while a video plays; nothing to do here.
pub fn set_landscape(_on: bool) {}

/// Windows registers its toast identity here; nothing to do elsewhere.
pub fn register_app_identity() {}

/// No per-user sealing here, so secrets are stored as they are.
pub fn seal_secret(_plain: &str) -> Option<String> {
    None
}
pub fn open_secret(_sealed: &str) -> Option<String> {
    None
}

// Controllers, CEC, refresh-rate switching and start at sign-in are Windows (and partly Android) only.
pub fn watch_controllers(_on: impl Fn(foyer_core::remote::Action) + Send + 'static) {}
pub fn set_cec(_on: bool, _handler: impl Fn(foyer_core::remote::Action) + Send + 'static) -> Result<(), String> {
    Err("Not supported here.".into())
}
pub fn display_modes(_w: &slint::Window) -> Option<(f64, Vec<(i32, f64)>)> {
    None
}
pub fn set_display_mode(_w: &slint::Window, _id: Option<i32>) {}
pub fn start_at_login() -> bool {
    false
}
pub fn set_start_at_login(_on: bool) -> Result<(), String> {
    Err("Not supported here.".into())
}
pub fn schedule_background_checks(_minutes: u64) {}

pub fn export_logs(_dir: &Path) -> Result<String, String> {
    Err("Not supported here.".into())
}
