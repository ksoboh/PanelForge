//! Screen drivers. Core session: Turing 3.5" rev A + desktop window. Screens session:
//! every other screen turing-smart-screen-python supports (rev B/C/D, Turing USB, WeAct).
//! To add a USB screen: one module, plus one line each in `classify()` (or `detect()`)
//! and `open_detected()`. The app only calls `open()` / `detect()`.
//! Byte-stream tests against upstream: `fixtures_test.rs` + `fixtures/gen_fixtures.py`.

mod link;
mod pixels;
mod turing_a;
mod turing_b;
mod turing_c;
mod turing_d;
mod turing_usb;
mod weact;
mod window;

#[cfg(test)]
mod fixtures_test;

use anyhow::{anyhow, bail, Result};
use panelforge_core::Panel;
pub use turing_a::TuringRevA;
pub use turing_b::TuringRevB;
pub use turing_c::{RevCModel, TuringRevC};
pub use turing_d::TuringRevD;
pub use turing_usb::TuringUsb;
pub use weact::{WeAct, WeActModel};
pub use window::{Closed, WindowPanel};

/// Screen orientation, as in turing-smart-screen-python.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Orientation {
    Portrait,
    Landscape,
    ReversePortrait,
    ReverseLandscape,
}

impl Orientation {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s.trim().to_ascii_lowercase().replace(['_', ' '], "-").as_str() {
            "portrait" => Self::Portrait,
            "landscape" => Self::Landscape,
            "reverse-portrait" => Self::ReversePortrait,
            "reverse-landscape" => Self::ReverseLandscape,
            _ => return None,
        })
    }
    pub fn is_landscape(self) -> bool {
        matches!(self, Self::Landscape | Self::ReverseLandscape)
    }
}

/// A USB screen found on a serial port.
#[derive(Debug, Clone)]
pub struct Detected {
    pub kind: &'static str,
    pub port: String,
    pub description: String,
}

/// Which screen a USB serial port is, from its VID/PID/serial only (never opens the port).
/// Order matters: rev B shares rev A's VID/PID and is told apart by its serial, like upstream.
fn classify(u: &serialport::UsbPortInfo) -> Option<(&'static str, String)> {
    use turing_c::State;
    Some(if turing_b::matches(u) {
        ("turing-b", "XuanFang 3.5\" rev B / flagship".into())
    } else if turing_a::matches(u) {
        ("turing-a", "Turing 3.5\" rev A".into())
    } else if let Some(s) = turing_c::matches(u) {
        match s {
            State::Asleep(Some(m)) => (m.kind(), format!("{}, asleep", m.name())),
            State::Asleep(None) => ("turing-c", "Turing rev C, asleep".into()),
            State::Awake => ("turing-c", "Turing rev C".into()),
        }
    } else if turing_d::matches(u) {
        ("turing-d", "Kipye Qiye 3.5\" (rev D)".into())
    } else {
        match weact::matches(u)? {
            WeActModel::A => ("weact-a", "WeAct Studio FS V1 3.5\"".into()),
            WeActModel::B => ("weact-b", "WeAct Studio FS V1 0.96\"".into()),
        }
    })
}

/// Every supported USB screen currently plugged in.
pub fn detect() -> Vec<Detected> {
    let ports = serialport::available_ports().unwrap_or_default();
    let mut out = Vec::new();
    for p in ports {
        if let serialport::SerialPortType::UsbPort(u) = &p.port_type {
            if let Some((kind, name)) = classify(u) {
                out.push(Detected {
                    kind,
                    port: p.port_name.clone(),
                    description: format!(
                        "{name} (USB {:04X}:{:04X}, serial {})",
                        u.vid,
                        u.pid,
                        u.serial_number.as_deref().unwrap_or("?")
                    ),
                });
            }
        }
    }
    for (pid, port) in turing_usb::detect() {
        let name = turing_usb::model(pid).map_or("Turing USB", |m| m.0);
        out.push(Detected { kind: "turing-usb", description: format!("{name} (USB {:04X}:{pid:04X})", turing_usb::VID), port });
    }
    out
}

/// Every USB screen kind `open_detected` can drive (config `panel = "<kind>"`).
/// "turing-c" finds the rev C size by itself; the sized kinds force it.
pub const KINDS: &[&str] = &[
    "turing-a",
    "turing-b",
    "turing-c",
    "turing-c-2.1",
    "turing-c-5",
    "turing-c-8.8",
    "turing-d",
    "weact-a",
    "weact-b",
    "turing-usb",
];

/// Open a screen that `detect()` found.
pub fn open_detected(d: &Detected, orientation: Orientation) -> Result<Box<dyn Panel>> {
    let port = d.port.as_str();
    Ok(match d.kind {
        "turing-a" => Box::new(TuringRevA::open(Some(port), orientation)?),
        "turing-b" => Box::new(TuringRevB::open(port, orientation)?),
        "turing-c" => Box::new(TuringRevC::open(None, port, orientation)?),
        "turing-d" => Box::new(TuringRevD::open(port, orientation)?),
        "weact-a" => Box::new(WeAct::open(WeActModel::A, port, orientation)?),
        "weact-b" => Box::new(WeAct::open(WeActModel::B, port, orientation)?),
        "turing-usb" => {
            // port "usb:1cbe:0088" from detect(); anything else = the first Turing USB screen
            let pid = port.rsplit(':').next().and_then(|p| u16::from_str_radix(p, 16).ok());
            let pid = pid.filter(|p| turing_usb::model(*p).is_some()).or_else(|| turing_usb::detect().first().map(|d| d.0));
            Box::new(TuringUsb::open(pid.ok_or_else(|| anyhow!("no Turing USB screen found"))?, orientation)?)
        }
        k => match RevCModel::ALL.into_iter().find(|m| m.kind() == k) {
            Some(m) => Box::new(TuringRevC::open(Some(m), port, orientation)?),
            None => bail!("no driver for screen kind '{k}'"),
        },
    })
}

/// Open the USB screen from config: `kind` = "auto" or a `Detected::kind`
/// (e.g. "turing-a"), `port` = None/"auto" or e.g. "COM3". With "auto" and
/// two or more screens plugged in, the error lists them so the user can pick a port.
pub fn open(kind: &str, port: Option<&str>, orientation: Orientation) -> Result<(Box<dyn Panel>, Detected)> {
    let port = port.filter(|p| !p.is_empty() && !p.eq_ignore_ascii_case("auto"));
    let kind = if kind.is_empty() { "auto" } else { kind };
    // a configured rev C size applies to whichever rev C port shows up (asleep or awake)
    let rev_c = |k: &str| k.starts_with("turing-c");
    let forced = KINDS.iter().copied().find(|k| *k == kind);
    let found: Vec<Detected> = detect()
        .into_iter()
        .filter(|d| kind == "auto" || d.kind == kind || (rev_c(kind) && rev_c(d.kind)))
        .map(|d| Detected { kind: forced.unwrap_or(d.kind), ..d })
        .collect();
    let d = match port {
        // fixed port: trust the config's kind even if the port isn't listed as USB
        Some(p) => match found.into_iter().find(|d| d.port.eq_ignore_ascii_case(p)) {
            Some(d) => d,
            None => {
                let k = if kind == "auto" { KINDS[0] } else { KINDS.iter().copied().find(|k| *k == kind).ok_or_else(|| anyhow!("unknown panel '{kind}'; known: {}", KINDS.join(", ")))? };
                Detected { kind: k, port: p.to_string(), description: k.to_string() }
            }
        },
        None => match found.len() {
            0 => bail!("no USB screen found. Plugged in? Use --window to show the theme on a monitor"),
            1 => found.into_iter().next().expect("one"),
            n => {
                let list: Vec<String> = found.iter().map(|d| format!("  {} {}", d.port, d.description)).collect();
                bail!("{n} screens found; set `port` in config.toml to one of:
{}", list.join("
"))
            }
        },
    };
    Ok((open_detected(&d, orientation)?, d))
}
