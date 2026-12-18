//! Tray icon + menu (the only UI). Runs the Win32 message loop on the main thread and
//! sends commands to the display thread.

use crate::display::{Cmd, Reason};
use crate::power;
use std::sync::atomic::{AtomicBool, Ordering};
use crate::{config_path, exe_dir, save_setting};
use anyhow::Result;
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::sync::Mutex;
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{Icon, TrayIconBuilder};

const BRIGHTNESS: [u8; 5] = [10, 25, 50, 75, 100];


/// The exe's own icon (branding/panelforge.ico, embedded by build.rs), else the placeholder.
fn icon() -> Icon {
    #[cfg(has_ico)]
    if let Ok(i) = Icon::from_resource(1, Some((32, 32))) {
        return i;
    }
    placeholder_icon()
}

/// Placeholder until branding/panelforge.ico exists: a little screen with three bars.
fn placeholder_icon() -> Icon {
    let mut px = vec![0u8; 32 * 32 * 4];
    for y in 0..32usize {
        for x in 0..32usize {
            let i = (y * 32 + x) * 4;
            let inside = (2..30).contains(&x) && (4..28).contains(&y);
            let border = inside && (x < 4 || x > 27 || y < 6 || y > 25);
            let bar = |x0: usize, top: usize| (x0..x0 + 5).contains(&x) && (top..24).contains(&y);
            let c: [u8; 4] = if border {
                [0x2e, 0xd3, 0xb7, 255]
            } else if bar(7, 15) || bar(14, 10) || bar(21, 18) {
                [0x39, 0xff, 0x14, 255]
            } else if inside {
                [0x10, 0x16, 0x1d, 255]
            } else {
                [0, 0, 0, 0]
            };
            px[i..i + 4].copy_from_slice(&c);
        }
    }
    Icon::from_rgba(px, 32, 32).expect("valid icon")
}

pub fn run(tx: Sender<Cmd>, status: &Mutex<String>, current_theme: &str, brightness: u8, animation: bool, rgb_profile: &str, rgb_use_theme: bool, use_task: bool) -> Result<()> {
    let menu = Menu::new();
    let theme_menu = Submenu::new("Theme", true);
    let theme_items: Vec<(String, CheckMenuItem)> = crate::list_themes()
        .into_iter()
        .map(|crate::ThemeInfo { folder, label, .. }| {
            let on = current_theme == folder || PathBuf::from(current_theme).file_name().is_some_and(|f| f.to_string_lossy() == folder);
            (folder, CheckMenuItem::new(label, true, on, None))
        })
        .collect();
    for (_, item) in &theme_items {
        theme_menu.append(item)?;
    }
    let bright_menu = Submenu::new("Brightness", true);
    let bright_items: Vec<(u8, CheckMenuItem)> =
        BRIGHTNESS.iter().map(|b| (*b, CheckMenuItem::new(format!("{b} %"), true, *b == brightness, None))).collect();
    for (_, item) in &bright_items {
        bright_menu.append(item)?;
    }
    let anim_item = CheckMenuItem::new("Moving background", true, animation, None);
    let off_item = CheckMenuItem::new("Screen off", true, false, None);
    let auto_menu = Submenu::new("Turn screen off automatically", true);
    let autos: Vec<(CheckMenuItem, &'static AtomicBool, &str, Reason)> = vec![
        (CheckMenuItem::new("When Windows is locked", true, power::AUTO_LOCK.load(Ordering::SeqCst), None), &power::AUTO_LOCK, "off_when_locked", Reason::Locked),
        (CheckMenuItem::new("When the monitors sleep", true, power::AUTO_MONITORS.load(Ordering::SeqCst), None), &power::AUTO_MONITORS, "off_when_monitors_sleep", Reason::Monitors),
        (CheckMenuItem::new("When the PC sleeps", true, power::AUTO_SLEEP.load(Ordering::SeqCst), None), &power::AUTO_SLEEP, "off_when_pc_sleeps", Reason::Sleep),
    ];
    for (item, ..) in &autos {
        auto_menu.append(item)?;
    }
    // Case RGB (OpenRGB profiles); the checked profile is the default, applied at start
    let rgb_menu = Submenu::new("RGB lights", true);
    let rgb_items: Vec<(String, CheckMenuItem)> = if crate::rgb::available() { crate::rgb::profiles() } else { Vec::new() }
        .into_iter()
        .map(|p| {
            let item = CheckMenuItem::new(&p, true, p == rgb_profile, None);
            (p, item)
        })
        .collect();
    let rgb_dark_item = CheckMenuItem::new("Lights off with screen", true, crate::rgb::OFF_WITH_SCREEN.load(Ordering::SeqCst), None);
    let rgb_theme_item = CheckMenuItem::new("Use theme's RGB profile", true, rgb_use_theme, None);
    for (_, item) in &rgb_items {
        rgb_menu.append(item)?;
    }
    rgb_menu.append(&PredefinedMenuItem::separator())?;
    rgb_menu.append(&rgb_dark_item)?;
    rgb_menu.append(&rgb_theme_item)?;
    if !crate::system::is_admin() {
        rgb_menu.append(&MenuItem::new("RAM colours need admin", false, None))?;
    }
    let open_item = MenuItem::new("Open themes folder", true, None);
    let detect_item = MenuItem::new("Detect hardware", true, None);
    let config_item = MenuItem::new("Edit settings", true, None);
    let admin_item = MenuItem::new("Restart as admin (CPU temperature)", true, None);
    let quit_item = MenuItem::new("Quit PanelForge", true, None);
    menu.append(&theme_menu)?;
    menu.append(&bright_menu)?;
    menu.append(&anim_item)?;
    menu.append(&PredefinedMenuItem::separator())?;
    menu.append(&off_item)?;
    menu.append(&auto_menu)?;
    if !rgb_items.is_empty() {
        menu.append(&rgb_menu)?; // hidden without OpenRGB or its profiles
    }
    menu.append(&PredefinedMenuItem::separator())?;
    menu.append(&open_item)?;
    menu.append(&detect_item)?;
    menu.append(&config_item)?;
    if !crate::system::is_admin() {
        menu.append(&admin_item)?; // CPU temps, fans and disks need admin (LHM driver)
    }
    menu.append(&PredefinedMenuItem::separator())?;
    menu.append(&quit_item)?;

    let tray = TrayIconBuilder::new().with_menu(Box::new(menu)).with_tooltip("PanelForge").with_icon(icon()).build()?;
    let mut shown = String::new();
    loop {
        if !crate::system::pump_messages(200) {
            break; // WM_QUIT: the display thread ended (window closed) or Quit
        }
        let s = status.lock().unwrap().clone();
        if s != shown {
            // Windows caps tooltips at 127 characters
            let tip: String = format!("PanelForge: {s}").chars().take(127).collect();
            let _ = tray.set_tooltip(Some(tip));
            shown = s;
        }
        while let Ok(ev) = MenuEvent::receiver().try_recv() {
            let id = ev.id();
            if id == quit_item.id() {
                let _ = tx.send(Cmd::Quit);
                return Ok(());
            } else if id == admin_item.id() {
                // the logon task first (no UAC), else one UAC prompt
                if (use_task && crate::system::run_task()) || crate::system::restart_as_admin() {
                    let _ = tx.send(Cmd::Quit); // the elevated copy waits for us to exit
                    return Ok(());
                }
            } else if id == off_item.id() {
                let _ = tx.send(Cmd::Off(Reason::Manual, off_item.is_checked())); // muda toggled it
            } else if let Some((item, flag, key, reason)) = autos.iter().find(|(i, ..)| i.id() == id) {
                let on = item.is_checked();
                flag.store(on, Ordering::SeqCst);
                save(save_setting(key, &on.to_string()));
                if !on {
                    let _ = tx.send(Cmd::Off(*reason, false)); // rule switched off: don't stay dark for it
                }
            } else if id == anim_item.id() {
                let on = anim_item.is_checked(); // muda already toggled it
                save(save_setting("animation", &on.to_string()));
                let _ = tx.send(Cmd::Animation(on));
            } else if id == open_item.id() {
                let _ = std::process::Command::new("explorer").arg(exe_dir().join("themes")).spawn();
            } else if id == config_item.id() {
                if let Some(p) = config_path() {
                    let _ = std::process::Command::new("notepad").arg(p).spawn();
                }
            } else if id == detect_item.id() {
                std::thread::spawn(show_detect);
            } else if let Some((b, _)) = bright_items.iter().find(|(_, i)| i.id() == id) {
                for (v, i) in &bright_items {
                    i.set_checked(v == b);
                }
                save(save_setting("brightness", &b.to_string()));
                let _ = tx.send(Cmd::Brightness(*b));
            } else if let Some((p, _)) = rgb_items.iter().find(|(_, i)| i.id() == id) {
                for (v, i) in &rgb_items {
                    i.set_checked(v == p);
                }
                save(save_setting("rgb_profile", &toml::Value::String(p.clone()).to_string()));
                crate::rgb::set(p, true);
            } else if id == rgb_dark_item.id() {
                let on = rgb_dark_item.is_checked(); // muda already toggled it
                crate::rgb::OFF_WITH_SCREEN.store(on, Ordering::SeqCst);
                save(save_setting("rgb_off_with_screen", &on.to_string()));
            } else if id == rgb_theme_item.id() {
                save(save_setting("rgb_use_theme", &rgb_theme_item.is_checked().to_string()));
                let _ = tx.send(Cmd::Reload); // picks the theme's (or the default) profile
            } else if let Some((folder, _)) = theme_items.iter().find(|(_, i)| i.id() == id) {
                for (f, i) in &theme_items {
                    i.set_checked(f == folder);
                }
                save(save_setting("theme", &toml::Value::String(folder.clone()).to_string()));
                let _ = tx.send(Cmd::Reload);
            }
        }
    }
    Ok(())
}

fn save(r: Result<()>) {
    if let Err(e) = r {
        eprintln!("saving settings: {e:#}");
    }
}

/// Run `panelforge --detect` (same rights as us) into a text file and open it in Notepad.
fn show_detect() {
    let out = std::env::temp_dir().join("PanelForge-detect.txt");
    let run = || -> Result<()> {
        let f = std::fs::File::create(&out)?;
        let mut cmd = std::process::Command::new(std::env::current_exe()?);
        cmd.arg("--detect").stdout(f.try_clone()?).stderr(f);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        cmd.status()?;
        std::process::Command::new("notepad").arg(&out).spawn()?;
        Ok(())
    };
    if let Err(e) = run() {
        eprintln!("detect: {e:#}");
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn icon_loads() {
        // with branding/panelforge.ico (or PANELFORGE_ICO) the embedded one, else the placeholder
        #[cfg(has_ico)]
        assert!(super::Icon::from_resource(1, Some((32, 32))).is_ok());
        let _ = super::icon();
    }
}
