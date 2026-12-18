//! Case RGB through OpenRGB's command line: `OpenRGB.exe --noautoconnect -p "<profile>"`
//! applies a saved profile (%APPDATA%\OpenRGB\<name>.orp) in ~3 s and exits, so OpenRGB
//! needn't stay running. No OpenRGB code is used. RAM (SMBus) needs admin; the GPU and
//! board don't. Runs are hidden, on a worker thread, latest request wins.

use anyhow::{bail, Result};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// "Lights off with screen" (config + tray).
pub static OFF_WITH_SCREEN: AtomicBool = AtomicBool::new(false);

static EXE: OnceLock<Option<PathBuf>> = OnceLock::new();
static QUEUE: Mutex<Queue> = Mutex::new(Queue { latest: None, busy: false });
/// The profile for when the screen is on, and whether the lights are dark for the screen now.
static LIGHTS: Mutex<(Option<String>, bool)> = Mutex::new((None, false));

/// Find OpenRGB.exe: the `openrgb_path` setting, else the default install folder.
pub fn init(setting: &str) {
    let default = std::env::var_os("ProgramFiles").map(PathBuf::from).unwrap_or_else(|| "C:\\Program Files".into()).join("OpenRGB").join("OpenRGB.exe");
    let exe = if setting.is_empty() { default } else { PathBuf::from(setting) };
    let _ = EXE.set(exe.is_file().then_some(exe));
}

pub fn available() -> bool {
    EXE.get().is_some_and(|e| e.is_some())
}

/// OpenRGB's saved profiles, by name.
pub fn profiles() -> Vec<String> {
    std::env::var_os("APPDATA").map(|d| profiles_in(&PathBuf::from(d).join("OpenRGB"))).unwrap_or_default()
}

fn profiles_in(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("orp")))
        .filter_map(|p| p.file_stem().map(|s| s.to_string_lossy().to_string()))
        .collect();
    v.sort();
    v
}

/// The profile for while the screen is on. `force` runs it even if it's already the current one.
pub fn set(profile: &str, force: bool) {
    let mut l = LIGHTS.lock().unwrap();
    if !force && l.0.as_deref() == Some(profile) {
        return;
    }
    l.0 = Some(profile.to_string());
    if !l.1 {
        run(profile); // while dark it's applied when the screen comes back
    }
}

/// The screen went off (true) or came back: with "Lights off with screen", switch to
/// `off_profile` and back. Fire and forget: before PC sleep Windows gives us only ~1.5 s
/// (power.rs) and OpenRGB needs ~2.6 s, so the lights may not change before the PC sleeps.
pub fn screen_off(off: bool, off_profile: &str) {
    let mut l = LIGHTS.lock().unwrap();
    if off {
        if OFF_WITH_SCREEN.load(Ordering::SeqCst) && !off_profile.is_empty() && !l.1 {
            l.1 = true;
            run(off_profile);
        }
    } else if l.1 {
        l.1 = false;
        if let Some(p) = l.0.clone() {
            run(&p);
        }
    }
}

/// Apply `profile` on the worker thread (started if none is running).
fn run(profile: &str) {
    let Some(Some(exe)) = EXE.get() else { return };
    if !profiles().iter().any(|p| p == profile) {
        eprintln!("rgb: no OpenRGB profile '{profile}' in %APPDATA%\\OpenRGB");
        return;
    }
    if QUEUE.lock().unwrap().push(profile.to_string()) {
        let exe = exe.clone();
        std::thread::spawn(move || {
            loop {
                // own statement: a `while let` would hold the lock while OpenRGB runs
                let next = QUEUE.lock().unwrap().pop();
                let Some(p) = next else { break };
                let t = Instant::now();
                match run_openrgb(&exe, &p) {
                    Ok(()) => eprintln!("rgb: '{p}' applied ({:.1} s)", t.elapsed().as_secs_f64()),
                    Err(e) => eprintln!("rgb: '{p}': {e:#}"),
                }
            }
        });
    }
}

fn run_openrgb(exe: &Path, profile: &str) -> Result<()> {
    use std::process::{Command, Stdio};
    let mut cmd = Command::new(exe);
    cmd.args(["--noautoconnect", "-p", profile]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let mut child = cmd.spawn()?;
    let t = Instant::now();
    loop {
        if let Some(st) = child.try_wait()? {
            if !st.success() {
                bail!("OpenRGB exited with {st} (its log: %APPDATA%\\OpenRGB\\logs)");
            }
            return Ok(());
        }
        if t.elapsed() > Duration::from_secs(30) {
            let _ = child.kill(); // only the OpenRGB we started
            let _ = child.wait();
            bail!("OpenRGB took over 30 s; stopped it");
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Requests while OpenRGB runs: only the latest is applied next.
struct Queue {
    latest: Option<String>,
    busy: bool,
}
impl Queue {
    /// Store the request; true if no worker runs, so the caller starts one.
    fn push(&mut self, p: String) -> bool {
        self.latest = Some(p);
        !std::mem::replace(&mut self.busy, true)
    }
    /// The worker's next profile; None ends the worker.
    fn pop(&mut self) -> Option<String> {
        let p = self.latest.take();
        self.busy = p.is_some();
        p
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_profiles_from_orp_files() {
        let dir = std::env::temp_dir().join(format!("panelforge-rgb-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("logs")).unwrap();
        for f in ["Teal.orp", "1 RED.orp", "2 Black.ORP", "OpenRGB.json", "logs/x.orp"] {
            std::fs::write(dir.join(f), "").unwrap();
        }
        assert_eq!(profiles_in(&dir), ["1 RED", "2 Black", "Teal"]);
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(profiles_in(&dir).is_empty());
    }

    #[test]
    fn only_the_latest_request_runs_next() {
        let mut q = Queue { latest: None, busy: false };
        assert!(q.push("a".into())); // idle: start a worker
        assert_eq!(q.pop().as_deref(), Some("a"));
        assert!(!q.push("b".into())); // a still running: the worker picks these up
        assert!(!q.push("c".into()));
        assert_eq!(q.pop().as_deref(), Some("c"));
        assert_eq!(q.pop(), None); // worker ends
        assert!(q.push("d".into())); // so the next request starts one again
    }
}
