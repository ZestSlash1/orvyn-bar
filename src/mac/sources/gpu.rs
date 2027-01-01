//! How busy the graphics are, from the numbers every Mac's graphics driver keeps.
use crate::state::Gpu;
use objc2_core_foundation::{CFData, CFDictionary, CFNumber, CFRetained, CFString, CFType};
use std::ffi::{c_char, c_void};
use std::ptr::{null, NonNull};

type Object = u32;

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C-unwind" {
    fn IOServiceMatching(name: *const c_char) -> *mut c_void;
    fn IOServiceGetMatchingServices(port: u32, matching: *mut c_void, out: *mut Object) -> i32;
    fn IOIteratorNext(iterator: Object) -> Object;
    fn IOObjectRelease(object: Object) -> i32;
    fn IORegistryEntryCreateCFProperty(entry: Object, key: &CFString, allocator: *const c_void, options: u32) -> *mut CFType;
    fn IORegistryEntrySearchCFProperty(
        entry: Object,
        plane: *const c_char,
        key: &CFString,
        allocator: *const c_void,
        options: u32,
    ) -> *mut CFType;
}

fn owned(p: *mut CFType) -> Option<CFRetained<CFType>> {
    NonNull::new(p).map(|p| unsafe { CFRetained::from_raw(p) })
}

pub struct Card {
    entry: Object,
    name: String,
    /// Bytes of its own memory; 0 where it shares the computer's.
    total: u64,
}

impl Drop for Card {
    fn drop(&mut self) {
        unsafe { IOObjectRelease(self.entry) };
    }
}

/// A property of the card, or of what it is plugged into.
fn about(entry: Object, key: &'static str) -> Option<CFRetained<CFType>> {
    const UPWARDS: u32 = 1 | 2;
    owned(unsafe { IORegistryEntrySearchCFProperty(entry, c"IOService".as_ptr(), &CFString::from_static_str(key), null(), UPWARDS) })
}

fn name(entry: Object) -> String {
    let Some(v) = about(entry, "model") else { return "Graphics".into() };
    let text = match v.downcast::<CFString>() {
        Ok(text) => text.to_string(),
        // Intel Macs keep it as plain bytes that end in a zero.
        Err(v) => v.downcast::<CFData>().map_or(String::new(), |d| String::from_utf8_lossy(&d.to_vec()).into_owned()),
    };
    short(&text)
}

fn short(text: &str) -> String {
    let text = text.trim_end_matches('\0').trim();
    let text = ["AMD ", "NVIDIA "].iter().fold(text, |t, maker| t.strip_prefix(maker).unwrap_or(t));
    if text.is_empty() { "Graphics" } else { text }.to_string()
}

impl Card {
    /// Of several cards, the one with memory of its own does the heavy work.
    pub fn find() -> Option<Card> {
        let mut best: Option<Card> = None;
        unsafe {
            let mut all = 0;
            if IOServiceGetMatchingServices(0, IOServiceMatching(c"IOAccelerator".as_ptr()), &mut all) != 0 {
                return None;
            }
            loop {
                let entry = IOIteratorNext(all);
                if entry == 0 {
                    break;
                }
                let name = name(entry);
                let shared = name.contains("Intel") || name.contains("Apple");
                let megabytes = about(entry, "VRAM,totalMB").and_then(|v| v.downcast::<CFNumber>().ok()).and_then(|n| n.as_i64());
                let total = if shared { 0 } else { megabytes.unwrap_or(0).max(0) as u64 * (1 << 20) };
                let card = Card { entry, name, total };
                if best.as_ref().is_none_or(|b| card.total > b.total) {
                    best = Some(card);
                }
            }
            IOObjectRelease(all);
        }
        best
    }

    pub fn read(&self) -> Gpu {
        let key = CFString::from_static_str("PerformanceStatistics");
        let all = owned(unsafe { IORegistryEntryCreateCFProperty(self.entry, &key, null(), 0) });
        let all = all.and_then(|v| v.downcast::<CFDictionary>().ok());
        let number = |name: &'static str| {
            // SAFETY: the keys of this list are texts, and the downcast says what a value is.
            let all = unsafe { all.as_ref()?.cast_unchecked::<CFString, CFType>() };
            all.get(&CFString::from_static_str(name))?.downcast::<CFNumber>().ok()?.as_i64()
        };
        let load = number("Device Utilization %").or_else(|| number("GPU Activity(%)")).unwrap_or(0);
        Gpu {
            name: self.name.clone(),
            load: load.clamp(0, 100) as u32,
            temperature: number("Temperature(C)").unwrap_or(0).clamp(0, 150) as u32,
            used: number("vramUsedBytes").or_else(|| number("inUseVidMemoryBytes")).unwrap_or(0).max(0) as u64,
            total: self.total,
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn names_are_short() {
        assert_eq!(super::short("AMD Radeon Pro 560X\0"), "Radeon Pro 560X");
        assert_eq!(super::short("Apple M1"), "Apple M1");
        assert_eq!(super::short(""), "Graphics");
    }
}
