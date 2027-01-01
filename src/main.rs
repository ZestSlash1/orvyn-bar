#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]
//! Orvyn Bar: a menu bar for Windows and macOS.
//!
//! What the bar shows and how it behaves is the same code on both. Below it, each system has its own half under the
//! same names: Windows here, macOS in `mac`.
#[cfg(not(any(windows, target_os = "macos")))]
compile_error!("Orvyn Bar runs on Windows and macOS.");

mod act;
mod bar;
mod config;
#[cfg(feature = "demo")]
mod demo;
mod field;
mod focus;
mod format;
mod forms;
mod menus;
mod page;
mod panels;
mod settings;
mod sheet;
mod state;
mod theme;
mod words;

#[cfg(windows)]
mod app;
#[cfg(target_os = "macos")]
#[path = "mac/app.rs"]
mod app;
#[cfg(windows)]
mod appbar;
#[cfg(windows)]
mod apps;
#[cfg(target_os = "macos")]
#[path = "mac/apps.rs"]
mod apps;
#[cfg(windows)]
mod clipboard;
#[cfg(target_os = "macos")]
#[path = "mac/clipboard.rs"]
mod clipboard;
#[cfg(windows)]
mod draw;
#[cfg(target_os = "macos")]
#[path = "mac/draw/mod.rs"]
mod draw;
#[cfg(windows)]
mod image;
#[cfg(target_os = "macos")]
#[path = "mac/image.rs"]
mod image;
#[cfg(windows)]
mod setup;
#[cfg(target_os = "macos")]
#[path = "mac/setup.rs"]
mod setup;
#[cfg(windows)]
mod sources;
#[cfg(target_os = "macos")]
#[path = "mac/sources/mod.rs"]
mod sources;
#[cfg(windows)]
mod start;
#[cfg(target_os = "macos")]
#[path = "mac/start.rs"]
mod start;
#[cfg(windows)]
mod usage;
#[cfg(target_os = "macos")]
#[path = "mac/usage.rs"]
mod usage;
#[cfg(windows)]
mod welcome;
#[cfg(windows)]
mod window;
#[cfg(target_os = "macos")]
#[path = "mac/window.rs"]
mod window;

fn main() {
    start::main();
}
