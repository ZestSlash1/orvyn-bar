#![cfg_attr(not(test), windows_subsystem = "windows")]
//! Orvyn Bar: a menu bar for Windows.
mod act;
mod app;
mod appbar;
mod apps;
mod bar;
mod config;
#[cfg(feature = "demo")]
mod demo;
mod draw;
mod focus;
mod format;
mod image;
mod menus;
mod page;
mod panels;
mod setup;
mod sheet;
mod sources;
mod state;
mod theme;
mod usage;
mod window;

use std::time::Duration;
use windows::core::w;
use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, HWND, LPARAM, WPARAM};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW, WM_CLOSE};

/// The bar that is running, if there is one.
fn running() -> Option<HWND> {
    unsafe { FindWindowW(window::CLASS, w!("Orvyn Bar")).ok() }
}

/// Asks the running bar to end, and waits until it has.
fn quit_running() {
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

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |flag: &str| args.iter().any(|a| a == flag);
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    #[cfg(feature = "demo")]
    if let Some(start) = demo::start(&args) {
        return run(start);
    }
    if has("--quit") {
        return quit_running();
    }
    if has("--uninstall") {
        quit_running();
        return setup::uninstall();
    }
    if has("--install") {
        quit_running();
        if let Ok(exe) = setup::install() {
            let _ = std::process::Command::new(exe).spawn();
        }
        return;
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
    // The compositor lives on this thread's queue, so the queue has to outlive everything else here.
    let Ok(_queue) = draw::dispatcher() else { return };
    if let Ok(mut app) = app::App::new(start) {
        app.run();
    }
}
