//! Worker threads that keep the state current. Each sleeps most of the time and touches no window.
pub mod claude;
pub mod gpu;
pub mod homelab;
pub mod machine;
pub mod media;
pub mod sound;

use std::sync::mpsc::Sender;

/// Small stacks: these threads only make short system calls.
fn spawn(name: &str, work: impl FnOnce() + Send + 'static) {
    let _ = std::thread::Builder::new().name(name.into()).stack_size(256 * 1024).spawn(work);
}

pub struct Controls {
    pub sound: Sender<sound::Command>,
    pub media: Sender<media::Command>,
}

pub fn start() -> Controls {
    machine::watch();
    claude::watch();
    homelab::watch();
    Controls { sound: sound::watch(), media: media::watch() }
}
