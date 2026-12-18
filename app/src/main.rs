//! panelforge.exe: config, sources, render loop, tray. Contract: SPEC.md.
// No console window at logon; CLI flags attach to the parent terminal (system::setup_console).
#![cfg_attr(windows, windows_subsystem = "windows")]

mod builtin;
mod display;
mod power;
mod system;
mod record;
mod rgb;
mod tray;

use anyhow::{anyhow, bail, Context, Result};
use panelforge_core::{Panel, Reading, Rect, Source};
use panelforge_panels::{Orientation, WindowPanel};
use panelforge_render::Renderer;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

const HELP: &str = "panelforge: live hardware stats on USB smart screens (or a window)

USAGE: panelforge [--theme <dir>] [--window] [--once <out.png>]

  --theme <dir>      theme folder (theme.toml + theme.svg); overrides config
  --window           show the theme in a desktop window instead of the USB screen
  --once <out.png>   render one frame with live sensors to a PNG and exit
  --record <out.gif> render the theme over time into a looping GIF (no screen needed)
     [--seconds 6]   length; rounded to whole loops of the theme's moving background
     [--sample-data] fixed realistic values instead of this PC's sensors
  --list-panels      list connected screens and exit
  --detect [--all]   show the screen found and every sensor key, its value and source
                     (--all adds the raw lhm:/hwinfo: keys)
  --bench-screen     measure full-frame and partial-update speed of the USB screen
  --install-task     start PanelForge at logon with admin rights (run once as admin)
  --uninstall-task   remove that logon task
  --background       accepted for the logon task (the app never opens a console)

Without --once/--detect/--list-panels/--bench-screen it runs in the tray: theme,
brightness and moving background are in the tray menu. Log when started without a
terminal: %APPDATA%\\PanelForge\\panelforge.log

In a terminal or script run `panelforge` (panelforge.com): it waits for the command
and passes its output and exit code through; panelforge.exe itself has no console.

Config: %APPDATA%\\PanelForge\\config.toml (created on first run).";

const DEFAULT_CONFIG: &str = r#"# PanelForge settings
# panel: "auto" (the USB screen found), "turing-a" (Turing 3.5" rev A) or "window"
panel = "auto"
# serial port: "auto" or e.g. "COM3"
port = "auto"
# theme folder (absolute, or a name inside the "themes" folder next to panelforge.exe)
theme = ""
brightness = 50
# "auto" (from the theme's shape), "portrait", "landscape", "reverse-portrait", "reverse-landscape"
orientation = "auto"
# moving backgrounds of themes that have one (false = keep their first frame still)
animation = true
# switch the USB screen off while Windows is locked / the monitors sleep / the PC sleeps
off_when_locked = true
off_when_monitors_sleep = true
off_when_pc_sleeps = true
# case RGB through OpenRGB's saved profiles (%APPDATA%\OpenRGB\*.orp); OpenRGB needn't be running.
# rgb_profile: applied at start ("" = leave the lights alone); rgb_off_profile: while the screen is off
rgb_profile = ""
rgb_off_profile = "2 Black"
rgb_off_with_screen = false
# use the theme's own rgb_profile (theme.toml) when it has one
rgb_use_theme = false
# OpenRGB.exe, if it isn't in C:\Program Files\OpenRGB
openrgb_path = ""

[sources]
lhm = true
hwinfo = true
fps = true

# Optional: take a key from a specific sensor (see `panelforge --detect --all`), e.g.
# [sensors]
# "cpu.temp" = "lhm:/amdcpu/0/temperature/3"
[sensors]
"#;

#[derive(serde::Deserialize)]
#[serde(default)]
struct Config {
    panel: String,
    port: String,
    theme: String,
    brightness: u8,
    orientation: String,
    sources: Sources,
    /// moving background on/off (off = its first frame as a still background)
    animation: bool,
    off_when_locked: bool,
    off_when_monitors_sleep: bool,
    off_when_pc_sleeps: bool,
    rgb_profile: String,
    rgb_off_profile: String,
    rgb_off_with_screen: bool,
    rgb_use_theme: bool,
    openrgb_path: String,
    /// canonical key -> raw key; dotted TOML keys arrive as nested tables
    sensors: toml::Table,
}
impl Default for Config {
    fn default() -> Self {
        // keep in sync with DEFAULT_CONFIG
        Self {
            panel: "auto".into(),
            port: "auto".into(),
            theme: String::new(),
            brightness: 50,
            orientation: "auto".into(),
            sources: Sources::default(),
            animation: true,
            off_when_locked: true,
            off_when_monitors_sleep: true,
            off_when_pc_sleeps: true,
            rgb_profile: String::new(),
            rgb_off_profile: "2 Black".into(),
            rgb_off_with_screen: false,
            rgb_use_theme: false,
            openrgb_path: String::new(),
            sensors: toml::Table::new(),
        }
    }
}

#[derive(serde::Deserialize)]
#[serde(default)]
struct Sources {
    lhm: bool,
    hwinfo: bool,
    fps: bool,
}
impl Default for Sources {
    fn default() -> Self {
        Self { lhm: true, hwinfo: true, fps: true }
    }
}

impl Config {
    /// `[sensors]` as flat "cpu.temp" -> "lhm:/..." pairs.
    fn overrides(&self) -> Vec<(String, String)> {
        fn walk(prefix: &str, t: &toml::Table, out: &mut Vec<(String, String)>) {
            for (k, v) in t {
                let key = if prefix.is_empty() { k.clone() } else { format!("{prefix}.{k}") };
                match v {
                    toml::Value::String(s) => out.push((key, s.clone())),
                    toml::Value::Table(t) => walk(&key, t, out),
                    _ => eprintln!("config [sensors] {key}: expected a string like \"lhm:/...\""),
                }
            }
        }
        let mut out = Vec::new();
        walk("", &self.sensors, &mut out);
        out
    }
}

#[derive(Default)]
struct Args {
    theme: Option<String>,
    window: bool,
    once: Option<PathBuf>,
    record: Option<PathBuf>,
    seconds: f64,
    sample: bool,
    list: bool,
    detect: bool,
    all: bool,
    bench: bool,
    install: bool,
    uninstall: bool,
    background: bool,
}

fn parse_args() -> Result<Args> {
    let mut a = Args::default();
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--theme" => a.theme = Some(it.next().context("--theme needs a folder")?),
            "--window" => a.window = true,
            "--record" => a.record = Some(it.next().context("--record needs an output .gif path")?.into()),
            "--seconds" => a.seconds = it.next().and_then(|s| s.parse().ok()).filter(|s: &f64| *s > 0.0 && *s <= 120.0).context("--seconds needs a number of seconds (up to 120)")?,
            "--sample-data" => a.sample = true,
            "--once" => a.once = Some(it.next().context("--once needs an output .png path")?.into()),
            "--list-panels" => a.list = true,
            "--detect" => a.detect = true,
            "--all" => a.all = true,
            "--bench-screen" => a.bench = true,
            "--install-task" => a.install = true,
            "--uninstall-task" => a.uninstall = true,
            "--background" => a.background = true,
            "-h" | "--help" => {
                println!("{HELP}");
                std::process::exit(0);
            }
            other => bail!("unknown argument '{other}'\n\n{HELP}"),
        }
    }
    Ok(a)
}

fn config_path() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|d| PathBuf::from(d).join("PanelForge").join("config.toml"))
}

fn load_config() -> Result<Config> {
    let Some(path) = config_path() else { return Ok(Config::default()) };
    if !path.exists() {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).ok();
        }
        std::fs::write(&path, DEFAULT_CONFIG).ok();
        eprintln!("created {}", path.display());
        return Ok(Config::default());
    }
    let text = std::fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
    toml::from_str(&text).with_context(|| format!("bad config {}", path.display()))
}

/// Set a top-level `key = value` (value already TOML-encoded) in config.toml, keeping comments.
fn save_setting(key: &str, value: &str) -> Result<()> {
    let path = config_path().context("no %APPDATA%")?;
    let text = std::fs::read_to_string(&path).unwrap_or_else(|_| DEFAULT_CONFIG.to_string());
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(&path, set_line(&text, key, value)).with_context(|| format!("writing {}", path.display()))
}

/// `text` with the top-level `key = value` line replaced (or added before the first [section]).
fn set_line(text: &str, key: &str, value: &str) -> String {
    let mut lines: Vec<String> = text.trim_start_matches('\u{feff}').lines().map(String::from).collect();
    let top_end = lines.iter().position(|l| l.trim_start().starts_with('[')).unwrap_or(lines.len());
    let is_key = |l: &String| !l.trim_start().starts_with('#') && l.split('=').next().is_some_and(|k| k.trim() == key);
    let line = format!("{key} = {value}");
    match lines[..top_end].iter().position(is_key) {
        Some(i) => lines[i] = line,
        None => lines.insert(top_end, line),
    }
    lines.join("\n") + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pick_theme_fits_the_screen() {
        let t = |f: &str, w, h| ThemeInfo { folder: f.into(), label: f.into(), size: Some((w, h)) };
        let themes = [t("a-wide", 480, 320), t("dash", 320, 480), t("moderno-nero", 320, 480), t("moderno-nero-xl", 320, 480), t("big", 480, 800)];
        assert_eq!(pick_theme(&themes, Some((320, 480))).as_deref(), Some("moderno-nero-xl"));
        assert_eq!(pick_theme(&themes[..3], Some((320, 480))).as_deref(), Some("moderno-nero")); // no XL: next preferred
        assert_eq!(pick_theme(&themes[..2], Some((320, 480))).as_deref(), Some("dash")); // none preferred: alphabetical
        assert_eq!(pick_theme(&themes, Some((800, 480))).as_deref(), Some("big")); // landscape screen, portrait theme
        assert_eq!(pick_theme(&themes, None).as_deref(), Some("moderno-nero-xl")); // window mode
        assert_eq!(pick_theme(&themes[..1], Some((320, 240))), None);
    }

    #[test]
    fn set_line_keeps_comments_and_sections() {
        let t = "\u{feff}# hi\ntheme = \"a\"\nbrightness = 50\n# brightness = 1\n\n[sources]\nbrightness = 7\n";
        let t = set_line(t, "brightness", "100");
        let t = set_line(&t, "theme", &toml::Value::String("hud-yellow".into()).to_string());
        let t = set_line(&t, "animation", "false");
        assert_eq!(t, "# hi\ntheme = \"hud-yellow\"\nbrightness = 100\n# brightness = 1\n\nanimation = false\n[sources]\nbrightness = 7\n");
        let cfg: Config = toml::from_str(&t).unwrap();
        assert_eq!((cfg.brightness, cfg.theme.as_str(), cfg.animation), (100, "hud-yellow", false));
    }

    #[test]
    fn task_restart_only_for_a_plain_unelevated_start() {
        let a = |f: fn(&mut Args)| {
            let mut a = Args::default();
            f(&mut a);
            a
        };
        assert!(task_restart(false, &a(|_| {})));
        assert!(!task_restart(true, &a(|_| {}))); // elevated never restarts
        assert!(!task_restart(false, &a(|a| a.background = true))); // the task's own start
        assert!(!task_restart(false, &a(|a| a.window = true)));
        assert!(!task_restart(false, &a(|a| a.theme = Some("x".into()))));
    }

    #[test]
    fn default_config_parses() {
        let cfg: Config = toml::from_str(DEFAULT_CONFIG).unwrap();
        assert_eq!((cfg.rgb_profile.as_str(), cfg.rgb_off_profile.as_str(), cfg.rgb_off_with_screen, cfg.rgb_use_theme), ("", "2 Black", false, false));
    }
}

fn exe_dir() -> PathBuf {
    std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)).unwrap_or_default()
}

/// A theme given as a folder path, or a name inside `<exe dir>/themes/`.
fn resolve_theme(t: &str) -> Result<PathBuf> {
    if t.is_empty() {
        bail!("no theme set: pass --theme <folder> or set `theme` in {}", config_path().unwrap_or_default().display());
    }
    let direct = PathBuf::from(t);
    if direct.join("theme.toml").exists() {
        return Ok(direct);
    }
    for base in theme_bases() {
        if base.join(t).join("theme.toml").exists() {
            return Ok(base.join(t));
        }
    }
    bail!("theme '{t}' not found (needs theme.toml + theme.svg)")
}

/// Where themes live, first wins on a name clash: the user's own
/// (%APPDATA%\PanelForge\themes, writable) and the bundled ones next to the exe.
fn theme_bases() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = config_path().and_then(|p| p.parent().map(|d| d.join("themes"))).into_iter().collect();
    v.push(exe_dir().join("themes"));
    v
}

struct ThemeInfo {
    /// folder name = what config `theme` holds
    folder: String,
    label: String,
    size: Option<(u32, u32)>,
}

/// Every theme from `theme_bases()`, by label.
fn list_themes() -> Vec<ThemeInfo> {
    let mut v: Vec<ThemeInfo> = Vec::new();
    for base in theme_bases() {
        for e in std::fs::read_dir(&base).into_iter().flatten().filter_map(|e| e.ok()) {
            let folder = e.file_name().to_string_lossy().to_string();
            let Some(t) = std::fs::read_to_string(e.path().join("theme.toml")).ok().and_then(|s| s.parse::<toml::Table>().ok()) else { continue };
            if v.iter().any(|x| x.folder == folder) {
                continue; // the user's copy wins
            }
            let int = |k: &str| t.get(k).and_then(|v| v.as_integer()).map(|n| n as u32);
            let size = int("width").zip(int("height"));
            let name = t.get("name").and_then(|v| v.as_str()).unwrap_or(&folder).to_string();
            let label = match size {
                Some((w, h)) => format!("{name} ({w}x{h})"),
                None => name,
            };
            v.push(ThemeInfo { folder, label, size });
        }
    }
    v.sort_by(|a, b| a.label.cmp(&b.label));
    v
}

/// First choice on first run, in order, among themes that fit the screen (Khalid's pick:
/// the readable XL one); with none of these, the alphabetically first theme that fits.
const PREFERRED_THEMES: &[&str] = &["moderno-nero-xl", "moderno-nero"];

/// First run (no theme in config): a theme that fits the screen.
fn pick_theme(themes: &[ThemeInfo], screen: Option<(u32, u32)>) -> Option<String> {
    let fits = |t: &&ThemeInfo| match (screen, t.size) {
        (Some((w, h)), Some(s)) => s == (w, h) || s == (h, w),
        (None, _) => true,
        _ => false,
    };
    let rank = |t: &&ThemeInfo| PREFERRED_THEMES.iter().position(|p| *p == t.folder).unwrap_or(usize::MAX);
    // then a theme in the screen's own orientation over a rotated one, then by name
    themes.iter().filter(fits).min_by_key(|t| (rank(t), screen.is_some() && t.size != screen, t.label.clone())).map(|t| t.folder.clone())
}

fn sources(cfg: &Config, refresh_ms: u64) -> Vec<Box<dyn Source>> {
    // Order matters: earlier sources win a key (SPEC: LHM, HWiNFO, FPS). Each one only does
    // work for the keys passed to set_wanted.
    let mut v: Vec<Box<dyn Source>> = Vec::new();
    if cfg.sources.lhm {
        let helper = exe_dir().join("lhm").join("PanelForgeLhm.exe");
        v.push(Box::new(panelforge_sensors_lhm::LhmSource::new(helper, refresh_ms)));
    }
    if cfg.sources.hwinfo {
        v.push(Box::new(panelforge_sensors_hwinfo::HwinfoSource::new()));
    }
    if cfg.sources.fps {
        v.push(Box::new(panelforge_sensors_fps::FpsSource::new()));
    }
    v.push(Box::new(builtin::Builtin));
    v
}

/// All readings, first source wins a key; also returns key -> source index.
fn poll_all(srcs: &mut [Box<dyn Source>], overrides: &[(String, String)]) -> (Vec<Reading>, HashMap<String, usize>) {
    let mut all: Vec<Reading> = Vec::new();
    let mut from = HashMap::new();
    for (i, s) in srcs.iter_mut().enumerate() {
        match s.poll() {
            Ok(r) => {
                for x in r {
                    if !from.contains_key(&x.key) {
                        from.insert(x.key.clone(), i);
                        all.push(x);
                    }
                }
            }
            Err(e) => eprintln!("{}: {e:#}", s.name()),
        }
    }
    for (key, raw) in overrides {
        if let Some(r) = all.iter().find(|r| &r.key == raw).cloned() {
            let src = from.get(raw).copied().unwrap_or(0);
            all.retain(|x| &x.key != key);
            from.insert(key.clone(), src);
            all.insert(0, Reading { key: key.clone(), ..r });
        }
    }
    (all, from)
}

/// The LHM helper needs ~1 s to its first sample; wait for it (max 15 s: as admin LHM probes drivers, SMBus and disks for ~6 s) when LHM is wanted.
fn poll_ready(srcs: &mut [Box<dyn Source>], overrides: &[(String, String)], wanted: &[String]) -> (Vec<Reading>, HashMap<String, usize>) {
    let need_lhm = srcs.iter().any(|s| s.name() == "lhm") && !panelforge_sensors_lhm::groups_for(wanted).is_empty();
    let t = Instant::now();
    loop {
        let (r, from) = poll_all(srcs, overrides);
        let lhm_idx = srcs.iter().position(|s| s.name() == "lhm");
        let lhm_ok = lhm_idx.is_some_and(|i| from.values().any(|v| *v == i));
        if !need_lhm || lhm_ok || t.elapsed() > Duration::from_secs(15) {
            return (r, from);
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

fn wanted_keys(renderer: &Renderer, overrides: &[(String, String)]) -> Vec<String> {
    let mut keys = renderer.keys();
    keys.extend(overrides.iter().map(|(_, raw)| raw.clone()));
    keys
}

fn open_panel(cfg: &Config, window: bool, renderer: &Renderer) -> Result<Box<dyn Panel>> {
    let (tw, th) = renderer.size();
    if window || cfg.panel == "window" {
        return Ok(Box::new(WindowPanel::open(&format!("PanelForge - {}", renderer.meta.name), tw, th)?));
    }
    let orientation = match cfg.orientation.as_str() {
        "auto" | "" => {
            if tw > th {
                Orientation::Landscape
            } else {
                Orientation::Portrait
            }
        }
        o => Orientation::parse(o).ok_or_else(|| anyhow!("unknown orientation '{o}'"))?,
    };
    let mut panel = open_usb(cfg, orientation)?;
    let (pw, ph) = panel.size();
    if (pw, ph) != (tw, th) {
        bail!("theme is {tw}x{th} but the screen is {pw}x{ph} in this orientation; pick a {pw}x{ph} theme or change `orientation`");
    }
    panel.set_brightness(cfg.brightness)?;
    Ok(panel)
}

fn open_usb(cfg: &Config, orientation: Orientation) -> Result<Box<dyn Panel>> {
    let (p, d) = panelforge_panels::open(&cfg.panel, Some(&cfg.port), orientation)?;
    eprintln!("screen: {} on {}", d.description, d.port);
    Ok(p)
}

fn detect(cfg: &Config, all: bool) -> Result<()> {
    let screens = panelforge_panels::detect();
    if screens.is_empty() {
        println!("screen: none found (window mode works on any monitor: --window)");
    }
    for d in &screens {
        println!("screen: {} on {} ({})", d.kind, d.port, d.description);
    }
    if !system::is_admin() {
        println!("note: not running as admin, so CPU temperature, fans and disks are missing");
    }
    let overrides = cfg.overrides();
    let mut srcs = sources(cfg, 1000);
    let everything = vec!["*".to_string()];
    for s in srcs.iter_mut() {
        s.set_wanted(&everything);
    }
    let (mut readings, from) = poll_ready(&mut srcs, &overrides, &everything);
    readings.sort_by(|a, b| a.key.cmp(&b.key));
    let raw = |k: &str| k.starts_with("lhm:") || k.starts_with("hwinfo:");
    println!("\n{:<24} {:<34} {:<8} from", "key", "value", "source");
    for r in readings.iter().filter(|r| all || !raw(&r.key)) {
        let v = match &r.text {
            Some(t) => t.clone(),
            None => format!("{} {}", (r.value * 100.0).round() / 100.0, r.unit),
        };
        let si = from.get(&r.key).copied().unwrap_or(0);
        let src = srcs.get(si).map(|s| s.name()).unwrap_or("?");
        let origin = srcs.get(si).and_then(|s| s.origin(&r.key)).unwrap_or_default();
        let origin = if overrides.iter().any(|(k, _)| k == &r.key) { format!("override {origin}") } else { origin };
        println!("{:<24} {:<34} {:<8} {}", r.key, v, src, origin);
    }
    let hidden = readings.iter().filter(|r| raw(&r.key)).count();
    if !all && hidden > 0 {
        println!("(+{hidden} raw lhm:/hwinfo: keys: panelforge --detect --all)");
    }
    Ok(())
}

/// Times full-frame and partial updates on the USB screen (SPEC: animation must adapt to it).
fn bench_screen(cfg: &Config) -> Result<()> {
    let mut p = open_usb(cfg, Orientation::Portrait)?;
    let (w, h) = p.size();
    let mut frame = vec![0u8; (w * h * 4) as usize];
    let mut time = |label: &str, r: Rect, n: u32, p: &mut Box<dyn Panel>| -> Result<()> {
        let t = Instant::now();
        for i in 0..n {
            let c = if i % 2 == 0 { 255 } else { 40 };
            frame.chunks_exact_mut(4).for_each(|px| px.copy_from_slice(&[c, c / 2, 255 - c, 255]));
            p.draw(&frame, w, r)?;
        }
        let ms = t.elapsed().as_secs_f64() * 1000.0 / n as f64;
        let kb = (r.w * r.h * 2) as f64 / 1024.0;
        println!("{label:<22} {:>4}x{:<4} {ms:>8.1} ms/update  {:>7.0} KB/s  ({:.1} fps max)", r.w, r.h, kb / ms * 1000.0, 1000.0 / ms);
        Ok(())
    };
    time("full frame", Rect { x: 0, y: 0, w, h }, 4, &mut p)?;
    time("half screen", Rect { x: 0, y: 0, w, h: h / 2 }, 6, &mut p)?;
    time("160x120 area", Rect { x: 80, y: 180, w: 160, h: 120 }, 10, &mut p)?;
    time("text line 200x24", Rect { x: 60, y: 40, w: 200, h: 24 }, 20, &mut p)?;
    time("16x16 tile", Rect { x: 0, y: 0, w: 16, h: 16 }, 40, &mut p)?;
    Ok(())
}

/// May the logon task stand in for this display run? It starts the exe with only `--background`
/// and admin, so not when elevated, not for `--window`/`--theme` (it would drop them) and not for
/// its own `--background` start (no loop if that still isn't elevated). CLI modes return earlier.
fn task_restart(admin: bool, a: &Args) -> bool {
    !admin && !a.background && !a.window && a.theme.is_none()
}

fn run() -> Result<()> {
    let args = parse_args()?;
    if args.list {
        for d in panelforge_panels::detect() {
            println!("{}  {}  {}", d.kind, d.port, d.description);
        }
        println!("window  -  desktop window on any monitor (--window)");
        return Ok(());
    }
    if args.install {
        return system::install_task();
    }
    if args.uninstall {
        return system::uninstall_task();
    }
    let cfg = load_config()?;
    if args.detect {
        return detect(&cfg, args.all);
    }
    if args.bench {
        return bench_screen(&cfg);
    }
    if let Some(out) = args.record {
        let theme_dir = resolve_theme(args.theme.as_deref().unwrap_or(&cfg.theme))?;
        let mut renderer = Renderer::load(&theme_dir)?;
        renderer.set_animation(true);
        let overrides = cfg.overrides();
        let mut srcs = if args.sample { Vec::new() } else { sources(&cfg, renderer.meta.refresh_ms) };
        let wanted = wanted_keys(&renderer, &overrides);
        for s in srcs.iter_mut() {
            s.set_wanted(&wanted);
        }
        let seconds = if args.seconds > 0.0 { args.seconds } else { 6.0 };
        record::record(&mut renderer, &mut srcs, &overrides, args.sample, seconds, &out)?;
        println!("wrote {}", out.display());
        return Ok(());
    }

    if let Some(out) = args.once {
        let theme_dir = resolve_theme(args.theme.as_deref().unwrap_or(&cfg.theme))?;
        let mut renderer = Renderer::load(&theme_dir)?;
        let overrides = cfg.overrides();
        let wanted = wanted_keys(&renderer, &overrides);
        let mut srcs = sources(&cfg, renderer.meta.refresh_ms);
        for s in srcs.iter_mut() {
            s.set_wanted(&wanted);
        }
        let (readings, _) = poll_ready(&mut srcs, &overrides, &wanted);
        let (w, h) = renderer.size();
        let (rgba, _) = renderer.render(&readings)?;
        panelforge_render::save_png(rgba, w, h, &out)?;
        println!("wrote {} ({w}x{h}, {} readings)", out.display(), readings.len());
        return Ok(());
    }

    // Display mode: render loop on a worker thread, tray (Win32 message loop) on this one.
    let use_task = task_restart(system::is_admin(), &args);
    if use_task && system::run_task() && system::wait_for_instance() {
        return Ok(()); // the elevated copy from the logon task runs instead (no UAC)
    }
    if !system::single_instance() {
        bail!("PanelForge is already running (see its tray icon)");
    }
    rgb::init(&cfg.openrgb_path);
    rgb::OFF_WITH_SCREEN.store(cfg.rgb_off_with_screen, std::sync::atomic::Ordering::SeqCst);
    let status = Arc::new(Mutex::new("starting".to_string()));
    let (tx, rx) = mpsc::channel();
    let main_thread = system::current_thread_id();
    let worker = {
        let (status, theme, window) = (status.clone(), args.theme.clone(), args.window);
        std::thread::spawn(move || {
            display::run(window, theme, rx, &status);
            power::APPLIED.fetch_add(1, std::sync::atomic::Ordering::SeqCst); // shutdown waits for this
            system::post_quit(main_thread); // e.g. preview window closed: end the tray too
        })
    };
    let current = args.theme.clone().unwrap_or_else(|| cfg.theme.clone());
    use std::sync::atomic::Ordering::SeqCst;
    power::AUTO_LOCK.store(cfg.off_when_locked, SeqCst);
    power::AUTO_MONITORS.store(cfg.off_when_monitors_sleep, SeqCst);
    power::AUTO_SLEEP.store(cfg.off_when_pc_sleeps, SeqCst);
    power::start(tx.clone());
    let r = tray::run(tx.clone(), &status, &current, cfg.brightness, cfg.animation, &cfg.rgb_profile, cfg.rgb_use_theme, use_task);
    let _ = tx.send(display::Cmd::Quit);
    let _ = worker.join(); // drops sources: stops the LHM helper and PresentMon
    r
}

fn main() {
    system::setup_console(config_path().map(|p| p.with_file_name("panelforge.log")));
    if let Err(e) = run() {
        eprintln!("error: {e:#}");
        std::process::exit(1);
    }
}
