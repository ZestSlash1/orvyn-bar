//! How the program begins: as the bar, or to install, remove or end it.
use crate::welcome::{self, Choice};
use crate::{app, draw, setup, window};
use std::time::Duration;
use windows::core::w;
#[cfg(feature = "demo")]
use windows::Win32::Foundation::RECT;
use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, HWND, LPARAM, WPARAM};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW, WM_CLOSE};

/// The bar that is running, if there is one.
fn running() -> Option<HWND> {
    unsafe { FindWindowW(window::CLASS, w!("Orvyn Bar")).ok() }
}

/// Asks the running bar to end, and waits until it has.
pub fn quit_running() {
    for i in 0..60 {
        let Some(hwnd) = running() else { break };
        if i == 0 {
            unsafe {
                let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

pub fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |flag: &str| args.iter().any(|a| a == flag);
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    #[cfg(feature = "demo")]
    if let Some(start) = crate::demo::start(&args) {
        let Ok(_queue) = draw::dispatcher() else { return };
        return run(start);
    }
    // The card that installs the bar, somewhere off the screen: --card=<left>,<top>,<scale>
    #[cfg(feature = "demo")]
    if let Some(at) = args.iter().find_map(|a| a.strip_prefix("--card=")) {
        let n: Vec<f32> = at.split(',').filter_map(|n| n.parse().ok()).collect();
        let (Ok(_queue), &[x, y, k]) = (draw::dispatcher(), &n[..]) else { return };
        let screen = RECT { left: x as i32, top: y as i32, right: x as i32 + 1200, bottom: y as i32 + 900 };
        let _ = welcome::ask(has("--running"), Some(window::Display { screen, k, monitor: 0 }));
        return;
    }
    if has("--quit") {
        return quit_running();
    }
    if has("--uninstall") {
        quit_running();
        return setup::uninstall();
    }
    if has("--install") {
        if let Ok(exe) = setup::install(true) {
            let _ = std::process::Command::new(exe).spawn();
        }
        return;
    }
    // The compositor lives on this thread's queue, so the queue has to outlive everything else here.
    let Ok(_queue) = draw::dispatcher() else { return };
    if !has("--run") && setup::is_new_here() {
        match welcome::ask(running().is_some(), None) {
            Ok(Choice::Nothing) => return,
            Ok(Choice::Installed(exe)) => {
                let _ = std::process::Command::new(exe).spawn();
                return;
            }
            // Without the card, the bar is still better than nothing.
            Ok(Choice::Try) | Err(_) => {}
        }
    }
    let _only_one = unsafe {
        let mutex = CreateMutexW(None, false, w!("OrvynBarSingleInstance"));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return;
        }
        mutex
    };
    run(app::Start::default());
}

fn run(start: app::Start) {
    if let Ok(mut app) = app::App::new(start) {
        app.run();
    }
}
