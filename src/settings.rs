//! What a person can change in the settings window, and what each press and letter there does to the settings file.
//! It works on the file's own JSON, so anything in it that this window does not know stays as it was. How it looks is
//! in `forms`; windows and fonts are not known here, so all of it can be tested.
use crate::act::{Act, WindowAct};
use crate::config::AppEntry;
use crate::field::{Field, Step};
use crate::menus::{self, Entry};
use serde_json::{json, Map, Value};
use std::cell::Cell;
use std::sync::Mutex;
use std::time::Instant;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Tab {
    #[default]
    General,
    Apps,
    Servers,
    Services,
    Menus,
}

impl Tab {
    pub const ALL: [(Tab, &'static str); 5] =
        [(Tab::General, "General"), (Tab::Apps, "Apps"), (Tab::Servers, "Servers"), (Tab::Services, "Services"), (Tab::Menus, "Menus")];

    /// Where its list is in the file.
    fn key(self) -> &'static str {
        match self {
            Tab::Apps => "apps",
            Tab::Servers => "servers",
            Tab::Services => "services",
            Tab::General | Tab::Menus => "",
        }
    }
}

/// Everything a press in the settings window can do.
#[derive(Clone, PartialEq, Debug)]
pub enum Do {
    /// Show the window, where it was left if that was a moment ago.
    Open,
    Tab(Tab),
    /// Open one entry of the list, or a new one.
    Show(usize),
    Add,
    /// Put an app on the bar that was found on this computer.
    Take(Box<AppEntry>),
    /// Fill in an app by hand.
    Blank,
    /// One place up (true) or down in the list.
    Move(usize, bool),
    Back,
    Remove,
    Field(usize),
    /// A built-in picture for an app; an empty name leaves the choice to the bar.
    Glyph(&'static str),
    Claude,
    /// The menus of one program, by its executable name.
    Program(String),
    /// One entry of those menus, by its title and label. An empty label is a new one.
    Entry(String, String),
    /// What the entry does: `!close` and the like, or empty for a shortcut.
    Does(&'static str),
    /// Forget a person's own menus for a program.
    BuiltIn,
}

/// What a person types into.
pub struct Line {
    /// Its name in the file.
    key: &'static str,
    pub label: &'static str,
    /// Shown while it is empty.
    pub hint: &'static str,
    pub field: Field,
    pub kind: Kind,
    /// The first letter on show, when the text is longer than its place.
    pub from: Cell<usize>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Text,
    Port,
    /// Takes the next shortcut that is pressed.
    Keys,
}

impl Line {
    fn new(key: &'static str, label: &'static str, hint: &'static str, kind: Kind, text: &str) -> Line {
        let mut field = Field::default();
        field.insert(text);
        Line { key, label, hint, field, kind, from: Cell::new(0) }
    }

    pub fn text(&self) -> &str {
        self.field.text().trim()
    }

    fn set(&mut self, text: &str) {
        self.field.select_all();
        if text.is_empty() {
            self.field.remove(Step::Left);
        } else {
            self.field.insert(text);
        }
    }
}

#[derive(Clone, PartialEq, Debug, Default)]
pub enum Place {
    #[default]
    List,
    /// Choosing an app from the ones on this computer.
    Find,
    /// One app, server or service. Without a number it is not in the file yet.
    Item(Option<usize>),
    Program(String),
    /// One entry in the menus of a program, by title and label. Without a label it is not in the file yet.
    Entry(String, String, Option<String>),
}

/// What a letter or key did.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Then {
    Nothing,
    /// The same page, with something else on it.
    Changed,
    /// Another page.
    Turned,
    Close,
}

#[derive(Default)]
pub struct Editor {
    pub tab: Tab,
    pub place: Place,
    pub lines: Vec<Line>,
    pub focus: Option<usize>,
    /// "Remove" was pressed once.
    pub sure: bool,
    /// What a menu entry does, if not a shortcut.
    pub does: &'static str,
    /// Apps on this computer, the most used first. Nothing while they are still being looked for.
    pub found: Option<Vec<AppEntry>>,
    /// Programs with a window, by executable name and display name.
    pub programs: Vec<(String, String)>,
    left: Option<Instant>,
}

/// How long the window remembers where it was.
const MEMORY: u64 = 120;

static FOUND: Mutex<Option<Vec<AppEntry>>> = Mutex::new(None);

/// Looks for the apps on this computer. It takes a moment, so it happens on another thread.
pub fn look_for_apps() {
    std::thread::spawn(|| {
        *FOUND.lock().unwrap_or_else(|e| e.into_inner()) = Some(crate::usage::installed());
        crate::state::announce(crate::state::Topic::Found);
    });
}

pub fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or("")
}

pub fn list<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v[key].as_array().map_or(&[], Vec::as_slice)
}

fn list_mut<'a>(v: &'a mut Value, key: &str) -> &'a mut Vec<Value> {
    if !v[key].is_array() {
        v[key] = json!([]);
    }
    v[key].as_array_mut().expect("it was just made one")
}

fn put(entry: &mut Value, key: &str, value: Value) {
    if !entry.is_object() {
        *entry = json!({});
    }
    let empty = value.as_str() == Some("") || value == json!(0);
    if !empty {
        entry[key] = value;
    } else if let Some(all) = entry.as_object_mut() {
        all.shift_remove(key);
    }
}

/// Why the bar cannot use an entry yet.
pub fn lacks(tab: Tab, v: &Value) -> Option<&'static str> {
    let empty = |key: &str| text(v, key).trim().is_empty();
    match tab {
        Tab::Apps if empty("exe") && empty("launch") => Some("Needs a program"),
        Tab::Servers if empty("host") => Some("Needs an address"),
        Tab::Services if v["port"].as_u64().unwrap_or(0) == 0 => Some("Needs a port"),
        _ => None,
    }
}

/// What a person pastes as an address, taken apart: `https://example.com:8443/status` is a host, a port and a page.
pub fn take_apart(address: &str) -> (String, Option<u16>, Option<String>) {
    let address = address.trim();
    let (scheme, rest) = address.split_once("://").map_or(("", address), |(s, rest)| (s, rest));
    let place = rest.split(['/', '?', '#']).next().unwrap_or("");
    let place = place.rsplit('@').next().unwrap_or("");
    // More than one colon is an IPv6 address, not a port.
    let (host, port) = match place.split_once(':') {
        Some((host, port)) if !port.contains(':') => (host, port.parse().ok()),
        _ => (place, None),
    };
    let web = scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https");
    let usual = match scheme.to_ascii_lowercase().as_str() {
        "http" => Some(80),
        "https" => Some(443),
        "ssh" => Some(22),
        _ => None,
    };
    (host.to_string(), port.filter(|p| *p != 0).or(usual), web.then(|| address.to_string()))
}

/// What an entry does, as the file writes it.
pub fn written(act: &Act) -> String {
    match act {
        Act::Window(WindowAct::Minimise) => "!minimise".into(),
        Act::Window(WindowAct::Zoom) => "!zoom".into(),
        Act::Window(WindowAct::Close) => "!close".into(),
        Act::Window(WindowAct::Quit) => "!quit".into(),
        Act::Keys(combo) => combo.clone(),
        _ => String::new(),
    }
}

/// A person's own menus for a program.
pub fn own<'a>(v: &'a Value, exe: &str) -> Option<&'a Map<String, Value>> {
    v["menus"].as_object()?.iter().find(|(name, _)| name.eq_ignore_ascii_case(exe))?.1.as_object()
}

/// One menu of a program, ready to be changed. The first change to a built-in menu starts from all it has, because a
/// person's menu takes the place of the built-in one.
fn menu_mut<'a>(v: &'a mut Value, exe: &str, title: &str) -> &'a mut Map<String, Value> {
    fn object(v: &mut Value) -> &mut Map<String, Value> {
        if !v.is_object() {
            *v = json!({});
        }
        v.as_object_mut().expect("it was just made one")
    }
    let now = menus::for_app(exe, v["menus"].as_object().unwrap_or(&Map::new()));
    let all = object(&mut v["menus"]);
    let name = all.keys().find(|n| n.eq_ignore_ascii_case(exe)).cloned().unwrap_or(exe.to_string());
    let mine = object(all.entry(name).or_insert(json!({})));
    let menu = mine.entry(title).or_insert_with(|| {
        let mut made = Map::new();
        for (i, entry) in now.into_iter().filter(|m| m.title == title).flat_map(|m| m.entries).enumerate() {
            match entry {
                Entry::Rule => made.insert(format!("-{i}"), json!("")),
                Entry::Item { label, act } => made.insert(label, json!(written(&act))),
            };
        }
        Value::Object(made)
    });
    object(menu)
}

/// Lines at the start, at the end or next to another line have nothing to part.
fn tidy(menu: &mut Map<String, Value>) {
    let keys: Vec<String> = menu.keys().cloned().collect();
    let is_line = |k: &String| k.starts_with('-');
    for (i, key) in keys.iter().enumerate() {
        if is_line(key) && (i == 0 || keys.get(i + 1).is_none_or(is_line)) {
            menu.shift_remove(key);
        }
    }
    if let Some(last) = menu.keys().next_back().filter(|k| is_line(k)).cloned() {
        menu.shift_remove(&last);
    }
}

impl Editor {
    // ---------- Pages ----------
    fn turn(&mut self, place: Place, v: &Value) -> Then {
        self.place = place;
        (self.sure, self.focus) = (false, None);
        self.lines = self.lines_of(v);
        if !matches!(self.place, Place::Find) {
            self.found = None;
        }
        let fresh = matches!(self.place, Place::Find | Place::Item(None) | Place::Entry(_, _, None));
        if fresh && !self.lines.is_empty() {
            // The title of the menu is known when an entry is added to one.
            let first = self.lines.iter().position(|l| l.field.is_empty()).unwrap_or(0);
            self.focus_on(Some(first));
        }
        Then::Turned
    }

    fn lines_of(&mut self, v: &Value) -> Vec<Line> {
        use Kind::{Keys, Port, Text};
        let none = json!({});
        let (key, place) = (self.tab.key(), self.place.clone());
        match place {
            Place::List | Place::Program(_) => vec![],
            Place::Find => vec![Line::new("", "", "Search", Text, "")],
            Place::Entry(exe, title, label) => {
                let all = menus::for_app(&exe, v["menus"].as_object().unwrap_or(&Map::new()));
                let entries = all.into_iter().filter(|m| m.title == title).flat_map(|m| m.entries);
                let act = entries.into_iter().find_map(|e| match e {
                    Entry::Item { label: l, act } if Some(&l) == label.as_ref() => Some(written(&act)),
                    _ => None,
                });
                let does = act.unwrap_or_default();
                self.does = ["!minimise", "!zoom", "!close", "!quit"].into_iter().find(|d| *d == does).unwrap_or("");
                let combo = if self.does.is_empty() { does.as_str() } else { "" };
                vec![
                    Line::new("menu", "Menu", "File", Text, &title),
                    Line::new("label", "Name", "New Layer", Text, label.as_deref().unwrap_or("")),
                    Line::new("keys", "Shortcut", "Press the keys together", Keys, combo),
                ]
            }
            Place::Item(i) => {
                let e = i.and_then(|i| list(v, key).get(i)).unwrap_or(&none);
                let port = e["port"].as_u64().filter(|p| *p > 0).map_or(String::new(), |p| p.to_string());
                let mac = cfg!(target_os = "macos");
                match self.tab {
                    Tab::Apps => vec![
                        Line::new("name", "Name", "Paint", Text, text(e, "name")),
                        Line::new(
                            "exe",
                            if mac { "Identifier" } else { "Program" },
                            if mac { "com.apple.Safari" } else { "mspaint.exe" },
                            Text,
                            text(e, "exe"),
                        ),
                        Line::new(
                            "launch",
                            "Opens with",
                            if mac { "Found by its identifier" } else { "mspaint.exe, or its full path" },
                            Text,
                            text(e, "launch"),
                        ),
                        Line::new("args", "Passed along", "Nothing", Text, text(e, "args")),
                    ],
                    Tab::Servers => vec![
                        Line::new("name", "Name", "Home server", Text, text(e, "name")),
                        Line::new("host", "Address", "192.168.1.10 or example.com", Text, text(e, "host")),
                        Line::new("port", "Port", "443", Port, &port),
                        Line::new("url", "Opens", "A web page, if you like", Text, text(e, "url")),
                    ],
                    _ => vec![
                        Line::new("name", "Name", "Local model", Text, text(e, "name")),
                        Line::new("port", "Port", "11434", Port, &port),
                        Line::new("start", "Starts with", "A command, if you like", Text, text(e, "start")),
                        Line::new("stop", "Stops with", "A command, if you like", Text, text(e, "stop")),
                    ],
                }
            }
        }
    }

    /// The page that "Back" leads to.
    fn parent(&self) -> Option<Place> {
        match &self.place {
            Place::List => None,
            Place::Entry(exe, ..) => Some(Place::Program(exe.clone())),
            _ => Some(Place::List),
        }
    }

    /// The window is shown again. Where it was is only worth something for a while.
    fn reopen(&mut self, v: &Value) -> Then {
        if self.left.take().is_some_and(|t| t.elapsed().as_secs() < MEMORY) {
            return Then::Turned;
        }
        self.turn(Place::List, v)
    }

    /// The window closes: what was typed is kept.
    pub fn leave(&mut self, v: &mut Value) {
        self.keep(v, true);
        (self.focus, self.sure, self.found) = (None, false, None);
        if self.place == Place::Find {
            self.place = Place::List;
            self.lines.clear();
        }
        self.left = Some(Instant::now());
    }

    /// The file was changed by someone else, so the page may be about something that is gone.
    pub fn start_over(&mut self, v: &Value) {
        self.turn(Place::List, v);
    }

    /// Whether the apps on this computer are wanted and not there yet.
    pub fn is_looking(&self) -> bool {
        self.place == Place::Find && self.found.is_none()
    }

    pub fn take_found(&mut self) {
        if self.is_looking() {
            self.found = FOUND.lock().unwrap_or_else(|e| e.into_inner()).take();
        }
    }

    /// The apps that fit what was typed, without the ones that are on the bar.
    pub fn matches(&self, v: &Value) -> Vec<&AppEntry> {
        let typed = self.lines.first().map_or(String::new(), |l| l.text().to_lowercase());
        let taken = |a: &AppEntry| {
            list(v, "apps").iter().any(|o| text(o, "exe").eq_ignore_ascii_case(&a.exe) && text(o, "name").eq_ignore_ascii_case(&a.name))
        };
        let fits = |a: &&AppEntry| a.name.to_lowercase().contains(&typed) && !taken(a);
        let mut all: Vec<&AppEntry> = self.found.iter().flatten().filter(fits).collect();
        if !typed.is_empty() {
            all.sort_by_key(|a| !a.name.to_lowercase().starts_with(&typed));
        }
        all
    }

    // ---------- Presses ----------
    pub fn act(&mut self, d: Do, v: &mut Value) -> Then {
        if d != Do::Remove {
            self.sure = false;
        }
        match d {
            Do::Open => return self.reopen(v),
            Do::Field(i) => {
                if self.focus != Some(i) {
                    self.keep(v, false);
                    self.focus_on(Some(i));
                }
            }
            Do::Tab(tab) => {
                self.keep(v, true);
                let same = self.tab == tab && self.place == Place::List;
                self.tab = tab;
                return if same { Then::Nothing } else { self.turn(Place::List, v) };
            }
            Do::Show(i) => return self.turn(Place::Item(Some(i)), v),
            Do::Add => return self.turn(if self.tab == Tab::Apps { Place::Find } else { Place::Item(None) }, v),
            Do::Blank => return self.turn(Place::Item(None), v),
            Do::Take(a) => {
                let mut entry = json!({ "name": a.name, "exe": a.exe, "launch": a.launch });
                put(&mut entry, "launch", json!(a.launch));
                list_mut(v, "apps").push(entry);
                return self.turn(Place::List, v);
            }
            Do::Move(i, up) => {
                let all = list_mut(v, self.tab.key());
                let to = if up { i.wrapping_sub(1) } else { i + 1 };
                if i < all.len() && to < all.len() {
                    all.swap(i, to);
                }
            }
            Do::Back => {
                self.keep(v, true);
                let to = self.parent().unwrap_or_default();
                return self.turn(to, v);
            }
            Do::Remove if !self.sure && !self.is_new() => self.sure = true,
            Do::Remove => {
                self.remove(v);
                let to = self.parent().unwrap_or_default();
                return self.turn(to, v);
            }
            Do::Glyph(name) => {
                self.keep(v, false);
                let Place::Item(Some(i)) = self.place else { return Then::Nothing };
                if let Some(entry) = list_mut(v, "apps").get_mut(i) {
                    put(entry, "icon", json!(name));
                }
            }
            Do::Claude => v["claude"] = json!(!v["claude"].as_bool().unwrap_or(true)),
            Do::Program(exe) => return self.turn(Place::Program(exe), v),
            Do::Entry(title, label) => {
                let Place::Program(exe) = &self.place else { return Then::Nothing };
                let label = (!label.is_empty()).then_some(label);
                return self.turn(Place::Entry(exe.clone(), title, label), v);
            }
            Do::Does(what) => {
                self.does = what;
                self.keep(v, false);
                // With a shortcut, the next thing to do is to press it.
                let empty = self.lines.iter().position(|l| l.kind == Kind::Keys && l.field.is_empty());
                self.focus_on(empty.filter(|_| what.is_empty()));
            }
            Do::BuiltIn => {
                if let (Place::Program(exe), Some(all)) = (&self.place, v["menus"].as_object_mut()) {
                    all.retain(|name, _| !name.eq_ignore_ascii_case(exe));
                }
            }
        }
        Then::Changed
    }

    /// Not in the file yet, so there is nothing to ask twice about.
    pub fn is_new(&self) -> bool {
        matches!(self.place, Place::Item(None) | Place::Entry(_, _, None))
    }

    fn remove(&mut self, v: &mut Value) {
        match &self.place {
            Place::Item(Some(i)) => {
                let all = list_mut(v, self.tab.key());
                if *i < all.len() {
                    all.remove(*i);
                }
            }
            Place::Entry(exe, title, Some(label)) => {
                let menu = menu_mut(v, exe, title);
                menu.shift_remove(label);
                tidy(menu);
                let empty = menu.is_empty();
                if empty {
                    forget(v, exe, title);
                }
            }
            _ => {}
        }
    }

    // ---------- Writing ----------
    pub fn focus_on(&mut self, i: Option<usize>) {
        self.focus = i.filter(|i| *i < self.lines.len());
        if let Some(l) = self.focus.and_then(|i| self.lines.get_mut(i)) {
            l.field.select_all();
        }
    }

    /// The keyboard goes somewhere else on the page.
    pub fn blur(&mut self, v: &mut Value) {
        self.keep(v, false);
        self.focus = None;
    }

    pub fn line(&mut self) -> Option<&mut Line> {
        self.focus.and_then(|i| self.lines.get_mut(i))
    }

    /// Whether the next keys are a shortcut to write down.
    pub fn is_listening(&self) -> bool {
        self.focus.and_then(|i| self.lines.get(i)).is_some_and(|l| l.kind == Kind::Keys)
    }

    /// Whether letters go into a field.
    pub fn is_writing(&self) -> bool {
        self.focus.is_some() && !self.is_listening()
    }

    /// Puts letters in the field that has the keyboard.
    pub fn insert(&mut self, text: &str) -> Then {
        let Some(l) = self.line() else { return Then::Nothing };
        let digits: String;
        let text = if l.kind == Kind::Port {
            digits = text.chars().filter(char::is_ascii_digit).collect();
            &digits
        } else {
            text
        };
        if l.kind == Kind::Keys || text.is_empty() {
            return Then::Nothing;
        }
        if l.kind == Kind::Port {
            let mut whole = l.field.text().to_string();
            whole.replace_range(l.field.selection(), text);
            if whole.parse::<u16>().is_err() {
                return Then::Nothing;
            }
        }
        l.field.insert(text);
        Then::Changed
    }

    /// A shortcut was pressed while one is being written down.
    pub fn hear(&mut self, combo: &str, v: &mut Value) -> Then {
        let Some(l) = self.line().filter(|l| l.kind == Kind::Keys) else { return Then::Nothing };
        l.set(combo);
        self.does = "";
        self.keep(v, false);
        self.focus = None;
        Then::Changed
    }

    /// Enter: on to the next empty line, or done after the last.
    pub fn enter(&mut self, v: &mut Value) -> Then {
        let Some(i) = self.focus else { return Then::Nothing };
        if self.place == Place::Find {
            let first = self.matches(v).first().map(|a| Box::new((*a).clone()));
            return first.map_or(Then::Nothing, |a| self.act(Do::Take(a), v));
        }
        self.keep(v, false);
        let shown = self.lines.iter().filter(|l| l.kind != Kind::Keys || self.does.is_empty()).count();
        let next = (i + 1..shown).find(|n| self.is_new() || self.lines[*n].field.is_empty());
        match next {
            Some(n) if self.is_young() => {
                self.focus_on(Some(n));
                Then::Changed
            }
            _ => self.act(Do::Back, v),
        }
    }

    /// Whether the entry still misses what it needs, so Enter goes on through its lines.
    fn is_young(&self) -> bool {
        self.lines.iter().any(|l| l.field.is_empty() && matches!(l.key, "name" | "host" | "exe" | "port" | "label" | "keys"))
    }

    pub fn escape(&mut self, v: &mut Value) -> Then {
        if self.place == Place::List {
            return Then::Close;
        }
        self.act(Do::Back, v)
    }

    // ---------- Into the file ----------
    /// Writes what was typed. `done` is when the page is left: then gaps are filled in, and nothing is kept of an entry
    /// with nothing in it.
    fn keep(&mut self, v: &mut Value, done: bool) {
        match self.place.clone() {
            Place::Item(at) => self.keep_item(v, at, done),
            Place::Entry(exe, title, label) => self.keep_entry(v, &exe, &title, label),
            _ => {}
        }
    }

    fn keep_item(&mut self, v: &mut Value, at: Option<usize>, done: bool) {
        let key = self.tab.key();
        if self.tab == Tab::Servers {
            self.sort_address();
        }
        if key.is_empty() {
            return;
        }
        let blank = self.lines.iter().all(|l| l.text().is_empty());
        let all = list_mut(v, key);
        let i = match at {
            Some(i) if i < all.len() => i,
            None if !blank => {
                all.push(json!({}));
                all.len() - 1
            }
            _ => return,
        };
        self.place = Place::Item(Some(i));
        if blank && done {
            all.remove(i);
            return;
        }
        let entry = &mut all[i];
        for l in &self.lines {
            match l.kind {
                Kind::Port => put(entry, l.key, json!(l.text().parse::<u16>().unwrap_or(0))),
                _ => put(entry, l.key, json!(l.text())),
            }
        }
        if !done {
            return;
        }
        if text(entry, "name").is_empty() {
            let name = match self.tab {
                Tab::Apps => text(entry, "exe").trim_end_matches(".exe").rsplit('.').next().unwrap_or("").to_string(),
                Tab::Servers => text(entry, "host").to_string(),
                _ => entry["port"].as_u64().map_or(String::new(), |p| format!("Port {p}")),
            };
            put(entry, "name", json!(name));
        }
        if self.tab == Tab::Servers && entry["port"].as_u64().unwrap_or(0) == 0 && lacks(Tab::Servers, entry).is_none() {
            entry["port"] = json!(443);
        }
    }

    /// A whole web address in the address line fills in the lines beside it.
    fn sort_address(&mut self) {
        let Some(at) = self.lines.iter().position(|l| l.key == "host") else { return };
        let typed = self.lines[at].text().to_string();
        let (host, port, page) = take_apart(&typed);
        if host == typed {
            return;
        }
        self.lines[at].set(&host);
        for l in &mut self.lines {
            match (l.key, port, &page) {
                ("port", Some(p), _) => l.set(&p.to_string()),
                ("url", _, Some(url)) if l.field.is_empty() => l.set(url),
                _ => {}
            }
        }
    }

    fn keep_entry(&mut self, v: &mut Value, exe: &str, title: &str, label: Option<String>) {
        let line = |key: &str| self.lines.iter().find(|l| l.key == key).map_or(String::new(), |l| l.text().to_string());
        let (to, mut name) = (line("menu"), line("label"));
        let does = if self.does.is_empty() { line("keys") } else { self.does.to_string() };
        if to.is_empty() || name.is_empty() || does.is_empty() {
            return;
        }
        // A dash at the start draws a line instead.
        name = name.trim_start_matches('-').trim().to_string();
        let known = menus::for_app(exe, v["menus"].as_object().unwrap_or(&Map::new()));
        let has = |title: &str, name: &str| {
            let all = known.iter().filter(|m| m.title == title).flat_map(|m| &m.entries);
            all.clone().any(|e| matches!(e, Entry::Item { label, .. } if label == name))
        };
        let same = to == title && Some(&name) == label.as_ref();
        if same
            && known.iter().filter(|m| m.title == to).flat_map(|m| &m.entries).any(|e| match e {
                Entry::Item { label, act } => *label == name && written(act) == does,
                Entry::Rule => false,
            })
        {
            return;
        }
        while !same && has(&to, &name) {
            name += " 2";
        }
        match label.filter(|_| to == title) {
            // In the same place, under its new name.
            Some(old) => {
                let menu = menu_mut(v, exe, title);
                *menu =
                    std::mem::take(menu).into_iter().map(|(k, d)| if k == old { (name.clone(), json!(does)) } else { (k, d) }).collect();
            }
            None => {
                let gone = matches!(&self.place, Place::Entry(_, _, Some(_)));
                if gone {
                    self.remove(v);
                }
                menu_mut(v, exe, &to).insert(name.clone(), json!(does));
            }
        }
        self.place = Place::Entry(exe.into(), to, Some(name));
    }
}

/// Drops one of a person's menus, and the program with its last one.
fn forget(v: &mut Value, exe: &str, title: &str) {
    let Some(all) = v["menus"].as_object_mut() else { return };
    let Some(name) = all.keys().find(|n| n.eq_ignore_ascii_case(exe)).cloned() else { return };
    if let Some(mine) = all.get_mut(&name).and_then(Value::as_object_mut) {
        mine.shift_remove(title);
        if mine.is_empty() {
            all.shift_remove(&name);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(tab: Tab, v: &mut Value) -> Editor {
        let mut e = Editor::default();
        e.act(Do::Open, v);
        e.act(Do::Tab(tab), v);
        e
    }

    fn write(e: &mut Editor, text: &str) {
        text.chars().for_each(|c| {
            e.insert(&c.to_string());
        });
    }

    #[test]
    fn a_server_is_added_with_the_keyboard_alone() {
        let mut v = json!({});
        let mut e = at(Tab::Servers, &mut v);
        assert_eq!((e.act(Do::Add, &mut v), e.focus), (Then::Turned, Some(0)));
        write(&mut e, "Website");
        assert_eq!((e.enter(&mut v), e.focus), (Then::Changed, Some(1)));
        // A whole address fills in the rest.
        e.insert("https://example.com:8443/status");
        e.enter(&mut v);
        assert_eq!(e.place, Place::List);
        assert_eq!(
            v["servers"],
            json!([{ "name": "Website", "host": "example.com", "port": 8443, "url": "https://example.com:8443/status" }])
        );
    }

    #[test]
    fn addresses_are_taken_apart() {
        let case = |s: &str| take_apart(s);
        assert_eq!(case("192.168.1.10"), ("192.168.1.10".into(), None, None));
        assert_eq!(case(" nas:5000 "), ("nas".into(), Some(5000), None));
        assert_eq!(case("http://nas"), ("nas".into(), Some(80), Some("http://nas".into())));
        assert_eq!(case("ssh://me@box"), ("box".into(), Some(22), None));
        assert_eq!(case("fe80::1"), ("fe80::1".into(), None, None));
        assert_eq!(case("nas:99999"), ("nas".into(), None, None));
    }

    #[test]
    fn nothing_is_kept_of_an_empty_entry() {
        let mut v = json!({ "servers": [] });
        let mut e = at(Tab::Servers, &mut v);
        e.act(Do::Add, &mut v);
        e.act(Do::Back, &mut v);
        assert_eq!(v["servers"], json!([]));
        // An emptied one goes as well, and a name and a port are filled in where they are missing.
        e.act(Do::Add, &mut v);
        e.act(Do::Field(1), &mut v);
        write(&mut e, "nas");
        e.act(Do::Back, &mut v);
        assert_eq!(v["servers"], json!([{ "host": "nas", "name": "nas", "port": 443 }]));
        e.act(Do::Show(0), &mut v);
        for i in 0..3 {
            e.act(Do::Field(i), &mut v);
            e.line().unwrap().field.remove(Step::Left);
        }
        e.leave(&mut v);
        assert_eq!(v["servers"], json!([]));
    }

    #[test]
    fn what_this_window_does_not_know_stays() {
        let mut v = json!({ "note": 1, "apps": [{ "name": "Paint", "exe": "mspaint.exe", "mine": [1, 2] }, { "exe": "b.exe" }] });
        let mut e = at(Tab::Apps, &mut v);
        e.act(Do::Show(0), &mut v);
        e.act(Do::Glyph("figma"), &mut v);
        e.act(Do::Field(0), &mut v);
        e.insert("Drawing");
        e.act(Do::Back, &mut v);
        e.act(Do::Move(0, false), &mut v);
        assert_eq!(v["apps"][1], json!({ "name": "Drawing", "exe": "mspaint.exe", "mine": [1, 2], "icon": "figma" }));
        assert_eq!(v["note"], 1);
        // Off the end goes nowhere.
        let before = v.clone();
        e.act(Do::Move(1, false), &mut v);
        e.act(Do::Move(0, true), &mut v);
        assert_eq!(v, before);
    }

    #[test]
    fn removing_asks_once_more() {
        let mut v = json!({ "services": [{ "name": "a", "port": 1 }, { "name": "b", "port": 2 }] });
        let mut e = at(Tab::Services, &mut v);
        e.act(Do::Show(0), &mut v);
        assert_eq!((e.act(Do::Remove, &mut v), list(&v, "services").len()), (Then::Changed, 2));
        e.act(Do::Field(0), &mut v);
        assert!(!e.sure, "anything else takes the question back");
        e.act(Do::Remove, &mut v);
        assert_eq!(e.act(Do::Remove, &mut v), Then::Turned);
        assert_eq!(v["services"], json!([{ "name": "b", "port": 2 }]));
    }

    #[test]
    fn a_port_is_a_number() {
        let mut v = json!({});
        let mut e = at(Tab::Services, &mut v);
        e.act(Do::Add, &mut v);
        e.act(Do::Field(1), &mut v);
        write(&mut e, "a65b5369");
        assert_eq!(e.lines[1].text(), "6553");
    }

    #[test]
    fn apps_are_found_by_name() {
        let app = |name: &str| AppEntry { name: name.into(), exe: format!("{}.exe", name.to_lowercase()), ..Default::default() };
        let mut v = json!({ "apps": [{ "name": "Paint", "exe": "paint.exe" }] });
        let mut e = at(Tab::Apps, &mut v);
        e.act(Do::Add, &mut v);
        assert!(e.is_looking());
        e.found = Some(vec![app("Big Notes"), app("Paint"), app("Notepad")]);
        write(&mut e, "not");
        assert_eq!(e.matches(&v).iter().map(|a| a.name.as_str()).collect::<Vec<_>>(), ["Notepad", "Big Notes"]);
        assert_eq!(e.enter(&mut v), Then::Turned);
        assert_eq!(v["apps"][1], json!({ "name": "Notepad", "exe": "notepad.exe" }));
    }

    #[test]
    fn an_entry_of_a_new_menu() {
        let mut v = json!({});
        let mut e = at(Tab::Menus, &mut v);
        e.act(Do::Program("paint.exe".into()), &mut v);
        e.act(Do::Entry("Layer".into(), String::new()), &mut v);
        assert_eq!(e.focus, Some(1));
        write(&mut e, "Merge");
        e.enter(&mut v);
        assert!(e.is_listening());
        e.hear("ctrl+e", &mut v);
        assert_eq!(v["menus"], json!({ "paint.exe": { "Layer": { "Merge": "ctrl+e" } } }));
        // It can move to another menu, and its old one goes with its last entry.
        e.act(Do::Field(0), &mut v);
        e.insert("Stack");
        e.act(Do::Does("!close"), &mut v);
        assert_eq!(v["menus"], json!({ "paint.exe": { "Stack": { "Merge": "!close" } } }));
        e.act(Do::Remove, &mut v);
        e.act(Do::Remove, &mut v);
        assert_eq!((&v["menus"], &e.place), (&json!({}), &Place::Program("paint.exe".into())));
    }

    /// A person's menu replaces the built-in one, so the first change must not lose the rest of it.
    #[test]
    #[cfg(windows)]
    fn changing_a_built_in_menu_keeps_the_rest() {
        let mut v = json!({});
        let titles = |v: &Value| menus::for_app("paint.exe", v["menus"].as_object().unwrap_or(&Map::new()));
        let before = titles(&v);
        let mut e = at(Tab::Menus, &mut v);
        e.act(Do::Program("paint.exe".into()), &mut v);
        e.act(Do::Entry("File".into(), "Save".into()), &mut v);
        assert_eq!(e.lines[2].text(), "ctrl+s");
        e.act(Do::Back, &mut v);
        assert_eq!(v, json!({}), "looking changes nothing");
        e.act(Do::Entry("File".into(), "Save".into()), &mut v);
        e.act(Do::Field(1), &mut v);
        e.insert("Keep");
        e.act(Do::Back, &mut v);
        let after = titles(&v);
        assert_eq!(after.len(), before.len());
        assert_eq!(after[0].entries.len(), before[0].entries.len());
        assert!(matches!(&after[0].entries[2], Entry::Item { label, act: Act::Keys(k) } if label == "Keep" && k == "ctrl+s"));
        // The lines between the entries are still there.
        e.act(Do::Entry("Edit".into(), "Undo".into()), &mut v);
        e.act(Do::Remove, &mut v);
        e.act(Do::Remove, &mut v);
        e.act(Do::Entry("Edit".into(), "Redo".into()), &mut v);
        e.act(Do::Remove, &mut v);
        e.act(Do::Remove, &mut v);
        let edit = &titles(&v)[1].entries;
        assert!(matches!(&edit[0], Entry::Item { label, .. } if label == "Cut"), "no line at the start");
        assert_eq!(edit.iter().filter(|e| **e == Entry::Rule).count(), 1);
        e.act(Do::BuiltIn, &mut v);
        assert_eq!(titles(&v), before);
    }

    #[test]
    fn it_remembers_where_it_was_for_a_while() {
        let mut v = json!({ "servers": [{ "name": "a", "host": "b" }] });
        let mut e = at(Tab::Servers, &mut v);
        e.act(Do::Show(0), &mut v);
        e.leave(&mut v);
        e.act(Do::Open, &mut v);
        assert_eq!(e.place, Place::Item(Some(0)));
        e.leave(&mut v);
        e.left = Instant::now().checked_sub(std::time::Duration::from_secs(MEMORY + 1));
        e.act(Do::Open, &mut v);
        assert_eq!((e.place, e.tab), (Place::List, Tab::Servers));
    }
}
