//! Windows hardware beyond mouse and keyboard: game controllers (XInput), a Pulse-Eight USB-CEC
//! adapter, the screen's refresh rate and "start when I sign in".

use foyer_core::remote::{cec_action, Action, PadState};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{ERROR_SUCCESS, POINT};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::Registry::{RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ};
use windows_sys::Win32::UI::Input::XboxController::{XInputGetState, XINPUT_STATE};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn foyer_is_in_front() -> bool {
    let mut pid = 0;
    // SAFETY: plain calls; `pid` is an out parameter, and a null window just leaves it 0.
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut pid) };
    pid == std::process::id()
}

/// Reads every connected controller and reports presses while Foyer is the window in front.
pub fn watch_controllers(on: impl Fn(Action) + Send + 'static) {
    std::thread::spawn(move || {
        let start = Instant::now();
        let mut pads = [PadState::default(); 4];
        let mut connected = [false; 4];
        let mut rescan = Instant::now();
        loop {
            std::thread::sleep(Duration::from_millis(if connected.contains(&true) { 25 } else { 500 }));
            // Asking about empty slots is slow in XInput, so they are only looked at every two seconds.
            let scan = rescan.elapsed() >= Duration::from_secs(2);
            if scan {
                rescan = Instant::now();
            }
            let front = foyer_is_in_front();
            for i in 0..4 {
                if !connected[i] && !scan {
                    continue;
                }
                // SAFETY: XINPUT_STATE is plain data that the call fills in.
                let mut s: XINPUT_STATE = unsafe { std::mem::zeroed() };
                connected[i] = unsafe { XInputGetState(i as u32, &mut s) } == ERROR_SUCCESS;
                if !connected[i] {
                    pads[i] = PadState::default();
                    continue;
                }
                let g = s.Gamepad;
                // Kept up to date in the background too, so coming back doesn't replay a held button.
                for a in pads[i].update(g.wButtons, (g.sThumbLX, g.sThumbLY), start.elapsed().as_millis() as u64) {
                    if front {
                        on(a);
                    }
                }
            }
        }
    });
}

// ---------------------------------------------------------------- HDMI-CEC

static CEC: Mutex<Option<std::process::Child>> = Mutex::new(None);

/// `cec-client`, which Pulse-Eight's USB-CEC Adapter software (libCEC) installs.
fn cec_client() -> Option<PathBuf> {
    ["ProgramFiles(x86)", "ProgramFiles", "ProgramW6432"]
        .iter()
        .filter_map(std::env::var_os)
        .flat_map(|root| {
            let base = PathBuf::from(root).join("Pulse-Eight").join("USB-CEC Adapter");
            ["x64\\cec-client.exe", "cec-client.exe", "x86\\cec-client.exe"].map(|p| base.join(p))
        })
        .find(|p| p.is_file())
}

/// Starts or stops listening to a TV remote through the adapter.
pub fn set_cec(on: bool, handler: impl Fn(Action) + Send + 'static) -> Result<(), String> {
    use std::io::BufRead;
    use std::os::windows::process::CommandExt;
    use std::process::Stdio;
    let mut held = CEC.lock().unwrap();
    if let Some(mut child) = held.take() {
        let _ = child.kill();
        let _ = child.wait();
    }
    if !on {
        return Ok(());
    }
    let exe = cec_client().ok_or("Pulse-Eight's USB-CEC Adapter software isn't installed.")?;
    let mut child = std::process::Command::new(exe)
        // act as a playback device named Foyer; print bus traffic (level 8)
        .args(["-t", "p", "-o", "Foyer", "-d", "8"])
        // an open, silent input keeps cec-client running
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(0x0800_0000)
        .spawn()
        .map_err(|e| format!("Couldn't start cec-client ({e})."))?;
    let out = child.stdout.take().ok_or("cec-client gave no output.")?;
    std::thread::spawn(move || {
        for line in std::io::BufReader::new(out).lines().map_while(Result::ok) {
            if let Some(a) = cec_action(&line) {
                handler(a);
            }
        }
    });
    *held = Some(child);
    Ok(())
}

// ---------------------------------------------------------------- refresh rate

/// The screen whose refresh rate Foyer changed, to put back.
static CHANGED: Mutex<Option<[u16; 32]>> = Mutex::new(None);

/// The name and current mode of the screen the window is on.
fn screen_of(w: &slint::Window) -> Option<([u16; 32], DEVMODEW)> {
    let (p, s) = (w.position(), w.size());
    let centre = POINT { x: p.x + s.width as i32 / 2, y: p.y + s.height as i32 / 2 };
    // SAFETY: both structures are plain data, given their sizes as the API asks.
    unsafe {
        let mut info: MONITORINFOEXW = std::mem::zeroed();
        info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if GetMonitorInfoW(MonitorFromPoint(centre, MONITOR_DEFAULTTONEAREST), &mut info.monitorInfo) == 0 {
            return None;
        }
        let mut mode: DEVMODEW = std::mem::zeroed();
        mode.dmSize = std::mem::size_of::<DEVMODEW>() as u16;
        (EnumDisplaySettingsW(info.szDevice.as_ptr(), ENUM_CURRENT_SETTINGS, &mut mode) != 0).then_some((info.szDevice, mode))
    }
}

/// (current rate, [(id, rate)]) at the current resolution. The id is the rate Windows lists.
pub fn display_modes(w: &slint::Window) -> Option<(f64, Vec<(i32, f64)>)> {
    let (name, now) = screen_of(w)?;
    let mut out: Vec<(i32, f64)> = Vec::new();
    for i in 0.. {
        // SAFETY: as in `screen_of`.
        let mut m: DEVMODEW = unsafe { std::mem::zeroed() };
        m.dmSize = std::mem::size_of::<DEVMODEW>() as u16;
        if unsafe { EnumDisplaySettingsW(name.as_ptr(), i, &mut m) } == 0 {
            break;
        }
        let same = m.dmPelsWidth == now.dmPelsWidth && m.dmPelsHeight == now.dmPelsHeight && m.dmBitsPerPel == now.dmBitsPerPel;
        let hz = m.dmDisplayFrequency as i32;
        if same && !out.iter().any(|o| o.0 == hz) {
            out.push((hz, hz as f64));
        }
    }
    Some((now.dmDisplayFrequency as f64, out))
}

/// Switches the screen to mode `id`, or (None) back to the user's own setting. The change is
/// temporary: Windows undoes it by itself if Foyer exits.
pub fn set_display_mode(w: &slint::Window, id: Option<i32>) {
    let mut changed = CHANGED.lock().unwrap();
    match id {
        Some(hz) => {
            let Some((name, mut mode)) = screen_of(w) else { return };
            mode.dmDisplayFrequency = hz as u32;
            mode.dmFields = DM_PELSWIDTH | DM_PELSHEIGHT | DM_BITSPERPEL | DM_DISPLAYFREQUENCY;
            // SAFETY: a device name and mode obtained from Windows above.
            if unsafe { ChangeDisplaySettingsExW(name.as_ptr(), &mode, std::ptr::null_mut(), CDS_FULLSCREEN, std::ptr::null()) } == DISP_CHANGE_SUCCESSFUL {
                *changed = Some(name);
            }
        }
        None => {
            if let Some(name) = changed.take() {
                // SAFETY: a null mode restores the registry settings for that device.
                unsafe { ChangeDisplaySettingsExW(name.as_ptr(), std::ptr::null(), std::ptr::null_mut(), 0, std::ptr::null()) };
            }
        }
    }
}

// ---------------------------------------------------------------- start at sign-in

const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN_VALUE: &str = "Foyer";

pub fn start_at_login() -> bool {
    let (key, value) = (wide(RUN_KEY), wide(RUN_VALUE));
    // SAFETY: only asks whether the value exists.
    unsafe { RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), value.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut()) == ERROR_SUCCESS }
}

/// Adds or removes Foyer from the programs Windows starts at sign-in; it starts in the tray.
pub fn set_start_at_login(on: bool) -> Result<(), String> {
    let (key, value) = (wide(RUN_KEY), wide(RUN_VALUE));
    let code = if on {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let command = wide(&format!("\"{}\" --startup", exe.display()));
        // SAFETY: `command` is a NUL-terminated string and its length is given in bytes.
        unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), value.as_ptr(), REG_SZ, command.as_ptr().cast(), (command.len() * 2) as u32) }
    } else if start_at_login() {
        // SAFETY: deletes only Foyer's own value.
        unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), value.as_ptr()) }
    } else {
        ERROR_SUCCESS
    };
    (code == ERROR_SUCCESS).then_some(()).ok_or_else(|| format!("Windows refused the change (error {code})."))
}
