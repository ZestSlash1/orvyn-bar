//! What the two systems call the same things.

#[cfg(windows)]
mod here {
    pub const SETTINGS: &str = "ms-settings:";
    pub const ABOUT: &str = "About This PC";
    pub const TASKS: &str = "Task Manager";
    pub const THIS: &str = "This PC";
    pub const LOCK_KEYS: &str = "⊞ L";
    pub const HIDE_KEYS: &str = "";
    pub const QUIT_KEYS: &str = "";
    /// Selects a part of the screen to copy.
    pub const SHOT: &str = "win+shift+s";
    pub const DISPLAYS: &str = "Mirror, extend";
}

#[cfg(target_os = "macos")]
mod here {
    pub const SETTINGS: &str = "settings:";
    pub const ABOUT: &str = "About This Mac";
    pub const TASKS: &str = "Activity Monitor";
    pub const THIS: &str = "This Mac";
    pub const LOCK_KEYS: &str = "⌃⌘Q";
    pub const HIDE_KEYS: &str = "⌘H";
    pub const QUIT_KEYS: &str = "⌘Q";
    pub const SHOT: &str = "screenshot";
    pub const DISPLAYS: &str = "Arrange, mirror";
}

pub use here::*;

/// Where the displays are arranged.
pub fn displays() -> crate::act::Act {
    if cfg!(windows) {
        crate::act::Act::Keys("win+p".into())
    } else {
        crate::act::Act::Open(format!("{SETTINGS}display"))
    }
}
