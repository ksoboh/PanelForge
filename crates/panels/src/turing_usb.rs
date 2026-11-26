//! Turing Smart Screen hardware rev 1.x over raw USB (not a COM port):
//! 2.8" round, 4.6", 5.2", 8.0", 8.8" (v1.x), 9.2", 12.3". USB vendor 1CBE.
//!
//! Protocol ported from mathoudebine/turing-smart-screen-python,
//! `library/lcd/lcd_comm_turing_usb.py` (GPL-3.0, (c) Matthieu Houdebine and contributors).
//! Each message is a 512-byte header (500-byte command, DES-CBC with key = IV = "slv3tuzx",
//! then bytes 510/511 = 161/26) followed by its data, written to the bulk OUT endpoint of
//! interface 0; the screen answers 512 bytes on bulk IN. Frames are whole-screen PNGs (JPEG
//! when over 1 MiB), so a dirty rect is pasted into a kept copy of the screen first.
//! The screen is portrait-native in reverse-portrait; other orientations are rotated here.
//! Needs the screen's WinUSB driver (Windows installs it from the device; no Zadig needed
//! unless the vendor app replaced it).

use crate::link::{check_frame, Link};
use crate::pixels::Img;
use crate::Orientation;
use anyhow::{anyhow, bail, Context, Result};
use des::cipher::{generic_array::GenericArray, BlockEncrypt, KeyInit};
use nusb::transfer::{Buffer, Bulk, In, Out};
use nusb::MaybeFuture;
use panelforge_core::{Panel, Rect};
use std::time::Duration;

pub const VID: u16 = 0x1cbe;
/// product id -> (name, portrait size)
pub const MODELS: &[(u16, &str, (u32, u32))] = &[
    (0x0028, "Turing 2.8\" round (USB)", (480, 480)),
    (0x0046, "Turing 4.6\"", (320, 960)),
    (0x0050, "Turing 5.2\"", (720, 1280)),
    (0x0080, "Turing 8.0\"", (800, 1280)),
    (0x0088, "Turing 8.8\" (v1.x)", (480, 1920)),
    (0x0092, "Turing 9.2\"", (462, 1920)),
    (0x0123, "Turing 12.3\"", (720, 1920)),
];

const CMD_SYNC: u8 = 10;
const CMD_BRIGHTNESS: u8 = 14;
const CMD_UPLOAD_JPEG: u8 = 101;
const CMD_UPLOAD_PNG: u8 = 102;
const DES_KEY: &[u8; 8] = b"slv3tuzx";
/// bigger uploads time out on the screen
const MAX_IMAGE_BYTES: usize = 1024 * 1024;
const TIMEOUT: Duration = Duration::from_millis(2000);

/// Turing USB screens plugged in: (product id, "usb:1cbe:XXXX"). Lists USB devices only, opens nothing.
pub(crate) fn detect() -> Vec<(u16, String)> {
    let Ok(devs) = nusb::list_devices().wait() else { return Vec::new() };
    devs.filter(|d| d.vendor_id() == VID && MODELS.iter().any(|m| m.0 == d.product_id()))
        .map(|d| (d.product_id(), format!("usb:{:04x}:{:04x}", VID, d.product_id())))
        .collect()
}

pub fn model(pid: u16) -> Option<(&'static str, (u32, u32))> {
    MODELS.iter().find(|m| m.0 == pid).map(|m| (m.1, m.2))
}

/// Bulk endpoints of interface 0. `send` = OUT, `recv` = one IN transfer, `clear_input` = drain IN.
struct UsbLink {
    out: nusb::Endpoint<Bulk, Out>,
    inp: nusb::Endpoint<Bulk, In>,
    _intf: nusb::Interface,
}

impl Link for UsbLink {
    fn send(&mut self, data: &[u8]) -> Result<()> {
        self.out.transfer_blocking(Buffer::from(data.to_vec()), TIMEOUT).into_result().context("USB write")?;
        Ok(())
    }
    fn recv(&mut self, buf: &mut [u8], timeout: Duration) -> usize {
        let mut b = self.inp.allocate(buf.len().max(512).next_multiple_of(self.inp.max_packet_size()));
        b.set_requested_len(b.capacity());
        let c = self.inp.transfer_blocking(b, timeout);
        let n = c.actual_len.min(buf.len());
        buf[..n].copy_from_slice(&c.buffer[..n]);
        n
    }
    fn clear_input(&mut self) {
        let mut b = [0u8; 512];
        for _ in 0..5 {
            if self.recv(&mut b, Duration::from_millis(100)) == 0 {
                break;
            }
        }
    }
}

pub struct TuringUsb {
    link: Box<dyn Link>,
    pub name: &'static str,
    native: (u32, u32),
    orientation: Orientation,
    /// what the screen shows, in the current orientation (upstream `current_state`)
    state: Vec<u8>,
    /// ms since local midnight, as upstream puts in every header
    clock: fn() -> u32,
}

fn ms_since_midnight() -> u32 {
    use chrono::Timelike;
    let t = chrono::Local::now().time();
    t.num_seconds_from_midnight() * 1000 + t.nanosecond() / 1_000_000 % 1000
}

impl TuringUsb {
    pub fn open(pid: u16, orientation: Orientation) -> Result<Self> {
        let (name, native) = model(pid).ok_or_else(|| anyhow!("unknown Turing USB product id {pid:04x}"))?;
        let info = nusb::list_devices()
            .wait()?
            .find(|d| d.vendor_id() == VID && d.product_id() == pid)
            .ok_or_else(|| anyhow!("{name} not found on USB"))?;
        let dev = info.open().wait().with_context(|| {
            format!("cannot open {name} over USB: close the vendor app (TURZX/UsbMonitor) and retry")
        })?;
        let intf = dev.claim_interface(0).wait().context("cannot claim the screen's USB interface 0")?;
        let eps: Vec<u8> = intf
            .descriptor()
            .map(|d| d.endpoints().filter(|e| e.transfer_type() == nusb::descriptors::TransferType::Bulk).map(|e| e.address()).collect())
            .unwrap_or_default();
        let (Some(&o), Some(&i)) = (eps.iter().find(|a| *a & 0x80 == 0), eps.iter().find(|a| *a & 0x80 != 0)) else {
            bail!("{name}: no bulk endpoints on USB interface 0");
        };
        let link = UsbLink { out: intf.endpoint(o)?, inp: intf.endpoint(i)?, _intf: intf };
        Self::start(Box::new(link), name, native, orientation, ms_since_midnight)
    }

    pub(crate) fn start(
        link: Box<dyn Link>,
        name: &'static str,
        native: (u32, u32),
        orientation: Orientation,
        clock: fn() -> u32,
    ) -> Result<Self> {
        let mut s = Self { link, name, native, orientation, state: Vec::new(), clock };
        s.set_orientation(orientation);
        s.command(CMD_SYNC, &[], &[])?;
        Ok(s)
    }

    pub fn set_orientation(&mut self, o: Orientation) {
        self.orientation = o;
        let (w, h) = self.size();
        self.state = vec![0; (w * h * 4) as usize]; // transparent black, like upstream
    }

    /// upstream `write_to_device(encrypt_command_packet(header) + data)`; returns the answer
    fn command(&mut self, id: u8, args: &[u8], data: &[u8]) -> Result<Vec<u8>> {
        let mut msg = header(id, args, (self.clock)()).to_vec();
        msg.extend_from_slice(data);
        self.link.send(&msg)?;
        let mut r = vec![0u8; 512];
        let n = self.link.recv(&mut r, TIMEOUT);
        r.truncate(n);
        self.link.clear_input();
        Ok(r)
    }
}

/// `encrypt_command_packet(build_command_packet_header(id))` with `args` from byte 8 on.
fn header(id: u8, args: &[u8], ms: u32) -> [u8; 512] {
    let mut p = [0u8; 504]; // 500 bytes, zero-padded to the DES block size
    p[0] = id;
    p[2] = 0x1A;
    p[3] = 0x6D;
    p[4..8].copy_from_slice(&ms.to_le_bytes());
    p[8..8 + args.len()].copy_from_slice(args);
    let des = des::Des::new(GenericArray::from_slice(DES_KEY));
    let mut prev = *DES_KEY; // CBC, IV = key
    for block in p.chunks_mut(8) {
        block.iter_mut().zip(prev).for_each(|(b, v)| *b ^= v);
        des.encrypt_block(GenericArray::from_mut_slice(block));
        prev.copy_from_slice(block);
    }
    let mut out = [0u8; 512];
    out[..504].copy_from_slice(&p);
    out[510] = 161;
    out[511] = 26;
    out
}

fn png_rgba(img: &Img) -> Result<Vec<u8>> {
    let mut buf = Vec::new();
    let mut e = png::Encoder::new(&mut buf, img.w, img.h);
    e.set_color(png::ColorType::Rgba);
    e.set_depth(png::BitDepth::Eight);
    e.set_compression(png::Compression::High); // upstream compress_level=9
    e.write_header()?.write_image_data(&img.px)?;
    Ok(buf)
}

/// upstream `_encode_jpeg_under_limit`: quality 90 down by 5 (then 1 below 10) until it fits.
fn jpeg_under_limit(img: &Img) -> Result<Vec<u8>> {
    let mut q: i32 = 90;
    while q >= 1 {
        let mut buf = Vec::new();
        let mut e = jpeg_encoder::Encoder::new(&mut buf, q as u8);
        e.set_sampling_factor(jpeg_encoder::SamplingFactor::R_4_2_0);
        e.encode(&img.px, img.w as u16, img.h as u16, jpeg_encoder::ColorType::Rgba)?;
        if buf.len() <= MAX_IMAGE_BYTES {
            return Ok(buf);
        }
        q -= if q > 10 { 5 } else { 1 };
    }
    bail!("frame does not fit in {MAX_IMAGE_BYTES} bytes even as JPEG")
}

impl Panel for TuringUsb {
    fn size(&self) -> (u32, u32) {
        let (w, h) = self.native;
        if self.orientation.is_landscape() { (h, w) } else { (w, h) }
    }

    fn draw(&mut self, rgba: &[u8], width: u32, d: Rect) -> Result<()> {
        let (pw, ph) = self.size();
        if !check_frame(rgba, width, &d, (pw, ph))? {
            return Ok(());
        }
        for y in d.y..d.y + d.h {
            let i = ((y * width + d.x) * 4) as usize;
            let n = (d.w * 4) as usize;
            self.state[i..i + n].copy_from_slice(&rgba[i..i + n]);
        }
        let full = Img { w: pw, h: ph, px: self.state.clone() };
        let deg = match self.orientation {
            Orientation::Landscape => 270,
            Orientation::ReverseLandscape => 90,
            Orientation::Portrait => 180,
            Orientation::ReversePortrait => 0,
        };
        let img = full.rotate(deg);
        let png = png_rgba(&img)?;
        let (id, data) = if png.len() <= MAX_IMAGE_BYTES { (CMD_UPLOAD_PNG, png) } else { (CMD_UPLOAD_JPEG, jpeg_under_limit(&img)?) };
        self.command(id, &(data.len() as u32).to_be_bytes(), &data)?;
        Ok(())
    }

    fn set_brightness(&mut self, percent: u8) -> Result<()> {
        self.command(CMD_BRIGHTNESS, &[(percent.min(100) as u32 * 102 / 100) as u8], &[])?;
        Ok(())
    }

    /// No real off command (upstream): ScreenOff = Clear (blank PNG) + brightness 0; on = brightness,
    /// which the app re-applies. The kept screen copy stays, so the next draw sends it all again.
    fn set_power(&mut self, on: bool) -> Result<()> {
        if on {
            return Ok(());
        }
        let (w, h) = self.native;
        let blank = png_rgba(&Img { w, h, px: vec![0; (w * h * 4) as usize] })?;
        self.command(CMD_UPLOAD_PNG, &(blank.len() as u32).to_be_bytes(), &blank)?;
        self.set_brightness(0)
    }
}

#[cfg(test)]
pub(crate) fn test_header(id: u8, args: &[u8], ms: u32) -> [u8; 512] {
    header(id, args, ms)
}
