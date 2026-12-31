//! The volume of whatever plays sound right now.
use crate::state::{self, Sound, Topic};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Media::Audio::{eConsole, eRender, Endpoints::IAudioEndpointVolume, IMMDeviceEnumerator, MMDeviceEnumerator};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED, STGM_READ};

pub enum Command {
    /// 0 to 1.
    Set(f32),
    Step(f32),
    Mute,
}

fn output(all: &IMMDeviceEnumerator) -> windows::core::Result<(IAudioEndpointVolume, String)> {
    unsafe {
        let device = all.GetDefaultAudioEndpoint(eRender, eConsole)?;
        let name = device.OpenPropertyStore(STGM_READ)?.GetValue(&PKEY_Device_FriendlyName)?.to_string();
        Ok((device.Activate(CLSCTX_ALL, None)?, name))
    }
}

fn apply(v: &IAudioEndpointVolume, command: Command) -> windows::core::Result<()> {
    let none = std::ptr::null();
    unsafe {
        let set = |level: f32, unmute: bool| {
            v.SetMasterVolumeLevelScalar(level.clamp(0.0, 1.0), none)?;
            if unmute {
                v.SetMute(false, none)
            } else {
                Ok(())
            }
        };
        match command {
            Command::Set(level) => set(level, level > 0.0),
            Command::Step(by) => set(v.GetMasterVolumeLevelScalar()? + by, by > 0.0),
            Command::Mute => v.SetMute(!v.GetMute()?.as_bool(), none),
        }
    }
}

pub fn watch() -> Sender<Command> {
    let (send, commands) = channel();
    super::spawn("sound", move || {
        let all: windows::core::Result<IMMDeviceEnumerator> = unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
        };
        let Ok(all) = all else { return };
        let (mut current, mut checked) = (output(&all).ok(), Instant::now());
        loop {
            let command = commands.recv_timeout(Duration::from_millis(200));
            if matches!(command, Err(RecvTimeoutError::Disconnected)) {
                return;
            }
            // Headphones come and go.
            if checked.elapsed() > Duration::from_secs(2) {
                current = output(&all).ok();
                checked = Instant::now();
            }
            let sound = match &current {
                None => Sound { level: 0, muted: true, device: "No output".into() },
                Some((v, device)) => {
                    if let Ok(c) = command {
                        let _ = apply(v, c);
                    }
                    let (level, muted) = unsafe { (v.GetMasterVolumeLevelScalar().unwrap_or(0.0), v.GetMute().is_ok_and(|m| m.as_bool())) };
                    Sound { level: (level * 100.0).round() as u32, muted, device: device.clone() }
                }
            };
            state::put(Topic::Sound, sound, |s| &mut s.sound);
        }
    });
    send
}
