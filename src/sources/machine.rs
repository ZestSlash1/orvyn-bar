//! Processor, memory, network and battery, once a second.
use super::gpu::Card;
use crate::apps::wide;
use crate::state::{self, Battery, Network, System, Topic};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::FILETIME;
use windows::Win32::NetworkManagement::IpHelper::{GetBestInterface, GetIfEntry2, MIB_IF_ROW2};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::SystemInformation::{GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::GetSystemTimes;

fn processor_times() -> (u64, u64) {
    let ticks = |f: FILETIME| (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64;
    let (mut idle, mut kernel, mut user) = Default::default();
    unsafe {
        let _ = GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user));
    }
    (ticks(idle), ticks(kernel) + ticks(user)) // kernel time already includes idle
}

/// The adapter that carries traffic to the internet, so virtual switches and VPNs are not counted twice.
fn adapter() -> Option<MIB_IF_ROW2> {
    unsafe {
        let mut row = MIB_IF_ROW2::default();
        if GetBestInterface(u32::from_ne_bytes([1, 1, 1, 1]), &mut row.InterfaceIndex) != 0 {
            return None;
        }
        GetIfEntry2(&mut row).is_ok().then_some(row)
    }
}

fn local_ip() -> String {
    // Connecting a UDP socket picks a route and sends nothing.
    let find = || {
        let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
        s.connect("1.1.1.1:80").ok()?;
        Some(s.local_addr().ok()?.ip().to_string())
    };
    find().unwrap_or_default()
}

fn battery() -> Option<Battery> {
    let mut s = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut s) }.ok()?;
    // 128 means no battery; 255 means unknown.
    if s.BatteryFlag & 128 != 0 || s.BatteryLifePercent > 100 {
        return None;
    }
    let left = (s.BatteryLifeTime != u32::MAX).then_some(s.BatteryLifeTime / 60);
    Some(Battery { percent: s.BatteryLifePercent as u32, charging: s.ACLineStatus == 1, minutes_left: left })
}

pub fn watch() {
    super::spawn("machine", || {
        let mut card = Card::find();
        let mut times = processor_times();
        let mut last: Option<(u32, u64, u64, Instant)> = None;
        let mut ip = String::new();
        let mut second = 0u64;
        loop {
            std::thread::sleep(Duration::from_secs(1));
            second += 1;
            let now = processor_times();
            let cpu = 100.0 * (1.0 - (now.0 - times.0) as f64 / (now.1 - times.1).max(1) as f64);
            times = now;
            let mut memory = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
            unsafe {
                let _ = GlobalMemoryStatusEx(&mut memory);
            }
            let system = System {
                cpu: cpu.clamp(0.0, 100.0).round() as u32,
                ram: memory.ullTotalPhys - memory.ullAvailPhys,
                ram_total: memory.ullTotalPhys,
                gpu: card.as_mut().map(Card::read),
                uptime: unsafe { GetTickCount64() } / 60_000,
            };

            if second % 10 == 1 {
                ip = local_ip();
                state::put(Topic::Battery, battery(), |s| &mut s.battery);
            }
            let network = adapter().map_or_else(Network::default, |row| {
                let at = Instant::now();
                let (down, up) = match last {
                    Some((index, received, sent, before)) if index == row.InterfaceIndex => {
                        let s = at.duration_since(before).as_secs_f64();
                        (row.InOctets.saturating_sub(received) as f64 / s, row.OutOctets.saturating_sub(sent) as f64 / s)
                    }
                    _ => (0.0, 0.0),
                };
                last = Some((row.InterfaceIndex, row.InOctets, row.OutOctets, at));
                Network { on: true, name: wide(&row.Alias), mbps: row.ReceiveLinkSpeed / 1_000_000, ip: ip.clone(), down, up }
            });

            {
                let mut s = state::read();
                state::remember(&mut s.past.cpu, system.cpu as f32);
                state::remember(&mut s.past.gpu, system.gpu.as_ref().map_or(0, |g| g.load) as f32);
                state::remember(&mut s.past.down, network.down as f32);
                state::remember(&mut s.past.up, network.up as f32);
            }
            state::put(Topic::System, system, |s| &mut s.system);
            state::put(Topic::Network, network, |s| &mut s.network);
        }
    });
}
