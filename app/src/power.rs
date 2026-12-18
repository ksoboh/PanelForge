//! Windows events that switch the USB screen off/on (SPEC "Screen on/off"): session
//! lock/unlock, monitors sleep/wake, PC sleep/resume, and shutdown/logoff. A hidden
//! top-level window on the tray thread receives them (message-only windows don't get
//! power/session broadcasts) and forwards them to the display thread.

use crate::display::{Cmd, Reason};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Which automatic off rules are on (config + tray).
pub static AUTO_LOCK: AtomicBool = AtomicBool::new(true);
pub static AUTO_MONITORS: AtomicBool = AtomicBool::new(true);
pub static AUTO_SLEEP: AtomicBool = AtomicBool::new(true);
/// Bumped by the display thread after it applied a power change (or quit).
pub static APPLIED: AtomicU32 = AtomicU32::new(0);

static TX: OnceLock<Mutex<Sender<Cmd>>> = OnceLock::new();

fn send(c: Cmd) {
    if let Some(tx) = TX.get() {
        let _ = tx.lock().unwrap().send(c);
    }
}

/// Send and wait (bounded) until the display thread has done it: Windows suspends or ends
/// the session right after these messages return.
fn send_and_wait(c: Cmd, max: Duration) {
    let before = APPLIED.load(Ordering::SeqCst);
    send(c);
    let t = Instant::now();
    while APPLIED.load(Ordering::SeqCst) == before && t.elapsed() < max {
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Create the hidden window and register for the notifications. Call on the tray thread.
pub fn start(tx: Sender<Cmd>) {
    let _ = TX.set(Mutex::new(tx));
    #[cfg(windows)]
    // SAFETY: standard window class + window creation with static NUL-terminated names.
    unsafe {
        use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
        use windows_sys::Win32::System::Power::RegisterPowerSettingNotification;
        use windows_sys::Win32::System::RemoteDesktop::{WTSRegisterSessionNotification, NOTIFY_FOR_THIS_SESSION};
        use windows_sys::Win32::System::SystemServices::GUID_CONSOLE_DISPLAY_STATE;
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        let class: Vec<u16> = "PanelForgePower\0".encode_utf16().collect();
        let inst = GetModuleHandleW(std::ptr::null());
        let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: inst, lpszClassName: class.as_ptr(), ..std::mem::zeroed() };
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(0, class.as_ptr(), class.as_ptr(), 0, 0, 0, 0, 0, std::ptr::null_mut(), std::ptr::null_mut(), inst, std::ptr::null());
        if hwnd.is_null() {
            eprintln!("power: cannot create the event window; automatic screen off is disabled");
            return;
        }
        WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION);
        RegisterPowerSettingNotification(hwnd, &GUID_CONSOLE_DISPLAY_STATE, DEVICE_NOTIFY_WINDOW_HANDLE);
    }
}

#[cfg(windows)]
unsafe extern "system" fn wndproc(hwnd: windows_sys::Win32::Foundation::HWND, msg: u32, wp: usize, lp: isize) -> isize {
    use windows_sys::Win32::System::Power::POWERBROADCAST_SETTING;
    use windows_sys::Win32::System::SystemServices::GUID_CONSOLE_DISPLAY_STATE;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    let auto = |a: &AtomicBool| a.load(Ordering::SeqCst);
    match msg {
        WM_WTSSESSION_CHANGE => {
            match wp as u32 {
                WTS_SESSION_LOCK if auto(&AUTO_LOCK) => send(Cmd::Off(Reason::Locked, true)),
                WTS_SESSION_UNLOCK => send(Cmd::Off(Reason::Locked, false)),
                _ => {}
            }
            0
        }
        WM_POWERBROADCAST => {
            match wp as u32 {
                PBT_POWERSETTINGCHANGE if lp != 0 => {
                    // SAFETY: for PBT_POWERSETTINGCHANGE, lParam points to a POWERBROADCAST_SETTING.
                    let s = unsafe { &*(lp as *const POWERBROADCAST_SETTING) };
                    let (a, b) = (&s.PowerSetting, &GUID_CONSOLE_DISPLAY_STATE);
                    let same = (a.data1, a.data2, a.data3, a.data4) == (b.data1, b.data2, b.data3, b.data4);
                    if same && s.DataLength >= 1 {
                        // 0 = monitors off, 1 = on, 2 = dimmed (counts as on)
                        match s.Data[0] {
                            0 if auto(&AUTO_MONITORS) => send(Cmd::Off(Reason::Monitors, true)),
                            1 | 2 => send(Cmd::Off(Reason::Monitors, false)),
                            _ => {}
                        }
                    }
                }
                // "Lights off with screen" (rgb.rs) is fire and forget: OpenRGB needs ~2.6 s, more than this 1.5 s
                PBT_APMSUSPEND if auto(&AUTO_SLEEP) => send_and_wait(Cmd::Off(Reason::Sleep, true), Duration::from_millis(1500)),
                PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMESUSPEND => send(Cmd::Off(Reason::Sleep, false)),
                _ => {}
            }
            1
        }
        WM_QUERYENDSESSION => 1,
        WM_ENDSESSION => {
            if wp != 0 {
                // shutdown / logoff: screen off, not frozen on the last frame
                send_and_wait(Cmd::Quit, Duration::from_secs(3));
            }
            0
        }
        // SAFETY: default handling for everything else.
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}
