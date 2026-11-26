//! HWiNFO source: reads HWiNFO's sensor shared memory (`Global\HWiNFO_SENS_SM2`) read-only.
//! Optional bonus only (HWiNFO's licence forbids bundling it): used silently when the
//! user already runs HWiNFO with shared memory on, never required, never prompted.
//! Works from a normal (non-admin) process; HWiNFO itself runs as admin.
//!
//! To turn it on: run HWiNFO64 ("Sensors-only" is enough) and tick
//! Sensors window > Settings (gear) > "Shared Memory Support". In the free version
//! shared memory switches itself off after 12 hours: the block's signature
//! becomes "DEAD" until the box is ticked again or HWiNFO is restarted. Pro has no limit.
//!
//! Canonical keys are picked automatically (zero-config, SPEC.md): CPU temp =
//! Tctl/Tdie (AMD) or Package (Intel); GPU = the discrete one (`dGPU`, else most
//! VRAM); drives by the letter HWiNFO prints (`[C:]`); network = the adapter with
//! the most traffic; fans from the motherboard sensor. Every reading is also
//! exposed as `hwinfo:<label>`, or `hwinfo:<sensor>/<label>` when the label is
//! used by more than one sensor.

use std::collections::{HashMap, HashSet};

use panelforge_core::{Reading, Source};

const SIG_ALIVE: u32 = u32::from_le_bytes(*b"HWiS");
const SIG_DEAD: u32 = u32::from_le_bytes(*b"DEAD");
const HEADER_LEN: usize = 44;

/// One HWiNFO reading as it sits in shared memory, before key mapping.
#[derive(Debug, Clone, PartialEq)]
pub struct RawReading {
    /// HWiNFO reading type: 1 temp, 2 volt, 3 fan, 4 current, 5 power, 6 clock, 7 usage, 8 other.
    pub kind: u32,
    pub sensor: String,
    pub label: String,
    pub unit: String,
    pub value: f64,
}

/// A detected key plus where it came from (for `panelforge --detect`).
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub key: String,
    pub value: f64,
    pub unit: String,
    /// Hardware names (`cpu.name`, `disk.c.name`...). `value` is 0.0 for these.
    pub text: Option<String>,
    pub origin: String,
}

impl Found {
    pub fn reading(&self) -> Reading {
        match &self.text {
            Some(t) => Reading::text(self.key.clone(), t.clone()),
            None => Reading::num(self.key.clone(), self.value, self.unit.clone()),
        }
    }
}

/// Parse a copy of the shared-memory block. Errors (never panics) on a bad or truncated blob.
pub fn parse(blob: &[u8]) -> anyhow::Result<Vec<RawReading>> {
    let u32_at = |o: usize| -> anyhow::Result<u32> {
        let b = blob.get(o..o + 4).ok_or_else(|| anyhow::anyhow!("truncated at {o}"))?;
        Ok(u32::from_le_bytes(b.try_into().unwrap()))
    };
    match u32_at(0)? {
        SIG_ALIVE => {}
        SIG_DEAD => anyhow::bail!("HWiNFO shared memory is switched off (free version 12 h limit?)"),
        s => anyhow::bail!("not a HWiNFO block (signature {s:#x})"),
    }
    if blob.len() < HEADER_LEN {
        anyhow::bail!("truncated header");
    }
    let (s_off, s_size, s_num) = (u32_at(20)? as usize, u32_at(24)? as usize, u32_at(28)? as usize);
    let (r_off, r_size, r_num) = (u32_at(32)? as usize, u32_at(36)? as usize, u32_at(40)? as usize);
    if s_size < 264 || r_size < 316 {
        anyhow::bail!("unexpected element sizes {s_size}/{r_size}");
    }
    let elem = |off: usize, size: usize, i: usize| -> anyhow::Result<&[u8]> {
        size.checked_mul(i)
            .and_then(|x| x.checked_add(off))
            .and_then(|s| blob.get(s..s.checked_add(size)?))
            .ok_or_else(|| anyhow::anyhow!("element {i} out of bounds"))
    };

    let mut sensors = Vec::with_capacity(s_num);
    for i in 0..s_num {
        let e = elem(s_off, s_size, i)?;
        // v2+ adds a "UTF-8" copy of the user name at 264; prefer it.
        let utf = (s_size >= 392).then(|| text_z(&e[264..392])).filter(|s| !s.is_empty());
        sensors.push(utf.unwrap_or_else(|| text_z(&e[136..264])));
    }

    let mut out = Vec::with_capacity(r_num);
    for i in 0..r_num {
        let e = elem(r_off, r_size, i)?;
        let has_utf = r_size >= 460;
        let label = has_utf.then(|| text_z(&e[316..444])).filter(|s| !s.is_empty());
        let unit = has_utf.then(|| text_z(&e[444..460])).filter(|s| !s.is_empty());
        out.push(RawReading {
            kind: u32::from_le_bytes(e[0..4].try_into().unwrap()),
            sensor: sensors.get(u32::from_le_bytes(e[4..8].try_into().unwrap()) as usize).cloned().unwrap_or_default(),
            label: label.unwrap_or_else(|| text_z(&e[140..268])),
            unit: unit.unwrap_or_else(|| text_z(&e[268..284])),
            value: f64::from_le_bytes(e[284..292].try_into().unwrap()),
        });
    }
    Ok(out)
}

/// NUL-terminated text. HWiNFO 8.60 still puts ANSI "°C" (0xB0) in its "UTF-8" unit
/// field, so invalid UTF-8 falls back to Latin-1 (right on Western code pages).
fn text_z(b: &[u8]) -> String {
    let b = &b[..b.iter().position(|&c| c == 0).unwrap_or(b.len())];
    let s = match std::str::from_utf8(b) {
        Ok(s) => s.to_string(),
        Err(_) => b.iter().map(|&c| c as char).collect(),
    };
    s.trim().to_string()
}

fn slug(s: &str) -> String {
    let mut out = String::new();
    for c in s.to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('_') {
            out.push('_');
        }
    }
    out.trim_matches('_').to_string()
}

// ':' would clash with the theme `{{key:format}}` syntax, braces with the placeholder itself.
fn clean(s: &str) -> String {
    s.replace([':', '{', '}'], "").split_whitespace().collect::<Vec<_>>().join(" ")
}

/// "dGPU [#0]: NVIDIA GeForce RTX 3060: ASUS ..." -> "NVIDIA GeForce RTX 3060".
fn second_part(name: &str) -> String {
    name.split(": ").nth(1).unwrap_or(name).trim().to_string()
}

/// "S.M.A.R.T.: KINGSTON SNV2S2000G (50026B77857E82AF) [C:]" -> ("KINGSTON SNV2S2000G", ['c']).
fn drive_info(name: &str) -> Option<(String, Vec<char>)> {
    let rest = name.strip_prefix("S.M.A.R.T.: ").or_else(|| name.strip_prefix("Drive: "))?;
    let model = rest.split(" (").next()?.split(" [").next()?.trim().to_string();
    let letters = rest.rsplit_once('[')?.1;
    let letters: Vec<char> = letters
        .split(|c: char| c == ',' || c == ']' || c.is_whitespace())
        .filter_map(|p| p.strip_suffix(':'))
        .filter(|p| p.len() == 1)
        .filter_map(|p| p.chars().next())
        .map(|c| c.to_ascii_lowercase())
        .collect();
    (!letters.is_empty()).then_some((model, letters))
}

/// Pick the canonical keys from HWiNFO's readings, then add every `hwinfo:` key.
pub fn detect(raw: &[RawReading]) -> Vec<Found> {
    let mut seen = HashSet::new();
    let mut out: Vec<Found> = Vec::new();
    let mut num = |out: &mut Vec<Found>, key: String, r: &RawReading, value: f64, unit: &str| {
        if seen.insert(key.clone()) {
            out.push(Found { key, value, unit: unit.into(), text: None, origin: format!("HWiNFO {} / {}", r.sensor, r.label) });
        }
    };
    let text = |out: &mut Vec<Found>, key: String, t: String, origin: &str| {
        if !t.is_empty() && !out.iter().any(|f| f.key == key) {
            out.push(Found { key, value: 0.0, unit: String::new(), text: Some(t), origin: format!("HWiNFO sensor \"{origin}\"") });
        }
    };
    let in_sensor = |pred: &dyn Fn(&str) -> bool, label: &str| raw.iter().find(|r| pred(&r.sensor) && r.label == label);

    // CPU: first CPU package. Temp label differs by vendor.
    let is_cpu = |s: &str| s.starts_with("CPU [#0]");
    if let Some(r) = raw.iter().find(|r| is_cpu(&r.sensor)) {
        text(&mut out, "cpu.name".into(), second_part(&r.sensor), &r.sensor);
    }
    for (key, labels) in [
        ("cpu.temp", &["CPU (Tctl/Tdie)", "CPU Package"][..]),
        ("cpu.load", &["Total CPU Usage"]),
        ("cpu.power", &["CPU Package Power"]),
        ("cpu.voltage", &["CPU Core Voltage (SVI2 TFN)", "CPU Core Voltage", "Vcore"]),
    ] {
        // "Vcore" lives in the motherboard sensor, the rest in the CPU sensors.
        let hit = labels.iter().find_map(|l| in_sensor(&|s| is_cpu(s) || *l == "Vcore", l));
        if let Some(r) = hit.filter(|r| key != "cpu.temp" || r.kind == 1) {
            num(&mut out, key.into(), r, r.value, &r.unit);
        }
    }
    let core_clock = raw
        .iter()
        .filter(|r| is_cpu(&r.sensor) && r.kind == 6 && r.label.starts_with("Core ") && r.label.contains(" Clock") && !r.label.contains("Effective"))
        .max_by(|a, b| a.value.total_cmp(&b.value));
    if let Some(r) = core_clock {
        num(&mut out, "cpu.clock".into(), r, r.value, &r.unit);
    }

    // GPU: discrete ("dGPU") wins, else the one with most VRAM.
    let gpu_id = |s: &str| -> Option<String> {
        let base = s.strip_prefix('d').or_else(|| s.strip_prefix('i')).unwrap_or(s);
        base.starts_with("GPU [#").then(|| s.split(']').next().unwrap_or(s).to_string() + "]")
    };
    let vram = |id: &str| -> f64 {
        raw.iter()
            .filter(|r| r.sensor.starts_with(id) && (r.label == "GPU Memory Available" || r.label == "GPU Memory Allocated"))
            .map(|r| r.value)
            .sum()
    };
    let mut gpus: Vec<String> = raw.iter().filter_map(|r| gpu_id(&r.sensor)).collect();
    gpus.dedup();
    let main_gpu = gpus.into_iter().max_by(|a, b| {
        (a.starts_with('d'), vram(a)).partial_cmp(&(b.starts_with('d'), vram(b))).unwrap_or(std::cmp::Ordering::Equal)
    });
    if let Some(id) = main_gpu {
        let is_gpu = |s: &str| s.starts_with(id.as_str());
        if let Some(r) = raw.iter().find(|r| is_gpu(&r.sensor)) {
            text(&mut out, "gpu.name".into(), second_part(&r.sensor), &r.sensor);
        }
        for (key, label) in [
            ("gpu.temp", "GPU Temperature"),
            ("gpu.hotspot", "GPU Hot Spot Temperature"),
            ("gpu.load", "GPU Core Load"),
            ("gpu.clock", "GPU Clock"),
            ("gpu.mem_clock", "GPU Memory Clock"),
            ("gpu.power", "GPU Power"),
            ("gpu.voltage", "GPU Core Voltage"),
            ("gpu.vram_used", "GPU Memory Allocated"),
            ("gpu.vram_load", "GPU Memory Usage"),
        ] {
            if let Some(r) = in_sensor(&is_gpu, label) {
                num(&mut out, key.into(), r, r.value, &r.unit);
            }
        }
        // Zero-RPM cards park one fan at 0, so report the fastest.
        let fan = raw
            .iter()
            .filter(|r| is_gpu(&r.sensor) && r.kind == 3 && r.label.starts_with("GPU Fan"))
            .max_by(|a, b| a.value.total_cmp(&b.value));
        if let Some(r) = fan {
            num(&mut out, "gpu.fan".into(), r, r.value, &r.unit);
        }
        if let (Some(u), Some(a)) = (in_sensor(&is_gpu, "GPU Memory Allocated"), in_sensor(&is_gpu, "GPU Memory Available")) {
            num(&mut out, "gpu.vram_total".into(), a, u.value + a.value, &u.unit);
        }
    }

    // RAM from the "System" sensor.
    let is_sys = |s: &str| s.starts_with("System: ");
    if let (Some(u), Some(a)) = (in_sensor(&is_sys, "Physical Memory Used"), in_sensor(&is_sys, "Physical Memory Available")) {
        let total = u.value + a.value;
        num(&mut out, "ram.used".into(), u, u.value, &u.unit);
        num(&mut out, "ram.total".into(), a, total, &u.unit);
        // shortcut: no DDR generation here (HWiNFO doesn't publish it in shared memory); LHM/SMBIOS can add "DDR4".
        text(&mut out, "ram.name".into(), format!("{:.0}GB", total / 1024.0), &u.sensor);
    }
    if let Some(r) = in_sensor(&is_sys, "Physical Memory Load") {
        num(&mut out, "ram.load".into(), r, r.value, &r.unit);
    }

    // Motherboard = the Super I/O sensor (has +12V / Vcore); its fans are the case fans.
    let board = raw.iter().find(|r| r.label == "+12V" || r.label == "Vcore").map(|r| r.sensor.clone());
    if let Some(b) = &board {
        let name = b.rsplit_once(" (").map(|(n, _)| n).unwrap_or(b); // drop "(Nuvoton NCT6687D)"
        text(&mut out, "board.name".into(), name.to_string(), b);
        for r in raw.iter().filter(|r| &r.sensor == b && r.kind == 3) {
            num(&mut out, format!("fan.{}.rpm", slug(&r.label)), r, r.value, &r.unit);
            if r.label.eq_ignore_ascii_case("CPU") {
                num(&mut out, "cpu.fan".into(), r, r.value, &r.unit);
            }
        }
    } else if let Some(r) = raw.iter().find(|r| is_sys(&r.sensor)) {
        text(&mut out, "board.name".into(), r.sensor["System: ".len()..].to_string(), &r.sensor);
    }

    // Drives by letter: S.M.A.R.T. sensor has the temperature, Drive sensor the rates.
    for r in raw {
        let Some((model, letters)) = drive_info(&r.sensor) else { continue };
        for l in letters {
            text(&mut out, format!("disk.{l}.name"), model.clone(), &r.sensor);
            let key = match r.label.as_str() {
                "Drive Temperature" => "temp",
                "Read Rate" => "read",
                "Write Rate" => "write",
                "Total Activity" => "load",
                _ => continue,
            };
            num(&mut out, format!("disk.{l}.{key}"), r, r.value, &r.unit);
        }
    }

    // Network: HWiNFO has no routing info, so the adapter that moved the most data is "active".
    let net = raw
        .iter()
        .filter(|r| r.sensor.starts_with("Network: ") && r.label == "Total DL")
        .max_by(|a, b| a.value.total_cmp(&b.value))
        .map(|r| r.sensor.clone());
    if let Some(n) = net {
        text(&mut out, "net.name".into(), n["Network: ".len()..].to_string(), &n);
        for (key, label) in [("net.down", "Current DL rate"), ("net.up", "Current UP rate")] {
            if let Some(r) = raw.iter().find(|r| r.sensor == n && r.label == label) {
                let k = if r.unit == "KB/s" { 1024.0 } else if r.unit == "MB/s" { 1048576.0 } else { 1.0 };
                num(&mut out, key.into(), r, r.value * k, "B/s");
            }
        }
    }

    // Escape hatch: everything, keyed by label (plus sensor when the label repeats).
    let mut label_sensors: HashMap<&str, HashSet<&str>> = HashMap::new();
    for r in raw {
        label_sensors.entry(&r.label).or_default().insert(&r.sensor);
    }
    let mut escape_keys = HashSet::new();
    for r in raw {
        let mut key = if label_sensors[r.label.as_str()].len() > 1 {
            format!("hwinfo:{}/{}", clean(&r.sensor), clean(&r.label))
        } else {
            format!("hwinfo:{}", clean(&r.label))
        };
        // Same label twice in one sensor (e.g. "GPU Fan1" in RPM and in %): tell them apart by unit.
        if !escape_keys.insert(key.clone()) {
            key = format!("{key} [{}]", clean(&r.unit));
            escape_keys.insert(key.clone());
        }
        num(&mut out, key, r, r.value, &r.unit);
    }
    out
}

/// Copy HWiNFO's shared-memory block. `Ok(None)` = HWiNFO not running / shared memory never enabled.
pub fn read_blob() -> anyhow::Result<Option<Vec<u8>>> {
    win::read_blob()
}

/// Key prefixes HWiNFO can answer; a theme using none of them means no shared-memory reads.
const PROVIDES: [&str; 8] = ["cpu.", "gpu.", "ram.", "disk.", "net.", "fan.", "board.", "hwinfo:"];

#[derive(Default)]
pub struct HwinfoSource {
    last_state: Option<String>,
    /// Set by `set_wanted` when the theme shows nothing HWiNFO provides.
    skip: bool,
    origins: HashMap<String, String>,
}

impl HwinfoSource {
    pub fn new() -> Self {
        Self::default()
    }

    /// Every detected key with its origin; `poll` is this minus the origins.
    pub fn detect(&mut self) -> Vec<Found> {
        // shortcut: copies without taking HWiNFO's Global\HWiNFO_SM2_MUTEX, so a value can rarely be torn mid-update; add the mutex if themes show glitches.
        let blob = match read_blob() {
            Ok(Some(b)) => b,
            Ok(None) => {
                self.last_state = None; // HWiNFO absent is normal: stay silent, but log again if it connects later
                return Vec::new();
            }
            Err(e) => {
                self.note(&format!("cannot read shared memory: {e}"));
                return Vec::new();
            }
        };
        match parse(&blob) {
            Ok(raw) => {
                self.note("connected");
                detect(&raw)
            }
            Err(e) => {
                self.note(&format!("{e}; re-tick Settings > Shared Memory Support in HWiNFO"));
                Vec::new()
            }
        }
    }

    /// Logs one line whenever availability changes, not on every poll.
    fn note(&mut self, state: &str) {
        if self.last_state.as_deref() != Some(state) {
            eprintln!("[hwinfo] {state}");
            self.last_state = Some(state.to_string());
        }
    }
}

impl Source for HwinfoSource {
    fn name(&self) -> &str {
        "hwinfo"
    }

    fn set_wanted(&mut self, keys: &[String]) {
        self.skip = !keys.iter().any(|k| PROVIDES.iter().any(|p| k.starts_with(p)));
    }

    fn origin(&self, key: &str) -> Option<String> {
        self.origins.get(key).cloned()
    }

    fn poll(&mut self) -> anyhow::Result<Vec<Reading>> {
        if self.skip {
            return Ok(Vec::new());
        }
        let found = self.detect();
        self.origins = found.iter().map(|f| (f.key.clone(), f.origin.clone())).collect();
        Ok(found.iter().map(Found::reading).collect())
    }
}

#[cfg(windows)]
mod win {
    use std::ffi::c_void;

    type Handle = *mut c_void;
    const FILE_MAP_READ: u32 = 4;

    #[repr(C)]
    struct MemoryBasicInformation {
        base_address: *mut c_void,
        allocation_base: *mut c_void,
        allocation_protect: u32,
        partition_id: u16,
        region_size: usize,
        state: u32,
        protect: u32,
        kind: u32,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn OpenFileMappingW(access: u32, inherit: i32, name: *const u16) -> Handle;
        fn MapViewOfFile(h: Handle, access: u32, off_hi: u32, off_lo: u32, len: usize) -> *mut c_void;
        fn UnmapViewOfFile(p: *const c_void) -> i32;
        fn CloseHandle(h: Handle) -> i32;
        fn VirtualQuery(p: *const c_void, info: *mut MemoryBasicInformation, len: usize) -> usize;
    }

    pub fn read_blob() -> anyhow::Result<Option<Vec<u8>>> {
        let name: Vec<u16> = "Global\\HWiNFO_SENS_SM2\0".encode_utf16().collect();
        // SAFETY: plain Win32 calls; the view is only read within the size VirtualQuery reports, then unmapped.
        unsafe {
            let h = OpenFileMappingW(FILE_MAP_READ, 0, name.as_ptr());
            if h.is_null() {
                let e = std::io::Error::last_os_error();
                return match e.raw_os_error() {
                    Some(2) => Ok(None), // ERROR_FILE_NOT_FOUND: HWiNFO not running / SM off
                    _ => Err(anyhow::anyhow!("OpenFileMapping failed: {e}")),
                };
            }
            let p = MapViewOfFile(h, FILE_MAP_READ, 0, 0, 0);
            if p.is_null() {
                CloseHandle(h);
                anyhow::bail!("MapViewOfFile failed: {}", std::io::Error::last_os_error());
            }
            let mut info: MemoryBasicInformation = std::mem::zeroed();
            let ok = VirtualQuery(p, &mut info, std::mem::size_of::<MemoryBasicInformation>()) != 0;
            let blob = ok.then(|| {
                let all = std::slice::from_raw_parts(p as *const u8, info.region_size);
                // The mapping is ~27 MB but only the sensor + reading arrays are used; copy just those.
                let used = used_len(all).unwrap_or(all.len()).min(all.len());
                all[..used].to_vec()
            });
            UnmapViewOfFile(p);
            CloseHandle(h);
            blob.map(Some).ok_or_else(|| anyhow::anyhow!("VirtualQuery failed"))
        }
    }

    fn used_len(b: &[u8]) -> Option<usize> {
        let u = |o: usize| Some(u32::from_le_bytes(b.get(o..o + 4)?.try_into().ok()?) as usize);
        let sensors = u(20)?.checked_add(u(24)?.checked_mul(u(28)?)?)?;
        let readings = u(32)?.checked_add(u(36)?.checked_mul(u(40)?)?)?;
        Some(sensors.max(readings).max(super::HEADER_LEN))
    }
}

#[cfg(not(windows))]
mod win {
    pub fn read_blob() -> anyhow::Result<Option<Vec<u8>>> {
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Captured on the owner's PC (Ryzen 5 5600X, RTX 3060, MSI B550M), drive serials scrubbed.
    const FIXTURE: &[u8] = include_bytes!("../tests/fixtures/hwinfo_sm2.bin");

    fn found() -> Vec<Found> {
        detect(&parse(FIXTURE).unwrap())
    }

    #[test]
    fn picks_canonical_keys_from_recorded_blob() {
        let out = found();
        let get = |k: &str| out.iter().find(|r| r.key == k).unwrap_or_else(|| panic!("missing {k}"));
        assert!(get("cpu.temp").origin.ends_with("CPU (Tctl/Tdie)"));
        assert_eq!(get("cpu.temp").unit, "°C");
        assert!(get("gpu.hotspot").value > get("gpu.temp").value);
        assert!(get("gpu.hotspot").origin.contains("dGPU [#0]"));
        assert_eq!(get("gpu.vram_total").value.round(), 12288.0);
        let gpu_fans = out.iter().filter(|f| f.key.starts_with("hwinfo:GPU Fan") && f.unit == "RPM");
        assert_eq!(out.iter().filter(|f| f.key.starts_with("hwinfo:GPU Fan")).count(), 4, "RPM and % kept apart");
        assert_eq!(get("gpu.fan").value, gpu_fans.map(|f| f.value).fold(0.0, f64::max), "fastest GPU fan");
        assert!(get("disk.c.temp").origin.contains("[C:]"));
        assert!(get("disk.c.read").origin.contains("[C:]"));
        for k in ["cpu.load", "cpu.power", "cpu.clock", "cpu.fan", "ram.used", "ram.total", "ram.load", "net.down", "fan.cpu.rpm", "fan.system_3.rpm", "disk.e.temp"] {
            get(k);
        }
        assert_eq!(get("cpu.name").text.as_deref(), Some("AMD Ryzen 5 5600X"));
        assert_eq!(get("gpu.name").text.as_deref(), Some("NVIDIA GeForce RTX 3060"));
        assert_eq!(get("ram.name").text.as_deref(), Some("32GB"));
        assert_eq!(get("board.name").text.as_deref(), Some("MSI MAG B550M BAZOOKA (MS-7C95)"));
        assert_eq!(get("disk.c.name").text.as_deref(), Some("KINGSTON SNV2S2000G"));
        assert!(get("net.name").text.as_deref().unwrap().contains("Ethernet"));
    }

    #[test]
    fn escape_keys_are_unique_and_colon_free() {
        let out = found();
        let keys: HashSet<_> = out.iter().map(|r| &r.key).collect();
        assert_eq!(keys.len(), out.len(), "duplicate keys");
        assert!(out.iter().filter_map(|r| r.key.strip_prefix("hwinfo:")).all(|k| !k.contains(':')));
        assert!(keys.contains(&"hwinfo:GPU Hot Spot Temperature".to_string()));
        let name = out.iter().find(|r| r.key == "cpu.name").unwrap().reading();
        assert_eq!((name.text.as_deref(), name.value), (Some("AMD Ryzen 5 5600X"), 0.0));
    }

    #[test]
    fn dead_and_truncated_blobs_error_without_panic() {
        let mut dead = FIXTURE.to_vec();
        dead[..4].copy_from_slice(b"DEAD");
        assert!(parse(&dead).unwrap_err().to_string().contains("switched off"));
        for n in [0, 3, 10, 43, 44, 500, FIXTURE.len() - 1] {
            assert!(parse(&FIXTURE[..n]).is_err(), "len {n}");
        }
    }

    #[test]
    fn helpers() {
        assert_eq!(slug("Chassis2 (Rear Fan)"), "chassis2_rear_fan");
        assert_eq!(clean("CPU [#0]: AMD Ryzen 5 5600X: Enhanced"), "CPU [#0] AMD Ryzen 5 5600X Enhanced");
        assert_eq!(text_z(b"\xb0C\0junk"), "°C");
        assert_eq!(drive_info("Drive: CT1000P2SSD8 (X) [D:, G:]"), Some(("CT1000P2SSD8".into(), vec!['d', 'g'])));
        assert_eq!(drive_info("Drive: USB stick (X)"), None);
    }
}
