use std::path::{Path, PathBuf};

#[path = "windows_remote.rs"]
mod windows_remote;
pub use windows_remote::*;

pub fn form_factor() -> super::FormFactor {
    super::FormFactor::Desktop
}

pub const SUPPORTS_MATERIAL: bool = true;

pub fn data_base() -> PathBuf {
    std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir)
}

/// None: computers have a name of their own, which emby-api looks up.
pub fn device_name() -> Option<String> {
    None
}

pub fn os_version() -> String {
    use std::os::windows::process::CommandExt;
    std::process::Command::new("cmd")
        .args(["/C", "ver"])
        .creation_flags(0x0800_0000)
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}

/// Runs `bytes` through Windows' per-user data protection (DPAPI), which ties them to this account.
fn dpapi(bytes: &[u8], protect: bool) -> Option<Vec<u8>> {
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB};
    let input = CRYPT_INTEGER_BLOB { cbData: bytes.len() as u32, pbData: bytes.as_ptr() as *mut u8 };
    let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
    // SAFETY: `input` points at `bytes` and is only read; on success Windows allocates `out`, freed below.
    unsafe {
        let ok = if protect {
            CryptProtectData(&input, std::ptr::null(), std::ptr::null(), std::ptr::null(), std::ptr::null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out)
        } else {
            CryptUnprotectData(&input, std::ptr::null_mut(), std::ptr::null(), std::ptr::null(), std::ptr::null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out)
        };
        if ok == 0 {
            return None;
        }
        let data = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(out.pbData.cast());
        Some(data)
    }
}

/// A secret as hex text that only this Windows account can turn back.
pub fn seal_secret(plain: &str) -> Option<String> {
    Some(dpapi(plain.as_bytes(), true)?.iter().map(|b| format!("{b:02x}")).collect())
}

/// Android only: Windows keeps checking from the tray.
pub fn schedule_background_checks(_minutes: u64) {}

pub fn open_secret(sealed: &str) -> Option<String> {
    let bytes = (0..sealed.len()).step_by(2).map(|i| u8::from_str_radix(sealed.get(i..i + 2)?, 16).ok()).collect::<Option<Vec<_>>>()?;
    String::from_utf8(dpapi(&bytes, false)?).ok()
}

/// Opens a web page in the default browser.
pub fn open_link(url: &str) -> Result<(), String> {
    std::process::Command::new("explorer").arg(url).spawn().map(|_| ()).map_err(|e| format!("Couldn't open the browser ({e})."))
}

pub fn open_folder(dir: &Path) {
    let _ = std::process::Command::new("explorer").arg(dir).spawn();
}

/// Identity Windows shows on toasts. Without a registered one notify-rust borrows PowerShell's, so
/// every Foyer notification said "Windows PowerShell".
const APP_ID: &str = "Foyer.Foyer";

pub fn system_notify(title: &str, body: &str) {
    let _ = notify_rust::Notification::new().appname("Foyer").app_id(APP_ID).summary(title).body(body).show();
}

/// XML-escapes text for a toast.
fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&apos;")
}

fn toast_xml(n: &super::RichNote) -> String {
    let mut x = format!("<toast launch=\"{}\" activationType=\"foreground\"><visual><binding template=\"ToastGeneric\">", esc(&n.target));
    if let Some(img) = &n.image {
        let src = format!("file:///{}", img.to_string_lossy().replace('\\', "/").replace(' ', "%20"));
        x += &format!("<image placement=\"appLogoOverride\" hint-crop=\"none\" src=\"{}\"/>", esc(&src));
    }
    x += &format!("<text>{}</text><text>{}</text></binding></visual>", esc(&n.title), esc(&n.body));
    if !n.actions.is_empty() {
        x += "<actions>";
        for (label, args) in n.actions.iter().take(4) {
            x += &format!("<action content=\"{}\" arguments=\"{}\" activationType=\"foreground\"/>", esc(label), esc(args));
        }
        x += "</actions>";
    }
    x + "</toast>"
}

thread_local! {
    /// Shown toasts are kept alive so their click handlers keep working.
    static SHOWN: std::cell::RefCell<Vec<windows::UI::Notifications::ToastNotification>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// A modern toast: the picture beside the text, buttons that work, and a click on the toast itself
/// goes to `target`. Clicks reach `set_note_handler` while Foyer is running (it stays in the tray).
pub fn system_notify_rich(n: &super::RichNote) {
    use windows::{
        core::{Interface, HSTRING},
        Data::Xml::Dom::XmlDocument,
        Foundation::TypedEventHandler,
        UI::Notifications::{ToastActivatedEventArgs, ToastNotification, ToastNotificationManager},
    };
    let xml = toast_xml(n);
    let shown = (|| -> windows::core::Result<()> {
        let doc = XmlDocument::new()?;
        doc.LoadXml(&HSTRING::from(xml))?;
        let toast = ToastNotification::CreateToastNotification(&doc)?;
        let launch = n.target.clone();
        toast.Activated(&TypedEventHandler::new(move |_, args: windows::core::Ref<'_, windows::core::IInspectable>| {
            let pressed = args
                .as_ref()
                .and_then(|a| a.cast::<ToastActivatedEventArgs>().ok())
                .and_then(|e| e.Arguments().ok())
                .map(|h| h.to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| launch.clone());
            super::dispatch_note(pressed);
            Ok(())
        }))?;
        ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(APP_ID))?.Show(&toast)?;
        SHOWN.with(|s| {
            let mut s = s.borrow_mut();
            s.push(toast);
            if s.len() > 20 {
                s.remove(0);
            }
        });
        Ok(())
    })();
    if let Err(e) = shown {
        eprintln!("toast failed, using a plain one: {e}");
        system_notify(&n.title, &n.body);
    }
}

/// Registers Foyer's name and icon for toast notifications (HKCU, no admin needed). Safe to call on
/// every start; runs in the background because it starts two short-lived `reg` processes.
pub fn register_app_identity() {
    std::thread::spawn(|| {
        use std::os::windows::process::CommandExt;
        let dir = foyer_core::data_dir();
        let _ = std::fs::create_dir_all(&dir);
        let icon = dir.join("app-icon.png");
        if std::fs::metadata(&icon).map(|m| m.len() == 0).unwrap_or(true) {
            let _ = std::fs::write(&icon, include_bytes!("../../assets/app.png"));
        }
        let key = format!("HKCU\\Software\\Classes\\AppUserModelId\\{APP_ID}");
        let set = |name: &str, value: &str| {
            let _ = std::process::Command::new("reg")
                .args(["add", &key, "/v", name, "/t", "REG_SZ", "/d", value, "/f"])
                .creation_flags(0x0800_0000)
                .output();
        };
        set("DisplayName", "Foyer");
        set("IconUri", &icon.to_string_lossy());
    });
}

/// Window material: 0 solid, 1 Mica, 2 Acrylic (Windows 11; needs the transparent window).
pub fn set_material(window: &slint::Window, idx: usize) {
    use slint::winit_030::{winit::platform::windows::{BackdropType, WindowExtWindows}, WinitWindowAccessor};
    let kind = match idx {
        1 => BackdropType::MainWindow,
        2 => BackdropType::TransientWindow,
        _ => BackdropType::None,
    };
    window.with_winit_window(|w| w.set_system_backdrop(kind));
}

/// The accent colour set in Windows (Settings > Personalization > Colours), as 0xRRGGBB.
pub fn system_accent() -> Option<u32> {
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
    let sub: Vec<u16> = "Software\\Microsoft\\Windows\\DWM\0".encode_utf16().collect();
    let val: Vec<u16> = "AccentColor\0".encode_utf16().collect();
    let mut data: u32 = 0;
    let mut size: u32 = 4;
    // SAFETY: valid NUL-terminated wide strings and a correctly sized DWORD out buffer.
    let rc = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, sub.as_ptr(), val.as_ptr(), RRF_RT_REG_DWORD, std::ptr::null_mut(), &mut data as *mut u32 as *mut _, &mut size)
    };
    if rc != 0 {
        return None;
    }
    // stored as 0xAABBGGRR
    Some(((data & 0xFF) << 16) | (data & 0xFF00) | ((data >> 16) & 0xFF))
}


/// Names of the installed display adapters (Windows registry), e.g. "Intel(R) UHD Graphics".
pub fn gpu_names() -> Vec<String> {
    use windows_sys::Win32::System::Registry::{RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, HKEY_LOCAL_MACHINE, KEY_READ, RRF_RT_REG_SZ};
    let base: Vec<u16> = r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11cd-be10-08002be10318}".encode_utf16().chain(Some(0)).collect();
    let mut out = Vec::new();
    // SAFETY: valid NUL-terminated wide strings, correctly sized buffers, handle closed after use.
    unsafe {
        let mut key = std::ptr::null_mut();
        if RegOpenKeyExW(HKEY_LOCAL_MACHINE, base.as_ptr(), 0, KEY_READ, &mut key) != 0 {
            return out;
        }
        let mut i = 0;
        loop {
            let mut name = [0u16; 64];
            let mut len = name.len() as u32;
            if RegEnumKeyExW(key, i, name.as_mut_ptr(), &mut len, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut()) != 0 {
                break;
            }
            i += 1;
            let sub: Vec<u16> = String::from_utf16_lossy(&name[..len as usize]).encode_utf16().chain(Some(0)).collect();
            let val: Vec<u16> = "DriverDesc".encode_utf16().chain(Some(0)).collect();
            let mut buf = [0u16; 256];
            let mut size = (buf.len() * 2) as u32;
            if RegGetValueW(key, sub.as_ptr(), val.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr() as *mut _, &mut size) == 0 {
                let n = (size as usize / 2).saturating_sub(1).min(buf.len());
                let d = String::from_utf16_lossy(&buf[..n]);
                if !d.is_empty() && !d.to_lowercase().contains("basic") && !d.to_lowercase().contains("remote") {
                    out.push(d);
                }
            }
        }
        RegCloseKey(key);
    }
    out
}


/// Phones turn to landscape while a video plays; nothing to do here.
pub fn set_landscape(_on: bool) {}

/// Asks for a folder, then copies the log files there. Returns where they went.
pub fn export_logs(dir: &Path) -> Result<String, String> {
    use std::os::windows::process::CommandExt;
    let out = std::process::Command::new("powershell")
        .args(["-NoProfile", "-STA", "-Command", "Add-Type -AssemblyName System.Windows.Forms; $d = New-Object System.Windows.Forms.FolderBrowserDialog; $d.Description = 'Save Foyer logs to'; if ($d.ShowDialog() -eq 'OK') { $d.SelectedPath }"])
        .creation_flags(0x0800_0000)
        .output()
        .map_err(|e| e.to_string())?;
    let target = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if target.is_empty() {
        return Err("No folder chosen.".into());
    }
    for e in std::fs::read_dir(dir).map_err(|e| e.to_string())?.flatten() {
        std::fs::copy(e.path(), std::path::Path::new(&target).join(e.file_name())).map_err(|e| e.to_string())?;
    }
    Ok(format!("Saved to {target}"))
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_sealed_secret_opens_again() {
        let sealed = super::seal_secret("token-123").expect("DPAPI is available");
        assert!(!sealed.contains("token-123"));
        assert_eq!(super::open_secret(&sealed).as_deref(), Some("token-123"));
        assert_eq!(super::open_secret("not hex"), None);
    }
}
