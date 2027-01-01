//! Which apps belong on the bar at first: the ones a person already keeps in the Dock, in the same order.
use crate::config::AppEntry;
use objc2_foundation::{ns_string, NSArray, NSDictionary, NSString, NSUserDefaults, NSURL};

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

#[cfg(test)]
mod tests {
    #[test]
    fn always_finds_something() {
        let all = super::favourites(6);
        assert!((1..=6).contains(&all.len()) && all.iter().all(|a| !a.name.is_empty() && !a.exe.is_empty()), "{all:?}");
    }
}
