//! The demo's own wallpaper on a Mac, and a tour that takes pictures of everything:
//! `orvyn-bar --demo [folder]`. With a folder it saves its pictures there, and what the program costs by then, and ends;
//! without one it stays. `--laptop` draws everything as on a display with twice the pixels and a camera housing.
//! `--wallpaper=<file>` makes the glass from that picture and leaves the desktop alone: the demo's own wallpaper is kept
//! whole in memory, which would hide what the bar itself uses.
use super::wallpaper;
use crate::act::Act;
use crate::app::Start;
use crate::bar::Panel;
use crate::config::Material;
use crate::image::Source;
use crate::page::{Further, Part, Row};
use crate::window::Display;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::*;
use std::sync::Arc;

pub enum Step {
    Wait,
    Scene(isize),
    Open(Panel),
    Into(Vec<usize>),
    Close,
    Point(f32),
    Leave,
    Key(u16),
    /// A page of the settings window, by its number in `demo::press`.
    Settings(isize),
    Write(&'static str),
    Material(Material),
}

pub struct Tour {
    pub wallpaper: Source,
    /// Draw as on a laptop, whatever this display is.
    laptop: bool,
    /// Whether the program ends with it.
    pub ends: bool,
    folder: String,
    /// What to do, how long that takes in milliseconds, and what the picture of it is called.
    steps: std::vec::IntoIter<(Step, u32, &'static str)>,
    picture: &'static str,
}

impl Tour {
    pub fn change(&self, d: &mut Display) {
        if self.laptop {
            let (w, h) = (d.frame.size.width as f32, d.frame.size.height as f32);
            (d.k, d.tall, d.notch) = (2.0, 37.0, Some((w / 2.0 - 92.0, w / 2.0 + 92.0)));
            (d.screen.right, d.screen.bottom) = ((w * 2.0) as i32, (h * 2.0) as i32);
        }
    }

    /// Takes the picture of the step before, then tells the next one.
    pub fn next(&mut self) -> Option<(Step, u32)> {
        if !self.picture.is_empty() {
            let file = format!("{}/{}.png", self.folder, self.picture);
            let _ = std::process::Command::new("/usr/sbin/screencapture").args(["-x", "-m", &file]).status();
        }
        let Some((step, ms, picture)) = self.steps.next() else {
            let id = std::process::id().to_string();
            if let (true, Ok(out)) = (self.ends, std::process::Command::new("/usr/bin/footprint").args(["-p", &id]).output()) {
                let _ = std::fs::write(format!("{}/memory.txt", self.folder), out.stdout);
            }
            return None;
        };
        self.picture = picture;
        Some((step, ms))
    }
}

fn steps() -> Vec<(Step, u32, &'static str)> {
    use Step::*;
    let mut all = vec![
        (Wait, 1800, "bar-frosted"),
        (Scene(10), 90, "switching-90ms"),
        (Wait, 90, "switching-180ms"),
        (Wait, 1400, "switched"),
        (Scene(2), 1400, "trouble"),
        (Scene(103), 1400, "laptop"),
        (Scene(0), 1000, ""),
        (Point(700.0), 700, "pointing"),
        (Leave, 300, ""),
        (Open(Panel::Orvyn), 70, "opening-70ms"),
        (Wait, 90, "opening-160ms"),
        (Wait, 1300, "orvyn-frosted"),
    ];
    let panels = [
        (Panel::App, "app"),
        (Panel::Menu(1), "menu"),
        (Panel::Agents, "agents"),
        (Panel::Media, "media"),
        (Panel::Servers, "servers"),
        (Panel::Compute, "compute"),
        (Panel::Network, "network"),
        (Panel::Sound, "sound"),
        (Panel::Control, "control"),
        (Panel::Calendar, "calendar"),
    ];
    for (panel, name) in panels {
        all.push((Open(panel), 1300, name));
        if name == "menu" {
            all.push((Key(125), 300, "menu-key"));
            all.push((Into(vec![2, 3]), 900, "submenu"));
        }
    }
    // Each page of the settings, and a server that is written in with the keys.
    all.push((Open(Panel::Settings), 1300, "settings"));
    for (n, name) in
        [(1, "settings-apps"), (10, "settings-app"), (6, ""), (5, "settings-find"), (4, "settings-menus"), (7, "settings-menu")]
    {
        all.push((Settings(n), 1000, name));
    }
    all.extend([
        (Settings(8), 1000, ""),
        (Write("Merge Down"), 300, "settings-entry"),
        (Settings(3), 700, ""),
        (Settings(2), 700, ""),
        (Settings(5), 700, ""),
        (Write("Website"), 200, ""),
        (Key(36), 200, ""),
        (Write("https://example.com:8443/status"), 300, "settings-writing"),
        (Key(36), 900, "settings-servers"),
    ]);
    all.extend([
        (Open(Panel::Orvyn), 120, "changing-120ms"),
        (Wait, 1200, ""),
        (Material(crate::config::Material::Clear), 1600, "orvyn-clear"),
        (Open(Panel::Control), 1300, "control-clear"),
        (Close, 700, "bar-clear"),
        (Material(crate::config::Material::Obsidian), 1400, "bar-obsidian"),
        (Open(Panel::Control), 1300, "control-obsidian"),
        (Close, 70, "closing-70ms"),
        (Wait, 600, "closed"),
    ]);
    all
}

/// A made-up menu, with one of everything that a menu can have.
pub fn menu(path: &[usize]) -> Option<Vec<Part>> {
    let row = |label: &str, key: &str| Part::Row(Row::new(label).act(Act::Pick(vec![0])).key(key));
    let faint = |label: &str, key: &str| Part::Row(Row { faint: true, ..Row::new(label).key(key) });
    Some(match path {
        [0] => vec![
            row("About VS Code", ""),
            Part::Rule,
            row("Settings…", "⌘,"),
            row("Check for Updates…", ""),
            Part::Rule,
            row("Hide VS Code", "⌘H"),
            row("Hide Others", "⌥⌘H"),
            Part::Rule,
            row("Quit VS Code", "⌘Q"),
        ],
        [top, _] => {
            let back = Row { further: Some(Further::Back), ..Row::new("Find").act(Act::Into(vec![*top])) };
            vec![Part::Row(back), Part::Rule, row("Find…", "⌘F"), row("Find Next", "⌘G"), faint("Find Previous", "⇧⌘G")]
        }
        [top] => vec![
            row("Undo", "⌘Z"),
            faint("Redo", "⇧⌘Z"),
            Part::Rule,
            Part::Row(Row { further: Some(Further::Into), ..Row::new("Find").act(Act::Into(vec![*top, 3])) }),
            Part::Rule,
            row("Cut", "⌘X"),
            row("Copy", "⌘C"),
            row("Paste", "⌘V"),
            row("Select All", "⌘A"),
        ],
        _ => return None,
    })
}

/// Covers the display with the demo's own wallpaper.
fn hang(mtm: MainThreadMarker, bright: bool) -> Option<Source> {
    let screen = NSScreen::screens(mtm).firstObject()?;
    let (frame, k) = (screen.frame(), screen.backingScaleFactor());
    let (w, h) = ((frame.size.width * k) as usize, (frame.size.height * k) as usize);
    let pixels = Arc::new(wallpaper(w as i32, h as i32, bright));

    let window = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mtm),
            frame,
            NSWindowStyleMask::Borderless,
            NSBackingStoreType::Buffered,
            false,
        )
    };
    // Over every other window, under the bar.
    window.setLevel(NSStatusWindowLevel);
    unsafe { window.setReleasedWhenClosed(false) };
    if let Some(view) = window.contentView() {
        view.setWantsLayer(true);
        if let Some(layer) = view.layer() {
            let picture = crate::draw::image_of(pixels.to_vec(), w, h);
            unsafe { layer.setContents(Some((*picture).as_ref())) };
        }
    }
    window.orderFrontRegardless();
    std::mem::forget(window);
    Some(Source::Pixels(pixels, w, h))
}

pub fn start(args: &[String]) -> Option<Start> {
    let at = args.iter().position(|a| a == "--demo")?;
    let folder = args.get(at + 1).filter(|a| !a.starts_with("--")).cloned();
    super::settle(args.iter().find_map(|a| a.strip_prefix("--material=")).unwrap_or("frosted"));
    let mtm = MainThreadMarker::new()?;
    NSApplication::sharedApplication(mtm);
    let wallpaper = match args.iter().find_map(|a| a.strip_prefix("--wallpaper=")) {
        Some(file) => Source::File(file.into(), true),
        None => hang(mtm, args.iter().any(|a| a == "--bright"))?,
    };

    let steps = if folder.is_some() { steps() } else { Vec::new() };
    let ends = folder.is_some();
    let laptop = args.iter().any(|a| a == "--laptop");
    Some(Start { demo: Some(Tour { wallpaper, laptop, ends, folder: folder.unwrap_or_default(), steps: steps.into_iter(), picture: "" }) })
}
