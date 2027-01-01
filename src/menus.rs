//! The menus beside the app's name. Windows apps do not share their menus, so each entry presses that app's own
//! shortcut. On a Mac they do, so there only the menus a person added come from here.
use crate::act::{Act, WindowAct};
use crate::state::State;
use serde_json::{Map, Value};

#[derive(Clone, PartialEq, Debug)]
pub enum Entry {
    Rule,
    Item { label: String, act: Act },
}

#[derive(Clone, PartialEq, Debug)]
pub struct Menu {
    pub title: String,
    pub entries: Vec<Entry>,
}

// "Title|Label=shortcut|-|Label=!window action"
const EDIT: &str = "Edit|Undo=ctrl+z|Redo=ctrl+y|-|Cut=ctrl+x|Copy=ctrl+c|Paste=ctrl+v|Select All=ctrl+a|-|Find…=ctrl+f|Clipboard History=win+v|Emoji & Symbols=win+dot";
const WINDOW: &str = "Window|Minimise=!minimise|Zoom=!zoom|-|Left Half=win+left|Right Half=win+right|Move to Other Display=win+shift+right|-|All Windows=win+tab|Show Desktop=win+d";
const VIEW: &str = "View|Zoom In=ctrl+plus|Zoom Out=ctrl+minus|Actual Size=ctrl+0|-|Full Screen=f11";
const STANDARD: &[&str] = &["File|New=ctrl+n|Open…=ctrl+o|Save=ctrl+s|Print…=ctrl+p", EDIT, VIEW, WINDOW];
const BROWSER: &[&str] = &[
    "File|New Tab=ctrl+t|New Window=ctrl+n|New Private Window=ctrl+shift+n|Reopen Closed Tab=ctrl+shift+t|-|Open Location…=ctrl+l|Save Page As…=ctrl+s|Print…=ctrl+p|-|Close Tab=ctrl+w",
    EDIT,
    "View|Reload=ctrl+r|Reload Without Cache=ctrl+shift+r|-|Zoom In=ctrl+plus|Zoom Out=ctrl+minus|Actual Size=ctrl+0|Full Screen=f11|-|Developer Tools=ctrl+shift+i",
    "History|Back=alt+left|Forward=alt+right|-|Show History=ctrl+h|Downloads=ctrl+j",
    "Bookmarks|Bookmark This Tab…=ctrl+d|Bookmark All Tabs…=ctrl+shift+d|-|Show Bookmarks Bar=ctrl+shift+b",
    WINDOW,
];
const TERMINAL: &[&str] = &[
    "Shell|New Tab=ctrl+shift+t|New Window=ctrl+shift+n|Split Pane=alt+shift+d|-|Close Pane=ctrl+shift+w",
    "Edit|Copy=ctrl+shift+c|Paste=ctrl+shift+v|Select All=ctrl+shift+a|-|Find…=ctrl+shift+f|Command Palette…=ctrl+shift+p",
    VIEW,
    WINDOW,
];
const FILES: &[&str] = &[
    "File|New Window=ctrl+n|New Tab=ctrl+t|New Folder=ctrl+shift+n|-|Rename=f2|Get Info=alt+enter|-|Close Tab=ctrl+w",
    EDIT,
    "Go|Back=alt+left|Forward=alt+right|Enclosing Folder=alt+up|-|Go to Folder…=ctrl+l",
    WINDOW,
];
const EDITOR: &[&str] = &[
    "File|New File=ctrl+n|Open File…=ctrl+o|Quick Open…=ctrl+p|-|Save=ctrl+s|Close Editor=ctrl+w",
    EDIT,
    "View|Command Palette…=ctrl+shift+p|Explorer=ctrl+shift+e|Source Control=ctrl+shift+g|Terminal=ctrl+tick|-|Zoom In=ctrl+plus|Zoom Out=ctrl+minus|Full Screen=f11",
    WINDOW,
];
const SETS: &[(&[&str], &[&str])] = &[
    (&["msedge.exe", "aloha.exe", "chrome.exe", "brave.exe", "opera.exe", "vivaldi.exe", "firefox.exe", "zen.exe", "arc.exe"], BROWSER),
    (&["windowsterminal.exe"], TERMINAL),
    (&["explorer.exe"], FILES),
    (&["code.exe", "cursor.exe", "windsurf.exe", "antigravity.exe", "vscodium.exe"], EDITOR),
];

fn item(label: &str, does: &str) -> Entry {
    let act = match does {
        "!minimise" => Act::Window(WindowAct::Minimise),
        "!zoom" => Act::Window(WindowAct::Zoom),
        "!close" => Act::Window(WindowAct::Close),
        "!quit" => Act::Window(WindowAct::Quit),
        keys => Act::Keys(keys.to_string()),
    };
    Entry::Item { label: label.to_string(), act }
}

fn parse(spec: &str) -> Menu {
    let mut parts = spec.split('|');
    let title = parts.next().unwrap_or("").to_string();
    let entries = parts.map(|p| p.split_once('=').map_or(Entry::Rule, |(label, does)| item(label, does))).collect();
    Menu { title, entries }
}

/// The menus for a program. `own` holds the person's, as `{"app.exe": {"Title": {"Label": "ctrl+x", "-": ""}}}`.
/// A title that is already there is replaced; a new one goes before Window.
pub fn for_app(exe: &str, own: &Map<String, Value>) -> Vec<Menu> {
    let known = SETS.iter().find(|(names, _)| names.contains(&exe)).map_or(STANDARD, |(_, set)| set);
    let set = if cfg!(windows) { known } else { &[] };
    let mut menus: Vec<Menu> = set.iter().map(|s| parse(s)).collect();
    let mine = own.iter().find(|(name, _)| name.eq_ignore_ascii_case(exe)).and_then(|(_, v)| v.as_object());
    for (title, list) in mine.into_iter().flatten() {
        let entries = list
            .as_object()
            .into_iter()
            .flatten()
            .map(|(label, does)| if label.starts_with('-') { Entry::Rule } else { item(label, does.as_str().unwrap_or("")) })
            .collect();
        let menu = Menu { title: title.clone(), entries };
        match menus.iter().position(|m| m.title == *title) {
            Some(i) => menus[i] = menu,
            None => menus.insert(menus.iter().position(|m| m.title == "Window").unwrap_or(menus.len()), menu),
        }
    }
    menus
}

/// The titles beside the name of the app in front.
pub fn titles(s: &State, own: &Map<String, Value>) -> Vec<String> {
    if s.menus.is_empty() {
        for_app(&s.app.0, own).into_iter().map(|m| m.title).collect()
    } else {
        s.menus.clone()
    }
}

/// A shortcut as it is printed at the end of a row.
pub fn pretty(combo: &str) -> String {
    if cfg!(target_os = "macos") {
        return pretty_mac(combo);
    }
    let name = |k: &str| match k {
        "ctrl" => "Ctrl".into(),
        "shift" => "⇧".into(),
        "alt" => "Alt".into(),
        "win" => "⊞".into(),
        "left" => "←".into(),
        "right" => "→".into(),
        "up" => "↑".into(),
        "down" => "↓".into(),
        "plus" => "+".into(),
        "minus" => "−".into(),
        "tick" => "`".into(),
        "dot" => ".".into(),
        "comma" => ",".into(),
        "slash" => "/".into(),
        "space" => "Space".into(),
        "tab" => "Tab".into(),
        "enter" => "↵".into(),
        "del" => "Del".into(),
        "esc" => "Esc".into(),
        other => other.to_uppercase(),
    };
    combo.split('+').map(name).collect::<Vec<String>>().join(" ")
}

/// As menus on a Mac print it: signs without spaces, always in the same order.
fn pretty_mac(combo: &str) -> String {
    let keys: Vec<&str> = combo.split('+').collect();
    let held = [("ctrl", "⌃"), ("alt", "⌥"), ("shift", "⇧"), ("win", "⌘"), ("cmd", "⌘")];
    let mut out: String = held.iter().filter(|(name, _)| keys.contains(name)).map(|(_, sign)| *sign).collect();
    for k in keys.iter().filter(|k| !held.iter().any(|(name, _)| name == *k)) {
        out += &match *k {
            "left" => "←".into(),
            "right" => "→".into(),
            "up" => "↑".into(),
            "down" => "↓".into(),
            "plus" => "+".into(),
            "minus" => "−".into(),
            "tick" => "`".into(),
            "dot" => ".".into(),
            "comma" => ",".into(),
            "slash" => "/".into(),
            "space" => "Space".into(),
            "tab" => "⇥".into(),
            "enter" => "↩".into(),
            "del" => "⌫".into(),
            "esc" => "⎋".into(),
            other => other.to_uppercase(),
        };
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(windows)]
    fn every_shortcut_can_be_pressed() {
        for (names, _) in SETS.iter().chain(&[(&["other.exe"][..], STANDARD)]) {
            for menu in for_app(names[0], &Map::new()) {
                assert!(!menu.title.is_empty() && !menu.entries.is_empty());
                for e in menu.entries {
                    if let Entry::Item { label, act: Act::Keys(combo) } = e {
                        assert!(crate::apps::parse_combo(&combo).is_some(), "{label}: {combo}");
                    }
                }
            }
        }
    }

    #[test]
    #[cfg(windows)]
    fn a_person_can_add_and_replace() {
        let own = serde_json::json!({ "Paint.exe": { "Layer": { "New Layer": "ctrl+shift+n", "-": "", "Close": "!close" }, "Edit": { "Undo": "ctrl+z" } } });
        let menus = for_app("paint.exe", own.as_object().unwrap());
        assert_eq!(menus.iter().map(|m| m.title.as_str()).collect::<Vec<_>>(), ["File", "Edit", "View", "Layer", "Window"]);
        assert_eq!((menus[1].entries.len(), menus[3].entries.len()), (1, 3));
        assert_eq!(menus[3].entries[2], Entry::Item { label: "Close".into(), act: Act::Window(WindowAct::Close) });
    }

    #[test]
    fn prints_shortcuts_as_a_mac_does() {
        assert_eq!(pretty_mac("shift+cmd+t"), "⇧⌘T");
        assert_eq!(pretty_mac("ctrl+alt+left"), "⌃⌥←");
    }

    #[test]
    #[cfg(windows)]
    fn prints_shortcuts() {
        assert_eq!(pretty("ctrl+shift+t"), "Ctrl ⇧ T");
        assert_eq!(pretty("alt+left"), "Alt ←");
    }
}
