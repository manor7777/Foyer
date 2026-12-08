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

/// The package manager for the release file this system takes (see `update::asset`): apt on Debian and Ubuntu,
/// dnf on Fedora, zypper on openSUSE.
fn package_tool() -> &'static str {
    if Path::new("/etc/debian_version").exists() {
        "/usr/bin/apt-get"
    } else if Path::new("/usr/bin/dnf").exists() {
        "/usr/bin/dnf"
    } else {
        "/usr/bin/zypper"
    }
}

/// The package manager's arguments for installing one local file.
fn install_args(tool: &str) -> Vec<&'static str> {
    if tool.ends_with("apt-get") {
        // Wait for another install (automatic updates, say) instead of failing on the lock straight away.
        vec!["-o", "DPkg::Lock::Timeout=180", "install", "-y"]
    } else if tool.ends_with("zypper") {
        // Foyer's package carries no RPM signature: the download was already checked against the signed checksum.
        vec!["--non-interactive", "install", "--allow-unsigned-rpm"]
    } else {
        vec!["install", "-y"]
    }
}

/// Whether this copy came from the .deb or .rpm and the system can upgrade it (a package manager, and pkexec to
/// ask for the password). Worked out once: after an upgrade the running file no longer has its old path.
pub fn can_install_package() -> bool {
    static CAN: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *CAN.get_or_init(|| {
        cfg!(target_os = "linux") && std::env::current_exe().is_ok_and(|e| e == Path::new("/usr/bin/foyer")) && Path::new("/usr/bin/pkexec").exists() && Path::new(package_tool()).exists()
    })
}

/// The command someone can run by hand to install the downloaded package.
pub fn manual_install_hint(asset: &str) -> String {
    let tool = package_tool();
    let name = tool.rsplit('/').next().unwrap_or("apt-get");
    let name = if name == "apt-get" { "apt" } else { name };
    format!("sudo {name} install ./{asset}")
}

/// Installs a downloaded package; the desktop shows its password prompt. Blocks until it is done.
pub fn install_package(file: &Path) -> Result<(), String> {
    let tool = package_tool();
    let out = std::process::Command::new("/usr/bin/pkexec").arg(tool).args(install_args(tool)).arg(file).output().map_err(|e| format!("Couldn't start the installer ({e})."))?;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn install_arguments_per_tool() {
        assert!(install_args("/usr/bin/apt-get").contains(&"DPkg::Lock::Timeout=180"));
        assert!(install_args("/usr/bin/zypper").contains(&"--allow-unsigned-rpm"));
        assert_eq!(install_args("/usr/bin/dnf"), vec!["install", "-y"]);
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

/// Linux: sign-in tokens go to the desktop's keyring (GNOME Keyring, KWallet... through the Secret Service), and
/// config.json keeps only a reference to them. With no keyring they are stored as they are, as before.
#[cfg(target_os = "linux")]
pub fn seal_secret(plain: &str) -> Option<String> {
    keyring::seal(plain)
}
#[cfg(target_os = "linux")]
pub fn open_secret(sealed: &str) -> Option<String> {
    keyring::open(sealed)
}
#[cfg(not(target_os = "linux"))]
pub fn seal_secret(_plain: &str) -> Option<String> {
    None
}
#[cfg(not(target_os = "linux"))]
pub fn open_secret(_sealed: &str) -> Option<String> {
    None
}

#[cfg(target_os = "linux")]
mod keyring {
    use sha2::{Digest, Sha256};
    use std::collections::HashMap;
    use std::sync::Mutex;
    use std::time::Duration;
    use zbus::{ObjectPath, OwnedObjectPath, OwnedVariant as OwnedValue, Variant as Value};
    use zbus::{block_on, Connection};

    const SERVICE: &str = "org.freedesktop.secrets";
    const ROOT: &str = "/org/freedesktop/secrets";
    const IFACE: &str = "org.freedesktop.Secret.Service";
    /// What config.json holds instead of the token.
    const PREFIX: &str = "ss:";

    type Secret = (OwnedObjectPath, Vec<u8>, Vec<u8>, String);

    /// Tokens already in the keyring this run (key -> token): settings are saved often, and the keyring is asked once.
    static KNOWN: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);

    fn key_of(plain: &str) -> String {
        Sha256::digest(plain.as_bytes()).iter().take(12).map(|b| format!("{b:02x}")).collect()
    }

    fn known(key: &str) -> Option<String> {
        KNOWN.lock().unwrap().as_ref()?.get(key).cloned()
    }

    fn remember(key: &str, plain: &str) {
        KNOWN.lock().unwrap().get_or_insert_with(HashMap::new).insert(key.to_string(), plain.to_string());
    }

    /// Runs a keyring conversation on its own thread, so a missing or stuck service can't hang the caller for long.
    /// `wait` allows for the desktop asking for the keyring password.
    fn with_timeout<T: Send + 'static>(wait: Duration, f: impl FnOnce() -> Option<T> + Send + 'static) -> Option<T> {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::Builder::new().name("keyring".into()).spawn(move || {
            let _ = tx.send(f());
        }).ok()?;
        rx.recv_timeout(wait).ok().flatten()
    }

    async fn connect() -> Option<(Connection, OwnedObjectPath)> {
        let conn = Connection::session().await.ok()?;
        let reply = conn.call_method(Some(SERVICE), ROOT, Some(IFACE), "OpenSession", &("plain", Value::from(""))).await.ok()?;
        let (_, session): (OwnedValue, OwnedObjectPath) = reply.body().deserialize().ok()?;
        Some((conn, session))
    }

    /// Shows the desktop's prompt (to unlock the keyring) and waits for the answer. True if it was accepted.
    async fn prompt(conn: &Connection, path: &OwnedObjectPath) -> bool {
        use futures_util::StreamExt;
        if path.as_str() == "/" {
            return true;
        }
        let Ok(rule) = zbus::MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .interface("org.freedesktop.Secret.Prompt")
            .member("Completed")
            .path(path.as_str())
            .build()
        else {
            return false;
        };
        let Ok(mut stream) = zbus::MessageStream::for_match_rule(rule, conn, None).await else { return false };
        if conn.call_method(Some(SERVICE), path.as_str(), Some("org.freedesktop.Secret.Prompt"), "Prompt", &("",)).await.is_err() {
            return false;
        }
        match stream.next().await {
            Some(Ok(msg)) => msg.body().deserialize::<(bool, OwnedValue)>().is_ok_and(|(dismissed, _)| !dismissed),
            _ => false,
        }
    }

    async fn unlock(conn: &Connection, objects: Vec<OwnedObjectPath>) -> bool {
        if objects.is_empty() {
            return true;
        }
        let paths: Vec<ObjectPath> = objects.iter().map(|o| o.as_ref()).collect();
        let Ok(reply) = conn.call_method(Some(SERVICE), ROOT, Some(IFACE), "Unlock", &(paths,)).await else { return false };
        let Ok((_, p)): Result<(Vec<OwnedObjectPath>, OwnedObjectPath), _> = reply.body().deserialize() else { return false };
        prompt(conn, &p).await
    }

    pub fn seal(plain: &str) -> Option<String> {
        let key = key_of(plain);
        if known(&key).is_some() {
            return Some(format!("{PREFIX}{key}"));
        }
        let (k, value) = (key.clone(), plain.to_string());
        let stored = with_timeout(Duration::from_secs(60), move || {
            block_on(async move {
                let (conn, session) = connect().await?;
                let reply = conn.call_method(Some(SERVICE), ROOT, Some(IFACE), "ReadAlias", &("default",)).await.ok()?;
                let collection: OwnedObjectPath = reply.body().deserialize().ok()?;
                if collection.as_str() == "/" {
                    return None; // no default keyring to put it in
                }
                if !unlock(&conn, vec![collection.clone()]).await {
                    return None;
                }
                let attributes: HashMap<&str, &str> = HashMap::from([("application", "foyer"), ("foyer-key", k.as_str())]);
                let mut props: HashMap<&str, Value> = HashMap::new();
                props.insert("org.freedesktop.Secret.Item.Label", Value::from("Foyer sign-in"));
                props.insert("org.freedesktop.Secret.Item.Attributes", Value::from(attributes));
                let secret = (session.as_ref(), Vec::<u8>::new(), value.into_bytes(), "text/plain");
                let reply = conn.call_method(Some(SERVICE), collection.as_str(), Some("org.freedesktop.Secret.Collection"), "CreateItem", &(props, secret, true)).await.ok()?;
                let (item, p): (OwnedObjectPath, OwnedObjectPath) = reply.body().deserialize().ok()?;
                (item.as_str() != "/" || prompt(&conn, &p).await).then_some(())
            })
        });
        stored?;
        remember(&key, plain);
        Some(format!("{PREFIX}{key}"))
    }

    pub fn open(sealed: &str) -> Option<String> {
        let key = sealed.strip_prefix(PREFIX)?.to_string();
        if let Some(p) = known(&key) {
            return Some(p);
        }
        let k = key.clone();
        // Long enough for someone to type the keyring password at start-up.
        let plain = with_timeout(Duration::from_secs(120), move || {
            block_on(async move {
                let (conn, session) = connect().await?;
                let attributes: HashMap<&str, &str> = HashMap::from([("application", "foyer"), ("foyer-key", k.as_str())]);
                let reply = conn.call_method(Some(SERVICE), ROOT, Some(IFACE), "SearchItems", &(attributes,)).await.ok()?;
                let (unlocked, locked): (Vec<OwnedObjectPath>, Vec<OwnedObjectPath>) = reply.body().deserialize().ok()?;
                let mut items = unlocked;
                if !locked.is_empty() && unlock(&conn, locked.clone()).await {
                    items.extend(locked);
                }
                let first = items.first()?.clone();
                let paths: Vec<ObjectPath> = vec![first.as_ref()];
                let reply = conn.call_method(Some(SERVICE), ROOT, Some(IFACE), "GetSecrets", &(paths, session.as_ref())).await.ok()?;
                let secrets: HashMap<OwnedObjectPath, Secret> = reply.body().deserialize().ok()?;
                let (_, _, value, _) = secrets.into_values().next()?;
                String::from_utf8(value).ok()
            })
        })?;
        remember(&key, &plain);
        Some(plain)
    }

    #[cfg(test)]
    mod tests {
        #[test]
        fn keys_are_stable_and_short() {
            assert_eq!(super::key_of("abc"), super::key_of("abc"));
            assert_ne!(super::key_of("abc"), super::key_of("abd"));
            assert_eq!(super::key_of("abc").len(), 24);
            assert_eq!(super::open("not-ours"), None);
        }

        /// Against the real keyring of the desktop running the tests: FOYER_TEST_KEYRING=1 cargo test keyring
        #[test]
        fn round_trip_through_the_desktop_keyring() {
            if std::env::var_os("FOYER_TEST_KEYRING").is_none() {
                return;
            }
            let token = "foyer-keyring-test-token";
            let sealed = super::seal(token).expect("stored in the keyring");
            *super::KNOWN.lock().unwrap() = None; // read it back from the keyring, not from memory
            assert_eq!(super::open(&sealed).as_deref(), Some(token));
            assert!(super::forget(&super::key_of(token)), "test item removed again");
        }
    }

    /// Deletes a stored token (tests only).
    #[cfg(test)]
    fn forget(key: &str) -> bool {
        let k = key.to_string();
        with_timeout(Duration::from_secs(10), move || {
            block_on(async move {
                let (conn, _) = connect().await?;
                let attributes: HashMap<&str, &str> = HashMap::from([("application", "foyer"), ("foyer-key", k.as_str())]);
                let reply = conn.call_method(Some(SERVICE), ROOT, Some(IFACE), "SearchItems", &(attributes,)).await.ok()?;
                let (unlocked, _): (Vec<OwnedObjectPath>, Vec<OwnedObjectPath>) = reply.body().deserialize().ok()?;
                for item in unlocked {
                    conn.call_method(Some(SERVICE), item.as_str(), Some("org.freedesktop.Secret.Item"), "Delete", &()).await.ok()?;
                }
                Some(())
            })
        })
        .is_some()
    }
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
