//! Kipye Qiye Smart Display 3.5" ("revision D"), 320x480.
//!
//! Protocol ported from mathoudebine/turing-smart-screen-python,
//! `library/lcd/lcd_comm_rev_d.py` (GPL-3.0, (c) Matthieu Houdebine and contributors).
//! Commands are 'C'/'D'/'A'-prefixed byte strings; a bitmap is BLOCKWRITE (x0 x1 y0 y1,
//! big-endian u16), INTOPICMODE, RGB565 big-endian in 63-byte lines each prefixed 0x50,
//! OUTPICMODE. The screen rotates 180 degrees itself; landscape is rotated here.

use crate::link::{check_frame, open_serial, Link};
use crate::pixels::Img;
use crate::Orientation;
use anyhow::Result;
use panelforge_core::{Panel, Rect};
use serialport::UsbPortInfo;

const SETORG: &[u8] = &[67, 72, 0, 0];
const SET180: &[u8] = &[67, 71, 0, 0];
const SETBL: &[u8] = &[67, 67];
const BLOCKWRITE: &[u8] = &[67, 65];
const INTOPICMODE: &[u8] = &[68, 0, 0, 0];
const OUTPICMODE: &[u8] = &[65, 0, 0, 0];

pub(crate) fn matches(u: &UsbPortInfo) -> bool {
    (u.vid, u.pid) == (0x454d, 0x4e41)
}

pub struct TuringRevD {
    link: Box<dyn Link>,
    orientation: Orientation,
}

impl TuringRevD {
    pub fn open(port: &str, orientation: Orientation) -> Result<Self> {
        Self::start(Box::new(open_serial(port)?), orientation)
    }

    pub(crate) fn start(link: Box<dyn Link>, orientation: Orientation) -> Result<Self> {
        let mut s = Self { link, orientation };
        s.set_orientation(orientation)?;
        Ok(s)
    }

    /// upstream `SendCommand` -> `WriteData`, which drops whatever the screen answered
    fn cmd(&mut self, cmd: &[u8], payload: &[u8]) -> Result<()> {
        self.link.send(&[cmd, payload].concat())?;
        self.link.clear_input();
        Ok(())
    }

    pub fn set_orientation(&mut self, o: Orientation) -> Result<()> {
        self.orientation = o;
        let reverse = matches!(o, Orientation::ReversePortrait | Orientation::ReverseLandscape);
        self.cmd(if reverse { SET180 } else { SETORG }, &[])
    }
}

impl Panel for TuringRevD {
    fn size(&self) -> (u32, u32) {
        if self.orientation.is_landscape() { (480, 320) } else { (320, 480) }
    }

    fn draw(&mut self, rgba: &[u8], width: u32, d: Rect) -> Result<()> {
        if !check_frame(rgba, width, &d, self.size())? {
            return Ok(());
        }
        let mut img = Img::crop(rgba, width, d);
        let (x0, y0, x1, y1) = if self.orientation.is_landscape() {
            img = img.rotate(270);
            (320 - d.y - d.h, d.x, 320 - d.y - 1, d.x + d.w - 1)
        } else {
            (d.x, d.y, d.x + d.w - 1, d.y + d.h - 1)
        };
        let mut p = Vec::with_capacity(8);
        for v in [x0, x1, y0, y1] {
            p.extend_from_slice(&(v as u16).to_be_bytes());
        }
        self.cmd(BLOCKWRITE, &p)?;
        self.cmd(INTOPICMODE, &[])?;
        for chunk in img.rgb565(true).chunks(63) {
            self.link.send(&[&[0x50], chunk].concat())?;
        }
        self.cmd(OUTPICMODE, &[])
    }

    fn set_brightness(&mut self, percent: u8) -> Result<()> {
        let level = (percent.min(100) as u16 * 5).to_be_bytes();
        // upstream sends it twice
        self.cmd(SETBL, &level)?;
        self.cmd(SETBL, &level)
    }
}
