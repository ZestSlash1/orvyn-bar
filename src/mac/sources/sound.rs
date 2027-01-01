//! The volume of whatever plays sound right now. Core Audio says when it changes, so this thread sleeps until then.
use crate::state::{self, Sound, Topic};
use objc2_core_foundation::{CFRetained, CFString};
use std::ffi::c_void;
use std::ptr::{null, NonNull};
use std::sync::mpsc::{channel, Sender};
use std::sync::OnceLock;

pub enum Command {
    /// 0 to 1.
    Set(f32),
    Step(f32),
    Mute,
    /// Something changed elsewhere.
    Look,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Address {
    selector: u32,
    scope: u32,
    element: u32,
}

type Listener = unsafe extern "C-unwind" fn(u32, u32, *const Address, *mut c_void) -> i32;

#[link(name = "CoreAudio", kind = "framework")]
unsafe extern "C-unwind" {
    fn AudioObjectGetPropertyData(id: u32, at: *const Address, n: u32, q: *const c_void, size: *mut u32, out: *mut c_void) -> i32;
    fn AudioObjectSetPropertyData(id: u32, at: *const Address, n: u32, q: *const c_void, size: u32, data: *const c_void) -> i32;
    fn AudioObjectAddPropertyListener(id: u32, at: *const Address, listener: Listener, data: *mut c_void) -> i32;
    fn AudioObjectRemovePropertyListener(id: u32, at: *const Address, listener: Listener, data: *mut c_void) -> i32;
}

// The volume of a device as a whole is this framework's, even where the device only has one for each side.
#[link(name = "AudioToolbox", kind = "framework")]
unsafe extern "C-unwind" {}

const SYSTEM: u32 = 1;

const fn at(selector: &[u8; 4], scope: &[u8; 4]) -> Address {
    Address { selector: u32::from_be_bytes(*selector), scope: u32::from_be_bytes(*scope), element: 0 }
}
const OUTPUT: Address = at(b"dOut", b"glob");
const VOLUME: Address = at(b"vmvc", b"outp");
const MUTE: Address = at(b"mute", b"outp");
const NAME: Address = at(b"lnam", b"glob");

/// SAFETY: `T` has to be what Core Audio keeps at this address.
unsafe fn get<T: Copy>(id: u32, at: Address, mut value: T) -> Option<T> {
    let mut size = size_of::<T>() as u32;
    let r = unsafe { AudioObjectGetPropertyData(id, &at, 0, null(), &mut size, &mut value as *mut T as *mut c_void) };
    (r == 0).then_some(value)
}

/// SAFETY: as for `get`.
unsafe fn set<T: Copy>(id: u32, at: Address, value: T) {
    unsafe { AudioObjectSetPropertyData(id, &at, 0, null(), size_of::<T>() as u32, &value as *const T as *const c_void) };
}

static NEWS: OnceLock<Sender<Command>> = OnceLock::new();

unsafe extern "C-unwind" fn changed(_: u32, _: u32, _: *const Address, _: *mut c_void) -> i32 {
    if let Some(to) = NEWS.get() {
        let _ = to.send(Command::Look);
    }
    0
}

fn output() -> Option<u32> {
    unsafe { get(SYSTEM, OUTPUT, 0u32) }.filter(|id| *id != 0)
}

fn name(id: u32) -> String {
    let text = unsafe { get(id, NAME, null::<CFString>()) }.and_then(|p| NonNull::new(p as *mut CFString));
    text.map_or(String::new(), |p| unsafe { CFRetained::from_raw(p) }.to_string())
}

fn apply(id: u32, c: Command) {
    unsafe {
        let level = |v: f32, unmute: bool| {
            set(id, VOLUME, v.clamp(0.0, 1.0));
            if unmute {
                set(id, MUTE, 0u32);
            }
        };
        match c {
            Command::Set(v) => level(v, v > 0.0),
            Command::Step(by) => level(get(id, VOLUME, 0f32).unwrap_or(0.0) + by, by > 0.0),
            Command::Mute => set(id, MUTE, u32::from(get(id, MUTE, 0u32) == Some(0))),
            Command::Look => {}
        }
    }
}

fn read(id: u32) -> Sound {
    let (level, muted) = unsafe { (get(id, VOLUME, 0f32), get(id, MUTE, 0u32)) };
    // A display or an interface may have no volume of its own; it always plays as loud as it can.
    Sound { level: (level.unwrap_or(1.0) * 100.0).round() as u32, muted: muted.is_some_and(|m| m != 0), device: name(id) }
}

pub fn watch() -> Sender<Command> {
    let (send, commands) = channel();
    let _ = NEWS.set(send.clone());
    super::spawn("sound", move || {
        let listen = |id: u32, on: bool| unsafe {
            for at in [VOLUME, MUTE] {
                if on {
                    AudioObjectAddPropertyListener(id, &at, changed, std::ptr::null_mut());
                } else {
                    AudioObjectRemovePropertyListener(id, &at, changed, std::ptr::null_mut());
                }
            }
        };
        unsafe { AudioObjectAddPropertyListener(SYSTEM, &OUTPUT, changed, std::ptr::null_mut()) };
        let mut device = None;
        let mut command = Some(Command::Look);
        while let Some(c) = command {
            let now = output();
            if now != device {
                // Headphones come and go.
                if let Some(old) = device {
                    listen(old, false);
                }
                if let Some(new) = now {
                    listen(new, true);
                }
                device = now;
            }
            let sound = match device {
                None => Sound { level: 0, muted: true, device: "No output".into() },
                Some(id) => {
                    apply(id, c);
                    read(id)
                }
            };
            state::put(Topic::Sound, sound, |s| &mut s.sound);
            command = commands.recv().ok();
        }
    });
    send
}
