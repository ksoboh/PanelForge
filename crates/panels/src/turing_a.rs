//! Turing Smart Screen 3.5" "revision A" (also sold as "USB35INCHIPS"/UsbMonitor).
//!
//! Protocol ported from mathoudebine/turing-smart-screen-python,
//! `library/lcd/lcd_comm_rev_a.py` (GPL-3.0, (c) Matthieu Houdebine and contributors).
//! Serial 115200 8N1 with RTS/CTS; 6-byte commands packing x,y,ex,ey (10/10/10/12 bits)
//! + command id; bitmaps are RGB565 little-endian, sent in chunks of `width * 8` bytes.

use crate::Orientation;
use anyhow::{anyhow, bail, Context, Result};
use panelforge_core::{Panel, Rect};
use serialport::{ClearBuffer, FlowControl, SerialPort, UsbPortInfo};
use std::io::Write;
use std::time::Duration;

const SERIAL: &str = "USB35INCHIPSV2";
const VID: u16 = 0x1a86;
const PID: u16 = 0x5722;

const SCREEN_OFF: u8 = 108;
const SCREEN_ON: u8 = 109;
const SET_BRIGHTNESS: u8 = 110;
const SET_ORIENTATION: u8 = 121;
const DISPLAY_BITMAP: u8 = 197;
const HELLO: u8 = 69;

pub(crate) fn matches(u: &UsbPortInfo) -> bool {
    u.serial_number.as_deref() == Some(SERIAL) || (u.vid == VID && u.pid == PID)
}

pub struct TuringRevA {
    port: Box<dyn SerialPort>,
    pub port_name: String,
    /// native (portrait) size, from the HELLO answer
    native: (u32, u32),
    orientation: Orientation,
    pub model: &'static str,
}

impl TuringRevA {
    /// Open the screen. `port` = "COM3", or None / "auto" to find it by VID/PID/serial.
    pub fn open(port: Option<&str>, orientation: Orientation) -> Result<Self> {
        let port_name = match port.filter(|p| !p.eq_ignore_ascii_case("auto")) {
            Some(p) => p.to_string(),
            None => crate::detect()
                .into_iter()
                .find(|d| d.kind == "turing-a")
                .map(|d| d.port)
                .ok_or_else(|| anyhow!("no Turing 3.5\" rev A screen found (USB 1A86:5722); is it plugged in?"))?,
        };
        let port = serialport::new(&port_name, 115_200)
            .flow_control(FlowControl::Hardware)
            .timeout(Duration::from_secs(1))
            .open()
            .map_err(|e| {
                anyhow!(
                    "cannot open {port_name}: {e}. Another app probably holds the screen: \
                     turn off AIDA64's LCD output (Preferences > LCD), close InfoPanel / the vendor app, then retry"
                )
            })?;
        let mut s = Self { port, port_name, native: (320, 480), orientation, model: "Turing 3.5\"" };
        s.hello()?;
        s.port.set_timeout(Duration::from_secs(5))?; // long bitmap writes under RTS/CTS
        s.set_orientation(orientation)?;
        Ok(s)
    }

    /// Ask the model. The original Turing 3.5" doesn't answer (1 s timeout), clones answer 6 bytes.
    fn hello(&mut self) -> Result<()> {
        self.port.write_all(&[HELLO; 6])?;
        let mut buf = [0u8; 6];
        let got = read_up_to(&mut *self.port, &mut buf);
        self.port.clear(ClearBuffer::Input).ok();
        (self.model, self.native) = match (got, buf[0]) {
            (6, 1) if buf.iter().all(|b| *b == 1) => ("UsbMonitor 3.5\"", (320, 480)),
            (6, 2) if buf.iter().all(|b| *b == 2) => ("UsbMonitor 5\"", (480, 800)),
            (6, 3) if buf.iter().all(|b| *b == 3) => ("UsbMonitor 7\"", (600, 1024)),
            _ => ("Turing 3.5\"", (320, 480)),
        };
        Ok(())
    }

    fn send(&mut self, cmd: u8, x: u32, y: u32, ex: u32, ey: u32) -> Result<()> {
        self.port.write_all(&command(cmd, x, y, ex, ey))?;
        Ok(())
    }

    pub fn set_orientation(&mut self, o: Orientation) -> Result<()> {
        self.orientation = o;
        let (w, h) = self.size();
        let mut b = [0u8; 16];
        b[..6].copy_from_slice(&command(SET_ORIENTATION, 0, 0, 0, 0));
        b[6] = 100
            + match o {
                Orientation::Portrait => 0,
                Orientation::ReversePortrait => 1,
                Orientation::Landscape => 2,
                Orientation::ReverseLandscape => 3,
            };
        b[7..11].copy_from_slice(&[(w >> 8) as u8, w as u8, (h >> 8) as u8, h as u8]);
        self.port.write_all(&b)?;
        Ok(())
    }

}

impl Panel for TuringRevA {
    fn size(&self) -> (u32, u32) {
        let (w, h) = self.native;
        if self.orientation.is_landscape() { (h, w) } else { (w, h) }
    }

    fn draw(&mut self, rgba: &[u8], width: u32, d: Rect) -> Result<()> {
        let (pw, ph) = self.size();
        if width != pw || rgba.len() as u32 != pw * ph * 4 {
            bail!("frame is {}x{} but the screen is {pw}x{ph}", width, rgba.len() as u32 / 4 / width.max(1));
        }
        if d.w == 0 || d.h == 0 || d.x + d.w > pw || d.y + d.h > ph {
            return Ok(());
        }
        let data = rgb565le(rgba, width, d);
        self.send(DISPLAY_BITMAP, d.x, d.y, d.x + d.w - 1, d.y + d.h - 1)?;
        for chunk in data.chunks((pw * 8) as usize) {
            self.port.write_all(chunk).with_context(|| format!("writing to {}", self.port_name))?;
        }
        Ok(())
    }

    fn set_brightness(&mut self, percent: u8) -> Result<()> {
        // Screen scale: 0 = brightest, 255 = darkest.
        let level = 255 - (percent.min(100) as u32 * 255 / 100);
        self.send(SET_BRIGHTNESS, level, 0, 0, 0)
    }

    /// Rev A has real SCREEN_OFF / SCREEN_ON commands (upstream ScreenOff/ScreenOn). Off also
    /// drops the backlight to 0 so no glow is left; the caller restores brightness after on.
    fn set_power(&mut self, on: bool) -> Result<()> {
        if on {
            self.send(SCREEN_ON, 0, 0, 0, 0)
        } else {
            self.set_brightness(0)?;
            self.send(SCREEN_OFF, 0, 0, 0, 0)
        }
    }
}

fn read_up_to(port: &mut dyn SerialPort, buf: &mut [u8]) -> usize {
    let mut got = 0;
    while got < buf.len() {
        match port.read(&mut buf[got..]) {
            Ok(0) | Err(_) => break, // timeout = no answer
            Ok(n) => got += n,
        }
    }
    got
}

fn command(cmd: u8, x: u32, y: u32, ex: u32, ey: u32) -> [u8; 6] {
    [
        (x >> 2) as u8,
        (((x & 3) << 6) + (y >> 4)) as u8,
        (((y & 15) << 4) + (ex >> 6)) as u8,
        (((ex & 63) << 2) + (ey >> 8)) as u8,
        (ey & 255) as u8,
        cmd,
    ]
}

fn rgb565le(rgba: &[u8], width: u32, d: Rect) -> Vec<u8> {
    let mut out = Vec::with_capacity((d.w * d.h * 2) as usize);
    for y in d.y..d.y + d.h {
        let row = ((y * width + d.x) * 4) as usize;
        for px in rgba[row..row + (d.w * 4) as usize].chunks_exact(4) {
            let v = ((px[0] as u16 >> 3) << 11) | ((px[1] as u16 >> 2) << 5) | (px[2] as u16 >> 3);
            out.extend_from_slice(&v.to_le_bytes());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_packing_matches_python() {
        // values computed with lcd_comm_rev_a.SendCommand
        assert_eq!(command(DISPLAY_BITMAP, 0, 0, 319, 479), [0, 0, 4, 253, 223, 197]);
        assert_eq!(command(DISPLAY_BITMAP, 17, 33, 100, 200), [4, 66, 17, 144, 200, 197]);
        assert_eq!(command(SET_BRIGHTNESS, 255, 0, 0, 0), [63, 192, 0, 0, 0, 110]);
    }

    #[test]
    fn rgb565_crop() {
        // 2x2 frame: red, green / blue, white; crop the right column
        let f = [255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255];
        assert_eq!(rgb565le(&f, 2, Rect { x: 1, y: 0, w: 1, h: 2 }), vec![0xE0, 0x07, 0xFF, 0xFF]);
        assert_eq!(rgb565le(&f, 2, Rect { x: 0, y: 1, w: 1, h: 1 }), vec![0x1F, 0x00]);
    }
}
