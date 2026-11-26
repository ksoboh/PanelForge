//! FPS source: runs Intel PresentMon (console app) as a child process, parses its CSV
//! from stdout on a background thread, and reports `fps` / `fps.low1` for the
//! foreground window's process. No foreground frames in the last 2 s = no keys.
//!
//! PresentMon (MIT, static CRT, ~1 MB) ships inside PanelForge as `PresentMon.exe`
//! next to `panelforge.exe`; see `third_party/PresentMon/README.md` for the exact
//! build and its licence. Lookup: `PANELFORGE_PRESENTMON`, then that bundled copy,
//! then `presentmon` on PATH (dev machines). It is started on the first `poll`, so
//! nothing runs unless a theme shows `fps`. It needs admin rights (the installer's
//! highest-privilege autostart task) or the "Performance Log Users" group.

use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader, Read};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use panelforge_core::{Reading, Source};

const SESSION: &str = "PanelForge";
const WINDOW: Duration = Duration::from_secs(10);
const STALE: Duration = Duration::from_secs(2);
const ACCESS_FIX: &str = "FPS needs PanelForge to run as administrator. Start it from its autostart task / Start menu entry (set up by the installer), or right-click > Run as administrator. Alternative: once in an admin terminal run  net localgroup \"Performance Log Users\" %USERNAME% /add  then sign out and back in.";

/// Column positions found in PresentMon's CSV header.
#[derive(Debug, Clone, Copy)]
pub struct Columns {
    pid: usize,
    swapchain: usize,
    ms: usize,
}

impl Columns {
    /// Reads the header line (v1 `msBetweenPresents` or v2 `MsBetweenPresents`).
    pub fn from_header(line: &str) -> Option<Self> {
        let cols: Vec<String> = line.trim().split(',').map(|c| c.trim().to_ascii_lowercase()).collect();
        let at = |name: &str| cols.iter().position(|c| c == name);
        Some(Self { pid: at("processid")?, swapchain: at("swapchainaddress")?, ms: at("msbetweenpresents")? })
    }

    /// One CSV row -> (pid, swap chain, ms since previous present).
    pub fn row(&self, line: &str) -> Option<(u32, String, f64)> {
        let f: Vec<&str> = line.trim().split(',').collect();
        let ms: f64 = f.get(self.ms)?.parse().ok()?;
        (ms > 0.0).then(|| Some((f.get(self.pid)?.parse().ok()?, f.get(self.swapchain)?.to_string(), ms)))?
    }
}

/// (fps over the newest ~1 s of frames, 1% low = 1000 / mean of the slowest 1% of frame times).
/// `frame_ms` is oldest -> newest.
pub fn stats(frame_ms: &[f64]) -> Option<(f64, f64)> {
    if frame_ms.is_empty() {
        return None;
    }
    let (mut n, mut sum) = (0.0, 0.0);
    for ms in frame_ms.iter().rev() {
        n += 1.0;
        sum += ms;
        if sum >= 1000.0 {
            break;
        }
    }
    let mut sorted = frame_ms.to_vec();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let worst = &sorted[sorted.len() - (sorted.len() / 100).max(1)..];
    let worst_ms = worst.iter().sum::<f64>() / worst.len() as f64;
    Some((n * 1000.0 / sum, 1000.0 / worst_ms))
}

type Frames = HashMap<(u32, String), VecDeque<(Instant, f64)>>;

#[derive(Default)]
struct Shared {
    frames: Frames,
    stderr: String,
    apps: HashMap<u32, String>,
}

pub struct FpsSource {
    started: bool,
    child: Option<Child>,
    exe: String,
    shared: Arc<Mutex<Shared>>,
    logged_exit: bool,
    /// False when the theme shows no `fps*` key: PresentMon is then not running.
    wanted: bool,
    /// Which process the last `fps` came from, e.g. "PresentMon: game.exe (PID 1234)".
    last_origin: Option<String>,
}

impl FpsSource {
    /// Cheap: PresentMon is only started by the first `poll` while `fps` is wanted.
    pub fn new() -> Self {
        let shared = Arc::new(Mutex::new(Shared::default()));
        Self { started: false, child: None, exe: find_presentmon(), shared, logged_exit: false, wanted: true, last_origin: None }
    }

    /// Kills only the PresentMon PID we started, then closes its ETW session so it doesn't linger.
    fn stop(&mut self) {
        self.started = false;
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
            let _ = hidden(&self.exe)
                .args(["--session_name", SESSION, "--terminate_existing_session"])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
    }

    /// Never fails: a missing PresentMon is logged once and `poll` returns nothing.
    fn start(&mut self) {
        self.started = true;
        match spawn(&self.exe, &self.shared) {
            Ok(c) => self.child = Some(c),
            Err(e) => eprintln!("[fps] cannot start PresentMon ({}): {e}. PresentMon.exe should sit next to panelforge.exe; reinstall PanelForge.", self.exe),
        }
    }

    fn check_child(&mut self) {
        let Some(child) = self.child.as_mut() else { return };
        if let Ok(Some(status)) = child.try_wait() {
            self.child = None;
            if !self.logged_exit {
                self.logged_exit = true;
                std::thread::sleep(Duration::from_millis(50)); // let the stderr thread finish
                let err = self.shared.lock().map(|s| s.stderr.clone()).unwrap_or_default();
                if err.to_ascii_lowercase().contains("access denied") {
                    eprintln!("[fps] {ACCESS_FIX}");
                } else {
                    eprintln!("[fps] PresentMon exited ({status}): {}", err.trim());
                }
            }
        }
    }
}

impl Default for FpsSource {
    fn default() -> Self {
        Self::new()
    }
}

impl Source for FpsSource {
    fn name(&self) -> &str {
        "fps"
    }

    fn set_wanted(&mut self, keys: &[String]) {
        self.wanted = keys.iter().any(|k| k == "fps" || k == "fps.low1");
        if !self.wanted {
            self.stop();
        }
    }

    fn origin(&self, key: &str) -> Option<String> {
        key.starts_with("fps").then(|| self.last_origin.clone())?
    }

    fn poll(&mut self) -> anyhow::Result<Vec<Reading>> {
        if !self.wanted {
            return Ok(Vec::new());
        }
        if !self.started {
            self.start();
        }
        self.check_child();
        let Some(pid) = foreground_pid() else { return Ok(Vec::new()) };
        let Ok(mut s) = self.shared.lock() else { return Ok(Vec::new()) };
        let now = Instant::now();
        s.frames.retain(|_, q| {
            while q.front().is_some_and(|(t, _)| now - *t > WINDOW) {
                q.pop_front();
            }
            !q.is_empty()
        });
        let live: std::collections::HashSet<u32> = s.frames.keys().map(|(p, _)| *p).collect();
        s.apps.retain(|p, _| live.contains(p));
        // A process can present on several swap chains (overlays, launchers): use its busiest one.
        let best = s
            .frames
            .iter()
            .filter(|((p, _), q)| *p == pid && q.back().is_some_and(|(t, _)| now - *t < STALE))
            .max_by_key(|(_, q)| q.len());
        self.last_origin = None;
        let Some((_, q)) = best else { return Ok(Vec::new()) };
        let ms: Vec<f64> = q.iter().map(|(_, m)| *m).collect();
        let Some((fps, low1)) = stats(&ms) else { return Ok(Vec::new()) };
        self.last_origin = Some(format!("PresentMon: {} (PID {pid})", s.apps.get(&pid).map_or("?", |a| a.as_str())));
        Ok(vec![
            Reading::num("fps", fps, "FPS"),
            Reading::num("fps.low1", low1, "FPS"),
        ])
    }
}

impl Drop for FpsSource {
    fn drop(&mut self) {
        self.stop();
    }
}

fn find_presentmon() -> String {
    if let Ok(p) = std::env::var("PANELFORGE_PRESENTMON") {
        return p;
    }
    let beside = std::env::current_exe().ok().and_then(|e| Some(e.parent()?.join("PresentMon.exe")));
    match beside {
        Some(p) if p.exists() => p.to_string_lossy().into_owned(),
        _ => "presentmon".into(),
    }
}

fn hidden(exe: &str) -> Command {
    let mut c = Command::new(exe);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    c
}

fn spawn(exe: &str, shared: &Arc<Mutex<Shared>>) -> std::io::Result<Child> {
    let mut child = hidden(exe)
        .args(["--output_stdout", "--no_console_stats", "--no_track_input", "--no_track_gpu"])
        .args(["--session_name", SESSION, "--stop_existing_session"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;

    let out = child.stdout.take().expect("piped");
    let sh = shared.clone();
    std::thread::spawn(move || {
        let mut cols = None;
        // Piped output is ANSI text; lossy decode keeps odd exe names from killing the thread.
        for line in BufReader::new(out).split(b'\n').map_while(Result::ok) {
            let line = String::from_utf8_lossy(&line);
            let Some(c) = cols else {
                cols = Columns::from_header(&line);
                continue;
            };
            if let Some((pid, sc, ms)) = c.row(&line) {
                let Ok(mut s) = sh.lock() else { return };
                // Application is always PresentMon's first column.
                s.apps.entry(pid).or_insert_with(|| line.split(',').next().unwrap_or_default().to_string());
                let q = s.frames.entry((pid, sc)).or_default();
                q.push_back((Instant::now(), ms));
                if q.len() > 5000 {
                    q.pop_front();
                }
            }
        }
    });

    let mut err = child.stderr.take().expect("piped");
    let sh = shared.clone();
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = err.read_to_end(&mut buf);
        if let Ok(mut s) = sh.lock() {
            s.stderr = String::from_utf8_lossy(&buf).into_owned();
        }
    });
    Ok(child)
}

#[cfg(windows)]
fn foreground_pid() -> Option<u32> {
    use std::ffi::c_void;
    #[link(name = "user32")]
    extern "system" {
        fn GetForegroundWindow() -> *mut c_void;
        fn GetWindowThreadProcessId(h: *mut c_void, pid: *mut u32) -> u32;
    }
    let mut pid = 0;
    // SAFETY: plain Win32 calls with a valid out-pointer.
    unsafe {
        let h = GetForegroundWindow();
        if h.is_null() {
            return None;
        }
        GetWindowThreadProcessId(h, &mut pid);
    }
    (pid != 0).then_some(pid)
}

#[cfg(not(windows))]
fn foreground_pid() -> Option<u32> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = include_str!("../tests/fixtures/presentmon.csv");

    #[test]
    fn parses_recorded_csv() {
        let mut lines = FIXTURE.lines();
        let cols = Columns::from_header(lines.next().unwrap()).expect("header");
        let mut per: HashMap<(u32, String), Vec<f64>> = HashMap::new();
        for l in lines {
            if let Some((pid, sc, ms)) = cols.row(l) {
                per.entry((pid, sc)).or_default().push(ms);
            }
        }
        assert!(!per.is_empty());
        let busiest = per.values().max_by_key(|v| v.len()).unwrap();
        let (fps, low1) = stats(busiest).unwrap();
        assert!(fps > 1.0 && low1 > 0.0 && low1 <= fps * 1.5, "fps {fps} low1 {low1}");
    }

    #[test]
    fn stats_math() {
        assert_eq!(stats(&[]), None);
        // Two 50 ms hitches then 198 frames at 10 ms: newest 1 s = 100 frames, slowest 1% (2) = 50 ms.
        let mut ms = vec![50.0, 50.0];
        ms.extend([10.0; 198]);
        let (fps, low1) = stats(&ms).unwrap();
        assert!((fps - 100.0).abs() < 0.01, "{fps}");
        assert!((low1 - 20.0).abs() < 0.01, "{low1}");
    }

    #[test]
    fn not_wanted_means_no_presentmon() {
        let mut src = FpsSource::new();
        src.set_wanted(&["cpu.temp".to_string()]);
        assert!(src.poll().unwrap().is_empty());
        assert!(!src.started && src.child.is_none());
        assert_eq!(src.origin("fps"), None);
    }

    #[test]
    fn bad_rows_are_skipped() {
        let c = Columns::from_header("Application,ProcessID,SwapChainAddress,MsBetweenPresents").unwrap();
        assert_eq!(c.row("a.exe,12,0x1,16.6"), Some((12, "0x1".into(), 16.6)));
        assert_eq!(c.row("a.exe,12,0x1,NA"), None);
        assert_eq!(c.row("a.exe,12,0x1,0"), None);
        assert_eq!(c.row("garbage"), None);
        assert!(Columns::from_header("Application,ProcessID").is_none());
    }
}
