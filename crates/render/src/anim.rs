//! Moving background (SPEC "Moving background"): looping frames drawn under the SVG.
//! APNG/GIF files are decoded once (small areas); a folder of numbered PNGs stays
//! compressed in memory and one frame is decoded per tick, so a full-screen loop
//! doesn't cost tens of MB of RAM.

use anyhow::{bail, Context, Result};
use image::{AnimationDecoder, RgbaImage};
use panelforge_core::Rect;
use std::io::Cursor;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, serde::Deserialize)]
pub struct AnimMeta {
    pub file: String,
    #[serde(default = "default_fps")]
    pub fps: f64,
    /// [x, y, w, h]; default = whole screen
    #[serde(default)]
    pub area: Option<[u32; 4]>,
}
fn default_fps() -> f64 {
    6.0
}

/// Decoded frames above this size must come as a folder of PNGs instead.
const MAX_DECODED: usize = 16 << 20;

enum Frames {
    Raw(Vec<Vec<u8>>),
    Png(Vec<Vec<u8>>),
}

pub struct Animation {
    pub area: Rect,
    pub fps: f64,
    frames: Frames,
    cache: Option<(usize, Vec<u8>)>,
}

impl Animation {
    pub fn load(dir: &Path, m: &AnimMeta, w: u32, h: u32) -> Result<Self> {
        let [x, y, aw, ah] = m.area.unwrap_or([0, 0, w, h]);
        if aw == 0 || ah == 0 || x + aw > w || y + ah > h {
            bail!("[animation] area [{x}, {y}, {aw}, {ah}] must fit inside the {w}x{h} screen");
        }
        let path = dir.join(&m.file);
        let frames = if path.is_dir() {
            let mut files: Vec<PathBuf> = std::fs::read_dir(&path)
                .with_context(|| format!("reading {}", path.display()))?
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("png")))
                .collect();
            // numerically: 2.png before 10.png
            files.sort_by_key(|p| {
                let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("").to_string();
                let num: String = stem.chars().filter(|c| c.is_ascii_digit()).collect();
                (num.parse::<u64>().unwrap_or(u64::MAX), stem)
            });
            if files.is_empty() {
                bail!("[animation] folder {} has no .png frames", path.display());
            }
            let bytes = files.iter().map(std::fs::read).collect::<std::io::Result<Vec<_>>>()?;
            Frames::Png(bytes)
        } else {
            let bytes = std::fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
            let imgs = decode_all(&bytes).with_context(|| format!("decoding {}", path.display()))?;
            if imgs.len() * (aw * ah * 4) as usize > MAX_DECODED {
                bail!("[animation] {} is too big decoded; use a folder of numbered PNGs", m.file);
            }
            Frames::Raw(imgs.into_iter().map(|i| fit(i, aw, ah)).collect())
        };
        Ok(Self { area: Rect { x, y, w: aw, h: ah }, fps: m.fps.clamp(0.5, 30.0), frames, cache: None })
    }

    pub fn len(&self) -> usize {
        match &self.frames {
            Frames::Raw(v) | Frames::Png(v) => v.len(),
        }
    }

    /// Straight RGBA of frame `i` (wraps), area-sized.
    pub fn frame(&mut self, i: usize) -> Result<&[u8]> {
        let i = i % self.len();
        let (aw, ah) = (self.area.w, self.area.h);
        match &self.frames {
            Frames::Raw(v) => Ok(&v[i]),
            Frames::Png(v) => {
                if self.cache.as_ref().is_none_or(|c| c.0 != i) {
                    let img = image::load_from_memory_with_format(&v[i], image::ImageFormat::Png)
                        .with_context(|| format!("animation frame {i}"))?
                        .to_rgba8();
                    self.cache = Some((i, fit(img, aw, ah)));
                }
                Ok(&self.cache.as_ref().expect("just set").1)
            }
        }
    }
}

/// All frames of an APNG / GIF, or the single frame of a plain PNG.
fn decode_all(bytes: &[u8]) -> Result<Vec<RgbaImage>> {
    let collect = |f: image::Frames| -> Result<Vec<RgbaImage>> { Ok(f.collect_frames()?.into_iter().map(|f| f.into_buffer()).collect()) };
    if bytes.starts_with(b"GIF") {
        return collect(image::codecs::gif::GifDecoder::new(Cursor::new(bytes))?.into_frames());
    }
    let d = image::codecs::png::PngDecoder::new(Cursor::new(bytes))?;
    if d.is_apng()? {
        return collect(d.apng()?.into_frames());
    }
    Ok(vec![image::load_from_memory_with_format(bytes, image::ImageFormat::Png)?.to_rgba8()])
}

/// Frames should be exactly area-sized; otherwise stretch (like the preview does).
fn fit(img: RgbaImage, w: u32, h: u32) -> Vec<u8> {
    if img.dimensions() == (w, h) {
        img.into_raw()
    } else {
        image::imageops::resize(&img, w, h, image::imageops::FilterType::Nearest).into_raw()
    }
}
