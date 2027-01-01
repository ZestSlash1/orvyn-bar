//! Processor, memory, network and battery, once a second.
use super::gpu::Card;
use crate::state::{self, Battery, Network, System, Topic};
use objc2_core_foundation::{CFArray, CFBoolean, CFDictionary, CFNumber, CFRetained, CFString, CFType, ConcreteType};
use std::collections::HashMap;
use std::ffi::{c_void, CStr};
use std::mem::{size_of, zeroed};
use std::net::{IpAddr, UdpSocket};
use std::ptr::{null_mut, NonNull};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[link(name = "System")]
unsafe extern "C-unwind" {
    fn mach_host_self() -> u32;
    fn host_statistics64(host: u32, flavor: i32, out: *mut i32, count: *mut u32) -> i32;
}

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C-unwind" {
    fn IOPSCopyPowerSourcesInfo() -> *mut CFType;
    fn IOPSCopyPowerSourcesList(info: &CFType) -> *mut CFArray;
    /// Belongs to `info`.
    fn IOPSGetPowerSourceDescription(info: &CFType, source: &CFType) -> *const CFDictionary;
}

#[link(name = "SystemConfiguration", kind = "framework")]
unsafe extern "C-unwind" {
    fn SCNetworkInterfaceCopyAll() -> *mut CFArray;
    fn SCNetworkInterfaceGetBSDName(i: &CFType) -> Option<&CFString>;
    fn SCNetworkInterfaceGetLocalizedDisplayName(i: &CFType) -> Option<&CFString>;
}

fn setting<T>(name: &CStr) -> Option<T> {
    unsafe {
        let (mut out, mut size) = (zeroed::<T>(), size_of::<T>());
        let r = libc::sysctlbyname(name.as_ptr(), &mut out as *mut T as *mut c_void, &mut size, null_mut(), 0);
        (r == 0 && size == size_of::<T>()).then_some(out)
    }
}

/// Ticks spent doing nothing, and all ticks. They are 32 bits wide and start over after some weeks.
fn processor_times(host: u32) -> [u32; 4] {
    const LOAD: i32 = 3;
    let (mut ticks, mut count) = ([0u32; 4], 4);
    unsafe { host_statistics64(host, LOAD, ticks.as_mut_ptr() as *mut i32, &mut count) };
    ticks
}

fn busy(before: [u32; 4], now: [u32; 4]) -> u32 {
    let spent: [u64; 4] = std::array::from_fn(|i| now[i].wrapping_sub(before[i]) as u64);
    let all: u64 = spent.iter().sum();
    // User, system, idle, nice.
    ((all - spent[2]) as f64 / all.max(1) as f64 * 100.0).round() as u32
}

/// What Activity Monitor calls "Memory Used": what apps hold, what cannot move, and what is compressed.
fn memory_used(host: u32) -> u64 {
    const MEMORY: i32 = 4;
    unsafe {
        let mut m: libc::vm_statistics64 = zeroed();
        let mut count = (size_of::<libc::vm_statistics64>() / size_of::<i32>()) as u32;
        if host_statistics64(host, MEMORY, &mut m as *mut _ as *mut i32, &mut count) != 0 {
            return 0;
        }
        let apps = m.internal_page_count.saturating_sub(m.purgeable_count) as u64;
        (apps + m.wire_count as u64 + m.compressor_page_count as u64) * libc::sysconf(libc::_SC_PAGESIZE) as u64
    }
}

/// The address this computer has on the way to the internet. Connecting a UDP socket picks a route and sends nothing.
fn local_ip() -> Option<IpAddr> {
    let s = UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("1.1.1.1:80").ok()?;
    Some(s.local_addr().ok()?.ip())
}

/// The interface with that address, such as `en0`.
fn interface(ip: IpAddr) -> Option<String> {
    let IpAddr::V4(ip) = ip else { return None };
    unsafe {
        let mut all = null_mut();
        if libc::getifaddrs(&mut all) != 0 {
            return None;
        }
        let (mut at, mut found) = (all, None);
        while let Some(i) = at.as_ref() {
            if let Some(a) = i.ifa_addr.as_ref().filter(|a| a.sa_family as i32 == libc::AF_INET) {
                let a = &*(a as *const libc::sockaddr as *const libc::sockaddr_in);
                if a.sin_addr.s_addr.to_ne_bytes() == ip.octets() {
                    found = Some(CStr::from_ptr(i.ifa_name).to_string_lossy().into_owned());
                    break;
                }
            }
            at = i.ifa_next;
        }
        libc::freeifaddrs(all);
        found
    }
}

/// What it has received and sent so far, in bytes, and how fast it is, in bits a second.
fn traffic(name: &str) -> Option<(u64, u64, u64)> {
    unsafe {
        let index = libc::if_nametoindex(std::ffi::CString::new(name).ok()?.as_ptr());
        let mut ask = [libc::CTL_NET, libc::PF_ROUTE, 0, 0, libc::NET_RT_IFLIST2, index as i32];
        let mut size = 0;
        if index == 0 || libc::sysctl(ask.as_mut_ptr(), 6, null_mut(), &mut size, null_mut(), 0) != 0 {
            return None;
        }
        let mut out = vec![0u8; size];
        if libc::sysctl(ask.as_mut_ptr(), 6, out.as_mut_ptr() as *mut c_void, &mut size, null_mut(), 0) != 0 {
            return None;
        }
        let mut at = 0;
        // Each message starts with its length, its version and its kind.
        while at + 4 <= size {
            let long = u16::from_ne_bytes([out[at], out[at + 1]]) as usize;
            if out[at + 3] as i32 == libc::RTM_IFINFO2 && at + size_of::<libc::if_msghdr2>() <= size {
                let m: libc::if_msghdr2 = std::ptr::read_unaligned(out.as_ptr().add(at) as *const _);
                return Some((m.ifm_data.ifi_ibytes, m.ifm_data.ifi_obytes, m.ifm_data.ifi_baudrate));
            }
            at += long.max(4);
        }
        None
    }
}

fn list(p: *mut CFArray) -> Vec<CFRetained<CFType>> {
    let Some(p) = NonNull::new(p) else { return Vec::new() };
    // SAFETY: both lists this reads hold objects of Core Foundation.
    unsafe { CFRetained::from_raw(p).cast_unchecked::<CFType>().iter().collect() }
}

/// What people call the interfaces: "Wi-Fi" rather than `en0`.
fn names() -> HashMap<String, String> {
    let all = list(unsafe { SCNetworkInterfaceCopyAll() });
    all.iter()
        .filter_map(|i| unsafe {
            Some((SCNetworkInterfaceGetBSDName(i)?.to_string(), SCNetworkInterfaceGetLocalizedDisplayName(i)?.to_string()))
        })
        .collect()
}

fn battery() -> Option<Battery> {
    unsafe {
        let info = CFRetained::from_raw(NonNull::new(IOPSCopyPowerSourcesInfo())?);
        for source in list(IOPSCopyPowerSourcesList(&info)) {
            let Some(d) = IOPSGetPowerSourceDescription(&info, &source).as_ref() else { continue };
            let d = d.cast_unchecked::<CFString, CFType>();
            fn get<T: ConcreteType>(d: &CFDictionary<CFString, CFType>, key: &'static str) -> Option<CFRetained<T>> {
                d.get(&CFString::from_static_str(key))?.downcast::<T>().ok()
            }
            let text = |key| get::<CFString>(d, key).map(|t| t.to_string());
            let number = |key| get::<CFNumber>(d, key).and_then(|n| n.as_i32());
            // A mouse or a battery in a socket can be listed too.
            if text("Type").as_deref() != Some("InternalBattery") || get::<CFBoolean>(d, "Is Present").is_some_and(|b| !b.as_bool()) {
                continue;
            }
            let (now, full) = (number("Current Capacity")?, number("Max Capacity")?.max(1));
            return Some(Battery {
                percent: (now * 100 / full).clamp(0, 100) as u32,
                charging: text("Power Source State").as_deref() == Some("AC Power"),
                // Below zero while macOS is still working it out.
                minutes_left: number("Time to Empty").and_then(|m| u32::try_from(m).ok()).filter(|m| *m > 0),
            });
        }
        None
    }
}

fn uptime() -> u64 {
    let since = setting::<libc::timeval>(c"kern.boottime").map_or(0, |t| t.tv_sec as u64);
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()).saturating_sub(since) / 60
}

pub fn watch() {
    super::spawn("machine", || {
        let host = unsafe { mach_host_self() };
        let card = Card::find();
        let ram_total = setting::<u64>(c"hw.memsize").unwrap_or(0);
        let mut known = names();
        let mut times = processor_times(host);
        let mut last: Option<(String, u64, u64, Instant)> = None;
        let mut route: Option<(String, String)> = None;
        let mut gpu = None;
        let mut second = 0u64;
        loop {
            std::thread::sleep(Duration::from_secs(1));
            second += 1;
            let now = processor_times(host);
            let cpu = busy(std::mem::replace(&mut times, now), now);
            if second % 2 == 1 {
                gpu = card.as_ref().map(Card::read);
            }
            let system = System { cpu, ram: memory_used(host), ram_total, gpu: gpu.clone(), uptime: uptime() };

            if second % 10 == 1 {
                state::put(Topic::Battery, battery(), |s| &mut s.battery);
            }
            if second % 5 == 1 {
                route = local_ip().and_then(|ip| Some((interface(ip)?, ip.to_string())));
                if route.as_ref().is_some_and(|r| !known.contains_key(&r.0)) {
                    // A new adapter, or a VPN, which has no name here.
                    known = names();
                    if let Some((name, _)) = &route {
                        known.entry(name.clone()).or_insert(if name.starts_with("utun") { "VPN".into() } else { name.clone() });
                    }
                }
            }
            let network = route.as_ref().and_then(|(name, ip)| {
                let (received, sent, speed) = traffic(name)?;
                let at = Instant::now();
                let (down, up) = match &last {
                    Some((same, r, s, before)) if same == name => {
                        let t = at.duration_since(*before).as_secs_f64();
                        (received.saturating_sub(*r) as f64 / t, sent.saturating_sub(*s) as f64 / t)
                    }
                    _ => (0.0, 0.0),
                };
                last = Some((name.clone(), received, sent, at));
                let name = known.get(name).cloned().unwrap_or_else(|| name.clone());
                Some(Network { on: true, name, mbps: speed / 1_000_000, ip: ip.clone(), down, up })
            });
            let network = network.unwrap_or_default();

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_through_an_overflow() {
        assert_eq!(busy([u32::MAX - 9, 0, 0, 0], [15, 0, 75, 0]), 25);
        assert_eq!(busy([0; 4], [0; 4]), 0);
    }

    #[test]
    fn this_mac_answers() {
        let host = unsafe { mach_host_self() };
        let total = setting::<u64>(c"hw.memsize").unwrap();
        assert!((1..total).contains(&memory_used(host)));
        assert!(processor_times(host).iter().any(|t| *t > 0));
        assert!(uptime() < 60 * 24 * 3650);
        // A loopback interface is always there.
        assert_eq!(interface("127.0.0.1".parse().unwrap()).as_deref(), Some("lo0"));
        assert!(traffic("lo0").is_some());
    }
}
