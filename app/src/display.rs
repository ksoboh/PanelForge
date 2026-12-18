//! The display loop (sensors -> renderer -> screen) on its own thread, steered by tray
//! commands. It never exits on screen trouble: an unplugged or busy screen is retried
//! every few seconds and gets a full redraw when it comes back. While the screen is off
//! (tray, lock, monitors asleep, PC sleep) nothing is rendered, sent or polled.

use crate::{load_config, open_panel, poll_all, resolve_theme, sources, system, wanted_keys};
use panelforge_core::{Panel, Rect};
use panelforge_panels::Closed;
use panelforge_render::Renderer;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub enum Cmd {
    /// config changed (theme picked): reload everything
    Reload,
    Brightness(u8),
    Animation(bool),
    /// a reason to keep the screen off started (true) or ended (false)
    Off(Reason, bool),
    Quit,
}

/// Why the screen is off; it's on only when none applies.
#[derive(Clone, Copy, Debug)]
pub enum Reason {
    Manual = 1,
    Locked = 2,
    Monitors = 4,
    Sleep = 8,
}

fn off_text(mask: u8) -> String {
    let names = [(Reason::Manual, "turned off"), (Reason::Locked, "PC locked"), (Reason::Monitors, "monitors asleep"), (Reason::Sleep, "PC asleep")];
    let why: Vec<&str> = names.iter().filter(|(r, _)| mask & *r as u8 != 0).map(|(_, t)| *t).collect();
    format!("screen off ({})", why.join(", "))
}

const RETRY: Duration = Duration::from_secs(3);

fn set_status(status: &Mutex<String>, s: String) {
    let mut cur = status.lock().unwrap();
    if *cur != s {
        eprintln!("status: {s}");
        *cur = s;
    }
}

/// Wait for the next command after an error that needs the user (bad theme/config).
/// Returns false on Quit.
fn wait_for_fix(rx: &Receiver<Cmd>) -> bool {
    loop {
        match rx.recv() {
            Ok(Cmd::Quit) | Err(_) => return false,
            Ok(Cmd::Reload) => return true,
            Ok(_) => {}
        }
    }
}

pub fn run(window: bool, mut theme_override: Option<String>, rx: Receiver<Cmd>, status: &Mutex<String>) {
    let mut off: u8 = 0; // Reason bits; survives theme reloads
    'reload: loop {
        let cfg = match load_config() {
            Ok(c) => c,
            Err(e) => {
                set_status(status, format!("{e:#}"));
                if wait_for_fix(&rx) { continue 'reload } else { return }
            }
        };
        let mut theme = theme_override.clone().unwrap_or_else(|| cfg.theme.clone());
        if theme.is_empty() {
            // first run: pick a bundled theme that fits the screen and remember it
            let screen = if window { None } else { panelforge_panels::open(&cfg.panel, Some(&cfg.port), panelforge_panels::Orientation::Portrait).ok().map(|(p, _)| p.size()) };
            match crate::pick_theme(&crate::list_themes(), screen) {
                Some(t) => {
                    eprintln!("first run: theme '{t}' fits the screen {screen:?}");
                    if let Err(e) = crate::save_setting("theme", &toml::Value::String(t.clone()).to_string()) {
                        eprintln!("saving theme: {e:#}");
                    }
                    theme = t;
                }
                None => {
                    set_status(status, format!("no theme fits this {screen:?} screen; pick one in the tray"));
                    if wait_for_fix(&rx) { continue 'reload } else { return }
                }
            }
        }
        let mut renderer = match resolve_theme(&theme).and_then(|d| Renderer::load(&d)) {
            Ok(r) => r,
            Err(e) => {
                set_status(status, format!("theme: {e:#}"));
                if wait_for_fix(&rx) {
                    theme_override = None;
                    continue 'reload;
                } else {
                    return;
                }
            }
        };
        // case RGB: the theme's profile if wanted and set, else the default ("" = leave the lights alone)
        let rgb = renderer.meta.rgb_profile.as_deref().filter(|_| cfg.rgb_use_theme).unwrap_or(&cfg.rgb_profile);
        if !rgb.is_empty() {
            crate::rgb::set(rgb, false);
        }
        let overrides = cfg.overrides();
        let wanted = wanted_keys(&renderer, &overrides);
        let mut srcs = sources(&cfg, renderer.meta.refresh_ms);
        let none: Vec<String> = Vec::new();
        for s in srcs.iter_mut() {
            // SPEC "Light": only poll what the theme shows; nothing while the screen is off
            s.set_wanted(if off == 0 { &wanted } else { &none });
        }
        if !system::is_admin() && !panelforge_sensors_lhm::groups_for(&wanted).is_empty() {
            eprintln!("note: not running as admin; CPU temperature, fans and disks need it (panelforge --install-task as admin)");
        }
        renderer.set_animation(cfg.animation);
        let (w, _) = renderer.size();
        let stats_every = Duration::from_millis(renderer.meta.refresh_ms.max(100));
        // Animation fps adapts to the screen: animation draws may use ~70 % of the time, so
        // the stats tick always fits (Turing rev A: 255 KB/s). Window mode stays at the theme's fps.
        let mut target_fps = renderer.animation_fps();
        let mut fps = target_fps.unwrap_or(1.0);
        let mut draw_secs: Option<f64> = None;
        let mut panel: Option<Box<dyn Panel>> = None;
        let mut retry_at = Instant::now();
        let mut brightness = cfg.brightness;
        let (mut next_stats, mut next_anim) = (Instant::now(), Instant::now());
        loop {
            // sleep until the next job, waking early for tray commands; while off, only commands
            let mut wake = next_stats;
            if panel.is_some() && target_fps.is_some() {
                wake = wake.min(next_anim);
            }
            if panel.is_none() {
                wake = wake.min(retry_at);
            }
            let wait = if off != 0 { Duration::from_secs(3600) } else { wake.saturating_duration_since(Instant::now()) };
            match rx.recv_timeout(wait) {
                Ok(Cmd::Quit) | Err(RecvTimeoutError::Disconnected) => {
                    // Quit / shutdown / logoff: switch the screen off instead of freezing the last frame
                    if let Some(p) = &mut panel {
                        let _ = p.set_power(false);
                    }
                    return;
                }
                Ok(Cmd::Off(reason, on)) => {
                    let was = off;
                    if on {
                        off |= reason as u8;
                    } else {
                        off &= !(reason as u8);
                    }
                    if was == 0 && off != 0 {
                        if let Some(p) = &mut panel {
                            let _ = p.set_power(false);
                        }
                        for s in srcs.iter_mut() {
                            s.set_wanted(&none);
                        }
                        crate::rgb::screen_off(true, &cfg.rgb_off_profile);
                    } else if was != 0 && off == 0 {
                        crate::rgb::screen_off(false, &cfg.rgb_off_profile);
                        for s in srcs.iter_mut() {
                            s.set_wanted(&wanted);
                        }
                        if let Some(p) = &mut panel {
                            let _ = p.set_power(true);
                            let _ = p.set_brightness(brightness);
                        }
                        renderer.invalidate();
                        next_stats = Instant::now();
                    }
                    if off != 0 {
                        set_status(status, off_text(off));
                    } else if was != 0 {
                        set_status(status, format!("{} (screen on)", renderer.meta.name));
                    }
                    crate::power::APPLIED.fetch_add(1, Ordering::SeqCst);
                    continue;
                }
                Ok(Cmd::Reload) => {
                    theme_override = None;
                    continue 'reload; // drops panel and sources (stops the LHM helper)
                }
                Ok(Cmd::Brightness(b)) => {
                    brightness = b;
                    if let (Some(p), 0) = (&mut panel, off) {
                        let _ = p.set_brightness(b); // while off it's applied when the screen comes back
                    }
                    continue;
                }
                Ok(Cmd::Animation(on)) => {
                    renderer.set_animation(on);
                    target_fps = renderer.animation_fps();
                    continue;
                }
                Err(RecvTimeoutError::Timeout) => {}
            }
            if off != 0 {
                continue;
            }
            let now = Instant::now();
            if panel.is_none() && now >= retry_at {
                match open_panel(&cfg, window, &renderer) {
                    Ok(mut p) => {
                        let _ = p.set_brightness(brightness);
                        panel = Some(p);
                        renderer.invalidate(); // (re)plugged: send the whole frame
                        let admin = if system::is_admin() { "" } else { " (no admin: no CPU temperature)" };
                        set_status(status, format!("{} on {}{admin}", renderer.meta.name, if window { "a window" } else { "the USB screen" }));
                    }
                    Err(e) => {
                        set_status(status, format!("{e:#}; retrying"));
                        retry_at = now + RETRY;
                    }
                }
            }
            let stats = now >= next_stats;
            let anim = !stats && panel.is_some() && target_fps.is_some() && now >= next_anim;
            if !stats && !anim {
                continue;
            }
            let frame = if stats {
                next_stats = (next_stats + stats_every).max(now);
                let (readings, _) = poll_all(&mut srcs, &overrides);
                renderer.render(&readings)
            } else {
                renderer.next_frame()
            };
            let (rgba, dirty) = match frame {
                Ok(f) => f,
                Err(e) => {
                    set_status(status, format!("render: {e:#}"));
                    if wait_for_fix(&rx) { continue 'reload } else { return }
                }
            };
            let Some(p) = &mut panel else { continue };
            let t = Instant::now();
            // An empty rect when nothing changed still lets the window report "closed".
            let none = [Rect { x: 0, y: 0, w: 0, h: 0 }];
            let mut lost = None;
            for d in if dirty.is_empty() { &none[..] } else { &dirty[..] } {
                if let Err(e) = p.draw(rgba, w, *d) {
                    lost = Some(e);
                    break;
                }
            }
            if let Some(e) = lost {
                if e.is::<Closed>() {
                    return; // window closed = quit
                }
                set_status(status, format!("screen lost ({e:#}); retrying"));
                panel = None;
                renderer.invalidate();
                retry_at = Instant::now() + RETRY;
                continue;
            }
            if let (true, Some(target)) = (anim, target_fps) {
                let secs = t.elapsed().as_secs_f64();
                let avg = draw_secs.map_or(secs, |a| a * 0.8 + secs * 0.2);
                draw_secs = Some(avg);
                let new = target.min(0.7 / avg.max(1e-3)).max(0.2);
                if (new - fps).abs() / fps > 0.25 {
                    eprintln!("animation: {new:.1} fps (frames take {:.0} ms to send)", avg * 1000.0);
                    fps = new;
                }
                next_anim = Instant::now() + Duration::from_secs_f64(1.0 / fps);
            }
        }
    }
}
