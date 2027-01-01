//! Other apps: which one is in front, starting and leaving them, and the menus they share through Accessibility.
use crate::act::{Act, WindowAct};
use crate::page::{Further, Part, Row};
use crate::state::{self, Topic};
use block2::RcBlock;
use objc2::rc::Retained;
use objc2_app_kit::*;
use objc2_application_services::{
    kAXTrustedCheckOptionPrompt, AXCopyMultipleAttributeOptions, AXError, AXIsProcessTrustedWithOptions, AXUIElement,
};
use objc2_core_foundation::{CFArray, CFBoolean, CFDictionary, CFNumber, CFRetained, CFString, CFType, ConcreteType};
use objc2_core_graphics::{CGEvent, CGEventFlags, CGEventTapLocation};
use objc2_foundation::{NSArray, NSError, NSString, NSURL};
use std::ptr::{null, NonNull};
use std::sync::mpsc::{channel, Sender};
use std::time::Duration;

// ---------- Who is there ----------
#[derive(Clone, PartialEq, Debug)]
pub struct App {
    pub pid: i32,
    /// The bundle identifier in lower case, or the name where there is none.
    pub id: String,
    pub name: String,
}

fn describe(a: &NSRunningApplication) -> App {
    let name = a.localizedName().map_or(String::new(), |n| n.to_string());
    let id = a.bundleIdentifier().map_or_else(|| name.clone(), |i| i.to_string());
    App { pid: a.processIdentifier(), id: id.to_lowercase(), name }
}

/// The app in front. Nothing while it is this one, or while one app hands over to the next.
pub fn front() -> Option<App> {
    let app = describe(&*NSWorkspace::sharedWorkspace().frontmostApplication()?);
    (app.pid > 0 && app.pid != std::process::id() as i32).then_some(app)
}

/// Every app with a place in the Dock.
pub fn running() -> Vec<App> {
    let all = NSWorkspace::sharedWorkspace().runningApplications();
    all.iter().filter(|a| a.activationPolicy() == NSApplicationActivationPolicy::Regular).map(|a| describe(&a)).collect()
}

pub fn is_app(entry: &str, id: &str, _: &str) -> bool {
    !entry.is_empty() && entry.eq_ignore_ascii_case(id)
}

fn with_pid(pid: i32) -> Option<Retained<NSRunningApplication>> {
    NSRunningApplication::runningApplicationWithProcessIdentifier(pid)
}

// ---------- Opening ----------
pub fn open_url(url: &str) {
    if let Some(url) = NSURL::URLWithString(&NSString::from_str(url)) {
        NSWorkspace::sharedWorkspace().openURL(&url);
    }
}

fn place_of(id: &str) -> Option<Retained<NSURL>> {
    NSWorkspace::sharedWorkspace().URLForApplicationWithBundleIdentifier(&NSString::from_str(id))
}

/// Goes to an app, as a click in the Dock does: starts it, or brings it forward with a window.
pub fn open_or_focus(id: &str, launch: &str, args: &str) {
    let given = (!launch.is_empty() && std::path::Path::new(launch).exists()).then(|| NSURL::fileURLWithPath(&NSString::from_str(launch)));
    let Some(url) = given.or_else(|| place_of(id)) else { return };
    let how = NSWorkspaceOpenConfiguration::configuration();
    if !args.is_empty() {
        let all: Vec<_> = args.split_whitespace().map(NSString::from_str).collect();
        how.setArguments(&NSArray::from_retained_slice(&all));
    }
    let done: RcBlock<dyn Fn(*mut NSRunningApplication, *mut NSError)> = RcBlock::new(|_, _| {});
    NSWorkspace::sharedWorkspace().openApplicationAtURL_configuration_completionHandler(&url, &how, Some(&done));
}

/// Runs a program to its end on a thread of its own, without waiting here.
pub fn run(program: &'static str, args: &[&str]) {
    let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
    std::thread::spawn(move || {
        let _ = std::process::Command::new(program).args(args).output();
    });
}

/// Asks another app for something in AppleScript. macOS asks the person once whether that is allowed.
pub fn ask(script: &str) {
    run("/usr/bin/osascript", &["-e", script]);
}

// ---------- Accessibility ----------
/// Whether other apps' menus can be read and chosen from.
pub fn trusted() -> bool {
    unsafe { AXIsProcessTrustedWithOptions(None) }
}

/// Has macOS ask the person for that.
pub fn ask_for_trust() {
    unsafe {
        let how = CFDictionary::<CFString, CFBoolean>::from_slices(&[kAXTrustedCheckOptionPrompt], &[CFBoolean::new(true)]);
        AXIsProcessTrustedWithOptions(Some((*how).as_ref()));
    }
}

/// An app that hangs must not hang the bar.
const PATIENCE: f32 = 0.25;

/// The part of an app that Accessibility talks to.
struct Element(CFRetained<AXUIElement>);

impl Element {
    fn of(pid: i32) -> Element {
        let app = unsafe { AXUIElement::new_application(pid) };
        unsafe { app.set_messaging_timeout(PATIENCE) };
        Element(app)
    }

    fn get<T: ConcreteType>(&self, name: &'static str) -> Option<CFRetained<T>> {
        let mut out: *const CFType = null();
        let asked = unsafe { self.0.copy_attribute_value(&CFString::from_static_str(name), NonNull::from(&mut out)) };
        let value = NonNull::new(out as *mut CFType).filter(|_| asked == AXError::Success)?;
        unsafe { CFRetained::from_raw(value) }.downcast::<T>().ok()
    }

    fn element(&self, name: &'static str) -> Option<Element> {
        let e: CFRetained<AXUIElement> = self.get(name)?;
        unsafe { e.set_messaging_timeout(PATIENCE) };
        Some(Element(e))
    }

    fn children(&self) -> Vec<Element> {
        let Some(all) = self.get::<CFArray>("AXChildren") else { return Vec::new() };
        elements(&all)
    }

    fn title(&self) -> String {
        self.get::<CFString>("AXTitle").map_or(String::new(), |t| t.to_string())
    }

    fn press(&self) -> bool {
        unsafe { self.0.perform_action(&CFString::from_static_str("AXPress")) == AXError::Success }
    }
}

fn elements(all: &CFArray) -> Vec<Element> {
    // SAFETY: every entry of this list is an object of Core Foundation; the downcast says which.
    let all = unsafe { all.cast_unchecked::<CFType>() };
    all.iter().filter_map(|c| c.downcast::<AXUIElement>().ok()).map(Element).collect()
}

/// The menus of an app, beginning with the one that has its name. The Apple menu comes before it.
fn menus(pid: i32) -> Vec<Element> {
    Element::of(pid).element("AXMenuBar").map_or_else(Vec::new, |bar| bar.children().into_iter().skip(1).collect())
}

/// The entries of a menu, or of the submenu that an entry opens.
fn entries(of: &Element) -> Vec<Element> {
    of.children().first().map_or_else(Vec::new, Element::children)
}

fn find(pid: i32, path: &[usize]) -> Option<Element> {
    let (first, rest) = path.split_first()?;
    let mut at = menus(pid).into_iter().nth(*first)?;
    for i in rest {
        at = entries(&at).into_iter().nth(*i)?;
    }
    Some(at)
}

const WANTED: [&str; 7] =
    ["AXTitle", "AXEnabled", "AXMenuItemCmdChar", "AXMenuItemCmdModifiers", "AXMenuItemMarkChar", "AXMenuItemCmdGlyph", "AXChildren"];

/// What a key that prints nothing is called in a menu, by the number the system has for its sign.
fn sign(glyph: i32) -> &'static str {
    match glyph {
        0x02 => "⇥",
        0x03 => "⇤",
        0x04 => "⌤",
        0x09 => "␣",
        0x0A => "⌦",
        0x0B | 0x0D => "↩",
        0x17 => "⌫",
        0x1B => "⎋",
        0x62 => "⇞",
        0x64 => "←",
        0x65 => "→",
        0x66 => "↖",
        0x68 => "↑",
        0x69 => "↘",
        0x6A => "↓",
        0x6B => "⇟",
        0x6F => "F1",
        0x70 => "F2",
        0x71 => "F3",
        0x72 => "F4",
        0x73 => "F5",
        0x74 => "F6",
        0x75 => "F7",
        0x76 => "F8",
        0x77 => "F9",
        0x78 => "F10",
        0x79 => "F11",
        0x7A => "F12",
        _ => "",
    }
}

/// A shortcut as a menu prints it. `held` has a bit each for shift, option, control and for *no* command key.
fn shortcut(key: &str, glyph: i32, held: i32) -> String {
    let key = match key {
        "" => sign(glyph).to_string(),
        "\u{8}" | "\u{7f}" => "⌫".into(),
        "\r" => "↩".into(),
        "\t" => "⇥".into(),
        "\u{1b}" => "⎋".into(),
        " " => "␣".into(),
        // The arrows have characters of their own, which no font shows.
        "\u{f700}" => "↑".into(),
        "\u{f701}" => "↓".into(),
        "\u{f702}" => "←".into(),
        "\u{f703}" => "→".into(),
        other => other.to_uppercase(),
    };
    if key.is_empty() {
        return key;
    }
    let signs = [(4, "⌃"), (2, "⌥"), (1, "⇧")];
    let mut out: String = signs.iter().filter(|(bit, _)| held & bit != 0).map(|(_, sign)| *sign).collect();
    if held & 8 == 0 {
        out.push('⌘');
    }
    out + &key
}

/// What the open menu shows, or `None` if the app does not say.
pub fn rows(pid: i32, path: &[usize]) -> Option<Vec<Part>> {
    let menu = find(pid, path)?;
    let names: Vec<CFRetained<CFString>> = WANTED.iter().map(|n| CFString::from_static_str(n)).collect();
    let names = CFArray::from_retained_objects(&names);
    let all: Vec<Vec<Option<CFRetained<CFType>>>> = entries(&menu)
        .iter()
        .map(|e| {
            // Everything in one question: a long menu would otherwise take hundreds of them.
            let mut out: *const CFArray = null();
            let asked = unsafe {
                e.0.copy_multiple_attribute_values((*names).as_ref(), AXCopyMultipleAttributeOptions(0), NonNull::from(&mut out))
            };
            let Some(list) = NonNull::new(out as *mut CFArray).filter(|_| asked == AXError::Success) else { return Vec::new() };
            let list = unsafe { CFRetained::from_raw(list) };
            let list = unsafe { list.cast_unchecked::<CFType>() };
            list.iter().map(Some).collect()
        })
        .collect();
    let mut parts = Vec::new();
    if path.len() > 1 {
        let up = path[..path.len() - 1].to_vec();
        parts.push(Part::Row(Row { further: Some(Further::Back), ..Row::new(menu.title()).act(Act::Into(up)) }));
        parts.push(Part::Rule);
    }
    let text = |v: &[Option<CFRetained<CFType>>], i: usize| {
        let v = v.get(i).cloned().flatten()?.downcast::<CFString>().ok()?.to_string();
        Some(v).filter(|t| !t.is_empty())
    };
    let whole = |v: &[Option<CFRetained<CFType>>], i: usize| {
        v.get(i).cloned().flatten().and_then(|v| v.downcast::<CFNumber>().ok()).and_then(|n| n.as_i32())
    };
    let ticks = all.iter().any(|v| text(v, 4).is_some());
    for (i, v) in all.iter().enumerate() {
        // A line between groups is an entry without a title.
        let Some(title) = text(v, 0) else {
            if !matches!(parts.last(), None | Some(Part::Rule)) {
                parts.push(Part::Rule);
            }
            continue;
        };
        let enabled = v.get(1).cloned().flatten().and_then(|v| v.downcast::<CFBoolean>().ok()).is_none_or(|b| b.as_bool());
        let opens = v.get(6).cloned().flatten().and_then(|v| v.downcast::<CFArray>().ok()).is_some_and(|a| !a.is_empty());
        let to = [path, &[i]].concat();
        let key = shortcut(&text(v, 2).unwrap_or_default(), whole(v, 5).unwrap_or(0), whole(v, 3).unwrap_or(8));
        parts.push(Part::Row(Row {
            act: enabled.then_some(if opens { Act::Into(to) } else { Act::Pick(to) }),
            key: if opens { String::new() } else { key },
            faint: !enabled,
            tick: ticks.then(|| text(v, 4).is_some()),
            further: (opens && enabled).then_some(Further::Into),
            ..Row::new(title)
        }));
    }
    while matches!(parts.last(), Some(Part::Rule)) {
        parts.pop();
    }
    (!parts.is_empty()).then_some(parts)
}

/// Chooses an entry, as if it had been clicked in the app's own menu.
pub fn pick(pid: i32, path: Vec<usize>) {
    std::thread::spawn(move || {
        // The panel gives the keyboard back first.
        std::thread::sleep(Duration::from_millis(70));
        if let Some(e) = find(pid, &path) {
            e.press();
        }
    });
}

/// Keeps the name in front and its menus together: both change at once, on a worker, because an app may take a
/// moment to answer.
pub fn teller() -> Sender<App> {
    let (send, asked) = channel::<App>();
    let _ = std::thread::Builder::new().name("menus".into()).stack_size(256 * 1024).spawn(move || {
        while let Ok(mut app) = asked.recv() {
            // Only the last of several quick changes counts.
            while let Ok(later) = asked.try_recv() {
                app = later;
            }
            let titles: Vec<String> =
                if trusted() { menus(app.pid).iter().skip(1).map(Element::title).filter(|t| !t.is_empty()).collect() } else { Vec::new() };
            let (now, mut s) = ((app.id, app.name), state::read());
            if s.app != now || s.menus != titles {
                (s.app, s.menus) = (now, titles);
                drop(s);
                state::announce(Topic::App);
            }
        }
    });
    send
}

// ---------- Acting on the app in front ----------
pub fn act_on(pid: i32, act: WindowAct) {
    let app = with_pid(pid);
    match act {
        WindowAct::Minimise => {
            if let Some(a) = app {
                a.hide();
            }
        }
        WindowAct::Quit => {
            if let Some(a) = app {
                a.terminate();
            }
        }
        WindowAct::Zoom | WindowAct::Close => {
            let button = if act == WindowAct::Zoom { "AXZoomButton" } else { "AXCloseButton" };
            std::thread::spawn(move || {
                let window = Element::of(pid).element("AXFocusedWindow");
                if let Some(b) = window.and_then(|w| w.element(button)) {
                    b.press();
                }
            });
        }
    }
}

/// Keys by their place on the keyboard, which is how macOS numbers them.
fn code(name: &str) -> Option<u16> {
    const LETTERS: [u16; 26] = [0, 11, 8, 2, 14, 3, 5, 4, 34, 38, 40, 37, 46, 45, 31, 35, 12, 15, 1, 17, 32, 9, 13, 7, 16, 6];
    const DIGITS: [u16; 10] = [29, 18, 19, 20, 21, 23, 22, 26, 28, 25];
    const F: [u16; 20] = [122, 120, 99, 118, 96, 97, 98, 100, 101, 109, 103, 111, 105, 107, 113, 106, 64, 79, 80, 90];
    Some(match name {
        "left" => 123,
        "right" => 124,
        "down" => 125,
        "up" => 126,
        "home" => 115,
        "end" => 119,
        "del" => 51,
        "esc" => 53,
        "tab" => 48,
        "space" => 49,
        "enter" => 36,
        "plus" => 24,
        "minus" => 27,
        "dot" => 47,
        "comma" => 43,
        "slash" => 44,
        "tick" => 50,
        f if f.len() > 1 && f.starts_with('f') => *F.get(f[1..].parse::<usize>().ok()?.checked_sub(1)?)?,
        c if c.len() == 1 => match c.as_bytes()[0].to_ascii_lowercase() {
            b @ b'a'..=b'z' => LETTERS[(b - b'a') as usize],
            b @ b'0'..=b'9' => DIGITS[(b - b'0') as usize],
            _ => return None,
        },
        _ => return None,
    })
}

/// The key of a shortcut such as `cmd+shift+t`, and what is held down with it.
pub fn parse_combo(combo: &str) -> Option<(u16, CGEventFlags)> {
    let (mut key, mut held) = (None, CGEventFlags(0));
    for part in combo.split('+') {
        match part {
            "cmd" | "win" => held |= CGEventFlags::MaskCommand,
            "ctrl" => held |= CGEventFlags::MaskControl,
            "alt" => held |= CGEventFlags::MaskAlternate,
            "shift" => {
                held |= CGEventFlags::MaskShift;
            }
            name if key.is_none() => key = Some(code(name)?),
            _ => return None,
        }
    }
    Some((key?, held))
}

/// A shortcut as the settings write it, from the key that was pressed and the ones held down with it: control, option,
/// shift and command.
pub fn combo(key: u16, held: [bool; 4]) -> Option<String> {
    let named = [
        "left", "right", "down", "up", "home", "end", "del", "esc", "tab", "space", "enter", "plus", "minus", "dot", "comma", "slash",
        "tick",
    ];
    let single = ('a'..='z').chain('0'..='9').map(String::from);
    let all = single.chain(named.map(String::from)).chain((1..=20).map(|n| format!("f{n}")));
    let name = all.into_iter().find(|n| code(n) == Some(key))?;
    let held = ["ctrl", "alt", "shift", "cmd"].iter().zip(held).filter(|(_, on)| *on).map(|(n, _)| n.to_string());
    Some(held.chain([name]).collect::<Vec<String>>().join("+"))
}

/// The programs in the Dock, by identifier and name.
pub fn programs() -> Vec<(String, String)> {
    running().into_iter().filter(|a| !a.id.is_empty()).map(|a| (a.id, a.name)).collect()
}

/// Presses a shortcut in the app that has the keyboard. macOS lets only apps that Accessibility trusts do this.
pub fn press(combo: &str) {
    if combo == "screenshot" {
        return open_or_focus("com.apple.screenshot.launcher", "/System/Applications/Utilities/Screenshot.app", "");
    }
    let Some((key, held)) = parse_combo(combo) else { return };
    if !trusted() {
        return ask_for_trust();
    }
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(70));
        for down in [true, false] {
            let e = CGEvent::new_keyboard_event(None, key, down);
            CGEvent::set_flags(e.as_deref(), held);
            CGEvent::post(CGEventTapLocation::HIDEventTap, e.as_deref());
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn combos() {
        assert_eq!(parse_combo("cmd+shift+t"), Some((17, CGEventFlags::MaskCommand | CGEventFlags::MaskShift)));
        assert_eq!(parse_combo("f11"), Some((103, CGEventFlags(0))));
        for wrong in ["ctrl+nonsense", "f0", "f21", "cmd", "a+b", ""] {
            assert_eq!(parse_combo(wrong), None, "{wrong}");
        }
    }

    /// What is written down has to be what is pressed later.
    #[test]
    fn pressed_keys_become_shortcuts() {
        for key in 0..=127 {
            if let Some(text) = combo(key, [true, false, false, true]) {
                assert_eq!(parse_combo(&text), Some((key, CGEventFlags::MaskControl | CGEventFlags::MaskCommand)), "{text}");
            }
        }
        assert_eq!(combo(17, [false, false, true, true]).as_deref(), Some("shift+cmd+t"));
        assert_eq!(combo(55, [false; 4]), None);
    }

    #[test]
    fn prints_shortcuts_as_menus_do() {
        assert_eq!(shortcut("n", 0, 0), "⌘N");
        assert_eq!(shortcut("z", 0, 1), "⇧⌘Z");
        assert_eq!(shortcut("f", 0, 4), "⌃⌘F");
        assert_eq!(shortcut("", 0x6F, 8), "F1");
        assert_eq!(shortcut("", 0, 8), "");
    }
}
