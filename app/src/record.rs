//! `--record out.gif`: render a theme over time into a looping GIF (README previews). Never
//! touches the screen. Each GIF frame holds only the box that changed, with unchanged pixels
//! transparent, so moving backgrounds stay small.

use anyhow::{Context, Result};
use panelforge_core::{Reading, Source};
use panelforge_render::Renderer;
use std::time::{Duration, Instant};

/// The browser preview's sample readings (values, units, sweep ranges, hardware names).
const SAMPLE: &str = include_str!("../../tools/preview/sample-data.json");

/// Frame rate and frame count: with an animation of `n` frames, a whole number of its cycles
/// (clean loop); without one, one frame per sensor refresh.
pub fn plan(anim: Option<(f64, usize)>, refresh_ms: u64, seconds: f64) -> (f64, usize) {
    match anim {
        Some((fps, n)) if n > 1 => {
            let cycles = (seconds * fps / n as f64).round().max(1.0);
            (fps, cycles as usize * n)
        }
        _ => {
            let fps = 1000.0 / refresh_ms.max(100) as f64;
            (fps, (seconds * fps).round().max(1.0) as usize)
        }
    }
}

/// Sample values at time `t` of a `total`-second loop: each drifts gently (sine over exactly
/// one loop, so the GIF loops without a jump), clamped to its range. Names stay as text.
pub fn sample_readings(t: f64, total: f64) -> Vec<Reading> {
    let json: serde_json::Value = serde_json::from_str(SAMPLE).expect("bundled sample-data.json is valid");
    let mut out = Vec::new();
    for (k, v) in json.as_object().into_iter().flatten() {
        if k.starts_with('_') {
            continue;
        }
        if let Some(text) = v["text"].as_str() {
            out.push(Reading::text(k.as_str(), text));
        } else if let Some(x) = v["value"].as_f64() {
            let (a, b) = (v["min"].as_f64().unwrap_or(0.0), v["max"].as_f64().unwrap_or(x * 2.0));
            let (lo, hi) = (a.min(b).min(x), a.max(b).max(x)); // tolerate odd ranges in the data
            let phase = k.bytes().map(u32::from).sum::<u32>() as f64;
            let drift = 0.04 * (hi - lo) * (std::f64::consts::TAU * t / total.max(0.1) + phase).sin();
            out.push(Reading::num(k.as_str(), (x + drift).clamp(lo, hi), v["unit"].as_str().unwrap_or("")));
        }
    }
    out
}

/// Live mode polls `srcs` in real time; sample mode uses `sample_readings` (clock frozen at the
/// start, so the loop seam doesn't show a jump).
pub fn record(renderer: &mut Renderer, srcs: &mut [Box<dyn Source>], overrides: &[(String, String)], sample: bool, seconds: f64, out: &std::path::Path) -> Result<()> {
    let (w, h) = renderer.size();
    let anim = renderer.animation_fps().zip(renderer.animation_frames());
    let (fps, frames) = plan(anim, renderer.meta.refresh_ms, seconds);
    let total = frames as f64 / fps;
    let stats_dt = renderer.meta.refresh_ms.max(100) as f64 / 1000.0;
    let mut clock = crate::builtin::Builtin.poll().unwrap_or_default();
    clock.retain(|r| ["time", "date", "day", "uptime"].contains(&r.key.as_str()));
    let readings_at = |t: f64, srcs: &mut [Box<dyn Source>]| -> Vec<Reading> {
        if sample {
            let mut r = sample_readings(t, total);
            r.extend(clock.iter().cloned());
            r
        } else {
            crate::poll_all(srcs, overrides).0
        }
    };
    if sample {
        // fill the graphs' history first, so they don't start empty
        for i in (1..=renderer.meta.history).rev() {
            renderer.render(&readings_at(-(i as f64) * stats_dt, srcs))?;
        }
    } else {
        crate::poll_ready(srcs, overrides, &renderer.keys()); // wait for the LHM helper's first sample
    }

    let file = std::fs::File::create(out).with_context(|| format!("creating {}", out.display()))?;
    let mut enc = gif::Encoder::new(std::io::BufWriter::new(file), w as u16, h as u16, &[])?;
    enc.set_repeat(gif::Repeat::Infinite)?;
    let delay = (100.0 / fps).round().max(2.0) as u16; // centiseconds
    let start = Instant::now();
    let mut prev: Vec<u8> = Vec::new();
    let mut next_stats = 0.0;
    for i in 0..frames {
        let t = i as f64 / fps;
        if !sample {
            std::thread::sleep(Duration::from_secs_f64(t).saturating_sub(start.elapsed())); // live values in real time
        }
        // frame i shows animation frame i: a stats tick redraws the SVG, then the animation advances
        let stats = t >= next_stats;
        if stats {
            next_stats += stats_dt;
        }
        let rgba = if i == 0 {
            renderer.render(&readings_at(t, srcs))?.0.to_vec()
        } else {
            if stats {
                renderer.render(&readings_at(t, srcs))?;
            }
            renderer.next_frame()?.0.to_vec()
        };
        enc.write_frame(&gif_frame(&prev, &rgba, w, h, delay))?;
        prev = rgba;
    }
    eprintln!("recorded {frames} frames at {fps:.1} fps ({total:.1} s loop)");
    Ok(())
}

/// The changed box of `cur` vs `prev` (whole frame first), unchanged pixels transparent.
fn gif_frame(prev: &[u8], cur: &[u8], w: u32, h: u32, delay: u16) -> gif::Frame<'static> {
    let px = |b: &[u8], x: u32, y: u32| -> [u8; 4] {
        let i = ((y * w + x) * 4) as usize;
        [b[i], b[i + 1], b[i + 2], b[i + 3]]
    };
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
    if prev.len() != cur.len() {
        (x0, y0, x1, y1) = (0, 0, w - 1, h - 1);
    } else {
        for y in 0..h {
            for x in 0..w {
                if px(prev, x, y) != px(cur, x, y) {
                    (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
                }
            }
        }
    }
    if x0 > x1 {
        (x0, y0, x1, y1) = (0, 0, 0, 0); // nothing changed: a 1-pixel frame keeps the timing
    }
    let (bw, bh) = (x1 - x0 + 1, y1 - y0 + 1);
    let mut sub = Vec::with_capacity((bw * bh * 4) as usize);
    for y in y0..=y1 {
        for x in x0..=x1 {
            let c = px(cur, x, y);
            let same = prev.len() == cur.len() && px(prev, x, y) == c;
            sub.extend_from_slice(if same { &[0, 0, 0, 0] } else { &c });
        }
    }
    let mut f = gif::Frame::from_rgba_speed(bw as u16, bh as u16, &mut sub, 10);
    (f.left, f.top, f.delay, f.dispose) = (x0 as u16, y0 as u16, delay, gif::DisposalMethod::Keep);
    f
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loop_length_is_whole_animation_cycles() {
        assert_eq!(plan(Some((6.0, 24)), 1000, 6.0), (6.0, 48)); // 4 s cycle: 6 s -> 2 cycles
        assert_eq!(plan(Some((6.0, 60)), 1000, 6.0), (6.0, 60)); // 10 s cycle: at least one
        assert_eq!(plan(None, 1000, 6.0), (1.0, 6));
        assert_eq!(plan(None, 500, 3.0), (2.0, 6));
    }

    #[test]
    fn sample_data_loops_and_has_names() {
        let a = sample_readings(0.0, 6.0);
        let b = sample_readings(6.0, 6.0);
        let get = |r: &[Reading], k: &str| r.iter().find(|x| x.key == k).cloned().unwrap();
        assert_eq!(get(&a, "cpu.name").text.as_deref(), Some("AMD Ryzen 5 5600X"));
        let (t0, t1) = (get(&a, "cpu.temp").value, get(&b, "cpu.temp").value);
        assert!((t0 - t1).abs() < 1e-6, "loop seam: {t0} vs {t1}");
        assert!((20.0..100.0).contains(&t0));
        assert!(sample_readings(1.5, 6.0).iter().any(|r| r.key == "cpu.load" && (0.0..=100.0).contains(&r.value)));
    }

    #[test]
    fn records_a_looping_gif() {
        let dir = std::env::temp_dir().join(format!("pf-record-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("theme.toml"), "name='r'\nwidth=40\nheight=20\nrefresh_ms=500\n").unwrap();
        std::fs::write(
            dir.join("theme.svg"),
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20"><rect width="40" height="20" fill="#202020"/><rect width="40" height="10" fill="#39ff14" data-bind="cpu.load" data-kind="bar-x"/></svg>"##,
        )
        .unwrap();
        let mut r = Renderer::load(&dir).unwrap();
        let out = dir.join("out.gif");
        record(&mut r, &mut [], &[], true, 3.0, &out).unwrap();
        let mut d = gif::DecodeOptions::new();
        d.set_color_output(gif::ColorOutput::RGBA);
        let mut d = d.read_info(std::fs::File::open(&out).unwrap()).unwrap();
        let mut n = 0;
        while d.read_next_frame().unwrap().is_some() {
            n += 1;
        }
        assert_eq!(n, 6); // 3 s at 2 fps
        assert_eq!(d.repeat(), gif::Repeat::Infinite);
        std::fs::remove_dir_all(&dir).ok();
    }
}
