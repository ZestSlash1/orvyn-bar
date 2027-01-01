//! The icon family: an 18-unit grid, 1.4-unit lines, round ends. Every glyph is a file in `assets/icons`.
use crate::config::AppEntry;
use std::borrow::Cow;

macro_rules! glyphs {
    ($folder:literal: $($name:literal),+ $(,)?) => {
        &[$(($name, include_str!(concat!("../../assets/icons/", $folder, "/", $name, ".svg")))),+]
    };
}

static APPS: &[(&str, &str)] = glyphs!("apps": "edge", "claude", "aloha", "zapfast", "player", "terminal", "chrome", "firefox", "brave", "code", "folder", "spotify", "discord", "slack", "steam", "obsidian", "figma", "notion", "whatsapp", "telegram", "obs", "vlc", "docker", "mail", "video", "note", "blender", "safari", "messages", "calendar", "photos", "store", "maps", "gear", "checklist", "music");
static UI: &[(&str, &str)] = glyphs!("ui": "play", "pause", "next", "previous", "music", "back", "forward", "out", "awake", "displays", "startup", "shot", "project", "lock", "control", "tick", "up", "down", "search");

/// Which glyph a program gets, by the start of its executable or package name.
static PROGRAMS: &[(&str, &str)] = &[
    ("msedge", "edge"),
    ("microsoft.microsoftedge", "edge"),
    ("claude", "claude"),
    ("aloha", "aloha"),
    ("zapfast", "zapfast"),
    ("chrome", "chrome"),
    ("chromium", "chrome"),
    ("firefox", "firefox"),
    ("mozilla.firefox", "firefox"),
    ("zen", "firefox"),
    ("brave", "brave"),
    ("code", "code"),
    ("cursor", "code"),
    ("windsurf", "code"),
    ("antigravity", "code"),
    ("devenv", "code"),
    ("windowsterminal", "terminal"),
    ("microsoft.windowsterminal", "terminal"),
    ("wezterm", "terminal"),
    ("alacritty", "terminal"),
    ("powershell", "terminal"),
    ("pwsh", "terminal"),
    ("explorer", "folder"),
    ("spotify", "spotify"),
    ("discord", "discord"),
    ("slack", "slack"),
    ("steam", "steam"),
    ("obsidian", "obsidian"),
    ("figma", "figma"),
    ("notion", "notion"),
    ("whatsapp", "whatsapp"),
    ("5319275a.whatsapp", "whatsapp"),
    ("telegram", "telegram"),
    ("obs64", "obs"),
    ("vlc", "vlc"),
    ("kmplayer", "player"),
    ("mpc-hc", "player"),
    ("mpv", "player"),
    ("potplayer", "player"),
    ("microsoft.zunevideo", "player"),
    ("docker", "docker"),
    ("outlook", "mail"),
    ("olk", "mail"),
    ("thunderbird", "mail"),
    ("zoom", "video"),
    ("ms-teams", "video"),
    ("msteams", "video"),
    ("notepad", "note"),
    ("microsoft.windowsnotepad", "note"),
    ("blender", "blender"),
    // On a Mac, by the start of the bundle identifier.
    ("com.apple.finder", "folder"),
    ("com.apple.safari", "safari"),
    ("com.apple.mobilesms", "messages"),
    ("com.apple.ichat", "messages"),
    ("com.apple.mail", "mail"),
    ("com.apple.ical", "calendar"),
    ("com.apple.photos", "photos"),
    ("com.apple.appstore", "store"),
    ("com.apple.maps", "maps"),
    ("com.apple.systempreferences", "gear"),
    ("com.apple.reminders", "checklist"),
    ("com.apple.notes", "note"),
    ("com.apple.textedit", "note"),
    ("com.apple.music", "music"),
    ("com.apple.itunes", "music"),
    ("com.apple.facetime", "video"),
    ("com.apple.quicktimeplayer", "player"),
    ("com.apple.tv", "player"),
    ("com.apple.terminal", "terminal"),
    ("com.apple.dt.xcode", "code"),
    ("com.googlecode.iterm2", "terminal"),
    ("com.mitchellh.ghostty", "terminal"),
    ("com.github.wez.wezterm", "terminal"),
    ("org.alacritty", "terminal"),
    ("dev.warp", "terminal"),
    ("net.kovidgoyal.kitty", "terminal"),
    ("com.google.chrome", "chrome"),
    ("org.chromium", "chrome"),
    ("com.microsoft.edgemac", "edge"),
    ("com.brave", "brave"),
    ("org.mozilla", "firefox"),
    ("app.zen-browser", "firefox"),
    ("com.anthropic.claude", "claude"),
    ("com.microsoft.vscode", "code"),
    ("com.vscodium", "code"),
    ("com.todesktop", "code"),
    ("com.exafunction.windsurf", "code"),
    ("com.google.antigravity", "code"),
    ("com.sublimetext", "code"),
    ("dev.zed", "code"),
    ("com.jetbrains", "code"),
    ("com.spotify.client", "spotify"),
    ("com.hnc.discord", "discord"),
    ("com.tinyspeck.slackmacgap", "slack"),
    ("com.valvesoftware.steam", "steam"),
    ("md.obsidian", "obsidian"),
    ("com.figma", "figma"),
    ("notion.id", "notion"),
    ("net.whatsapp", "whatsapp"),
    ("ru.keepcoder.telegram", "telegram"),
    ("org.telegram", "telegram"),
    ("com.obsproject", "obs"),
    ("org.videolan.vlc", "vlc"),
    ("com.colliderli.iina", "player"),
    ("com.docker.docker", "docker"),
    ("com.microsoft.outlook", "mail"),
    ("us.zoom", "video"),
    ("com.microsoft.teams", "video"),
    ("org.blenderfoundation", "blender"),
];

fn find(all: &'static [(&str, &str)], name: &str) -> Option<&'static str> {
    all.iter().find(|(n, _)| *n == name).map(|(_, svg)| *svg)
}

pub fn ui(name: &str) -> &'static str {
    find(UI, name).unwrap_or("")
}

#[cfg(test)]
pub fn all() -> impl Iterator<Item = &'static str> {
    APPS.iter().chain(UI).map(|(_, svg)| *svg)
}

/// The built-in pictures to choose from for an app.
pub fn for_apps() -> impl Iterator<Item = (&'static str, &'static str)> {
    APPS.iter().copied()
}

/// The glyph for an app on the bar, or `None` when it gets its first letter instead.
pub fn app(entry: &AppEntry) -> Option<Cow<'static, str>> {
    if let Some(svg) = find(APPS, &entry.icon) {
        return Some(svg.into());
    }
    if entry.icon.to_lowercase().ends_with(".svg") {
        if let Ok(own) = std::fs::read_to_string(crate::config::expand(&entry.icon)) {
            return Some(own.into());
        }
    }
    PROGRAMS.iter().find(|(start, _)| entry.exe.starts_with(start)).and_then(|(_, name)| find(APPS, name)).map(Cow::from)
}

fn wrap(body: &str) -> String {
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 18" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round">{body}</svg>"#
    )
}

/// Two stacked servers; the lamps are painted separately, in their own colours.
pub fn servers() -> String {
    wrap(
        r#"<rect x="2.2" y="3" width="13.6" height="5.2" rx="1.9"/><rect x="2.2" y="9.8" width="13.6" height="5.2" rx="1.9"/><path d="M8.8 5.6h4M8.8 12.4h4" stroke-opacity=".45"/>"#,
    )
}

/// A chip inside a ring that fills with `share` of the memory in use.
pub fn chip(share: f32, load: f32) -> String {
    let round = 2.0 * std::f32::consts::PI * 7.2;
    let on = round * share.clamp(0.0, 1.0);
    let ring = if on < 0.4 {
        String::new()
    } else {
        format!(r#"<circle cx="9" cy="9" r="7.2" stroke-width="1.7" stroke-dasharray="{on:.2} {round:.2}" transform="rotate(-90 9 9)"/>"#)
    };
    let core = 0.25 + 0.75 * load.clamp(0.0, 1.0);
    wrap(&format!(
        r#"<circle cx="9" cy="9" r="7.2" stroke-opacity=".2" stroke-width="1.7"/>{ring}<rect x="6.3" y="6.3" width="5.4" height="5.4" rx="1.4" stroke-width="1.2"/><circle cx="9" cy="9" r="1" fill="currentColor" fill-opacity="{core:.2}" stroke="none"/>"#
    ))
}

/// A speaker with as many waves as it is loud.
pub fn speaker(level: u32, muted: bool) -> String {
    let mut body = String::from(r#"<path d="M2.3 7.1v3.8h2.3L8 13.8V4.2L4.6 7.1Z" fill="currentColor" fill-opacity=".18"/>"#);
    if muted || level == 0 {
        body += r#"<path d="m10.8 7 4 4M14.8 7l-4 4"/>"#;
    } else {
        for (from, wave) in [(1, "M10.3 7.3a2.5 2.5 0 0 1 0 3.4"), (34, "M12.2 5.5a5 5 0 0 1 0 7"), (67, "M14.1 3.7a7.5 7.5 0 0 1 0 10.6")]
        {
            if level >= from {
                body += &format!(r#"<path d="{wave}"/>"#);
            }
        }
    }
    wrap(&body)
}

pub fn battery(percent: u32, charging: bool) -> String {
    let w = 8.8 * percent.min(100) as f32 / 100.0;
    let bolt =
        if charging { r#"<path d="M8.9 5.4 6.6 9.4h1.900l-.7 3.2 2.5-4.100H8.300Z" fill="currentColor" stroke="none"/>"# } else { "" };
    let level = if charging {
        String::new()
    } else {
        format!(r#"<rect x="3.6" y="6.9" width="{w:.1}" height="4.2" rx="1.1" fill="currentColor" stroke="none"/>"#)
    };
    wrap(&format!(
        r#"<rect x="1.6" y="4.9" width="12.8" height="8.2" rx="2.7"/><path d="M16.4 7.900v2.2" stroke-width="1.7"/>{level}{bolt}"#
    ))
}

pub fn arrow(up: bool) -> &'static str {
    if up {
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 8 8" fill="none" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round"><path d="M4 7V1.2M1.5 3.7 4 1.2l2.5 2.5"/></svg>"#
    } else {
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 8 8" fill="none" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round"><path d="M4 1v5.800M1.5 4.3 4 6.800l2.5-2.5"/></svg>"#
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_program_has_a_glyph() {
        for (program, glyph) in PROGRAMS {
            assert!(find(APPS, glyph).is_some(), "{program} points at a missing glyph, {glyph}");
        }
        for (name, svg) in APPS.iter().chain(UI) {
            assert!(svg.contains(r#"viewBox="0 0 18 18""#) && svg.contains("currentColor"), "{name} is off the grid");
        }
    }

    #[test]
    fn chooses_a_glyph() {
        let entry = |exe: &str, icon: &str| AppEntry { exe: exe.into(), icon: icon.into(), ..Default::default() };
        assert_eq!(app(&entry("msedge.exe", "")), find(APPS, "edge").map(Cow::from));
        assert_eq!(app(&entry("msedge.exe", "claude")), find(APPS, "claude").map(Cow::from));
        assert_eq!(app(&entry("unheard-of.exe", "")), None);
        assert_eq!(app(&entry("unheard-of.exe", "missing.svg")), None);
    }
}
