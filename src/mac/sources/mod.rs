//! Worker threads that keep the state current. Each sleeps most of the time and touches no window.
#[path = "../../sources/claude.rs"]
pub mod claude;
pub mod gpu;
#[path = "../../sources/homelab.rs"]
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
}

/// Called on the main thread, because news about music arrives there.
pub fn start() -> Controls {
    machine::watch();
    claude::watch();
    homelab::watch();
    media::watch();
    Controls { sound: sound::watch() }
}
