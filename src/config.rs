//! Settings, kept in one file a person can read and edit.
//!
//! `config.json` beside the program wins, which makes a portable copy. Otherwise it is in
//! `%APPDATA%\Orvyn Bar`, or in `~/Library/Application Support/Orvyn Bar` on a Mac, written on the first start.
use serde_json::{json, Map, Value};
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Material {
    Obsidian,
    Frosted,
    Clear,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Light {
    Full,
    Soft,
    Off,
}

impl Material {
    pub const ALL: [(Material, &'static str); 3] =
        [(Material::Obsidian, "Obsidian"), (Material::Frosted, "Frosted"), (Material::Clear, "Clear")];
}

impl Light {
    pub const ALL: [(Light, &'static str); 3] = [(Light::Full, "Full"), (Light::Soft, "Soft"), (Light::Off, "Off")];
}

/// An app on the bar.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct AppEntry {
    pub name: String,
    /// Executable name in lower case, or the start of a Store package's folder name. On a Mac, the bundle identifier.
    pub exe: String,
    pub launch: String,
    pub args: String,
    /// One of the built-in glyphs, or a path to an SVG file. Empty picks one from `exe`.
    pub icon: String,
}

#[derive(Clone, PartialEq, Debug)]
pub struct ServerEntry {
    pub name: String,
    pub host: String,
    pub port: u16,
    pub url: String,
}

#[derive(Clone, PartialEq, Debug)]
pub struct ServiceEntry {
    pub name: String,
    pub port: u16,
    pub start: String,
    pub stop: String,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Config {
    pub material: Material,
    pub light: Light,
    pub all_displays: bool,
    pub claude: bool,
    pub apps: Vec<AppEntry>,
    pub servers: Vec<ServerEntry>,
    pub services: Vec<ServiceEntry>,
    /// Extra menus or replacements, by executable name.
    pub menus: Map<String, Value>,
}

fn text(v: &Value) -> String {
    v.as_str().unwrap_or("").to_string()
}

/// Whether an entry says anything here. One that a person has only begun to fill in is left out of the bar.
fn is_there(v: &Value) -> bool {
    v.as_str().is_some_and(|s| !s.trim().is_empty())
}

fn port(v: &Value) -> u16 {
    v.as_u64().and_then(|p| u16::try_from(p).ok()).unwrap_or(0)
}

fn pick<T: Copy>(all: &[(T, &str)], v: &Value, otherwise: T) -> T {
    all.iter().find(|(_, name)| v.as_str().is_some_and(|s| s.eq_ignore_ascii_case(name))).map_or(otherwise, |(t, _)| *t)
}

impl Config {
    /// Anything missing or of the wrong type falls back to its default, so a typo never stops the bar.
    pub fn from_json(v: &Value) -> Self {
        let list = |key: &str| v[key].as_array().cloned().unwrap_or_default();
        Config {
            material: pick(&Material::ALL, &v["material"], Material::Frosted),
            light: pick(&Light::ALL, &v["light"], Light::Full),
            all_displays: v["all_displays"].as_bool().unwrap_or(true),
            claude: v["claude"].as_bool().unwrap_or(true),
            apps: list("apps")
                .iter()
                .filter(|a| is_there(&a["exe"]) || is_there(&a["launch"]))
                .map(|a| AppEntry {
                    name: text(&a["name"]),
                    exe: text(&a["exe"]).to_lowercase(),
                    launch: text(&a["launch"]),
                    args: text(&a["args"]),
                    icon: text(&a["icon"]),
                })
                .collect(),
            servers: list("servers")
                .iter()
                .filter(|s| is_there(&s["host"]))
                .map(|s| ServerEntry { name: text(&s["name"]), host: text(&s["host"]), port: port(&s["port"]), url: text(&s["url"]) })
                .collect(),
            services: list("services")
                .iter()
                .filter(|s| port(&s["port"]) != 0)
                .map(|s| ServiceEntry { name: text(&s["name"]), port: port(&s["port"]), start: text(&s["start"]), stop: text(&s["stop"]) })
                .collect(),
            menus: v["menus"].as_object().cloned().unwrap_or_default(),
        }
    }
}

pub fn folder() -> PathBuf {
    let beside = std::env::current_exe().ok().and_then(|p| p.parent().map(PathBuf::from)).unwrap_or_default();
    if beside.join("config.json").is_file() {
        return beside;
    }
    let own = if cfg!(windows) {
        PathBuf::from(std::env::var("APPDATA").unwrap_or_default())
    } else {
        home().join("Library/Application Support")
    };
    own.join("Orvyn Bar")
}

/// The person's own folder.
pub fn home() -> PathBuf {
    PathBuf::from(std::env::var(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).unwrap_or_default())
}

pub fn file() -> PathBuf {
    folder().join("config.json")
}

fn store() -> &'static Mutex<Value> {
    static STORE: OnceLock<Mutex<Value>> = OnceLock::new();
    STORE.get_or_init(|| Mutex::new(load()))
}

fn load() -> Value {
    let read = std::fs::read_to_string(file()).ok();
    match read.as_deref().map(serde_json::from_str::<Value>) {
        Some(Ok(v)) if v.is_object() => v,
        // Unreadable: run on defaults and leave the person's file as it is.
        Some(_) => json!({ "unreadable": true }),
        None => first_run(),
    }
}

fn first_run() -> Value {
    let apps: Vec<Value> =
        crate::usage::favourites(6).into_iter().map(|a| json!({ "name": a.name, "exe": a.exe, "launch": a.launch })).collect();
    let v = first_settings(apps);
    save(&v);
    v
}

fn first_settings(apps: Vec<Value>) -> Value {
    json!({
        "material": "frosted", "light": "full", "all_displays": true, "claude": true,
        "apps": apps, "servers": [], "services": [], "menus": {}
    })
}

fn save(v: &Value) {
    if v["unreadable"] == true {
        return;
    }
    if let Ok(body) = serde_json::to_string_pretty(v) {
        let _ = std::fs::create_dir_all(folder());
        // Written beside and renamed, so a crash cannot leave half a file.
        let draft = folder().join("config.json.tmp");
        if std::fs::write(&draft, body + "\n").is_ok() {
            let _ = std::fs::rename(&draft, file());
        }
    }
}

pub fn get() -> Config {
    Config::from_json(&store().lock().unwrap_or_else(|e| e.into_inner()))
}

pub fn set(key: &str, value: Value) {
    let mut v = store().lock().unwrap_or_else(|e| e.into_inner());
    v[key] = value;
    if !cfg!(feature = "demo") {
        save(&v);
    }
}

/// Reads the settings as the file has them.
pub fn look<T>(at: impl FnOnce(&Value) -> T) -> T {
    // A copy, so that whoever looks can also ask for the settings as the bar reads them.
    let v = store().lock().unwrap_or_else(|e| e.into_inner()).clone();
    at(&v)
}

/// Changes any part of the settings. Returns what `change` does, and whether anything is different now.
pub fn edit<T>(change: impl FnOnce(&mut Value) -> T) -> (T, bool) {
    let mut v = store().lock().unwrap_or_else(|e| e.into_inner());
    // As text, because two lists of menus with another order count as equal.
    let before = v.to_string();
    let out = change(&mut v);
    let changed = v.to_string() != before;
    if changed && !cfg!(feature = "demo") {
        save(&v);
    }
    (out, changed)
}

/// Used by the demo, which must not read the settings of whoever runs it.
#[cfg(feature = "demo")]
pub fn replace(v: Value) {
    *store().lock().unwrap() = v;
}

pub fn reload() {
    let fresh = load();
    *store().lock().unwrap_or_else(|e| e.into_inner()) = fresh;
}

/// Expands `%NAME%`, and a `~` at the start on a Mac, so paths work without spelling out a user folder.
pub fn expand(text: &str) -> String {
    if let (false, Some(rest)) = (cfg!(windows), text.strip_prefix("~/")) {
        return home().join(rest).display().to_string();
    }
    let mut out = String::new();
    let mut parts = text.split('%');
    out.push_str(parts.next().unwrap_or(""));
    while let Some(name) = parts.next() {
        match (std::env::var(name), parts.next()) {
            (Ok(value), Some(rest)) => {
                out.push_str(&value);
                out.push_str(rest);
            }
            (_, rest) => {
                out.push('%');
                out.push_str(name);
                if let Some(rest) = rest {
                    out.push('%');
                    out.push_str(rest);
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bad_values_fall_back() {
        let c = Config::from_json(
            &json!({ "material": "CLEAR", "light": 7, "apps": "none", "servers": [{ "name": "x" }, { "host": "h", "port": 99999 }] }),
        );
        assert_eq!((c.material, c.light, c.all_displays), (Material::Clear, Light::Full, true));
        assert!(c.apps.is_empty());
        assert_eq!((c.servers.len(), c.servers[0].port), (1, 0));
    }

    /// The guide's example has to work as printed, and every key it names has to exist.
    #[test]
    fn the_guide_tells_the_truth() {
        let guide = include_str!("../docs/settings.md");
        let example = guide.split("```json").nth(1).and_then(|s| s.split("```").next()).unwrap();
        let v: Value = serde_json::from_str(example).unwrap();
        let c = Config::from_json(&v);
        let mut known = first_settings(vec![]);
        for key in v.as_object().unwrap().keys() {
            assert!(known.as_object_mut().unwrap().remove(key).is_some(), "{key} is not a setting");
            assert!(guide.contains(&format!("| `{key}` |")), "{key} is not explained");
        }
        assert_eq!(known, json!({}), "missing from the example");
        assert_eq!((c.apps.len(), c.servers.len(), c.services.len()), (2, 2, 1));
        for menu in crate::menus::for_app("mspaint.exe", &c.menus) {
            for entry in menu.entries {
                if let crate::menus::Entry::Item { act: crate::act::Act::Keys(combo), .. } = entry {
                    assert!(crate::apps::parse_combo(&combo).is_some(), "{combo}");
                }
            }
        }
        let keys = guide.split("Shortcuts are joined with `+`:").nth(1).and_then(|s| s.split("Four entries").next()).unwrap();
        for key in keys.split('`').skip(1).step_by(2) {
            // A Mac has no keys beyond F20.
            if cfg!(target_os = "macos") && key == "f24" {
                continue;
            }
            let held = ["ctrl", "shift", "alt", "win"].contains(&key);
            let combo = if held { format!("{key}+a") } else { key.into() };
            assert!(crate::apps::parse_combo(&combo).is_some(), "{key}");
        }
    }

    #[test]
    fn expands_only_known_names() {
        std::env::set_var("ORVYN_TEST", "C:\\x");
        assert_eq!(expand("%ORVYN_TEST%\\a.exe"), "C:\\x\\a.exe");
        assert_eq!(expand("%NOT_A_NAME%\\a"), "%NOT_A_NAME%\\a");
        assert_eq!(expand("100% sure"), "100% sure");
    }
}
