//! Which apps belong on the bar at first: the ones a person already keeps in the Dock, in the same order.
use crate::config::AppEntry;
use objc2_foundation::{ns_string, NSArray, NSBundle, NSDictionary, NSFileManager, NSString, NSUserDefaults, NSURL};

/// Not apps to go back to.
const BORING: [&str; 4] = ["com.apple.launchpad", "com.apple.apps", "com.apple.systempreferences", "orvyn"];

/// One entry of the Dock: its name, identifier and place.
fn entry(tile: &NSDictionary) -> Option<AppEntry> {
    let data = tile.objectForKey(ns_string!("tile-data"))?.downcast::<NSDictionary>().ok()?;
    let text = |d: &NSDictionary, key: &NSString| d.objectForKey(key)?.downcast::<NSString>().ok().map(|s| s.to_string());
    let exe = text(&data, ns_string!("bundle-identifier"))?.to_lowercase();
    if BORING.iter().any(|b| exe.contains(b)) {
        return None;
    }
    let file = data.objectForKey(ns_string!("file-data")).and_then(|f| f.downcast::<NSDictionary>().ok());
    let url = file.and_then(|f| text(&f, ns_string!("_CFURLString")));
    let path = url.and_then(|u| NSURL::URLWithString(&NSString::from_str(&u))?.path()).map_or(String::new(), |p| p.to_string());
    Some(AppEntry {
        name: text(&data, ns_string!("file-label"))?,
        exe,
        launch: path.trim_end_matches('/').to_string(),
        ..Default::default()
    })
}

pub fn favourites(count: usize) -> Vec<AppEntry> {
    let dock = NSUserDefaults::standardUserDefaults().persistentDomainForName(ns_string!("com.apple.dock"));
    let tiles = dock.and_then(|d| d.objectForKey(ns_string!("persistent-apps"))).and_then(|t| t.downcast::<NSArray>().ok());
    let all = tiles.iter().flat_map(|t| t.iter()).filter_map(|t| entry(&*t.downcast::<NSDictionary>().ok()?));
    let mut out: Vec<AppEntry> = all.take(count).collect();
    if out.is_empty() {
        let known =
            [("Finder", "com.apple.finder"), ("Safari", "com.apple.safari"), ("Mail", "com.apple.mail"), ("Notes", "com.apple.notes")];
        out.extend(known.map(|(name, exe)| AppEntry { name: name.into(), exe: exe.into(), ..Default::default() }));
    }
    out
}

/// What an app's own description says: its name and identifier.
fn read(path: &std::path::Path) -> Option<AppEntry> {
    let launch = path.display().to_string();
    let bundle = NSBundle::bundleWithPath(&NSString::from_str(&launch))?;
    let exe = bundle.bundleIdentifier()?.to_string().to_lowercase();
    // macOS knows the name in the person's language, which the file's own name may not be.
    let name = NSFileManager::defaultManager().displayNameAtPath(&NSString::from_str(&launch)).to_string();
    (!exe.contains("orvyn")).then(|| AppEntry { name: name.trim_end_matches(".app").to_string(), exe, launch, ..Default::default() })
}

/// The apps on this Mac: the ones in the Dock, then all others by name.
pub fn installed() -> Vec<AppEntry> {
    let mut out = favourites(40);
    let own = crate::config::home().join("Applications");
    let places = ["/Applications", "/Applications/Utilities", "/System/Applications", "/System/Applications/Utilities"];
    let mut all: Vec<AppEntry> = places
        .iter()
        .map(std::path::PathBuf::from)
        .chain([own])
        .filter_map(|folder| std::fs::read_dir(folder).ok())
        .flat_map(|folder| folder.flatten().map(|f| f.path()))
        .filter(|path| path.extension().is_some_and(|e| e == "app"))
        .filter_map(|path| read(&path))
        .collect();
    all.sort_by_key(|a| a.name.to_lowercase());
    for a in all {
        if !out.iter().any(|o| o.exe == a.exe) {
            out.push(a);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn finds_what_is_installed() {
        let all = super::installed();
        assert!(all.iter().any(|a| a.exe == "com.apple.terminal" && a.name == "Terminal"), "{all:?}");
    }

    #[test]
    fn always_finds_something() {
        let all = super::favourites(6);
        assert!((1..=6).contains(&all.len()) && all.iter().all(|a| !a.name.is_empty() && !a.exe.is_empty()), "{all:?}");
    }
}
