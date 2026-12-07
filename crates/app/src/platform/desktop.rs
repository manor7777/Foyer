//! Linux (shipped as .deb and .rpm). macOS only builds, for development and tests.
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

/// There is no desktop-wide accent to read, so the first choice in Settings is Foyer's own blue.
pub fn system_accent() -> Option<u32> {
    Some(foyer_core::Config::default().accent_rgb)
}

pub fn set_material(_window: &slint::Window, _idx: usize) {}

/// Hands a folder or link to whatever the desktop opens it with.
fn xdg_open(what: impl AsRef<std::ffi::OsStr>) -> Result<(), String> {
    let mut child = std::process::Command::new("xdg-open").arg(what).spawn().map_err(|e| format!("Couldn't open it ({e})."))?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

pub fn open_folder(dir: &Path) {
    let _ = xdg_open(dir);
}

/// The package manager for the release file this system takes (see `update::asset`).
fn package_tool() -> &'static str {
    if Path::new("/etc/debian_version").exists() { "/usr/bin/apt-get" } else { "/usr/bin/dnf" }
}

/// Whether this copy came from the .deb or .rpm and the system can upgrade it (a package manager, and pkexec to
/// ask for the password). Worked out once: after an upgrade the running file no longer has its old path.
pub fn can_install_package() -> bool {
    static CAN: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *CAN.get_or_init(|| {
        cfg!(target_os = "linux") && std::env::current_exe().is_ok_and(|e| e == Path::new("/usr/bin/foyer")) && Path::new("/usr/bin/pkexec").exists() && Path::new(package_tool()).exists()
    })
}

/// Installs a downloaded package; the desktop shows its password prompt. Blocks until it is done.
pub fn install_package(file: &Path) -> Result<(), String> {
    let out = std::process::Command::new("/usr/bin/pkexec").arg(package_tool()).args(["install", "-y"]).arg(file).output().map_err(|e| format!("Couldn't start the installer ({e})."))?;
    match out.status.code() {
        Some(0) => Ok(()),
        Some(126) => Err("The password prompt was closed. Nothing was installed.".into()),
        Some(127) => Err("The system didn't allow the install. Nothing was installed.".into()),
        _ => {
            let err = String::from_utf8_lossy(&out.stderr);
            Err(format!("The package manager failed: {}", err.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("no details")))
        }
    }
}

/// Opens the new package's download in the browser, for a copy that can't upgrade itself.
pub fn update_open(url: &str) -> Result<(), String> {
    xdg_open(url)
}

/// Names the window after foyer.desktop, so the desktop shows Foyer's icon and groups it. Needs the window
/// system to be up (the window created) but the window not yet shown.
#[cfg(target_os = "linux")]
pub fn set_app_id() {
    let _ = slint::set_xdg_app_id("foyer");
}

/// Stops the screen blanking while a video plays, through the desktop's screensaver service.
#[cfg(target_os = "linux")]
pub fn keep_screen_on(on: bool) {
    use zbus::{block_on, Connection};
    const NAME: &str = "org.freedesktop.ScreenSaver";
    const PATH: &str = "/org/freedesktop/ScreenSaver";
    // Held while a video plays: the desktop drops the request when the connection closes. The cookie is
    // None when there is no such service, so it isn't asked again on every playback tick.
    static HELD: std::sync::Mutex<Option<Option<(Connection, u32)>>> = std::sync::Mutex::new(None);
    let mut held = HELD.lock().unwrap();
    if !on {
        if let Some(Some((conn, cookie))) = held.take() {
            let _ = block_on(conn.call_method(Some(NAME), PATH, Some(NAME), "UnInhibit", &cookie));
        }
    } else if held.is_none() {
        *held = Some(block_on(async {
            let conn = Connection::session().await.ok()?;
            let reply = conn.call_method(Some(NAME), PATH, Some(NAME), "Inhibit", &("Foyer", "Playing a video")).await.ok()?;
            let cookie: u32 = reply.body().deserialize().ok()?;
            Some((conn, cookie))
        }));
    }
}

#[cfg(not(target_os = "linux"))]
pub fn keep_screen_on(_on: bool) {}

pub fn system_notify(title: &str, body: &str) {
    let _ = notify_rust::Notification::new().appname("Foyer").icon("foyer").summary(title).body(body).show();
}

/// A plain notification, no picture or buttons.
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

/// Copies the log files into ~/Downloads/Foyer logs. Returns where they went.
pub fn export_logs(dir: &Path) -> Result<String, String> {
    let home = std::env::var_os("HOME").ok_or("No home folder.")?;
    let target = PathBuf::from(home).join("Downloads").join("Foyer logs");
    std::fs::create_dir_all(&target).map_err(|e| e.to_string())?;
    for e in std::fs::read_dir(dir).map_err(|e| e.to_string())?.flatten() {
        std::fs::copy(e.path(), target.join(e.file_name())).map_err(|e| e.to_string())?;
    }
    Ok(format!("Saved to {}", target.display()))
}
