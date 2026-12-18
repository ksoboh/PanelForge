//! Windows plumbing: admin check, logon task (autostart with admin, SPEC "One app"), console.

use anyhow::{bail, Context, Result};

const TASK: &str = "PanelForge";

pub fn is_admin() -> bool {
    #[cfg(windows)]
    // SAFETY: no arguments, reads the current process token.
    return unsafe { windows_sys::Win32::UI::Shell::IsUserAnAdmin() != 0 };
    #[cfg(not(windows))]
    false
}

/// panelforge.exe is a GUI-subsystem app (no console flash at logon). When started from a
/// terminal, print CLI output there; with no console at all (logon task, Explorer), send
/// stderr to %APPDATA%\PanelForge\panelforge.log instead.
pub fn setup_console(log: Option<std::path::PathBuf>) {
    #[cfg(windows)]
    // SAFETY: plain Win32 calls; the log file handle is leaked on purpose (it lives as stderr).
    unsafe {
        use windows_sys::Win32::System::Console::{AttachConsole, GetStdHandle, SetStdHandle, ATTACH_PARENT_PROCESS, STD_ERROR_HANDLE, STD_OUTPUT_HANDLE};
        let redirected = !GetStdHandle(STD_OUTPUT_HANDLE).is_null() || !GetStdHandle(STD_ERROR_HANDLE).is_null();
        if redirected || AttachConsole(ATTACH_PARENT_PROCESS) != 0 {
            return; // pipes/files (tools, AIs) or the parent terminal
        }
        if let Some(path) = log {
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            if let Ok(f) = std::fs::File::create(&path) {
                use std::os::windows::io::IntoRawHandle;
                SetStdHandle(STD_ERROR_HANDLE, f.into_raw_handle() as _);
            }
        }
    }
    #[cfg(not(windows))]
    let _ = log;
}

const LOCK: &str = "Local\\PanelForge.Display";

/// One display instance per user session (a second one would fight over the COM port).
/// Waits up to 5 s for a previous instance to finish (restart as admin, logon races).
pub fn single_instance() -> bool {
    #[cfg(windows)]
    // SAFETY: named mutex; the handle we keep stays open for the process lifetime.
    unsafe {
        use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS};
        let name: Vec<u16> = LOCK.encode_utf16().chain([0]).collect();
        for _ in 0..25 {
            let h = windows_sys::Win32::System::Threading::CreateMutexW(std::ptr::null(), 0, name.as_ptr());
            if GetLastError() != ERROR_ALREADY_EXISTS {
                return true;
            }
            CloseHandle(h);
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
        return false;
    }
    #[cfg(not(windows))]
    true
}

/// Start this exe again elevated (one UAC prompt). True if the user said yes.
pub fn restart_as_admin() -> bool {
    #[cfg(windows)]
    // SAFETY: ShellExecuteW with NUL-terminated wide strings.
    unsafe {
        let w = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let Ok(exe) = std::env::current_exe() else { return false };
        let args: Vec<String> = std::env::args().skip(1).map(|a| format!("\"{a}\"")).collect();
        let r = windows_sys::Win32::UI::Shell::ShellExecuteW(
            std::ptr::null_mut(),
            w("runas").as_ptr(),
            w(&exe.to_string_lossy()).as_ptr(),
            w(&args.join(" ")).as_ptr(),
            std::ptr::null(),
            1, // SW_SHOWNORMAL (ignored: we have no window)
        );
        return r as isize > 32;
    }
    #[cfg(not(windows))]
    false
}

/// Start the logon task now: "highest privileges" means elevated with no UAC prompt. Only when
/// the task runs this very exe (a dev build or second copy must not start the installed one).
pub fn run_task() -> bool {
    let schtasks = |args: &[&str]| {
        let mut cmd = std::process::Command::new("schtasks");
        cmd.args(args);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        cmd.output().ok().filter(|o| o.status.success())
    };
    let Ok(exe) = std::env::current_exe() else { return false };
    let Some(xml) = schtasks(&["/Query", "/TN", TASK, "/XML"]) else { return false };
    String::from_utf8_lossy(&xml.stdout).to_lowercase().contains(&exe.to_string_lossy().to_lowercase()) && schtasks(&["/Run", "/TN", TASK]).is_some()
}

/// Waits up to 5 s for another instance to hold the display lock (`/Run` also says
/// "success" when the task doesn't start, e.g. on battery).
pub fn wait_for_instance() -> bool {
    #[cfg(windows)]
    // SAFETY: OpenMutexW with a NUL-terminated name; the handle is closed at once.
    unsafe {
        use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ACCESS_DENIED};
        let name: Vec<u16> = LOCK.encode_utf16().chain([0]).collect();
        for _ in 0..25 {
            let h = windows_sys::Win32::System::Threading::OpenMutexW(0x0010_0000, 0, name.as_ptr()); // SYNCHRONIZE
            if !h.is_null() {
                CloseHandle(h);
                return true;
            }
            if GetLastError() == ERROR_ACCESS_DENIED {
                return true; // an elevated instance's lock
            }
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
        return false;
    }
    #[cfg(not(windows))]
    false
}

pub fn current_thread_id() -> u32 {
    #[cfg(windows)]
    // SAFETY: no arguments.
    return unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() };
    #[cfg(not(windows))]
    0
}

/// Ask the main (tray) thread's message loop to end.
pub fn post_quit(thread_id: u32) {
    #[cfg(windows)]
    // SAFETY: posting a message to a thread id; harmless if the thread is gone.
    unsafe {
        use windows_sys::Win32::UI::WindowsAndMessaging::{PostThreadMessageW, WM_QUIT};
        PostThreadMessageW(thread_id, WM_QUIT, 0, 0);
    }
    #[cfg(not(windows))]
    let _ = thread_id;
}

/// Dispatch pending window messages (tray), then wait up to `ms` for more.
/// Returns false once WM_QUIT arrives.
pub fn pump_messages(ms: u32) -> bool {
    #[cfg(windows)]
    // SAFETY: standard Win32 message loop on the thread that owns the tray icon.
    unsafe {
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        let mut msg: MSG = std::mem::zeroed();
        while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
            if msg.message == WM_QUIT {
                return false;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        MsgWaitForMultipleObjects(0, std::ptr::null(), 0, ms, QS_ALLINPUT);
        true
    }
    #[cfg(not(windows))]
    {
        std::thread::sleep(std::time::Duration::from_millis(ms as u64));
        true
    }
}

/// Scheduled task: at logon of this user, highest privileges, so there's one UAC at install
/// and none afterwards.
pub fn install_task() -> Result<()> {
    if !is_admin() {
        bail!("run this once from an admin terminal (it creates a task that starts PanelForge with admin rights at logon)");
    }
    let exe = std::env::current_exe()?;
    let user = std::env::var("USERNAME").unwrap_or_default();
    let tr = format!("\"{}\" --background", exe.display());
    let status = std::process::Command::new("schtasks")
        .args(["/Create", "/F", "/TN", TASK, "/SC", "ONLOGON", "/RL", "HIGHEST", "/TR", &tr])
        .args(if user.is_empty() { vec![] } else { vec!["/RU".to_string(), user] })
        .status()
        .context("running schtasks")?;
    if !status.success() {
        bail!("schtasks failed ({status})");
    }
    println!("PanelForge will start at logon with admin rights (task '{TASK}')");
    Ok(())
}

pub fn uninstall_task() -> Result<()> {
    let status = std::process::Command::new("schtasks").args(["/Delete", "/F", "/TN", TASK]).status().context("running schtasks")?;
    if !status.success() {
        bail!("schtasks failed ({status}); was the task installed? (needs an admin terminal)");
    }
    println!("removed task '{TASK}'");
    Ok(())
}
