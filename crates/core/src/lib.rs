//! Shared types every PanelForge crate builds against. Contract lives in SPEC.md.

#[derive(Debug, Clone, PartialEq)]
pub struct Reading {
    pub key: String,
    pub value: f64,
    pub unit: String,
    /// Text readings (`cpu.name`, `gpu.name`...): `Some(text)` with `value` 0.0.
    pub text: Option<String>,
}

impl Reading {
    pub fn num(key: impl Into<String>, value: f64, unit: impl Into<String>) -> Self {
        Self { key: key.into(), value, unit: unit.into(), text: None }
    }
    pub fn text(key: impl Into<String>, text: impl Into<String>) -> Self {
        Self { key: key.into(), value: 0.0, unit: String::new(), text: Some(text.into()) }
    }
}

/// A sensor provider (LibreHardwareMonitor, HWiNFO, FPS...).
/// Must not panic or block > 200 ms; a missing backing app returns an empty Vec.
pub trait Source {
    fn name(&self) -> &str;
    fn poll(&mut self) -> anyhow::Result<Vec<Reading>>;
    /// The keys the active theme uses (called before the first poll and on theme
    /// change). Sources may skip work nobody shows. Default: ignore.
    fn set_wanted(&mut self, _keys: &[String]) {}
    /// Where a key's value came from, for `panelforge --detect`
    /// (e.g. "/amdcpu/0/temperature/2 Core (Tctl/Tdie)"). Default: unknown.
    fn origin(&self, _key: &str) -> Option<String> {
        None
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

/// A screen: USB smart screen or desktop window.
pub trait Panel {
    /// Size in the current orientation.
    fn size(&self) -> (u32, u32);
    /// `rgba` is the full frame (row stride = `width * 4`); only `dirty` needs sending.
    fn draw(&mut self, rgba: &[u8], width: u32, dirty: Rect) -> anyhow::Result<()>;
    fn set_brightness(&mut self, percent: u8) -> anyhow::Result<()>;
    /// Screen off/on. Drivers override this with the screen's real off command where the
    /// protocol has one. Default: off = brightness 0, on = nothing; the caller always
    /// re-applies its brightness after `set_power(true)`, so the level comes back.
    fn set_power(&mut self, on: bool) -> anyhow::Result<()> {
        if on {
            Ok(())
        } else {
            self.set_brightness(0)
        }
    }
}
