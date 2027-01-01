//! Everything a click can do.
use crate::config::{Light, Material};
use crate::sources::media;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Power {
    Lock,
    Sleep,
    Restart,
    ShutDown,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WindowAct {
    Minimise,
    Zoom,
    Close,
    Quit,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Act {
    /// A web page, or a page of the system's settings.
    Open(String),
    TaskManager,
    DockerDesktop,
    EditSettings,
    /// Press a shortcut in the app that was in front.
    Keys(String),
    Window(WindowAct),
    /// Ask once more before doing it.
    Confirm(Power),
    Power(Power),
    Media(media::Command),
    /// Go to an app, by its executable name.
    GoTo(String),
    /// Start or stop one of the services in the settings.
    Service(usize, bool),
    RestartContainer(String),
    ShowStopped,
    /// Move the calendar by some months; 0 goes back to today.
    Month(i32),
    Material(Material),
    Light(Light),
    Awake,
    OpenAtLogin,
    AllDisplays,
    Mute,
    /// The volume slider; where on it was pressed says how loud.
    Volume,
    Quit,
    /// Choose from the front app's own menus: a menu, an entry, and so on into submenus.
    #[cfg(target_os = "macos")]
    Pick(Vec<usize>),
    /// Show a submenu in the open panel.
    #[cfg(target_os = "macos")]
    Into(Vec<usize>),
    /// Ask for the permission that the front app's menus need.
    #[cfg(target_os = "macos")]
    AllowMenus,
    /// Slide away for a moment, so the Mac's own menu bar can be reached.
    #[cfg(target_os = "macos")]
    Peek,
}

impl Act {
    /// Whether the panel stays open to show the result.
    pub fn stays(&self) -> bool {
        use Act::*;
        #[cfg(target_os = "macos")]
        if matches!(self, Into(_)) {
            return true;
        }
        matches!(
            self,
            Confirm(_)
                | Media(_)
                | RestartContainer(_)
                | ShowStopped
                | Month(_)
                | Material(_)
                | Light(_)
                | Awake
                | OpenAtLogin
                | Mute
                | Volume
        )
    }
}
