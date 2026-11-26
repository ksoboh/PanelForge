//! LibreHardwareMonitor source, bundled (SPEC "One app").
//!
//! Choice: a tiny hidden .NET Framework 4.8 helper (`helper/PanelForgeLhm.cs`, built with
//! the C# compiler that ships in Windows) that links LibreHardwareMonitorLib (MPL-2.0) and
//! prints one JSON line per interval. Why not the alternatives:
//! - LHM's own app + web server / WMI: a second install the user must run (and 0.9.x has no WMI).
//! - Native Rust: re-implementing LHM's per-chip code (Ryzen SMU, Super I/O, NVAPI, NVMe
//!   SMART...) is months of work and hardware we can't test.
//! - .NET 8 helper: needs a runtime install. .NET Framework 4.8 is built into Windows 10/11.
//! The helper is a child process: started on first poll, only with the LHM groups the theme
//! needs, killed on drop, and it exits by itself when our stdin pipe closes (crash-safe).
//! CPU temps, fans and disks need admin (and the PawnIO driver LHM 0.9.5+ uses).

use anyhow::Result;
use panelforge_core::{Reading, Source};
use serde_json::Value;
use std::collections::{BTreeSet, HashMap};
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const ALL_GROUPS: &str = "cpu,gpu,memory,motherboard,storage,network";

pub struct LhmSource {
    helper: PathBuf,
    interval_ms: u64,
    groups: String,
    child: Option<Child>,
    latest: Arc<Mutex<Option<String>>>,
    origins: HashMap<String, String>,
    sys: SysInfo,
    sys_at: Option<Instant>,
    retry_at: Option<Instant>,
    logged: bool,
    started: Option<Instant>,
    /// nothing wanted (screen off): helper paused, kept warm for a fast resume
    paused: bool,
}

impl LhmSource {
    /// `helper` = path to PanelForgeLhm.exe (shipped in `lhm\` next to panelforge.exe).
    pub fn new(helper: PathBuf, interval_ms: u64) -> Self {
        Self {
            helper,
            interval_ms: interval_ms.max(250),
            groups: ALL_GROUPS.into(),
            child: None,
            latest: Arc::default(),
            origins: HashMap::new(),
            sys: SysInfo::default(),
            sys_at: None,
            retry_at: None,
            logged: false,
            started: None,
            paused: false,
        }
    }

    fn start(&mut self) -> Result<()> {
        let mut cmd = Command::new(&self.helper);
        cmd.arg(self.interval_ms.to_string()).arg(&self.groups);
        cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        // .NET sizes the GC's gen0 from the CPU cache (32 MB L3 on a 5600X); 4 MB (hex) is plenty
        // for one JSON line a second. Measured: private bytes 58 -> 44 MB, private WS 19 -> 6 MB.
        cmd.env("COMPlus_GCgen0size", "400000");
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        let mut child = cmd.spawn()?;
        let out = child.stdout.take().expect("piped");
        let err = child.stderr.take().expect("piped");
        std::thread::spawn(move || {
            for line in BufReader::new(err).lines().map_while(|l| l.ok()) {
                eprintln!("lhm helper: {line}");
            }
        });
        let latest = self.latest.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(out).lines() {
                let Ok(line) = line else { break };
                *latest.lock().unwrap() = Some(line);
            }
        });
        self.child = Some(child);
        self.started = Some(Instant::now());
        Ok(())
    }

    fn tell(&mut self, line: &str) {
        use std::io::Write;
        if let Some(stdin) = self.child.as_mut().and_then(|c| c.stdin.as_mut()) {
            let _ = writeln!(stdin, "{line}");
            let _ = stdin.flush();
        }
    }

    fn stop(&mut self) {
        if let Some(mut c) = self.child.take() {
            let _ = c.kill(); // our own child PID only
            let _ = c.wait();
        }
        *self.latest.lock().unwrap() = None;
    }

    fn fail(&mut self, msg: String) -> Result<Vec<Reading>> {
        self.stop();
        self.retry_at = Some(Instant::now() + Duration::from_secs(10));
        if !self.logged {
            eprintln!("lhm: {msg}");
            self.logged = true;
        }
        Ok(vec![])
    }
}

impl Drop for LhmSource {
    fn drop(&mut self) {
        self.stop();
    }
}

impl Source for LhmSource {
    fn name(&self) -> &str {
        "lhm"
    }

    fn set_wanted(&mut self, keys: &[String]) {
        let g = groups_for(keys);
        if g.is_empty() && self.child.is_some() {
            // screen off / nothing shown: pause the running helper instead of killing it,
            // so values are back at once (as admin a fresh start probes drivers for ~6 s)
            self.paused = true;
            self.tell("pause");
        } else if g != self.groups {
            self.paused = false;
            self.groups = g;
            self.stop(); // restarts with the new groups on next poll
        } else if self.paused {
            self.paused = false;
            self.tell("resume");
        }
    }

    fn origin(&self, key: &str) -> Option<String> {
        self.origins.get(key).cloned()
    }

    fn poll(&mut self) -> Result<Vec<Reading>> {
        if self.paused || self.groups.is_empty() || self.retry_at.is_some_and(|t| Instant::now() < t) {
            return Ok(vec![]);
        }
        if let Some(c) = &mut self.child {
            if let Ok(Some(status)) = c.try_wait() {
                return self.fail(format!("helper exited ({status})"));
            }
        } else if let Err(e) = self.start() {
            return self.fail(format!("cannot start {} ({e})", self.helper.display()));
        }
        if self.sys_at.is_none_or(|t| t.elapsed() > Duration::from_secs(30)) {
            self.sys = SysInfo::read(); // default route / drive letters can change
            self.sys_at = Some(Instant::now());
        }
        let Some(line) = self.latest.lock().unwrap().clone() else { return Ok(vec![]) }; // still starting
        let json: Value = match serde_json::from_str(&line) {
            Ok(v) => v,
            Err(e) => return self.fail(format!("bad helper output ({e})")),
        };
        if let Some(t) = self.started.take() {
            eprintln!("lhm: first data after {:.1} s ({})", t.elapsed().as_secs_f32(), self.groups);
        }
        self.logged = false;
        let (hw, sensors) = parse(&json);
        let (readings, origins) = map(&hw, &sensors, &self.sys);
        self.origins = origins;
        Ok(readings)
    }
}

/// LHM hardware groups needed for these keys ("" = start nothing). `*` = all.
pub fn groups_for(keys: &[String]) -> String {
    let mut g = BTreeSet::new();
    for k in keys {
        let k = k.as_str();
        if k == "*" {
            return ALL_GROUPS.into();
        }
        let id_part = k.strip_prefix("lhm:/").map(|s| s.split('/').next().unwrap_or(""));
        let group = match id_part {
            Some(p) if p.ends_with("cpu") => "cpu",
            Some(p) if p.starts_with("gpu") => "gpu",
            Some("ram" | "vram" | "memory") => "memory",
            Some("lpc" | "motherboard") => "motherboard",
            Some("nvme" | "hdd" | "ssd" | "storage" | "scsi" | "ata") => "storage",
            Some("nic") => "network",
            Some(_) => continue,
            None if k == "cpu.fan" || k.starts_with("fan.") || k.starts_with("board.") => "motherboard",
            None if k.starts_with("cpu.") => "cpu",
            None if k.starts_with("gpu.") => "gpu",
            None if k.starts_with("ram.") => "memory",
            None if k.starts_with("net.") => "network",
            // used/free/total/load come from the app's built-in source
            None if k.starts_with("disk.") && [".temp", ".read", ".write", ".name"].iter().any(|s| k.ends_with(s)) => "storage",
            None => continue,
        };
        g.insert(group);
    }
    g.into_iter().collect::<Vec<_>>().join(",")
}

#[derive(Debug, Clone, PartialEq)]
pub struct Hw {
    pub id: String,
    pub ty: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Sensor {
    pub id: String,
    pub name: String,
    pub ty: String,
    pub hw: String,
    pub value: f64,
}

fn parse(json: &Value) -> (Vec<Hw>, Vec<Sensor>) {
    let s = |v: &Value, k: &str| v[k].as_str().unwrap_or("").to_string();
    let hw = json["hw"].as_array().map(|a| a.iter().map(|h| Hw { id: s(h, "id"), ty: s(h, "type"), name: s(h, "name") }).collect()).unwrap_or_default();
    let sensors = json["s"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|x| {
                    Some(Sensor { id: s(x, "id"), name: s(x, "name"), ty: s(x, "type"), hw: s(x, "hw"), value: x["v"].as_f64()? })
                })
                .collect()
        })
        .unwrap_or_default();
    (hw, sensors)
}

fn unit(ty: &str) -> &'static str {
    match ty {
        "Temperature" => "°C",
        "Load" | "Control" | "Level" | "Humidity" => "%",
        "Clock" => "MHz",
        "Power" => "W",
        "Voltage" => "V",
        "Current" => "A",
        "Fan" => "RPM",
        "Data" => "GB",
        "SmallData" => "MB",
        "Throughput" => "B/s",
        "Frequency" => "Hz",
        "Flow" => "L/h",
        "Timing" => "ns",
        _ => "",
    }
}

/// What the OS says about this PC, to pick LHM devices.
#[derive(Debug, Default, Clone)]
pub struct SysInfo {
    /// fixed drive letter (lowercase) -> physical disk number (= LHM storage index)
    pub disks: Vec<(char, u32)>,
    /// GUID of the adapter with the default route, e.g. "{E4B0...}"
    pub net_guid: Option<String>,
}

impl SysInfo {
    pub fn read() -> Self {
        #[cfg(windows)]
        return win::sysinfo();
        #[cfg(not(windows))]
        Self::default()
    }
}

/// Map LHM sensors to SPEC keys (+ `lhm:<id>` for each). Also returns key -> origin text.
pub fn map(hw: &[Hw], sensors: &[Sensor], sys: &SysInfo) -> (Vec<Reading>, HashMap<String, String>) {
    let mut out: Vec<Reading> = Vec::new();
    let mut origins = HashMap::new();
    let mut push = |key: String, s: &Sensor, value: f64| {
        if !out.iter().any(|r| r.key == key) {
            origins.insert(key.clone(), format!("{} ({})", s.id, s.name));
            out.push(Reading::num(key, value, unit(&s.ty)));
        }
    };
    // Not-admin LHM reports 0 °C / 0 MHz for sensors it can't read, and energy-based power is
    // 0 W in the first sample; real ones are never 0.
    let valid = |s: &&Sensor| !(matches!(s.ty.as_str(), "Temperature" | "Clock" | "Power") && s.value <= 0.0);
    let find = |hw_id: &str, ty: &str, names: &[&str]| -> Option<&Sensor> {
        names.iter().find_map(|n| sensors.iter().filter(valid).find(|s| s.hw == hw_id && s.ty == ty && s.name == *n))
    };
    let mut names: Vec<(String, String, String)> = Vec::new(); // (key, text, origin)

    // CPU
    if let Some(cpu) = hw.iter().find(|h| h.ty == "Cpu") {
        let c = cpu.id.as_str();
        names.push(("cpu.name".into(), cpu.name.clone(), cpu.id.clone()));
        let temp_names: &[&str] = if c.contains("amdcpu") {
            &["Core (Tctl/Tdie)", "Core (Tctl)", "Core (Tdie)", "CPU Package", "Core Max"]
        } else {
            &["CPU Package", "Core Max", "Core Average"]
        };
        let pairs = [
            ("cpu.temp", find(c, "Temperature", temp_names)),
            ("cpu.load", find(c, "Load", &["CPU Total"])),
            ("cpu.clock", find(c, "Clock", &["Cores (Average)"])),
            ("cpu.power", find(c, "Power", &["Package", "CPU Package"])),
            ("cpu.voltage", find(c, "Voltage", &["Core (SVI2 TFN)", "Core (SVI3 TFN)", "CPU Core", "Core", "Core (VID)"])),
        ];
        for (k, s) in pairs {
            if let Some(s) = s {
                push(k.into(), s, s.value);
            }
        }
        // Older LHM: no "Cores (Average)"; average the plain "Core #N" clocks (not "(Effective)").
        let clocks: Vec<&Sensor> = sensors
            .iter()
            .filter(valid)
            .filter(|s| s.hw == c && s.ty == "Clock" && s.name.strip_prefix("Core #").is_some_and(|n| n.parse::<u32>().is_ok()))
            .collect();
        if !clocks.is_empty() {
            push("cpu.clock".into(), clocks[0], clocks.iter().map(|s| s.value).sum::<f64>() / clocks.len() as f64);
        }
        for s in sensors.iter().filter(|s| s.hw == c && s.ty == "Load") {
            if let Some(n) = s.name.strip_prefix("CPU Core #").and_then(|n| n.parse::<u32>().ok()) {
                push(format!("cpu.core{}.load", n.saturating_sub(1)), s, s.value);
            }
        }
    }

    // GPU: the one with the most dedicated VRAM (discrete over integrated)
    let vram = |id: &str| find(id, "SmallData", &["GPU Memory Total"]).map_or(0.0, |s| s.value);
    let rank = |h: &Hw| match h.ty.as_str() {
        "GpuNvidia" | "GpuAmd" => 1,
        _ => 0,
    };
    if let Some(gpu) = hw
        .iter()
        .filter(|h| h.ty.starts_with("Gpu"))
        .max_by(|a, b| vram(&a.id).total_cmp(&vram(&b.id)).then(rank(a).cmp(&rank(b))).then(b.id.cmp(&a.id)))
    {
        let g = gpu.id.as_str();
        names.push(("gpu.name".into(), gpu.name.clone(), gpu.id.clone()));
        let pairs = [
            ("gpu.temp", find(g, "Temperature", &["GPU Core"])),
            ("gpu.hotspot", find(g, "Temperature", &["GPU Hot Spot"])),
            ("gpu.load", find(g, "Load", &["GPU Core"])),
            ("gpu.clock", find(g, "Clock", &["GPU Core"])),
            ("gpu.mem_clock", find(g, "Clock", &["GPU Memory"])),
            ("gpu.power", find(g, "Power", &["GPU Package", "GPU Power", "GPU Core"])),
            ("gpu.fan", find(g, "Fan", &["GPU Fan", "GPU Fan 1"])),
            ("gpu.voltage", find(g, "Voltage", &["GPU Core Voltage", "GPU Core"])),
            ("gpu.vram_used", find(g, "SmallData", &["GPU Memory Used"])),
            ("gpu.vram_total", find(g, "SmallData", &["GPU Memory Total"])),
            ("gpu.vram_load", find(g, "Load", &["GPU Memory"])),
        ];
        for (k, s) in pairs {
            if let Some(s) = s {
                push(k.into(), s, s.value);
            }
        }
    }

    // RAM: hardware "/ram" ("/vram" is virtual memory with the same sensor names)
    let ram = |ty: &str, n: &str| sensors.iter().find(|s| s.hw == "/ram" && s.ty == ty && s.name == n);
    if let Some(s) = ram("Load", "Memory") {
        push("ram.load".into(), s, s.value);
    }
    if let (Some(used), avail) = (ram("Data", "Memory Used"), ram("Data", "Memory Available")) {
        push("ram.used".into(), used, used.value);
        if let Some(a) = avail {
            let total = used.value + a.value;
            push("ram.total".into(), used, total);
            // e.g. "32GB DDR4": DDR generation from the DIMM names when LHM can read SPD (admin)
            let ddr = hw.iter().filter(|h| h.ty == "Memory").find_map(|h| {
                h.name.find("DDR").map(|i| h.name[i..].chars().take_while(|c| c.is_ascii_alphanumeric()).collect::<String>())
            });
            let gb = total.round() as u64;
            let t = match ddr {
                Some(d) => format!("{gb}GB {d}"),
                None => format!("{gb}GB"),
            };
            names.push(("ram.name".into(), t, "/ram total".into()));
        }
    }

    // Disks per drive letter: LHM storage index = physical disk number
    for (letter, n) in &sys.disks {
        let Some(d) = hw.iter().find(|h| h.ty == "Storage" && h.id.rsplit('/').next() == Some(&n.to_string())) else { continue };
        let id = d.id.as_str();
        names.push((format!("disk.{letter}.name"), d.name.clone(), d.id.clone()));
        let pairs = [
            ("temp", find(id, "Temperature", &["Temperature", "Composite Temperature", "Temperature 1"])),
            ("read", find(id, "Throughput", &["Read Rate"])),
            ("write", find(id, "Throughput", &["Write Rate"])),
        ];
        for (k, s) in pairs {
            if let Some(s) = s {
                push(format!("disk.{letter}.{k}"), s, s.value);
            }
        }
    }

    // Network: the adapter with the default route, else the busiest
    let nics: Vec<&Hw> = hw.iter().filter(|h| h.ty == "Network").collect();
    let rate = |id: &str, n: &str| find(id, "Throughput", &[n]);
    let total = |id: &str| rate(id, "Download Speed").map_or(0.0, |s| s.value) + rate(id, "Upload Speed").map_or(0.0, |s| s.value);
    let by_route = sys.net_guid.as_ref().and_then(|g| {
        nics.iter().find(|h| h.id.replace("%7B", "{").replace("%7D", "}").to_ascii_uppercase().ends_with(&g.to_ascii_uppercase()))
    });
    if let Some(nic) = by_route.or_else(|| nics.iter().max_by(|a, b| total(&a.id).total_cmp(&total(&b.id)))) {
        names.push(("net.name".into(), nic.name.clone(), nic.id.clone()));
        if let Some(s) = rate(&nic.id, "Download Speed") {
            push("net.down".into(), s, s.value);
        }
        if let Some(s) = rate(&nic.id, "Upload Speed") {
            push("net.up".into(), s, s.value);
        }
    }

    // Board + fans (named as the board names them; GPU fans are under gpu.*)
    if let Some(b) = hw.iter().find(|h| h.ty == "Motherboard") {
        names.push(("board.name".into(), b.name.clone(), b.id.clone()));
    }
    for s in sensors.iter().filter(|s| s.ty == "Fan" && !s.hw.starts_with("/gpu")) {
        if s.name.to_ascii_lowercase().contains("cpu") {
            push("cpu.fan".into(), s, s.value);
        }
        let slug: String = s.name.to_ascii_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
        let slug = slug.split('_').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("_");
        push(format!("fan.{slug}.rpm"), s, s.value);
    }

    for s in sensors.iter().filter(valid) {
        push(format!("lhm:{}", s.id), s, s.value);
    }
    for (k, t, from) in names {
        if !t.is_empty() && !out.iter().any(|r| r.key == k) {
            origins.insert(k.clone(), from);
            out.push(Reading::text(k, t));
        }
    }
    (out, origins)
}

#[cfg(windows)]
mod win {
    use super::SysInfo;
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::NetworkManagement::IpHelper::{ConvertInterfaceIndexToLuid, ConvertInterfaceLuidToGuid, GetBestInterface};
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, GetDriveTypeW, GetLogicalDrives, FILE_SHARE_READ, FILE_SHARE_WRITE, IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS, OPEN_EXISTING,
    };
    use windows_sys::Win32::System::IO::DeviceIoControl;
    use windows_sys::Win32::System::Ioctl::VOLUME_DISK_EXTENTS;

    pub fn sysinfo() -> SysInfo {
        // SAFETY: Win32 calls with valid NUL-terminated strings, sized out-buffers; handles closed.
        unsafe {
            let mut disks = Vec::new();
            let mask = GetLogicalDrives();
            for i in 0..26u32 {
                if mask & (1 << i) == 0 {
                    continue;
                }
                let letter = (b'a' + i as u8) as char;
                let root: Vec<u16> = format!("{}:\\", letter.to_ascii_uppercase()).encode_utf16().chain([0]).collect();
                if GetDriveTypeW(root.as_ptr()) != 3 {
                    continue; // DRIVE_FIXED only
                }
                let dev: Vec<u16> = format!("\\\\.\\{}:", letter.to_ascii_uppercase()).encode_utf16().chain([0]).collect();
                let h = CreateFileW(dev.as_ptr(), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, std::ptr::null(), OPEN_EXISTING, 0, std::ptr::null_mut());
                if h == INVALID_HANDLE_VALUE {
                    continue;
                }
                let mut ext = VOLUME_DISK_EXTENTS::default();
                let mut got = 0u32;
                let ok = DeviceIoControl(
                    h,
                    IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS,
                    std::ptr::null(),
                    0,
                    &mut ext as *mut _ as *mut _,
                    std::mem::size_of::<VOLUME_DISK_EXTENTS>() as u32,
                    &mut got,
                    std::ptr::null_mut(),
                );
                CloseHandle(h);
                // spanned volumes (more than one extent) don't fit one disk; virtual drives
                // (e.g. Google Drive) answer with an empty extent on "disk 0": skip both
                if ok != 0 && ext.NumberOfDiskExtents == 1 && ext.Extents[0].ExtentLength > 0 {
                    disks.push((letter, ext.Extents[0].DiskNumber));
                }
            }

            // Which adapter would carry traffic to the internet (no packet is sent).
            let mut idx = 0u32;
            let dest = u32::from_ne_bytes([8, 8, 8, 8]);
            let mut net_guid = None;
            if GetBestInterface(dest, &mut idx) == 0 {
                let mut luid = std::mem::zeroed();
                let mut g: windows_sys::core::GUID = std::mem::zeroed();
                if ConvertInterfaceIndexToLuid(idx, &mut luid) == 0 && ConvertInterfaceLuidToGuid(&luid, &mut g) == 0 {
                    net_guid = Some(format!(
                        "{{{:08X}-{:04X}-{:04X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}}}",
                        g.data1, g.data2, g.data3, g.data4[0], g.data4[1], g.data4[2], g.data4[3], g.data4[4], g.data4[5], g.data4[6], g.data4[7]
                    ));
                }
            }
            SysInfo { disks, net_guid }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hw(id: &str, ty: &str, name: &str) -> Hw {
        Hw { id: id.into(), ty: ty.into(), name: name.into() }
    }
    fn s(id: &str, name: &str, ty: &str, v: f64) -> Sensor {
        let hw = id.rsplitn(3, '/').nth(2).unwrap_or("").to_string();
        Sensor { id: id.into(), name: name.into(), ty: ty.into(), hw, value: v }
    }

    #[test]
    fn picks_the_right_devices() {
        let hws = vec![
            hw("/motherboard", "Motherboard", "MSI B550M"),
            hw("/amdcpu/0", "Cpu", "AMD Ryzen 5 5600X"),
            hw("/vram", "Memory", "Virtual Memory"),
            hw("/ram", "Memory", "Total Memory"),
            hw("/gpu-intel/0", "GpuIntel", "Intel UHD"),
            hw("/gpu-nvidia/0", "GpuNvidia", "NVIDIA GeForce RTX 3060"),
            hw("/nvme/3", "Storage", "Samsung 1TB"),
            hw("/nvme/2", "Storage", "WD 2TB"),
            hw("/nic/%7BAAAA%7D", "Network", "Wi-Fi"),
            hw("/nic/%7BBBBB%7D", "Network", "Ethernet"),
            hw("/lpc/nct6687d/0", "SuperIO", "Nuvoton"),
        ];
        let sensors = vec![
            s("/amdcpu/0/temperature/2", "Core (Tctl/Tdie)", "Temperature", 55.5),
            s("/amdcpu/0/temperature/3", "CCD1 (Tdie)", "Temperature", 52.0),
            s("/amdcpu/0/load/0", "CPU Total", "Load", 14.2),
            s("/amdcpu/0/load/2", "CPU Core #1", "Load", 23.4),
            s("/amdcpu/0/clock/1", "Cores (Average)", "Clock", 4495.0),
            s("/amdcpu/0/clock/3", "Core #1", "Clock", 4650.0),
            s("/amdcpu/0/clock/4", "Core #1 (Effective)", "Clock", 100.0),
            s("/vram/data/2", "Memory Used", "Data", 20.5),
            s("/ram/data/0", "Memory Used", "Data", 14.6),
            s("/ram/data/1", "Memory Available", "Data", 17.3),
            s("/ram/load/0", "Memory", "Load", 45.8),
            s("/gpu-intel/0/smalldata/2", "GPU Memory Total", "SmallData", 512.0),
            s("/gpu-nvidia/0/smalldata/2", "GPU Memory Total", "SmallData", 12288.0),
            s("/gpu-nvidia/0/temperature/0", "GPU Core", "Temperature", 36.0),
            s("/gpu-nvidia/0/voltage/0", "GPU Core Voltage", "Voltage", 0.669),
            s("/nvme/3/temperature/0", "Composite Temperature", "Temperature", 35.0),
            s("/nvme/2/temperature/0", "Composite Temperature", "Temperature", 38.0),
            s("/nvme/2/throughput/54", "Read Rate", "Throughput", 33417.1),
            s("/nic/%7BAAAA%7D/throughput/8", "Download Speed", "Throughput", 9999.0),
            s("/nic/%7BBBBB%7D/throughput/8", "Download Speed", "Throughput", 4113.2),
            s("/lpc/nct6687d/0/fan/0", "CPU Fan", "Fan", 605.0),
            s("/lpc/nct6687d/0/fan/2", "System Fan #1", "Fan", 0.0),
        ];
        let sys = SysInfo { disks: vec![('c', 2), ('d', 3)], net_guid: Some("{BBBB}".into()) };
        let (r, origins) = map(&hws, &sensors, &sys);
        let num = |k: &str| r.iter().find(|x| x.key == k).map(|x| x.value);
        let txt = |k: &str| r.iter().find(|x| x.key == k).and_then(|x| x.text.clone());
        assert_eq!(num("cpu.temp"), Some(55.5));
        assert_eq!(num("cpu.clock"), Some(4495.0));
        assert_eq!(num("cpu.core0.load"), Some(23.4));
        assert_eq!(num("ram.used"), Some(14.6));
        assert_eq!(num("ram.total"), Some(31.9));
        assert_eq!(txt("ram.name").as_deref(), Some("32GB"));
        assert_eq!(num("gpu.temp"), Some(36.0));
        assert_eq!(num("gpu.voltage"), Some(0.669));
        assert_eq!(txt("gpu.name").as_deref(), Some("NVIDIA GeForce RTX 3060"));
        assert_eq!(num("disk.c.temp"), Some(38.0));
        assert_eq!(num("disk.c.read"), Some(33417.1));
        assert_eq!(txt("disk.c.name").as_deref(), Some("WD 2TB"));
        assert_eq!(num("disk.d.temp"), Some(35.0));
        assert_eq!(num("net.down"), Some(4113.2)); // default route, not the busiest
        assert_eq!(txt("net.name").as_deref(), Some("Ethernet"));
        assert_eq!(num("cpu.fan"), Some(605.0));
        assert_eq!(num("fan.system_fan_1.rpm"), Some(0.0));
        assert_eq!(txt("board.name").as_deref(), Some("MSI B550M"));
        assert_eq!(txt("cpu.name").as_deref(), Some("AMD Ryzen 5 5600X"));
        assert_eq!(origins["cpu.temp"], "/amdcpu/0/temperature/2 (Core (Tctl/Tdie))");
    }

    #[test]
    fn non_admin_zero_temps_are_ignored() {
        let hws = vec![hw("/amdcpu/0", "Cpu", "Ryzen")];
        let sensors = vec![s("/amdcpu/0/temperature/2", "Core (Tctl/Tdie)", "Temperature", 0.0)];
        let (r, _) = map(&hws, &sensors, &SysInfo::default());
        assert!(!r.iter().any(|x| x.key == "cpu.temp" || x.key.starts_with("lhm:")));
    }

    #[test]
    fn groups_follow_theme_keys() {
        let k = |v: &[&str]| groups_for(&v.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert_eq!(k(&["time", "disk.c.used"]), "");
        assert_eq!(k(&["cpu.temp", "gpu.load", "disk.c.temp", "fan.pump.rpm"]), "cpu,gpu,motherboard,storage");
        assert_eq!(k(&["lhm:/nic/x/throughput/7", "ram.used"]), "memory,network");
        assert_eq!(k(&["*"]), ALL_GROUPS);
    }

    #[test]
    #[ignore] // prints this PC's drive -> disk map: cargo test -- --ignored --nocapture
    fn print_sysinfo() {
        eprintln!("{:?}", SysInfo::read());
    }

    #[test]
    fn missing_helper_is_empty_not_error() {
        let mut src = LhmSource::new("C:/nope/PanelForgeLhm.exe".into(), 1000);
        let t = Instant::now();
        assert!(src.poll().unwrap().is_empty());
        assert!(src.poll().unwrap().is_empty()); // backed off, instant
        assert!(t.elapsed() < Duration::from_millis(400));
    }
}
