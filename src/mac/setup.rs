//! Opening at login, for the current person: one small file that macOS reads, and nothing else outside the app.
use crate::config;
use std::path::{Path, PathBuf};

const NAME: &str = "com.orvyn.bar";

fn agent() -> PathBuf {
    config::home().join("Library/LaunchAgents").join(format!("{NAME}.plist"))
}

fn words(exe: &Path) -> String {
    let path = exe.display().to_string().replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>{NAME}</string>
    <key>ProgramArguments</key>
    <array>
        <string>{path}</string>
    </array>
    <key>AssociatedBundleIdentifiers</key>
    <string>{NAME}</string>
    <key>LimitLoadToSessionType</key>
    <string>Aqua</string>
    <key>ProcessType</key>
    <string>Interactive</string>
    <key>RunAtLoad</key>
    <true/>
</dict>
</plist>
"#
    )
}

pub fn opens_at_login() -> bool {
    agent().is_file()
}

pub fn open_at_login(on: bool, exe: &Path) {
    if on {
        let _ = std::fs::create_dir_all(config::home().join("Library/LaunchAgents"));
        let _ = std::fs::write(agent(), words(exe));
    } else {
        let _ = std::fs::remove_file(agent());
    }
}

/// Says that the bar was set to open at login once. From then on that is the person's choice.
fn mark() -> PathBuf {
    config::folder().join(".opens-at-login")
}

/// On its first start from the Applications folder the bar sets itself to open at login, even if it ran from somewhere
/// else before. Later it only follows the app if that was moved.
pub fn settle() {
    let Ok(exe) = std::env::current_exe() else { return };
    // macOS runs an app that was never moved from where it was downloaded out of a made-up, changing place.
    let lasting = !exe.to_string_lossy().contains("/AppTranslocation/");
    let installed = exe.to_string_lossy().contains("/Applications/") && lasting;
    let moved = || lasting && std::fs::read_to_string(agent()).is_ok_and(|now| now != words(&exe));
    if installed && !mark().exists() {
        open_at_login(true, &exe);
        let _ = std::fs::write(mark(), "");
    } else if moved() {
        open_at_login(true, &exe);
    }
}

/// Removes what opening at login added. The settings stay, in case the person comes back.
pub fn uninstall() {
    open_at_login(false, Path::new(""));
    let _ = std::fs::remove_file(mark());
}
