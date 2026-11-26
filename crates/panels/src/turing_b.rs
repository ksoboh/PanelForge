//! XuanFang 3.5" "revision B" and "flagship" (backplate RGB LEDs), 320x480.
//!
//! Protocol ported from mathoudebine/turing-smart-screen-python,
//! `library/lcd/lcd_comm_rev_b.py` (GPL-3.0, (c) Matthieu Houdebine and contributors).
//! 10-byte commands: id, 8 payload bytes, id. Bitmaps are RGB565 big-endian. The screen
//! only knows portrait/landscape; reverse orientations are rotated 180 degrees in software.
//! Same USB VID/PID as the Turing rev A (1A86:5722): told apart by serial "2017-2-25".

use crate::link::{check_frame, open_serial, Link};
use crate::pixels::Img;
use crate::Orientation;
use anyhow::{bail, Result};
use panelforge_core::{Panel, Rect};
use serialport::UsbPortInfo;
use std::time::Duration;

const SERIAL: &str = "2017-2-25";

const HELLO: u8 = 0xCA;
const SET_ORIENTATION: u8 = 0xCB;
const DISPLAY_BITMAP: u8 = 0xCC;
const SET_BRIGHTNESS: u8 = 0xCE;

pub(crate) fn matches(u: &UsbPortInfo) -> bool {
    u.serial_number.as_deref() == Some(SERIAL)
}

pub struct TuringRevB {
    link: Box<dyn Link>,
    orientation: Orientation,
    /// sub-revision A11/A12: brightness 0-255 (A01/A02: on/off only)
    brightness_range: bool,
    /// sub-revision A02/A12 ("flagship", with backplate LEDs)
    pub flagship: bool,
}

impl TuringRevB {
    pub fn open(port: &str, orientation: Orientation) -> Result<Self> {
        Self::start(Box::new(open_serial(port)?), orientation)
    }

    pub(crate) fn start(link: Box<dyn Link>, orientation: Orientation) -> Result<Self> {
        let mut s = Self { link, orientation, brightness_range: false, flagship: false };
        s.hello()?;
        s.set_orientation(orientation)?;
        Ok(s)
    }

    fn cmd(&mut self, id: u8, payload: &[u8]) -> Result<()> {
        let mut b = [0u8; 10];
        b[0] = id;
        b[1..1 + payload.len()].copy_from_slice(payload);
        b[9] = id;
        self.link.send(&b)
    }

    fn hello(&mut self) -> Result<()> {
        self.cmd(HELLO, b"HELLO")?;
        let mut r = [0u8; 10];
        let n = self.link.recv(&mut r, Duration::from_secs(1));
        self.link.clear_input();
        if n == 0 {
            bail!("the screen did not answer HELLO (not a XuanFang rev B?)");
        }
        // r[6] == 0x0A, r[7] = sub-revision; anything else: upstream keeps the A01 default
        if n == 10 && r[6] == 0x0A {
            (self.brightness_range, self.flagship) = match r[7] {
                0x02 => (false, true),
                0x11 => (true, false),
                0x12 => (true, true),
                _ => (false, false),
            };
        }
        Ok(())
    }

    pub fn set_orientation(&mut self, o: Orientation) -> Result<()> {
        self.orientation = o;
        self.cmd(SET_ORIENTATION, &[o.is_landscape() as u8])
    }

    fn reverse(&self) -> bool {
        matches!(self.orientation, Orientation::ReversePortrait | Orientation::ReverseLandscape)
    }
}

impl Panel for TuringRevB {
    fn size(&self) -> (u32, u32) {
        if self.orientation.is_landscape() { (480, 320) } else { (320, 480) }
    }

    fn draw(&mut self, rgba: &[u8], width: u32, d: Rect) -> Result<()> {
        let (pw, ph) = self.size();
        if !check_frame(rgba, width, &d, (pw, ph))? {
            return Ok(());
        }
        let mut img = Img::crop(rgba, width, d);
        let (x0, y0, x1, y1) = if self.reverse() {
            img = img.rotate(180);
            (pw - d.x - d.w, ph - d.y - d.h, pw - d.x - 1, ph - d.y - 1)
        } else {
            (d.x, d.y, d.x + d.w - 1, d.y + d.h - 1)
        };
        let mut p = [0u8; 8];
        for (i, v) in [x0, y0, x1, y1].into_iter().enumerate() {
            p[i * 2..i * 2 + 2].copy_from_slice(&(v as u16).to_be_bytes());
        }
        self.cmd(DISPLAY_BITMAP, &p)?;
        for chunk in img.rgb565(true).chunks((pw * 8) as usize) {
            self.link.send(chunk)?;
        }
        std::thread::sleep(Duration::from_millis(50)); // upstream pause after each bitmap
        Ok(())
    }

    fn set_brightness(&mut self, percent: u8) -> Result<()> {
        let p = percent.min(100) as u32;
        // without the 0-255 range the screen only has on (0) / off (1)
        let level = if self.brightness_range { p * 255 / 100 } else { (p == 0) as u32 };
        self.cmd(SET_BRIGHTNESS, &[level as u8])
    }
}
