//! Turing Smart Screen "revision C": 2.1" round / 2.8" (480x480), 5" (480x800), 8.8" (480x1920).
//!
//! Protocol ported from mathoudebine/turing-smart-screen-python,
//! `library/lcd/lcd_comm_rev_c.py` (GPL-3.0, (c) Matthieu Houdebine and contributors).
//! The screen boots "asleep" on one USB id; opening that port wakes it and it comes back
//! as a different serial port. Every message is padded to a multiple of 250 bytes.
//! Full frames are BGRA; partial updates are row records (3-byte address, 2-byte width,
//! pixels) in BGR, or BGRA on 5"/8.8" with ROM > 88. The panel is landscape-native on
//! 2.1"/5" and portrait-native (reverse portrait) on 8.8"; other orientations are rotated here.

use crate::link::{check_frame, open_serial, Link};
use crate::pixels::Img;
use crate::Orientation;
use anyhow::{anyhow, bail, Result};
use panelforge_core::{Panel, Rect};
use serialport::{SerialPortType, UsbPortInfo};
use std::time::Duration;

const HELLO: &[u8] = &[0x01, 0xef, 0x69, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0xc5, 0xd3];
const OPTIONS: &[u8] = &[0x7d, 0xef, 0x69, 0x00, 0x00, 0x00, 0x05, 0x00, 0x00, 0x00, 0x2d];
const SET_BRIGHTNESS: &[u8] = &[0x7b, 0xef, 0x69, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00];
const STOP_VIDEO: &[u8] = &[0x79, 0xef, 0x69, 0x00, 0x00, 0x00, 0x01];
const STOP_MEDIA: &[u8] = &[0x96, 0xef, 0x69, 0x00, 0x00, 0x00, 0x01];
const TURNOFF: &[u8] = &[0x83, 0xef, 0x69, 0x00, 0x00, 0x00, 0x01];
const QUERY_STATUS: &[u8] = &[0xcf, 0xef, 0x69, 0x00, 0x00, 0x00, 0x01];
const PRE_UPDATE_BITMAP: &[u8] = &[0x86, 0xef, 0x69, 0x00, 0x00, 0x00, 0x01];
const START_DISPLAY_BITMAP: u8 = 0x2c;
const UPDATE_BITMAP: &[u8] = &[0xcc, 0xef, 0x69, 0x00];
const DISPLAY_BITMAP: &[u8] = &[0xc8, 0xef, 0x69, 0x00];
/// upstream reads (and ignores) up to 1024 status bytes after frames, with pyserial's 1 s timeout
const STATUS_READ: usize = 1024;
const READ_TIMEOUT: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RevCModel {
    /// 2.1" round and 2.8", 480x480
    Inch2,
    /// 5", 480x800
    Inch5,
    /// 8.8", 480x1920
    Inch8_8,
}

impl RevCModel {
    pub const ALL: [RevCModel; 3] = [Self::Inch2, Self::Inch5, Self::Inch8_8];

    /// upstream `display_width, display_height` (portrait)
    fn native(self) -> (u32, u32) {
        match self {
            Self::Inch2 => (480, 480),
            Self::Inch5 => (480, 800),
            Self::Inch8_8 => (480, 1920),
        }
    }
    pub fn kind(self) -> &'static str {
        match self {
            Self::Inch2 => "turing-c-2.1",
            Self::Inch5 => "turing-c-5",
            Self::Inch8_8 => "turing-c-8.8",
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Inch2 => "Turing 2.1\"/2.8\" (rev C)",
            Self::Inch5 => "Turing 5\" (rev C)",
            Self::Inch8_8 => "Turing 8.8\" (rev C)",
        }
    }
    fn display_bitmap_size(self) -> [u8; 2] {
        match self {
            Self::Inch2 => [0x0E, 0x10],
            Self::Inch5 => [0x17, 0x70],
            Self::Inch8_8 => [0x38, 0x40],
        }
    }
    /// shortcut: model guessed from the HELLO id ("chs_5inch.dev1_rom1.87"-style); upstream takes
    /// the size from the theme instead. Upgrade when real ids from 2.1"/8.8" owners are known.
    fn from_hello(id: &str) -> Option<Self> {
        let id = id.to_ascii_lowercase();
        if id.contains("88inch") || id.contains("8.8") {
            Some(Self::Inch8_8)
        } else if ["21inch", "28inch", "2inch", "2.1", "2.8"].iter().any(|s| id.contains(s)) {
            Some(Self::Inch2)
        } else if id.contains("5inch") {
            Some(Self::Inch5)
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum State {
    /// boot id; the model is known from its serial number when it has one
    Asleep(Option<RevCModel>),
    Awake,
}

/// Same ids as upstream `auto_detect_com_port` / `_get_awake_com_port`.
pub(crate) fn matches(u: &UsbPortInfo) -> Option<State> {
    match u.serial_number.as_deref() {
        // shortcut: USB7INCH taken as the 5" (the only rev C size without its own boot serial)
        Some("USB7INCH") => return Some(State::Asleep(Some(RevCModel::Inch5))),
        Some("CT21INCH") => return Some(State::Asleep(Some(RevCModel::Inch2))),
        Some("CT88INCH") => return Some(State::Asleep(Some(RevCModel::Inch8_8))),
        Some("20080411") => return Some(State::Awake),
        _ => {}
    }
    match (u.vid, u.pid) {
        (0x1a86, 0xca21) => Some(State::Asleep(None)),
        (0x0525, 0xa4a7) | (0x1d6b, 0x0121) | (0x1d6b, 0x0106) => Some(State::Awake),
        _ => None,
    }
}

fn awake_port() -> Option<String> {
    serialport::available_ports().unwrap_or_default().into_iter().find_map(|p| match &p.port_type {
        SerialPortType::UsbPort(u) if matches(u) == Some(State::Awake) => Some(p.port_name),
        _ => None,
    })
}

pub struct TuringRevC {
    link: Box<dyn Link>,
    pub model: RevCModel,
    orientation: Orientation,
    rom_version: u32,
    count: u32,
}

impl TuringRevC {
    /// `port` = the asleep or awake port `detect()` found (or the user's); `model` None = from HELLO.
    pub fn open(model: Option<RevCModel>, port: &str, orientation: Orientation) -> Result<Self> {
        let port = match awake_port() {
            Some(p) => p,
            None => wake(port)?,
        };
        Self::start(Box::new(open_serial(&port)?), model, orientation)
    }

    pub(crate) fn start(link: Box<dyn Link>, model: Option<RevCModel>, orientation: Orientation) -> Result<Self> {
        let mut s = Self { link, model: model.unwrap_or(RevCModel::Inch5), orientation, rom_version: 87, count: 0 };
        let id = s.hello()?;
        s.model = model.or_else(|| RevCModel::from_hello(&id)).ok_or_else(|| {
            anyhow!(
                "rev C screen answered '{id}' and its size is unknown: set panel = \"turing-c-2.1\", \
                 \"turing-c-5\" or \"turing-c-8.8\" in config.toml"
            )
        })?;
        s.screen_on()?;
        s.set_orientation(orientation)?;
        Ok(s)
    }

    /// upstream ScreenOn: stop the screen's own video/media playback (it never sends TURNON)
    fn screen_on(&mut self) -> Result<()> {
        self.send(STOP_VIDEO, &[], 0)?;
        self.send(STOP_MEDIA, &[], 0)?;
        self.read_status();
        Ok(())
    }

    /// upstream `_send_command`: cmd + payload, padded to a multiple of 250 bytes
    fn send(&mut self, cmd: &[u8], payload: &[u8], pad: u8) -> Result<()> {
        let mut m = Vec::with_capacity(cmd.len() + payload.len() + 250);
        m.extend_from_slice(cmd);
        m.extend_from_slice(payload);
        m.resize(m.len().div_ceil(250) * 250, pad);
        self.link.send(&m)
    }

    fn read_status(&mut self) {
        let mut buf = [0u8; STATUS_READ];
        self.link.recv(&mut buf, READ_TIMEOUT);
    }

    /// Returns the printable id string; sets the ROM version (default 87 like upstream).
    fn hello(&mut self) -> Result<String> {
        for attempt in 0..10 {
            if attempt > 0 {
                std::thread::sleep(Duration::from_secs(1));
            }
            self.link.clear_input();
            self.send(HELLO, &[], 0)?;
            let mut buf = [0u8; 23];
            let n = self.link.recv(&mut buf, READ_TIMEOUT);
            self.link.clear_input();
            // Python: decode(errors="ignore") then keep string.printable = drop non-ASCII / control bytes
            let id: String = buf[..n]
                .iter()
                .filter(|b| b.is_ascii_graphic() || b" \t\n\r\x0b\x0c".contains(b))
                .map(|&b| b as char)
                .collect();
            if id.starts_with("chs_") {
                self.rom_version = id
                    .split('.')
                    .nth(2)
                    .and_then(|v| v.trim().parse().ok())
                    .filter(|v| (80..=100).contains(v))
                    .unwrap_or(87);
                return Ok(id);
            }
        }
        bail!("the screen did not answer HELLO with a rev C id (unplug it, plug it back and retry)")
    }

    pub fn set_orientation(&mut self, o: Orientation) -> Result<()> {
        self.orientation = o;
        // start mode default, padding, no flip, sleep interval off
        self.send(OPTIONS, &[0, 0, 0, 0], 0)
    }

    fn full_image(&self, img: &Img) -> Vec<u8> {
        use Orientation::*;
        let deg = match (self.model, self.orientation) {
            (RevCModel::Inch8_8, Landscape) => 270,
            (RevCModel::Inch8_8, ReverseLandscape) => 90,
            (RevCModel::Inch8_8, Portrait) => 180,
            (RevCModel::Inch8_8, ReversePortrait) => 0,
            (_, Portrait) => 90,
            (_, ReversePortrait) => 270,
            (_, ReverseLandscape) => 180,
            (_, Landscape) => 0,
        };
        join_249(&img.rotate(deg).bgra())
    }

    /// upstream `_generate_update_image`: (row records + ef 69, header payload)
    fn update_image(&self, img: &Img, x: u32, y: u32) -> (Vec<u8>, Vec<u8>) {
        use Orientation::*;
        let (gw, gh) = self.size();
        let (dw, dh) = self.model.native();
        let eight = self.model == RevCModel::Inch8_8;
        let (deg, x0, y0) = match (eight, self.orientation) {
            (true, Landscape) => (270, x, gh - y - img.h),
            (true, ReverseLandscape) => (90, gw - x - img.w, y),
            // upstream uses get_height() for y0 here (an offset bug on the 8.8" in portrait): width is right
            (true, Portrait) => (180, gh - y - img.h, gw - x - img.w),
            (true, ReversePortrait) => (0, y, x),
            (false, Portrait) => (90, gw - x - img.w, y),
            (false, ReversePortrait) => (270, x, gh - y - img.h),
            (false, ReverseLandscape) => (180, gh - y - img.h, gw - x - img.w),
            (false, Landscape) => (0, y, x),
        };
        let img = img.rotate(deg);
        let (data, px) = if self.model != RevCModel::Inch2 && self.rom_version > 88 { (img.bgra(), 4) } else { (img.bgr(), 3) };
        let stride = if eight { dw } else { dh };
        let mut raw = Vec::with_capacity(data.len() + img.h as usize * 5);
        for (h, line) in data.chunks((img.w * px) as usize).enumerate() {
            raw.extend_from_slice(&((x0 + h as u32) * stride + y0).to_be_bytes()[1..]);
            raw.extend_from_slice(&(img.w as u16).to_be_bytes());
            raw.extend_from_slice(line);
        }
        let mut payload = UPDATE_BITMAP.to_vec();
        payload.extend_from_slice(&(raw.len() as u32 + 2).to_be_bytes()[1..]); // +2 for the ef 69 below
        payload.extend_from_slice(&[0, 0, 0]);
        payload.extend_from_slice(&self.count.to_be_bytes());
        if raw.len() > 250 {
            raw = join_249(&raw);
        }
        raw.extend_from_slice(&[0xef, 0x69]);
        (raw, payload)
    }
}

/// `b'\x00'.join(chunked(data, 249))`
fn join_249(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + data.len() / 249 + 1);
    for (i, c) in data.chunks(249).enumerate() {
        if i > 0 {
            out.push(0);
        }
        out.extend_from_slice(c);
    }
    out
}

/// Opening the boot port wakes the screen; it re-appears as another port (upstream `_wake_up_device`).
fn wake(port: &str) -> Result<String> {
    for _ in 0..15 {
        drop(open_serial(port));
        if let Some(p) = awake_port() {
            std::thread::sleep(Duration::from_secs(1));
            return Ok(p);
        }
        std::thread::sleep(Duration::from_secs(1));
    }
    bail!("the Turing rev C screen on {port} did not wake up after 15 s")
}

impl Panel for TuringRevC {
    fn size(&self) -> (u32, u32) {
        let (w, h) = self.model.native();
        if self.orientation.is_landscape() { (h, w) } else { (w, h) }
    }

    fn draw(&mut self, rgba: &[u8], width: u32, d: Rect) -> Result<()> {
        let (pw, ph) = self.size();
        if !check_frame(rgba, width, &d, (pw, ph))? {
            return Ok(());
        }
        let img = Img::crop(rgba, width, d);
        if d.x == 0 && d.y == 0 && d.w == pw && d.h == ph {
            self.send(PRE_UPDATE_BITMAP, &[], 0)?;
            self.send(&[START_DISPLAY_BITMAP], &[], START_DISPLAY_BITMAP)?;
            // upstream sends display_width^2 / 64 (= 3600) for every model
            let (dw, _) = self.model.native();
            let mut cmd = DISPLAY_BITMAP.to_vec();
            cmd.extend_from_slice(&self.model.display_bitmap_size());
            self.send(&cmd, &((dw * dw / 64) as u16).to_be_bytes(), 0)?;
            let data = self.full_image(&img);
            self.send(&[], &data, 0)?;
            self.read_status();
        } else {
            let (raw, payload) = self.update_image(&img, d.x, d.y);
            self.send(&[], &payload, 0)?;
            self.send(&[], &raw, 0)?;
            self.count += 1;
        }
        self.send(QUERY_STATUS, &[], 0)?;
        self.read_status();
        Ok(())
    }

    fn set_brightness(&mut self, percent: u8) -> Result<()> {
        self.send(SET_BRIGHTNESS, &[(percent.min(100) as u32 * 255 / 100) as u8], 0)
    }

    fn set_power(&mut self, on: bool) -> Result<()> {
        if on {
            return self.screen_on();
        }
        // upstream ScreenOff (stop video, stop media, TURNOFF), after brightness 0 like rev A
        self.set_brightness(0)?;
        self.screen_on()?;
        self.send(TURNOFF, &[], 0)
    }
}
