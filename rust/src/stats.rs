//! Numbers about the computer for the system tile, and about AsciiLive itself for the settings of the gallery.

use std::collections::HashMap;
use std::time::Instant;
use windows::Win32::Foundation::{CloseHandle, FILETIME};
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::ProcessStatus::*;
use windows::Win32::System::SystemInformation::*;
use windows::Win32::System::Threading::*;
use windows::core::HSTRING;

fn ticks(t: FILETIME) -> u64 {
    (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64
}
const GB: f64 = 1073741824.0;

#[derive(Default)]
pub struct System {
    idle: u64,
    total: u64,
}
impl System {
    /// `{"type":"system", …}`, with the load since the last call
    pub fn json(&mut self) -> String {
        unsafe {
            let (mut i, mut k, mut u) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
            let mut cpu = 0.0;
            if GetSystemTimes(Some(&mut i), Some(&mut k), Some(&mut u)).is_ok() {
                // Kernel time contains the idle time
                let (idle, total) = (ticks(i), ticks(k) + ticks(u));
                if self.total > 0 && total > self.total {
                    cpu = 1.0 - (idle - self.idle) as f64 / (total - self.total) as f64;
                }
                (self.idle, self.total) = (idle, total);
            }
            let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
            _ = GlobalMemoryStatusEx(&mut m);
            let (total, used) = (m.ullTotalPhys as f64, (m.ullTotalPhys - m.ullAvailPhys) as f64);
            let (mut free, mut size) = (0u64, 0u64);
            let disk = GetDiskFreeSpaceExW(&HSTRING::from(crate::win::windows_dir().as_os_str()), Some(&mut free), Some(&mut size), None).is_ok() && size > 0;
            let mut p = SYSTEM_POWER_STATUS::default();
            // Flag 128: no battery, 255: unknown
            let battery = GetSystemPowerStatus(&mut p).is_ok() && p.BatteryFlag & 128 == 0 && p.BatteryLifePercent <= 100;
            serde_json::json!({
                "type": "system",
                "cpu": round(cpu.clamp(0.0, 1.0), 3),
                "ram": round(if total > 0.0 { used / total } else { 0.0 }, 3),
                "ramUsed": round(used / GB, 1),
                "ramTotal": round(total / GB, 1),
                "disk": disk.then(|| round(1.0 - free as f64 / size as f64, 3)),
                "diskFree": disk.then(|| round(free as f64 / GB, 0)),
                "battery": battery.then(|| round(p.BatteryLifePercent as f64 / 100.0, 2)),
                "charging": battery && (p.BatteryFlag & 8 != 0 || p.ACLineStatus == 1),
            })
            .to_string()
        }
    }
}
pub fn round(v: f64, digits: i32) -> f64 {
    let k = 10f64.powi(digits);
    (v * k).round() / k
}

/// Load of AsciiLive and of the browser processes the gallery starts
#[derive(Default)]
pub struct Own {
    cpu: HashMap<u32, u64>,
    at: Option<Instant>,
}
#[derive(Default, Debug)]
pub struct Sample {
    /// Percent of all cores together
    pub app_cpu: f64,
    pub web_cpu: f64,
    /// Private bytes
    pub app_ram: f64,
    pub web_ram: f64,
    pub processes: u32,
}
impl Own {
    pub fn read(&mut self) -> Sample {
        let own = unsafe { GetCurrentProcessId() };
        let elapsed = self.at.replace(Instant::now()).map_or(0.0, |t| t.elapsed().as_secs_f64());
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get()) as f64;
        let mut s = Sample::default();
        let mut now = HashMap::new();
        for pid in tree(own) {
            let Some((cpu, ram)) = measure(pid) else { continue };
            let before = self.cpu.get(&pid).copied().unwrap_or(cpu);
            let load = if elapsed > 0.0 { cpu.saturating_sub(before) as f64 / 1e7 / elapsed * 100.0 / cores } else { 0.0 };
            now.insert(pid, cpu);
            s.processes += 1;
            if pid == own {
                (s.app_cpu, s.app_ram) = (load, ram as f64);
            } else {
                s.web_cpu += load;
                s.web_ram += ram as f64;
            }
        }
        self.cpu = now;
        s
    }
}

/// Processor time in units of 100 ns and private bytes
fn measure(pid: u32) -> Option<(u64, usize)> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let (mut a, mut b, mut k, mut u) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
        let mut m = PROCESS_MEMORY_COUNTERS_EX { cb: size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32, ..Default::default() };
        let ok = GetProcessTimes(h, &mut a, &mut b, &mut k, &mut u).is_ok() && GetProcessMemoryInfo(h, &mut m as *mut _ as _, m.cb).is_ok();
        _ = CloseHandle(h);
        ok.then(|| (ticks(k) + ticks(u), m.PrivateUsage))
    }
}

/// A process and everything it started
fn tree(root: u32) -> Vec<u32> {
    let mut all = Vec::new();
    unsafe {
        if let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) {
            let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
            let mut more = Process32FirstW(snap, &mut e).is_ok();
            while more {
                all.push((e.th32ProcessID, e.th32ParentProcessID));
                more = Process32NextW(snap, &mut e).is_ok();
            }
            _ = CloseHandle(snap);
        }
    }
    let mut found = vec![root];
    let mut i = 0;
    while i < found.len() {
        let parent = found[i];
        found.extend(all.iter().filter(|(p, up)| *up == parent && *p != 0 && !found.contains(p)).map(|(p, _)| *p).collect::<Vec<_>>());
        i += 1;
    }
    found
}

/// Gives memory that is not in use right now back to Windows.
pub fn trim() {
    unsafe { _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX) };
}

#[cfg(test)]
#[test]
fn reads_numbers() {
    let mut s = System::default();
    s.json();
    let v: serde_json::Value = serde_json::from_str(&s.json()).unwrap();
    assert!(v["ramTotal"].as_f64().unwrap() > 1.0 && v["disk"].as_f64().unwrap() > 0.0, "{v}");
    let own = Own::default().read();
    assert!(own.processes >= 1 && own.app_ram > 100_000.0, "{own:?}");
}
