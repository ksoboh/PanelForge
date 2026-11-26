//! Print live FPS for the foreground window once a second:
//! `cargo run -p panelforge-sensors-fps --example fps_live -- [seconds]` (default 20).
use panelforge_core::Source;

fn main() -> anyhow::Result<()> {
    let secs: u64 = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(20);
    let mut src = panelforge_sensors_fps::FpsSource::new();
    for i in 0..secs {
        std::thread::sleep(std::time::Duration::from_secs(1));
        let t = std::time::Instant::now();
        let r = src.poll()?;
        let line: Vec<String> = r.iter().map(|r| format!("{}={:.1}", r.key, r.value)).collect();
        let what = if line.is_empty() { "(no fps key)".into() } else { line.join(" ") };
        println!("t={:>3}s poll {:?}: {what}  <- {}", i + 1, t.elapsed(), src.origin("fps").unwrap_or_else(|| "-".into()));
    }
    Ok(())
}
