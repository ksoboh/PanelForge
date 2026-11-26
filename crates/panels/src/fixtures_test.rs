//! Simulated-panel harness: run each driver against `link::Sim` and compare the bytes it
//! would send with `fixtures/streams.txt`, made by `fixtures/gen_fixtures.py` from a hand
//! transcription of turing-smart-screen-python (PIL does the crops/rotations there).
//! Regenerate: `py -3.13 crates/panels/fixtures/gen_fixtures.py`.

use crate::link::Sim;
use crate::{Orientation, RevCModel, TuringRevB, TuringRevC, TuringRevD, TuringUsb, WeAct, WeActModel};
use panelforge_core::{Panel, Rect};

const STREAMS: &str = include_str!("../fixtures/streams.txt");
const ORIENTS: [(&str, Orientation); 4] = [
    ("portrait", Orientation::Portrait),
    ("landscape", Orientation::Landscape),
    ("reverse-portrait", Orientation::ReversePortrait),
    ("reverse-landscape", Orientation::ReverseLandscape),
];
const RECT_A: Rect = Rect { x: 5, y: 7, w: 13, h: 9 };
const RECT_B: Rect = Rect { x: 1, y: 2, w: 2, h: 2 };

fn fnv(data: &[u8]) -> u64 {
    data.iter().fold(0xcbf29ce484222325, |h, b| (h ^ *b as u64).wrapping_mul(0x100000001b3))
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

#[track_caller]
fn check(name: &str, got: &[u8]) {
    let line = STREAMS.lines().find(|l| l.split(' ').next() == Some(name)).unwrap_or_else(|| panic!("no fixture '{name}'"));
    let f: Vec<&str> = line.split(' ').collect();
    let want = (f[1].parse::<usize>().unwrap(), f[2].to_string(), f[3].to_string());
    let have = (got.len(), format!("{:016x}", fnv(got)), hex(&got[..got.len().min(32)]));
    assert_eq!(have, want, "{name}: (len, fnv, head) differ from upstream");
}

/// Same pattern as gen_fixtures.py `frame`.
fn frame((w, h): (u32, u32)) -> Vec<u8> {
    let mut v = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            v.extend_from_slice(&[((x * 7 + y * 3) & 255) as u8, (((x * 5) ^ (y * 11)) & 255) as u8, ((x + y * 13) & 255) as u8, 255]);
        }
    }
    v
}

fn draw(p: &mut dyn Panel, r: Rect) {
    let (w, h) = p.size();
    p.draw(&frame((w, h)), w, r).unwrap();
}

fn full(p: &dyn Panel) -> Rect {
    let (w, h) = p.size();
    Rect { x: 0, y: 0, w, h }
}

#[test]
fn rev_b_xuanfang() {
    let hello: &[u8] = &[0xCA, b'H', b'E', b'L', b'L', b'O', 0x0A, 0x12, 0x00, 0xCA];
    let sim = Sim::new(&[hello]);
    let mut p = TuringRevB::start(sim.link(), Orientation::Portrait).unwrap();
    check("b_open", &sim.take());
    assert!(p.flagship);
    p.set_brightness(50).unwrap();
    check("b_brightness_range", &sim.take());
    for (name, o) in ORIENTS {
        let sim = Sim::new(&[hello]);
        let mut p = TuringRevB::start(sim.link(), o).unwrap();
        sim.take();
        draw(&mut p, RECT_A);
        check(&format!("b_rect_{name}"), &sim.take());
        let r = full(&p);
        draw(&mut p, r);
        check(&format!("b_full_{name}"), &sim.take());
    }
    // sub-revision A01: brightness is on/off only
    let sim = Sim::new(&[&[0xCA, b'H', b'E', b'L', b'L', b'O', 0x0A, 0x01, 0x00, 0xCA]]);
    let mut p = TuringRevB::start(sim.link(), Orientation::Portrait).unwrap();
    sim.take();
    p.set_brightness(0).unwrap();
    p.set_brightness(50).unwrap();
    check("b_brightness_onoff", &sim.take());
    assert!(TuringRevB::start(Sim::new(&[]).link(), Orientation::Portrait).is_err(), "no HELLO answer must fail");
}

#[test]
fn rev_c() {
    let models = [("2", RevCModel::Inch2), ("5", RevCModel::Inch5), ("8.8", RevCModel::Inch8_8)];
    let sim = Sim::new(&[b"chs_5inch.dev1_rom1.87"]);
    let mut p = TuringRevC::start(sim.link(), Some(RevCModel::Inch5), Orientation::Portrait).unwrap();
    check("c_open", &sim.take());
    p.set_brightness(50).unwrap();
    check("c_brightness", &sim.take());
    for (m, model) in models {
        for rom in [87, 89] {
            for (name, o) in ORIENTS {
                let id = format!("chs_5inch.dev1_rom1.{rom}");
                let sim = Sim::new(&[id.as_bytes()]);
                let mut p = TuringRevC::start(sim.link(), Some(model), o).unwrap();
                sim.take();
                draw(&mut p, RECT_A);
                draw(&mut p, RECT_B);
                check(&format!("c{m}_rom{rom}_rects_{name}"), &sim.take());
            }
        }
        for (name, o) in ORIENTS {
            let sim = Sim::new(&[b"chs_5inch.dev1_rom1.89"]);
            let mut p = TuringRevC::start(sim.link(), Some(model), o).unwrap();
            sim.take();
            let r = full(&p);
            draw(&mut p, r);
            check(&format!("c{m}_full_{name}"), &sim.take());
        }
    }
    // size from the HELLO id when the port didn't tell; unknown id = clear error
    let p = TuringRevC::start(Sim::new(&[b"chs_88inch.dev1_rom1.90"]).link(), None, Orientation::Landscape).unwrap();
    assert_eq!((p.model, p.size()), (RevCModel::Inch8_8, (1920, 480)));
    assert!(TuringRevC::start(Sim::new(&[b"chs_xx.dev1_rom1.90"]).link(), None, Orientation::Portrait).is_err());
}

#[test]
fn rev_d_kipye() {
    for (name, o) in ORIENTS {
        let sim = Sim::new(&[]);
        let mut p = TuringRevD::start(sim.link(), o).unwrap();
        check(&format!("d_open_{name}"), &sim.take());
        draw(&mut p, RECT_A);
        check(&format!("d_rect_{name}"), &sim.take());
    }
    let sim = Sim::new(&[]);
    let mut p = TuringRevD::start(sim.link(), Orientation::Portrait).unwrap();
    sim.take();
    p.set_brightness(50).unwrap();
    check("d_brightness", &sim.take());
}

#[test]
fn weact() {
    for (m, model) in [("a", WeActModel::A), ("b", WeActModel::B)] {
        for (name, o) in ORIENTS {
            let sim = Sim::new(&[]);
            let mut p = WeAct::start(sim.link(), model, o).unwrap();
            check(&format!("weact{m}_open_{name}"), &sim.take());
            draw(&mut p, RECT_A);
            check(&format!("weact{m}_rect_{name}"), &sim.take());
        }
    }
    let sim = Sim::new(&[]);
    let mut p = WeAct::start(sim.link(), WeActModel::A, Orientation::Portrait).unwrap();
    sim.take();
    p.set_brightness(50).unwrap();
    check("weact_brightness", &sim.take());
}

#[test]
fn turing_usb() {
    const MS: u32 = 12345678;
    let sim = Sim::new(&[]);
    let mut p = TuringUsb::start(sim.link(), "8.8", (480, 1920), Orientation::Portrait, || MS).unwrap();
    check("usb_sync", &sim.take());
    p.set_brightness(50).unwrap();
    check("usb_brightness", &sim.take());
    for (name, o) in ORIENTS {
        let sim = Sim::new(&[]);
        let mut p = TuringUsb::start(sim.link(), "8.8", (480, 1920), o, || MS).unwrap();
        sim.take();
        draw(&mut p, RECT_A);
        let sent = sim.take();
        let (head, png) = sent.split_at(512);
        assert_eq!(head, crate::turing_usb::test_header(102, &(png.len() as u32).to_be_bytes(), MS), "{name} header");
        let mut dec = png::Decoder::new(std::io::Cursor::new(png)).read_info().unwrap();
        let mut px = vec![0; dec.output_buffer_size().unwrap()];
        dec.next_frame(&mut px).unwrap();
        check(&format!("usb_pixels_{name}"), &px);
    }
}

/// `set_power(false)` then `set_power(true)`, each checked against its fixture.
fn power(p: &mut dyn Panel, sim: &Sim, off: &str, on: &str) {
    sim.take();
    p.set_power(false).unwrap();
    check(off, &sim.take());
    p.set_power(true).unwrap();
    check(on, &sim.take());
}

#[test]
fn screen_power() {
    let hello: &[u8] = &[0xCA, b'H', b'E', b'L', b'L', b'O', 0x0A, 0x12, 0x00, 0xCA];
    let sim = Sim::new(&[hello]);
    power(&mut TuringRevB::start(sim.link(), Orientation::Portrait).unwrap(), &sim, "b_power_off", "b_power_on");
    let sim = Sim::new(&[b"chs_5inch.dev1_rom1.89"]);
    let mut p = TuringRevC::start(sim.link(), Some(RevCModel::Inch5), Orientation::Portrait).unwrap();
    power(&mut p, &sim, "c_power_off", "c_power_on");
    let sim = Sim::new(&[]);
    power(&mut TuringRevD::start(sim.link(), Orientation::Portrait).unwrap(), &sim, "d_power_off", "d_power_on");
    for (m, model) in [("a", WeActModel::A), ("b", WeActModel::B)] {
        let sim = Sim::new(&[]);
        let mut p = WeAct::start(sim.link(), model, Orientation::Portrait).unwrap();
        power(&mut p, &sim, &format!("weact{m}_power_off"), "weact_power_on");
    }
    // Turing USB: blank PNG (header + transparent pixels), then brightness 0; on sends nothing
    const MS: u32 = 12345678;
    let sim = Sim::new(&[]);
    let mut p = TuringUsb::start(sim.link(), "8.8", (480, 1920), Orientation::Landscape, || MS).unwrap();
    sim.take();
    p.set_power(false).unwrap();
    let sent = sim.take();
    let (clear, bright) = sent.split_at(sent.len() - 512);
    check("usb_power_off_brightness", bright);
    let (head, png) = clear.split_at(512);
    assert_eq!(head, crate::turing_usb::test_header(102, &(png.len() as u32).to_be_bytes(), MS));
    let mut dec = png::Decoder::new(std::io::Cursor::new(png)).read_info().unwrap();
    assert_eq!((dec.info().width, dec.info().height), (480, 1920), "clear frame is native portrait");
    let mut px = vec![0; dec.output_buffer_size().unwrap()];
    dec.next_frame(&mut px).unwrap();
    check("usb_clear_pixels", &px);
    p.set_power(true).unwrap();
    assert!(sim.take().is_empty());
}

#[test]
fn detection_never_claims_unknown_ports() {
    use serialport::UsbPortInfo;
    let usb = |vid, pid, serial: Option<&str>| UsbPortInfo {
        vid,
        pid,
        serial_number: serial.map(str::to_string),
        manufacturer: None,
        product: None,
    };
    let kind = |u: UsbPortInfo| crate::classify(&u).map(|k| k.0);
    assert_eq!(kind(usb(0x1a86, 0x5722, Some("USB35INCHIPSV2"))), Some("turing-a"));
    assert_eq!(kind(usb(0x1a86, 0x5722, Some("2017-2-25"))), Some("turing-b"));
    assert_eq!(kind(usb(0x1a86, 0x5722, None)), Some("turing-a"));
    assert_eq!(kind(usb(0x1a86, 0xca21, Some("CT88INCH"))), Some("turing-c-8.8"));
    assert_eq!(kind(usb(0x1a86, 0xca21, Some("CT21INCH"))), Some("turing-c-2.1"));
    assert_eq!(kind(usb(0x1a86, 0xca21, None)), Some("turing-c"));
    assert_eq!(kind(usb(0x1d6b, 0x0121, Some("20080411"))), Some("turing-c"));
    assert_eq!(kind(usb(0x454d, 0x4e41, None)), Some("turing-d"));
    assert_eq!(kind(usb(0x1a86, 0xfe0c, Some("AB1234"))), Some("weact-a"));
    assert_eq!(kind(usb(0x1a86, 0xfe0c, Some("AD1234"))), Some("weact-b"));
    // upstream would open these (serial prefix alone); we don't
    assert_eq!(kind(usb(0x0403, 0x6001, Some("AB0LXYZ"))), None);
    assert_eq!(kind(usb(0x0403, 0x6001, Some("AD0LXYZ"))), None);
    // common USB-serial chips, Arduino, etc.
    assert_eq!(kind(usb(0x1a86, 0x7523, None)), None);
    assert_eq!(kind(usb(0x2341, 0x0043, Some("USB35"))), None);
    for k in ["turing-c-2.1", "turing-c-5", "turing-c-8.8"] {
        assert!(crate::KINDS.contains(&k));
    }
}
