//! Built-in readings from the OS: `time date day uptime` (SPEC) and
//! `disk.<letter>.used/free/total/load` (GB, %), which LHM can't map to drive letters.

use panelforge_core::{Reading, Source};

pub struct Builtin;

fn r(key: String, value: f64, unit: &str) -> Reading {
    Reading::num(key, value, unit)
}

impl Source for Builtin {
    fn name(&self) -> &str {
        "builtin"
    }

    fn poll(&mut self) -> anyhow::Result<Vec<Reading>> {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
        let mut out = vec![r("time".into(), now, "s"), r("date".into(), now, "s"), r("day".into(), now, "s")];
        #[cfg(windows)]
        win::poll(&mut out);
        Ok(out)
    }
}

#[cfg(windows)]
mod win {
    use super::r;
    use panelforge_core::Reading;
    use windows_sys::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives};
    use windows_sys::Win32::System::SystemInformation::GetTickCount64;

    const DRIVE_FIXED: u32 = 3;
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;

    pub fn poll(out: &mut Vec<Reading>) {
        // SAFETY: plain Win32 calls with valid, NUL-terminated buffers and out-pointers.
        unsafe {
            out.push(r("uptime".into(), (GetTickCount64() / 1000) as f64, "s"));
            let mask = GetLogicalDrives();
            for i in 0..26u32 {
                if mask & (1 << i) == 0 {
                    continue;
                }
                let letter = (b'a' + i as u8) as char;
                let root: Vec<u16> = format!("{}:\\", letter.to_ascii_uppercase()).encode_utf16().chain([0]).collect();
                if GetDriveTypeW(root.as_ptr()) != DRIVE_FIXED {
                    continue;
                }
                let (mut avail, mut total, mut free) = (0u64, 0u64, 0u64);
                if GetDiskFreeSpaceExW(root.as_ptr(), &mut avail, &mut total, &mut free) == 0 || total == 0 {
                    continue;
                }
                let used = total - free;
                out.push(r(format!("disk.{letter}.used"), used as f64 / GB, "GB"));
                out.push(r(format!("disk.{letter}.free"), free as f64 / GB, "GB"));
                out.push(r(format!("disk.{letter}.total"), total as f64 / GB, "GB"));
                out.push(r(format!("disk.{letter}.load"), used as f64 * 100.0 / total as f64, "%"));
            }
        }
    }
}
