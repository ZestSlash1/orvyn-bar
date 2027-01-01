//! How the program begins: as the bar, or to end it or remove what it added.
use crate::{app, config, setup};
use std::fs::File;
use std::io::{Read, Seek, Write};
use std::os::fd::AsRawFd;
use std::time::Duration;

/// Holds the process number of the bar that runs, and is locked while it does.
fn lock_file() -> Option<File> {
    std::fs::create_dir_all(config::folder()).ok()?;
    File::options().read(true).write(true).create(true).truncate(false).open(config::folder().join(".running")).ok()
}

fn lock(file: &File) -> bool {
    unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) == 0 }
}

/// Asks the running bar to end, and waits until it has.
fn quit_running() {
    let Some(mut file) = lock_file() else { return };
    let mut text = String::new();
    let _ = file.read_to_string(&mut text);
    for i in 0..60 {
        if lock(&file) {
            return;
        }
        // Nobody but the bar holds this lock, so the number in it is the bar's.
        if let (0, Ok(pid @ 2..)) = (i, text.trim().parse::<i32>()) {
            unsafe { libc::kill(pid, libc::SIGTERM) };
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

pub fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |flag: &str| args.iter().any(|a| a == flag);
    if let Some((crate::image::READ, rest)) = args.split_first().map(|(a, rest)| (a.as_str(), rest)) {
        crate::image::answer(rest);
        return;
    }
    #[cfg(feature = "demo")]
    if let Some(start) = crate::demo::start(&args) {
        return app::run(start);
    }
    if has("--quit") {
        return quit_running();
    }
    if has("--uninstall") {
        quit_running();
        return setup::uninstall();
    }
    let first = !config::file().is_file();
    let Some(mut only_one) = lock_file() else { return };
    if !lock(&only_one) {
        return;
    }
    let _ = only_one.set_len(0).and_then(|_| only_one.rewind()).and_then(|_| write!(only_one, "{}", std::process::id()));
    setup::settle(first);
    app::run(app::Start::default());
}
