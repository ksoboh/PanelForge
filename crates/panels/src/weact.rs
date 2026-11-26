//! WeAct Studio Display FS V1: 3.5" (320x480) and 0.96" (80x160).
//!
//! Protocol ported from mathoudebine/turing-smart-screen-python,
//! `library/lcd/lcd_comm_weact_a.py` and `lcd_comm_weact_b.py`
//! (GPL-3.0, (c) Matthieu Houdebine and contributors). Both models speak the same protocol:
//! commands end with 0x0A, coordinates are little-endian u16, bitmaps RGB565 little-endian,
//! and the screen rotates itself.
//! Both use USB 1A86:FE0C; the serial number prefix tells them apart ("AB" = 3.5", "AD" = 0.96").
//! Upstream also accepts any port whose serial starts with AB/AD; we require the VID/PID too,
//! so other USB-serial adapters (FTDI serials often start with "A") are never opened.

use crate::link::{check_frame, open_serial, Link};
use crate::Orientation;
use anyhow::Result;
use panelforge_core::{Panel, Rect};
use serialport::UsbPortInfo;
use std::time::Duration;

const SET_ORIENTATION: u8 = 0x02;
const SET_BRIGHTNESS: u8 = 0x03;
const SET_BITMAP: u8 = 0x05;
const ENABLE_HUMITURE_REPORT: u8 = 0x06;
const FREE: u8 = 0x07;
const SYSTEM_VERSION: u8 = 0x42;
const READ: u8 = 0x80;
const END: u8 = 0x0A;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WeActModel {
    /// FS V1 3.5", 320x480
    A,
    /// FS V1 0.96", 80x160
    B,
}

impl WeActModel {
    fn native(self) -> (u32, u32) {
        match self {
            Self::A => (320, 480),
            Self::B => (80, 160),
        }
    }
}

pub(crate) fn matches(u: &UsbPortInfo) -> Option<WeActModel> {
    if (u.vid, u.pid) != (0x1a86, 0xfe0c) {
        return None;
    }
    Some(if u.serial_number.as_deref().is_some_and(|s| s.starts_with("AD")) { WeActModel::B } else { WeActModel::A })
}

pub struct WeAct {
    link: Box<dyn Link>,
    pub model: WeActModel,
    orientation: Orientation,
    /// firmware version from the screen, if it answered
    pub version: Option<String>,
}

impl WeAct {
    pub fn open(model: WeActModel, port: &str, orientation: Orientation) -> Result<Self> {
        Self::start(Box::new(open_serial(port)?), model, orientation)
    }

    pub(crate) fn start(link: Box<dyn Link>, model: WeActModel, orientation: Orientation) -> Result<Self> {
        let mut s = Self { link, model, orientation, version: None };
        s.link.clear_input();
        s.link.send(&[SYSTEM_VERSION | READ, END])?;
        let mut r = [0u8; 19];
        if s.link.recv(&mut r, Duration::from_secs(1)) == 19 {
            s.version = Some(String::from_utf8_lossy(&r[1..9]).trim().to_string());
        }
        s.link.clear_input();
        s.set_orientation(orientation)?;
        Ok(s)
    }

    pub fn set_orientation(&mut self, o: Orientation) -> Result<()> {
        self.orientation = o;
        // upstream sends its Orientation enum value
        let v = match o {
            Orientation::Portrait => 0,
            Orientation::ReversePortrait => 1,
            Orientation::Landscape => 2,
            Orientation::ReverseLandscape => 3,
        };
        self.link.send(&[SET_ORIENTATION, v, END])
    }
}

impl Panel for WeAct {
    fn size(&self) -> (u32, u32) {
        let (w, h) = self.model.native();
        if self.orientation.is_landscape() { (h, w) } else { (w, h) }
    }

    fn draw(&mut self, rgba: &[u8], width: u32, d: Rect) -> Result<()> {
        let (pw, _) = self.size();
        if !check_frame(rgba, width, &d, self.size())? {
            return Ok(());
        }
        let mut b = vec![SET_BITMAP];
        for v in [d.x, d.y, d.x + d.w - 1, d.y + d.h - 1] {
            b.extend_from_slice(&(v as u16).to_le_bytes());
        }
        b.push(END);
        self.link.send(&b)?;
        let data = crate::pixels::Img::crop(rgba, width, d).rgb565(false);
        for chunk in data.chunks((pw * 4) as usize) {
            self.link.send(chunk)?;
        }
        Ok(())
    }

    fn set_brightness(&mut self, percent: u8) -> Result<()> {
        let level = (percent.min(100) as u32 * 255 / 100) as u8;
        let ms = 1000u16.to_le_bytes(); // fade time
        self.link.send(&[SET_BRIGHTNESS, level, ms[0], ms[1], END])
    }

    /// upstream ScreenOff: brightness 0, (3.5" only) sensor reports off, then FREE.
    /// ScreenOn only restores brightness, which the app does after `set_power(true)`.
    fn set_power(&mut self, on: bool) -> Result<()> {
        if on {
            return Ok(());
        }
        self.set_brightness(0)?;
        if self.model == WeActModel::A {
            self.link.send(&[ENABLE_HUMITURE_REPORT, 0, 0, END])?;
        }
        self.link.send(&[FREE, END])
    }
}
