//! SVG theme -> RGBA frame. Theme rules live in SPEC.md ("Theme format").
//!
//! How it works: the theme SVG is parsed once with roxmltree to find the live
//! parts (text with `{{...}}`, elements with `data-bind`). Each frame we splice
//! new attribute values / text into the original SVG source, parse that with
//! usvg and draw it with resvg. Re-parsing a small SVG at ~1 Hz costs a few ms
//! and keeps the source exactly as the theme author wrote it.
//!
//! Limit: bound properties must be presentation attributes (`fill="..."`), not
//! inline `style="fill:..."`, because CSS in `style` beats attributes.

mod anim;

pub use anim::{AnimMeta, Animation};
use anyhow::{bail, Context, Result};
use panelforge_core::{Reading, Rect};
use resvg::{tiny_skia, usvg};
use std::collections::{HashMap, VecDeque};
use std::fmt::Write as _;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Debug, Clone, serde::Deserialize)]
pub struct ThemeMeta {
    pub name: String,
    #[serde(default)]
    pub author: String,
    pub width: u32,
    pub height: u32,
    #[serde(default = "default_refresh")]
    pub refresh_ms: u64,
    #[serde(default)]
    pub fonts: Vec<String>,
    #[serde(default = "default_history")]
    pub history: usize,
    #[serde(default)]
    pub animation: Option<AnimMeta>,
    /// OpenRGB profile for the case lights, used when the user turns on `rgb_use_theme`
    #[serde(default)]
    pub rgb_profile: Option<String>,
}
fn default_refresh() -> u64 {
    1000
}
fn default_history() -> usize {
    60
}

/// Latest value, unit and text (for `cpu.name` etc.) per sensor key.
pub type Values = HashMap<String, (f64, String, Option<String>)>;

pub struct Renderer {
    pub meta: ThemeMeta,
    pub dir: PathBuf,
    template: Template,
    opt: usvg::Options<'static>,
    history: HashMap<String, VecDeque<f64>>,
    prev: Vec<u8>,
    /// the SVG rendered on a transparent canvas (premultiplied RGBA), redrawn by `render`
    overlay: Vec<u8>,
    anim: Option<Animation>,
    anim_on: bool,
    anim_idx: usize,
}

impl Renderer {
    /// Load `dir/theme.toml` + `dir/theme.svg` and the theme's bundled fonts.
    pub fn load(dir: &Path) -> Result<Self> {
        let toml_path = dir.join("theme.toml");
        let meta: ThemeMeta = toml::from_str(
            &std::fs::read_to_string(&toml_path).with_context(|| format!("reading {}", toml_path.display()))?,
        )
        .with_context(|| format!("parsing {}", toml_path.display()))?;
        if meta.width == 0 || meta.height == 0 || meta.width > 4096 || meta.height > 4096 {
            bail!("theme width/height must be 1..4096, got {}x{}", meta.width, meta.height);
        }
        let svg_path = dir.join("theme.svg");
        let src = std::fs::read_to_string(&svg_path).with_context(|| format!("reading {}", svg_path.display()))?;

        // Only the theme's own fonts: what the author sees is what every PC shows.
        let mut db = usvg::fontdb::Database::new();
        for f in &meta.fonts {
            let p = dir.join(f);
            db.load_font_file(&p).with_context(|| format!("loading font {}", p.display()))?;
        }
        let mut opt = usvg::Options { resources_dir: Some(dir.to_path_buf()), ..Default::default() };
        let first = db.faces().next().and_then(|f| f.families.first()).map(|f| f.0.clone());
        match first {
            Some(fam) => {
                // Unknown or generic family names fall back to the first bundled font.
                db.set_serif_family(&fam);
                db.set_sans_serif_family(&fam);
                db.set_monospace_family(&fam);
                db.set_cursive_family(&fam);
                db.set_fantasy_family(&fam);
                opt.font_family = fam;
            }
            None if src.contains("<text") => eprintln!("theme {}: no fonts listed in theme.toml, text will not render", meta.name),
            None => {}
        }
        opt.fontdb = Arc::new(db);
        let mut template = Template::parse(keep_tspan_spaces(with_arc_ids(src)?)?)?;
        template.measure_arcs(&opt);
        let anim = match &meta.animation {
            Some(m) => Some(Animation::load(dir, m, meta.width, meta.height)?),
            None => None,
        };
        Ok(Self {
            meta,
            dir: dir.to_path_buf(),
            template,
            opt,
            history: HashMap::new(),
            prev: Vec::new(),
            overlay: Vec::new(),
            anim,
            anim_on: true,
            anim_idx: 0,
        })
    }

    pub fn size(&self) -> (u32, u32) {
        (self.meta.width, self.meta.height)
    }

    /// Animation off = its first frame stays as a still background.
    pub fn set_animation(&mut self, on: bool) {
        self.anim_on = on;
    }

    /// Number of frames in the theme's animation (one loop), if it has one.
    pub fn animation_frames(&self) -> Option<usize> {
        self.anim.as_ref().map(|a| a.len())
    }

    /// Frames per second the theme asks for, if it has a running animation.
    pub fn animation_fps(&self) -> Option<f64> {
        self.anim.as_ref().filter(|a| self.anim_on && a.len() > 1).map(|a| a.fps)
    }

    /// The area the animation covers (where `next_frame` can change pixels).
    pub fn animation_area(&self) -> Option<Rect> {
        self.anim.as_ref().map(|a| a.area)
    }

    /// Advance the animation one frame and compose; same return as `render`.
    pub fn next_frame(&mut self) -> Result<(&[u8], Vec<Rect>)> {
        if self.anim_on {
            self.anim_idx = self.anim_idx.wrapping_add(1);
        }
        self.compose()
    }

    /// Every sensor key the theme uses (placeholders + data-bind), sorted.
    pub fn keys(&self) -> Vec<String> {
        let mut k: Vec<String> = self.template.binds.iter().map(|b| b.key.clone()).collect();
        for (_, t) in &self.template.texts {
            let mut rest = t.as_str();
            while let Some(i) = rest.find("{{") {
                let Some(j) = rest[i + 2..].find("}}") else { break };
                let inner = &rest[i + 2..i + 2 + j];
                k.push(inner.split(':').next().unwrap_or("").trim().to_string());
                rest = &rest[i + 2 + j + 2..];
            }
        }
        k.retain(|x| !x.is_empty());
        k.sort();
        k.dedup();
        k
    }

    /// Forget the last frame so the next render reports the whole screen dirty.
    pub fn invalidate(&mut self) {
        self.prev.clear();
    }

    /// Render one frame. Returns the full RGBA frame (opaque, row stride = width*4)
    /// and the rectangles that changed since the previous call.
    pub fn render(&mut self, readings: &[Reading]) -> Result<(&[u8], Vec<Rect>)> {
        let values = to_values(readings);
        for key in &self.template.graph_keys {
            if let Some((v, _, _)) = values.get(key) {
                let h = self.history.entry(key.clone()).or_default();
                h.push_back(*v);
                while h.len() > self.meta.history.max(2) {
                    h.pop_front();
                }
            }
        }
        let svg = self.template.apply(&values, &self.history, self.meta.history.max(2));
        let tree = usvg::Tree::from_str(&svg, &self.opt).context("rendering theme SVG")?;
        let (w, h) = self.size();
        let mut pm = tiny_skia::Pixmap::new(w, h).context("pixmap")?; // transparent
        let s = tree.size();
        let ts = tiny_skia::Transform::from_scale(w as f32 / s.width(), h as f32 / s.height());
        resvg::render(&tree, ts, &mut pm.as_mut());
        self.overlay = pm.take();
        self.compose()
    }

    /// black, then the animation frame (if any) in its area, then the SVG on top
    fn compose(&mut self) -> Result<(&[u8], Vec<Rect>)> {
        let (w, h) = self.size();
        let mut cur = vec![0u8; (w * h * 4) as usize];
        for px in cur.chunks_exact_mut(4) {
            px[3] = 255;
        }
        let idx = if self.anim_on { self.anim_idx } else { 0 };
        if let Some(a) = &mut self.anim {
            let area = a.area;
            let f = a.frame(idx)?;
            for y in 0..area.h {
                for x in 0..area.w {
                    let s = ((y * area.w + x) * 4) as usize;
                    let d = (((area.y + y) * w + area.x + x) * 4) as usize;
                    let al = f[s + 3] as u32;
                    for c in 0..3 {
                        cur[d + c] = (f[s + c] as u32 * al / 255) as u8; // straight alpha over black
                    }
                }
            }
        }
        if self.overlay.len() == cur.len() {
            for (d, o) in cur.chunks_exact_mut(4).zip(self.overlay.chunks_exact(4)) {
                let inv = 255 - o[3] as u32;
                for c in 0..3 {
                    d[c] = (o[c] as u32 + d[c] as u32 * inv / 255) as u8; // premultiplied src-over
                }
            }
        }
        let dirty = if self.prev.len() == cur.len() { diff(&self.prev, &cur, w, h) } else { vec![Rect { x: 0, y: 0, w, h }] };
        self.prev = cur;
        Ok((&self.prev, dirty))
    }
}

/// Save an opaque RGBA frame as PNG (for `--once`).
pub fn save_png(rgba: &[u8], width: u32, height: u32, path: &Path) -> Result<()> {
    let size = tiny_skia::IntSize::from_wh(width, height).context("bad size")?;
    let pm = tiny_skia::Pixmap::from_vec(rgba.to_vec(), size).context("frame size mismatch")?;
    pm.save_png(path).with_context(|| format!("writing {}", path.display()))
}

fn to_values(readings: &[Reading]) -> Values {
    let mut m = Values::new();
    for r in readings {
        // First source wins (SPEC: later sources don't override earlier keys).
        m.entry(r.key.clone()).or_insert((r.value, r.unit.clone(), r.text.clone()));
    }
    m
}

// ---------- template ----------

struct Bind {
    key: String,
    kinds: Vec<String>,
    min: f64,
    max: f64,
    /// existing attributes: name -> (value byte range, value)
    attrs: HashMap<String, (Range<usize>, String)>,
    /// where to insert attributes the element doesn't have yet (right after the tag name)
    insert_at: usize,
    /// real path length for `arc` (resvg ignores `pathLength`)
    length: Option<f64>,
    /// child elements, for `segments`
    children: Vec<Bind>,
}

struct Template {
    src: String,
    texts: Vec<(Range<usize>, String)>,
    binds: Vec<Bind>,
    graph_keys: Vec<String>,
}

impl Template {
    fn parse(src: String) -> Result<Self> {
        let doc = roxmltree::Document::parse(&src).context("theme.svg is not valid XML")?;
        let mut texts = Vec::new();
        let mut binds = Vec::new();
        for node in doc.descendants() {
            if node.is_text() {
                let t = node.text().unwrap_or("");
                if t.contains("{{") {
                    texts.push((node.range(), t.to_string()));
                }
            } else if node.is_element() {
                let Some(key) = node.attribute("data-bind") else { continue };
                let mut b = Bind::element(&node, &src);
                b.key = key.trim().to_string();
                b.kinds = node.attribute("data-kind").unwrap_or("").split_whitespace().map(String::from).collect();
                b.min = b.num_or("data-min", 0.0);
                b.max = b.num_or("data-max", 100.0);
                if b.kinds.iter().any(|k| k == "segments") {
                    b.children = node.children().filter(|c| c.is_element()).map(|c| Bind::element(&c, &src)).collect();
                }
                binds.push(b);
            }
        }
        let mut graph_keys: Vec<String> =
            binds.iter().filter(|b| b.kinds.iter().any(|k| k == "graph")).map(|b| b.key.clone()).collect();
        graph_keys.sort();
        graph_keys.dedup();
        Ok(Self { src, texts, binds, graph_keys })
    }

    /// resvg ignores `pathLength`, so measure each arc's real length once and
    /// write dashes in real units (see `arc` below).
    fn measure_arcs(&mut self, opt: &usvg::Options) {
        if !self.binds.iter().any(|b| b.kinds.iter().any(|k| k == "arc")) {
            return;
        }
        let Ok(tree) = usvg::Tree::from_str(&self.src, opt) else { return };
        for b in &mut self.binds {
            if b.kinds.iter().any(|k| k == "arc") {
                b.length = b.attr("id").and_then(|id| tree.node_by_id(id)).and_then(path_length).filter(|l| *l > 0.0);
            }
        }
    }

    fn apply(&self, vals: &Values, hist: &HashMap<String, VecDeque<f64>>, history: usize) -> String {
        let mut edits: Vec<(Range<usize>, String)> = Vec::new();
        for (r, t) in &self.texts {
            edits.push((r.clone(), xml_escape(&fill_placeholders(t, vals))));
        }
        for b in &self.binds {
            b.edits(vals, hist.get(&b.key), history, &mut edits);
        }
        edits.sort_by_key(|e| e.0.start); // stable: inserts at one spot keep their order
        let mut out = String::with_capacity(self.src.len() + 256);
        let mut pos = 0;
        for (r, s) in edits {
            out.push_str(&self.src[pos..r.start]);
            out.push_str(&s);
            pos = r.end;
        }
        out.push_str(&self.src[pos..]);
        out
    }
}

impl Bind {
    /// Attributes + insertion point of any element (key/kinds filled in by the caller).
    fn element(node: &roxmltree::Node, src: &str) -> Bind {
        let attrs = node
            .attributes()
            .filter(|a| a.namespace().is_none())
            .map(|a| (a.name().to_string(), (a.range_value(), a.value().to_string())))
            .collect();
        let start = node.range().start + 1;
        let name_len = src[start..].find(|c: char| c.is_whitespace() || c == '/' || c == '>').unwrap_or(0);
        Bind {
            key: String::new(),
            kinds: vec![],
            min: 0.0,
            max: 100.0,
            attrs,
            insert_at: start + name_len,
            length: None,
            children: vec![],
        }
    }

    fn attr(&self, n: &str) -> Option<&str> {
        self.attrs.get(n).map(|(_, v)| v.as_str())
    }
    fn num(&self, n: &str) -> f64 {
        self.attr(n).and_then(|v| v.trim().parse().ok()).unwrap_or(0.0)
    }
    fn set(&self, name: &str, value: &str, edits: &mut Vec<(Range<usize>, String)>) {
        let value = xml_escape(value).replace('"', "&quot;");
        match self.attrs.get(name) {
            Some((r, _)) => edits.push((r.clone(), value)),
            None => edits.push((self.insert_at..self.insert_at, format!(" {name}=\"{value}\""))),
        }
    }

    fn edits(&self, vals: &Values, hist: Option<&VecDeque<f64>>, history: usize, e: &mut Vec<(Range<usize>, String)>) {
        let v = vals.get(&self.key).map(|x| x.0);
        let frac = |v: f64| {
            let span = self.max - self.min;
            if span == 0.0 { 0.0 } else { ((v - self.min) / span).clamp(0.0, 1.0) }
        };
        let f = v.map(frac).unwrap_or(0.0); // missing sensor = empty bar / needle at start
        for kind in &self.kinds {
            match kind.as_str() {
                "bar-x" => self.set("width", &n(self.num("width") * f), e),
                "bar-y" => {
                    let (y, h) = (self.num("y"), self.num("height"));
                    self.set("height", &n(h * f), e);
                    self.set("y", &n(y + h * (1.0 - f)), e);
                }
                "arc" => match self.length {
                    // pathLength set to the real length too, so both readings of the SVG agree
                    Some(l) => {
                        self.set("pathLength", &n(l), e);
                        self.set("stroke-dasharray", &format!("{} {}", n(f * l), n(l * 10.0)), e);
                    }
                    None => self.set("stroke-dasharray", &format!("{} 1000", n(f * 100.0)), e), // big gap: no repeat
                },
                "rotate" => {
                    let a = self.num_or("data-from", -135.0);
                    let b = self.num_or("data-to", 135.0);
                    let rot = format!("rotate({} {} {})", n(a + f * (b - a)), n(self.num("data-cx")), n(self.num("data-cy")));
                    let t = match self.attr("transform") {
                        Some(orig) if !orig.trim().is_empty() => format!("{orig} {rot}"),
                        _ => rot,
                    };
                    self.set("transform", &t, e);
                }
                "graph" => {
                    let (w, h) = (self.num("data-w"), self.num("data-h"));
                    let step = w / (history - 1) as f64;
                    let pts: Vec<String> = match hist {
                        Some(hs) if hs.len() >= 2 => {
                            let len = hs.len();
                            // newest value at the right edge
                            hs.iter()
                                .enumerate()
                                .map(|(i, v)| {
                                    let x = w - (len - 1 - i) as f64 * step;
                                    format!("{},{}", n(x), n(h - frac(*v) * h))
                                })
                                .collect()
                        }
                        _ => vec![], // fewer than 2 samples: no line yet
                    };
                    self.set("points", &pts.join(" "), e);
                }
                "show-if" => {
                    let above = self.attr("data-above").and_then(|s| s.trim().parse::<f64>().ok());
                    let below = self.attr("data-below").and_then(|s| s.trim().parse::<f64>().ok());
                    let visible = match v {
                        Some(v) => above.is_none_or(|a| v > a) && below.is_none_or(|b| v < b),
                        None => false,
                    };
                    if !visible {
                        self.set("display", "none", e);
                    }
                }
                "color-steps" => {
                    let Some(v) = v else { continue };
                    let mut color = None;
                    let mut best = f64::NEG_INFINITY;
                    for step in self.attr("data-steps").unwrap_or("").split(',') {
                        if let Some((t, c)) = step.split_once(':') {
                            if let Ok(t) = t.trim().parse::<f64>() {
                                if v >= t && t >= best {
                                    best = t;
                                    color = Some(c.trim());
                                }
                            }
                        }
                    }
                    let Some(c) = color else { continue }; // below every step: keep the authored colour
                    // data-target="fill|stroke"; default stroke when fill="none", else fill
                    let target = match self.attr("data-target").map(str::trim) {
                        Some(t @ ("fill" | "stroke")) => t,
                        _ if self.attr("fill").is_some_and(|f| f.trim() == "none") => "stroke",
                        _ => "fill",
                    };
                    self.set(target, c, e);
                }
                "segments" => {
                    // first round(frac * n) children lit; data-on/data-off = opacity (number) or colour
                    let lit = (f * self.children.len() as f64).round() as usize;
                    let on = self.attr("data-on");
                    let off = self.attr("data-off").unwrap_or("0.15");
                    for (i, c) in self.children.iter().enumerate() {
                        let Some(v) = (if i < lit { on } else { Some(off) }) else { continue };
                        let v = v.trim();
                        if !v.is_empty() && v.chars().all(|ch| ch.is_ascii_digit() || ch == '.') {
                            c.set("opacity", v, e);
                        } else {
                            let target = match self.attr("data-target").map(str::trim) {
                                Some(t @ ("fill" | "stroke")) => t,
                                _ if c.attr("fill").is_some_and(|f| f.trim() == "none") => "stroke",
                                _ => "fill",
                            };
                            c.set(target, v, e);
                        }
                    }
                }
                "" => {}
                other => eprintln!("unknown data-kind '{other}' on data-bind=\"{}\"", self.key),
            }
        }
    }
    fn num_or(&self, n: &str, d: f64) -> f64 {
        self.attr(n).and_then(|v| v.trim().parse().ok()).unwrap_or(d)
    }
}

/// usvg drops the space at the start of a `<tspan>` that follows other text; Chrome keeps
/// one ("45<tspan> MB/s</tspan>" -> "45 MB/s"). Make that one space a no-break space so the
/// device matches the browser preview.
fn keep_tspan_spaces(src: String) -> Result<String> {
    let doc = roxmltree::Document::parse(&src).context("theme.svg is not valid XML")?;
    let mut edits = Vec::new();
    for node in doc.descendants().filter(|n| n.is_text()) {
        let Some(parent) = node.parent_element() else { continue };
        let follows_text = parent.prev_sibling().is_some_and(|p| p.descendants().any(|d| d.text().is_some_and(|t| !t.trim().is_empty())));
        if parent.tag_name().name() != "tspan" || node.prev_sibling().is_some() || !follows_text {
            continue;
        }
        let r = node.range();
        let raw = &src[r.clone()];
        let lead = raw.len() - raw.trim_start_matches([' ', '\t', '\n', '\r']).len();
        if lead > 0 && lead < raw.len() {
            edits.push((r.start..r.start + lead, "\u{a0}"));
        }
    }
    drop(doc);
    let mut out = src;
    for (r, s) in edits.into_iter().rev() {
        out.replace_range(r, s);
    }
    Ok(out)
}

/// Give every `arc` element an id so its path can be found in the usvg tree.
fn with_arc_ids(src: String) -> Result<String> {
    let doc = roxmltree::Document::parse(&src).context("theme.svg is not valid XML")?;
    let mut inserts = Vec::new();
    for (i, node) in doc.descendants().filter(|n| n.is_element()).enumerate() {
        let is_arc = node.attribute("data-kind").is_some_and(|k| k.split_whitespace().any(|k| k == "arc"));
        if is_arc && node.attribute("data-bind").is_some() && node.attribute("id").is_none() {
            let start = node.range().start + 1;
            let len = src[start..].find(|c: char| c.is_whitespace() || c == '/' || c == '>').unwrap_or(0);
            inserts.push((start + len, format!(" id=\"pf-arc-{i}\"")));
        }
    }
    drop(doc);
    let mut out = src;
    for (pos, s) in inserts.into_iter().rev() {
        out.insert_str(pos, &s);
    }
    Ok(out)
}

fn path_length(node: &usvg::Node) -> Option<f64> {
    use tiny_skia::PathSegment as S;
    match node {
        usvg::Node::Group(g) => g.children().iter().find_map(path_length),
        usvg::Node::Path(p) => {
            let (mut len, mut cur, mut start) = (0.0f64, (0.0f32, 0.0f32), (0.0f32, 0.0f32));
            let d = |a: (f32, f32), b: (f32, f32)| ((b.0 - a.0) as f64).hypot((b.1 - a.1) as f64);
            for seg in p.data().segments() {
                match seg {
                    S::MoveTo(pt) => (cur, start) = ((pt.x, pt.y), (pt.x, pt.y)),
                    S::LineTo(pt) => {
                        len += d(cur, (pt.x, pt.y));
                        cur = (pt.x, pt.y);
                    }
                    S::QuadTo(c, pt) => {
                        let c3 = |t: f32| {
                            let u = 1.0 - t;
                            (u * u * cur.0 + 2.0 * u * t * c.x + t * t * pt.x, u * u * cur.1 + 2.0 * u * t * c.y + t * t * pt.y)
                        };
                        len += (1..=32).map(|i| d(c3((i - 1) as f32 / 32.0), c3(i as f32 / 32.0))).sum::<f64>();
                        cur = (pt.x, pt.y);
                    }
                    S::CubicTo(c1, c2, pt) => {
                        let at = |t: f32| {
                            let u = 1.0 - t;
                            let (a, b, c, e) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
                            (a * cur.0 + b * c1.x + c * c2.x + e * pt.x, a * cur.1 + b * c1.y + c * c2.y + e * pt.y)
                        };
                        len += (1..=32).map(|i| d(at((i - 1) as f32 / 32.0), at(i as f32 / 32.0))).sum::<f64>();
                        cur = (pt.x, pt.y);
                    }
                    S::Close => {
                        len += d(cur, start);
                        cur = start;
                    }
                }
            }
            Some(len)
        }
        _ => None,
    }
}

/// Compact number for SVG attributes.
fn n(v: f64) -> String {
    let s = format!("{v:.3}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.to_string() }
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

// ---------- placeholders ----------

/// Replace every `{{key}}` / `{{key:format}}` in `t`.
pub fn fill_placeholders(t: &str, vals: &Values) -> String {
    let mut out = String::new();
    let mut rest = t;
    while let Some(i) = rest.find("{{") {
        out.push_str(&rest[..i]);
        let after = &rest[i + 2..];
        let Some(j) = after.find("}}") else {
            out.push_str(&rest[i..]);
            return out;
        };
        let inner = &after[..j];
        let (key, fmt) = inner.split_once(':').unwrap_or((inner, ""));
        out.push_str(&format_value(key.trim(), fmt.trim(), vals));
        rest = &after[j + 2..];
    }
    out.push_str(rest);
    out
}

/// Format one sensor value (rules shared with tools/preview, see the Themes notes):
/// numbers `[conv][.N]`, conv = `gb` `mb` (from the reading's byte unit), `ghz` (MHz/1000),
/// `k` (/1000); no `.N` = 0 decimals, or 1 with a conv. `time`/`date`/`day`: strftime
/// (optionally prefixed `time:`). `uptime`: `%d %H %M %S` on the duration. Missing -> `--`.
pub fn format_value(key: &str, fmt: &str, vals: &Values) -> String {
    let Some((v, unit, text)) = vals.get(key) else { return "--".into() };
    if let Some(t) = text {
        // text formats: `short`, `.N`, `short.N` (anything else: raw text)
        let (short, rest) = match fmt.strip_prefix("short") {
            Some(r) => (true, r),
            None => (false, fmt),
        };
        let t = if short { short_name(t) } else { t.clone() };
        return match rest.strip_prefix('.').and_then(|n| n.trim().parse::<usize>().ok()) {
            Some(n) if t.chars().count() > n => format!("{}…", t.chars().take(n).collect::<String>().trim_end()),
            _ => t,
        };
    }
    if v.is_nan() {
        return "--".into();
    }
    let fmt = fmt.strip_prefix("time:").unwrap_or(fmt);
    let clock_default = match key {
        "time" => Some("%H:%M"),
        "date" => Some("%d.%m.%Y"),
        "day" => Some("%a"),
        _ => None,
    };
    if key == "uptime" {
        return duration(*v, if fmt.is_empty() { "%H:%M" } else { fmt });
    }
    if clock_default.is_some() || fmt.contains('%') {
        let pat = if fmt.is_empty() { clock_default.unwrap_or("%H:%M") } else { fmt };
        use chrono::TimeZone;
        let Some(dt) = chrono::Local.timestamp_opt(*v as i64, 0).single() else { return "--".into() };
        let mut s = String::new();
        // write! (not to_string) so a bad pattern gives "--" instead of a panic
        return if write!(s, "{}", dt.format(pat)).is_ok() { s } else { "--".into() };
    }
    let (conv, dec) = match fmt.split_once('.') {
        Some((c, d)) => (c.trim(), d.trim().parse::<usize>().ok()),
        None => (fmt, None),
    };
    let mut v = *v;
    match conv {
        "" => {}
        "ghz" | "k" => v /= 1000.0,
        c => {
            if let (Some(to), Some(from)) = (byte_factor(c), byte_factor(unit)) {
                v = v * from / to;
            } // unknown unit: show the raw value
        }
    }
    let d = dec.unwrap_or(if conv.is_empty() { 0 } else { 1 }).min(9);
    let p = 10f64.powi(d as i32);
    let r = (v * p).round() / p; // half away from zero, like JS toFixed in the preview
    let s = format!("{r:.d$}");
    if s.trim_start_matches(['-', '0', '.']).is_empty() { s.trim_start_matches('-').to_string() } else { s }
}

/// `:short`: drop vendor and marketing words from a hardware name (same rule as the preview):
/// "NVIDIA GeForce RTX 3060" -> "RTX 3060", "Intel(R) Core(TM) i7-10700K CPU @ 3.80GHz" -> "i7-10700K".
pub fn short_name(t: &str) -> String {
    const DROP: [&str; 10] = ["nvidia", "geforce", "amd", "radeon", "intel", "corporation", "cpu", "processor", "graphics", "with"];
    let mut s = t.split('@').next().unwrap_or("").to_string();
    for m in ["(r)", "(tm)"] {
        while let Some(i) = s.to_ascii_lowercase().find(m) {
            s.replace_range(i..i + m.len(), "");
        }
    }
    s = s.replace(['®', '™'], "");
    let words: Vec<&str> = s.split_whitespace().collect();
    let mut out = Vec::new();
    for (i, w) in words.iter().enumerate() {
        let lw = w.to_ascii_lowercase();
        let n_core = lw.strip_suffix("-core").is_some_and(|d| !d.is_empty() && d.chars().all(|c| c.is_ascii_digit()));
        let next = words.get(i + 1).map(|n| n.to_ascii_lowercase()).unwrap_or_default();
        let core_before_model = lw == "core"
            && (next.starts_with("ultra") || (next.starts_with('i') && next[1..].starts_with(|c: char| c.is_ascii_digit())));
        if !(DROP.contains(&lw.as_str()) || n_core || core_before_model) {
            out.push(*w);
        }
    }
    let r = out.join(" ");
    if r.is_empty() { t.to_string() } else { r }
}

/// `%d` days, `%H` hours (total hours when there's no `%d`), `%M`, `%S`; `%-H` etc. unpadded.
fn duration(secs: f64, pat: &str) -> String {
    let t = secs.max(0.0) as u64;
    let days = pat.contains("%d") || pat.contains("%-d");
    let h = if days { t % 86400 / 3600 } else { t / 3600 };
    let (m, sec) = (t % 3600 / 60, t % 60);
    // `%-H` etc. = no zero padding (as in strftime)
    pat.replace("%-d", &(t / 86400).to_string())
        .replace("%d", &(t / 86400).to_string())
        .replace("%-H", &h.to_string())
        .replace("%H", &format!("{h:02}"))
        .replace("%-M", &m.to_string())
        .replace("%M", &format!("{m:02}"))
        .replace("%-S", &sec.to_string())
        .replace("%S", &format!("{sec:02}"))
}

/// Bytes per unit (1024-based, like Windows and LHM). `/s` suffix ignored.
fn byte_factor(unit: &str) -> Option<f64> {
    let u = unit.trim().to_ascii_lowercase();
    let u = u.strip_suffix("/s").unwrap_or(&u);
    Some(match u {
        "b" => 1.0,
        "kb" => 1024.0,
        "mb" => 1024.0 * 1024.0,
        "gb" => 1024.0 * 1024.0 * 1024.0,
        "tb" => 1024f64.powi(4),
        _ => return None,
    })
}

// ---------- dirty rectangles ----------

const TILE: u32 = 16;

/// Changed regions between two same-size RGBA frames, as 16 px tiles merged
/// into horizontal runs, then stacked vertically when runs line up.
pub fn diff(prev: &[u8], cur: &[u8], w: u32, h: u32) -> Vec<Rect> {
    let (tw, th) = (w.div_ceil(TILE), h.div_ceil(TILE));
    let dirty = |tx: u32, ty: u32| {
        let (x0, x1) = ((tx * TILE * 4) as usize, ((tx * TILE + TILE).min(w) * 4) as usize);
        (ty * TILE..(ty * TILE + TILE).min(h)).any(|y| {
            let row = (y * w * 4) as usize;
            prev[row + x0..row + x1] != cur[row + x0..row + x1]
        })
    };
    let mut rects: Vec<Rect> = Vec::new();
    for ty in 0..th {
        let y0 = ty * TILE;
        let rh = (y0 + TILE).min(h) - y0;
        let mut tx = 0;
        while tx < tw {
            if !dirty(tx, ty) {
                tx += 1;
                continue;
            }
            let start = tx;
            while tx < tw && dirty(tx, ty) {
                tx += 1;
            }
            let r = Rect { x: start * TILE, y: y0, w: (tx * TILE).min(w) - start * TILE, h: rh };
            match rects.iter_mut().find(|p| p.x == r.x && p.w == r.w && p.y + p.h == r.y) {
                Some(p) => p.h += r.h,
                None => rects.push(r),
            }
        }
    }
    rects
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn vals(items: &[(&str, f64, &str)]) -> Values {
        items.iter().map(|(k, v, u)| (k.to_string(), (*v, u.to_string(), None))).collect()
    }
    fn apply(svg: &str, v: &Values) -> String {
        Template::parse(svg.to_string()).unwrap().apply(v, &HashMap::new(), 60)
    }

    #[test]
    fn placeholder_formats() {
        let v = vals(&[("cpu.temp", 45.67, "°C"), ("ram.used", 12884901888.0, "B"), ("vram", 2048.0, "MB"), ("x", 45.0, ""), ("clk", 4525.0, "MHz"), ("rpm", 1807.0, "RPM"), ("half", 0.25, ""), ("neg", -0.2, "")]);
        assert_eq!(fill_placeholders("{{cpu.temp}}°", &v), "46°");
        assert_eq!(fill_placeholders("{{ x }}", &v), "45");
        assert_eq!(fill_placeholders("{{clk:ghz}} {{clk:ghz.2}} {{rpm:k}}", &v), "4.5 4.53 1.8");
        assert_eq!(fill_placeholders("{{half:.1}} {{neg:.0}}", &v), "0.3 0");
        assert_eq!(fill_placeholders("{{cpu.temp:.0}} {{cpu.temp:.2}}", &v), "46 45.67");
        assert_eq!(fill_placeholders("{{ram.used:gb.1}}", &v), "12.0");
        assert_eq!(fill_placeholders("{{vram:gb}}", &v), "2.0");
        assert_eq!(fill_placeholders("{{nope}} {{nope:.1}}", &v), "-- --");
        assert_eq!(fill_placeholders("a {{ unclosed", &v), "a {{ unclosed");
    }

    #[test]
    fn time_formats() {
        use chrono::TimeZone;
        let ts = chrono::Local.with_ymd_and_hms(2026, 11, 26, 9, 5, 0).unwrap().timestamp() as f64;
        let v = vals(&[("time", ts, "s"), ("date", ts, "s"), ("day", ts, "s"), ("uptime", 93784.0, "s")]);
        assert_eq!(fill_placeholders("{{time}}", &v), "09:05");
        assert_eq!(fill_placeholders("{{time:%H:%M}}|{{time:time:%M}}", &v), "09:05|05");
        assert_eq!(fill_placeholders("{{date}} {{day}}", &v), "26.11.2026 Thu");
        assert_eq!(fill_placeholders("{{uptime}}|{{uptime:%dd %H:%M:%S}}", &v), "26:03|1d 02:03:04");
        assert_eq!(fill_placeholders("{{uptime:%-Hh %Mm}}|{{uptime:%-dd %-Hh}}", &v), "26h 03m|1d 2h");
        assert_eq!(fill_placeholders("{{time:%Q}}", &v), "--"); // bad pattern, no panic
        assert_eq!(fill_placeholders("{{time:%-I:%M %P}}", &v), "9:05 am");
    }

    #[test]
    fn text_is_escaped() {
        let out = apply(r#"<svg xmlns="http://www.w3.org/2000/svg"><text>{{k}} &amp; ok</text></svg>"#, &vals(&[]));
        assert!(out.contains("<text>-- &amp; ok</text>"), "{out}");
    }

    #[test]
    fn bar_x_and_bar_y() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg"><rect data-bind="a" data-kind="bar-x" x="10" width="200" height="5"/><rect data-bind="a" data-kind="bar-y" y="100" height="50"/></svg>"#;
        let out = apply(svg, &vals(&[("a", 25.0, "%")]));
        assert!(out.contains(r#"x="10" width="50""#), "{out}");
        assert!(out.contains(r#"y="137.5" height="12.5""#), "{out}");
    }

    #[test]
    fn arc_rotate_inserts_missing_attrs() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg"><path data-bind="a" data-kind="arc" pathLength="100" d="M0 0"/><line data-bind="a" data-kind="rotate" data-from="-90" data-to="90" data-cx="5" data-cy="6" transform="translate(1 2)"/></svg>"#;
        let out = apply(svg, &vals(&[("a", 50.0, "%")]));
        assert!(out.contains(r#"<path stroke-dasharray="50 1000" data-bind"#), "{out}");
        assert!(out.contains(r#"transform="translate(1 2) rotate(0 5 6)""#), "{out}");
        let out = apply(svg, &vals(&[("a", 150.0, "%")])); // clamps
        assert!(out.contains(r#"stroke-dasharray="100 1000""#) && out.contains("rotate(90 5 6)"), "{out}");
    }

    #[test]
    fn graph_points_right_aligned() {
        let t = Template::parse(r#"<svg xmlns="http://www.w3.org/2000/svg"><polyline data-bind="a" data-kind="graph" data-w="10" data-h="10" points=""/></svg>"#.into()).unwrap();
        assert_eq!(t.graph_keys, vec!["a".to_string()]);
        let hist = HashMap::from([("a".to_string(), VecDeque::from(vec![0.0, 50.0, 100.0]))]);
        let out = t.apply(&vals(&[("a", 100.0, "%")]), &hist, 3);
        assert!(out.contains(r#"points="0,10 5,5 10,0""#), "{out}");
        let hist = HashMap::from([("a".to_string(), VecDeque::from(vec![100.0]))]);
        assert!(t.apply(&vals(&[]), &hist, 3).contains(r#"points="""#)); // < 2 samples
    }

    #[test]
    fn show_if_and_color_steps() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg"><g data-bind="t" data-kind="show-if" data-above="80"/><rect data-bind="t" data-kind="color-steps bar-x" width="100" data-steps="60:#ffcc00,80:#ff3030" fill="#00ff00"/><circle data-bind="t" data-kind="color-steps" data-steps="60:#ffcc00" stroke="#fff" fill="none"/><rect data-bind="t" data-kind="color-steps" data-target="stroke" data-steps="0:#123456" fill="#000"/></svg>"##;
        let hot = apply(svg, &vals(&[("t", 85.0, "°C")]));
        assert!(!hot.contains("display"), "{hot}");
        assert!(hot.contains(r##"fill="#ff3030""##) && hot.contains(r##"stroke="#ffcc00" fill="none""##), "{hot}");
        assert!(hot.contains(r##"<rect stroke="#123456" data-bind"##), "{hot}");
        let cool = apply(svg, &vals(&[("t", 50.0, "°C")]));
        assert!(cool.contains(r#"<g display="none""#) && cool.contains(r##"fill="#00ff00""##), "{cool}");
        assert!(apply(svg, &vals(&[])).contains(r#"<g display="none""#)); // missing sensor hides
    }

    #[test]
    fn dirty_rects() {
        let (w, h) = (64u32, 48u32);
        let a = vec![0u8; (w * h * 4) as usize];
        assert!(diff(&a, &a, w, h).is_empty());
        let mut b = a.clone();
        for (x, y) in [(1, 1), (20, 1), (20, 20), (63, 47)] {
            b[((y * w + x) * 4) as usize] = 255;
        }
        assert_eq!(
            diff(&a, &b, w, h),
            vec![Rect { x: 0, y: 0, w: 32, h: 16 }, Rect { x: 16, y: 16, w: 16, h: 16 }, Rect { x: 48, y: 32, w: 16, h: 16 }]
        );
    }

    #[test]
    fn arc_uses_real_length() {
        let dir = std::env::temp_dir().join(format!("pf-arc-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("theme.toml"), "name='t'
width=40
height=40
").unwrap();
        std::fs::write(dir.join("theme.svg"), r#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="40"><circle cx="20" cy="20" r="10" fill="none" stroke="red" pathLength="100" data-bind="a" data-kind="arc"/></svg>"#).unwrap();
        let r = Renderer::load(&dir).unwrap();
        let l = r.template.binds[0].length.unwrap();
        assert!((l - 62.83).abs() < 0.1, "{l}");
        let out = r.template.apply(&vals(&[("a", 50.0, "%")]), &HashMap::new(), 60);
        assert!(out.contains(r#"pathLength="62.83"#) && out.contains(r#"stroke-dasharray="31.4"#), "{out}");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn segments_and_text_values() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg"><g data-bind="a" data-kind="segments" data-on="#0f0" data-off="#222"><rect/><rect/><rect fill="none"/><rect/></g><g data-bind="a" data-kind="segments"><circle/><circle/></g><text>{{cpu.name}} {{cpu.name:.5}}</text></svg>"##;
        let mut v = vals(&[("a", 60.0, "%")]);
        v.insert("cpu.name".into(), (0.0, String::new(), Some("Ryzen 5 & co".into())));
        let out = apply(svg, &v);
        // round(0.6*4)=2 lit; third child has fill="none" so it gets stroke
        assert!(out.contains(r##"<rect fill="#0f0"/><rect fill="#0f0"/><rect stroke="#222" fill="none"/><rect fill="#222"/>"##), "{out}");
        // no data-on: lit children untouched; unlit get the default 0.15 opacity
        assert!(out.contains(r#"<circle/><circle opacity="0.15"/>"#), "{out}");
        assert!(out.contains("<text>Ryzen 5 &amp; co Ryzen…</text>"), "{out}"); // `.N` cuts text
    }

    fn theme_dir(name: &str, toml: &str, svg: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("pf-{name}-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("fonts")).unwrap();
        let font = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/test-theme/fonts/Roboto-Regular.ttf");
        std::fs::copy(font, dir.join("fonts/Roboto-Regular.ttf")).unwrap();
        std::fs::write(dir.join("theme.toml"), toml).unwrap();
        std::fs::write(dir.join("theme.svg"), svg).unwrap();
        dir
    }

    /// SPEC "Quality bar": everything Khalid's reference screens need, at once.
    #[test]
    fn quality_bar_features_render_fast() {
        let mut graphs = String::new();
        for i in 0..12 {
            let (x, y) = (8 + (i % 4) * 78, 300 + (i / 4) * 40);
            graphs += &format!(r##"<g transform="translate({x} {y})"><rect width="72" height="34" fill="url(#hatch)"/><polyline fill="none" stroke="#39ff14" stroke-width="1.5" filter="url(#glow)" data-bind="cpu.core{i}.load" data-kind="graph" data-w="72" data-h="34" points=""/><text x="2" y="12" font-size="11" fill="#fff">C{i} {{{{cpu.core{i}.load:.0}}}}%</text></g>"##);
        }
        let mut leds = String::new();
        for i in 0..20 {
            leds += &format!(r##"<rect x="{}" y="0" width="12" height="18" rx="2"/>"##, i * 15);
        }
        let svg = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="320" height="480" font-family="Roboto">
<defs>
  <linearGradient id="bg" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#0a1a0a"/><stop offset="1" stop-color="#000"/></linearGradient>
  <radialGradient id="dial"><stop offset="0.6" stop-color="#112211"/><stop offset="1" stop-color="#39ff14" stop-opacity="0.3"/></radialGradient>
  <filter id="glow" x="-20%" y="-20%" width="140%" height="140%"><feGaussianBlur stdDeviation="3" result="b"/><feMerge><feMergeNode in="b"/><feMergeNode in="SourceGraphic"/></feMerge></filter>
  <pattern id="hatch" width="6" height="6" patternUnits="userSpaceOnUse" patternTransform="rotate(45)"><rect width="6" height="6" fill="#050805"/><line x1="0" y1="0" x2="0" y2="6" stroke="#1d3a1d" stroke-width="2"/></pattern>
  <clipPath id="chip"><path d="M20 210 h50 l10 10 v40 h-60 z"/></clipPath>
  <mask id="fade"><rect width="320" height="480" fill="#fff"/><circle cx="160" cy="130" r="40" fill="#000"/></mask>
</defs>
<rect width="320" height="480" fill="url(#bg)"/>
<circle cx="160" cy="130" r="100" fill="url(#dial)" mask="url(#fade)"/>
<circle cx="160" cy="130" r="90" fill="none" stroke="#39ff14" stroke-width="10" pathLength="100" transform="rotate(135 160 130)" filter="url(#glow)" data-bind="cpu.temp" data-min="20" data-max="100" data-kind="arc color-steps" data-steps="80:#ff3030"/>
<line x1="160" y1="130" x2="160" y2="50" stroke="#fff" stroke-width="3" filter="url(#glow)" data-bind="cpu.load" data-kind="rotate" data-cx="160" data-cy="130"/>
<line x1="160" y1="130" x2="160" y2="70" stroke="#ff0" stroke-width="2" data-bind="gpu.load" data-kind="rotate" data-cx="160" data-cy="130"/>
<text x="160" y="140" font-size="30" fill="#39ff14" text-anchor="middle" filter="url(#glow)">{{{{cpu.temp}}}}°</text>
<g clip-path="url(#chip)"><rect x="20" y="210" width="60" height="50" fill="#333"/><rect x="20" y="210" width="60" height="50" fill="#ff5500" data-bind="gpu.temp" data-kind="bar-y"/></g>
<g transform="translate(10 275)" data-bind="ram.load" data-kind="segments" data-on="#39ff14" data-off="#0d1f0d">{leds}</g>
{graphs}
</svg>"##
        );
        let dir = theme_dir("quality", "name='q'\nwidth=320\nheight=480\nfonts=['fonts/Roboto-Regular.ttf']\n", &svg);
        let mut r = Renderer::load(&dir).unwrap();
        let mut readings = vec![
            Reading::num("cpu.temp", 65.0, "°C"),
            Reading::num("cpu.load", 40.0, "%"),
            Reading::num("gpu.load", 70.0, "%"),
            Reading::num("gpu.temp", 50.0, "°C"),
            Reading::num("ram.load", 50.0, "%"),
        ];
        let t = Instant::now();
        let frames = 10;
        for f in 0..frames {
            readings.truncate(5);
            for i in 0..12 {
                readings.push(Reading::num(format!("cpu.core{i}.load"), ((f * 7 + i * 13) % 100) as f64, "%"));
            }
            r.render(&readings).unwrap();
        }
        let per_frame = t.elapsed() / frames as u32;
        eprintln!("quality frame: {per_frame:?} per render ({})", if cfg!(debug_assertions) { "debug" } else { "release" });
        let (px, _) = r.render(&readings).unwrap();
        let at = |x: u32, y: u32| px[((y * 320 + x) * 4) as usize..((y * 320 + x) * 4 + 3) as usize].to_vec();
        assert_eq!(at(10 + 2, 275 + 9), vec![0x39, 0xff, 0x14]); // first LED lit
        assert_eq!(at(10 + 19 * 15 + 6, 275 + 9), vec![0x0d, 0x1f, 0x0d]); // last LED off
        assert_eq!(at(50, 255), vec![0xff, 0x55, 0x00]); // chip filled from the bottom, clipped
        assert_ne!(at(50, 212), vec![0xff, 0x55, 0x00]); // top half not filled (50 °C)
        assert!(r.template.binds.iter().any(|b| b.length.is_some()));
        // release budget: well under 100 ms/frame keeps 1 fps far below 1 % CPU
        let limit = if cfg!(debug_assertions) { 2000 } else { 100 };
        assert!(per_frame.as_millis() < limit, "{per_frame:?}");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn animation_under_svg_and_only_its_area_changes() {
        // 2 numbered PNG frames (red, blue) in a 4x4 area at (2,2); SVG covers the left column only
        let dir = theme_dir("anim", "name='a'\nwidth=8\nheight=8\n[animation]\nfile='frames'\narea=[2,2,4,4]\n",
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"><rect width="1" height="8" fill="#00ff00"/></svg>"##);
        std::fs::create_dir_all(dir.join("frames")).unwrap();
        for (i, c) in [(10, [255u8, 0, 0, 255]), (2, [0, 0, 255, 255])] {
            image::RgbaImage::from_pixel(4, 4, image::Rgba(c)).save(dir.join(format!("frames/{i}.png"))).unwrap();
        }
        let mut r = Renderer::load(&dir).unwrap();
        assert_eq!(r.animation_fps(), Some(6.0)); // SPEC default
        let px = |f: &[u8], x: u32, y: u32| f[((y * 8 + x) * 4) as usize..((y * 8 + x) * 4 + 3) as usize].to_vec();
        let (f, _) = r.render(&[]).unwrap();
        assert_eq!(px(f, 3, 3), vec![0, 0, 255]); // frame "2.png" sorts before "10.png"
        assert_eq!(px(f, 0, 3), vec![0, 255, 0]); // SVG on top
        assert_eq!(px(f, 7, 7), vec![0, 0, 0]);
        let (f, dirty) = r.next_frame().unwrap();
        assert_eq!(px(f, 3, 3), vec![255, 0, 0]);
        assert_eq!(dirty, vec![Rect { x: 0, y: 0, w: 8, h: 8 }]); // one 16px tile covers the tiny screen
        r.set_animation(false);
        assert_eq!(r.animation_fps(), None);
        let (f, _) = r.next_frame().unwrap();
        assert_eq!(px(f, 3, 3), vec![0, 0, 255]); // off = first frame as a still background
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn short_names_match_preview_selftest() {
        for (raw, short) in [
            ("NVIDIA GeForce RTX 3060", "RTX 3060"),
            ("AMD Ryzen 5 5600X 6-Core Processor", "Ryzen 5 5600X"),
            ("Intel(R) Core(TM) i7-10700K CPU @ 3.80GHz", "i7-10700K"),
            ("AMD Radeon RX 7800 XT", "RX 7800 XT"),
            ("Intel(R) Core(TM) Ultra 7 155H", "Ultra 7 155H"),
            ("KINGSTON SNV2S2000G", "KINGSTON SNV2S2000G"),
        ] {
            assert_eq!(short_name(raw), short, "{raw}");
        }
        let mut v = Values::new();
        v.insert("gpu.name".into(), (0.0, String::new(), Some("NVIDIA GeForce RTX 4070 Ti SUPER".into())));
        assert_eq!(fill_placeholders("{{gpu.name:short}}|{{gpu.name:short.16}}|{{gpu.name:x}}", &v), "RTX 4070 Ti SUPER|RTX 4070 Ti SUPE…|NVIDIA GeForce RTX 4070 Ti SUPER");
    }

    #[test]
    fn symbol_use_icons_render() {
        // icon set: <symbol> + <use href> (SVG2) and xlink:href (SVG1.1), recoloured via currentColor
        let dir = theme_dir("use", "name='u'
width=20
height=10
", r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="20" height="10"><defs><symbol id="chip" viewBox="0 0 10 10"><rect width="10" height="10" fill="currentColor"/></symbol></defs><use href="#chip" x="0" y="0" width="10" height="10" color="#ff0000"/><use xlink:href="#chip" x="10" y="0" width="10" height="10" color="#00ff00"/></svg>"##);
        let mut r = Renderer::load(&dir).unwrap();
        let (px, _) = r.render(&[]).unwrap();
        assert_eq!(&px[(5 * 20 + 5) * 4..(5 * 20 + 5) * 4 + 3], &[255, 0, 0]);
        assert_eq!(&px[(5 * 20 + 15) * 4..(5 * 20 + 15) * 4 + 3], &[0, 255, 0]);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn tspan_leading_space_is_kept() {
        let out = keep_tspan_spaces(r#"<svg xmlns="http://www.w3.org/2000/svg"><text>{{a}}<tspan> MB/s</tspan><tspan>x</tspan></text><text><tspan> lone</tspan></text></svg>"#.into()).unwrap();
        assert!(out.contains("<tspan>\u{a0}MB/s</tspan><tspan>x</tspan>"), "{out}");
        assert!(out.contains("<tspan> lone</tspan>"), "{out}"); // nothing before it: stays collapsed
    }

    #[test]
    fn keys_lists_everything_used() {
        let dir = theme_dir("keys", "name='k'\nwidth=10\nheight=10\n", r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><text>{{ time:%H }} {{cpu.name}}</text><rect data-bind="gpu.load" data-kind="bar-x"/></svg>"#);
        let r = Renderer::load(&dir).unwrap();
        assert_eq!(r.keys(), vec!["cpu.name", "gpu.load", "time"]);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn renders_bar_pixels() {
        let dir = std::env::temp_dir().join(format!("pf-render-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("theme.toml"), "name='t'\nwidth=10\nheight=4\n").unwrap();
        std::fs::write(dir.join("theme.svg"), r##"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="4"><rect data-bind="a" data-kind="bar-x" width="10" height="4" fill="#ff0000"/></svg>"##).unwrap();
        let mut r = Renderer::load(&dir).unwrap();
        let reading = |v| vec![Reading::num("a", v, "%")];
        let (px, dirty) = r.render(&reading(50.0)).unwrap();
        assert_eq!(&px[0..4], &[255, 0, 0, 255]); // left half red
        assert_eq!(&px[9 * 4..9 * 4 + 4], &[0, 0, 0, 255]); // right half black
        assert_eq!(dirty, vec![Rect { x: 0, y: 0, w: 10, h: 4 }]);
        assert!(r.render(&reading(50.0)).unwrap().1.is_empty());
        std::fs::remove_dir_all(&dir).ok();
    }
}
