//! What the bar knows about the machine. Worker threads write it, the window thread reads it.
use std::collections::VecDeque;
use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering::SeqCst};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

/// Posted to the main window when a worker changed something; `take_changes` says what.
pub const WM_CHANGED: u32 = WM_APP + 1;
/// How many one-second readings the graphs keep.
pub const HISTORY: usize = 60;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u32)]
pub enum Topic {
    App = 1,
    Agents = 2,
    Media = 4,
    Docker = 8,
    Remote = 16,
    Services = 32,
    System = 64,
    Network = 128,
    Sound = 256,
    Battery = 512,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Agent {
    pub title: String,
    pub working: bool,
    /// Minutes since the session last wrote something.
    pub age: u64,
}

/// A small square picture, premultiplied BGRA.
#[derive(Debug)]
pub struct Picture {
    pub side: u32,
    pub pixels: Vec<u8>,
}

#[derive(Clone, Debug, Default)]
pub struct Media {
    pub title: String,
    pub artist: String,
    pub playing: bool,
    pub art: Option<Arc<Picture>>,
    pub position: f64,
    pub duration: f64,
    /// Milliseconds since 1970 at which `position` was true.
    pub at: i64,
}

impl PartialEq for Media {
    fn eq(&self, o: &Self) -> bool {
        let art = |m: &Self| m.art.as_ref().map(Arc::as_ptr);
        (&self.title, &self.artist, self.playing, self.position, self.duration, self.at)
            == (&o.title, &o.artist, o.playing, o.position, o.duration, o.at)
            && art(self) == art(o)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, PartialOrd, Ord)]
pub enum Health {
    Bad,
    Starting,
    Ok,
    Off,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Container {
    pub id: String,
    pub name: String,
    pub health: Health,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Docker {
    pub installed: bool,
    pub on: bool,
    pub containers: Vec<Container>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Server {
    pub name: String,
    pub url: String,
    pub ms: Option<u64>,
    /// `None` until it is known. One missed answer is not yet an outage.
    pub up: Option<bool>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Peer {
    pub name: String,
    pub online: bool,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Tailnet {
    pub installed: bool,
    pub on: bool,
    pub ip: String,
    pub peers: Vec<Peer>,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Gpu {
    pub name: String,
    pub load: u32,
    pub temperature: u32,
    pub used: u64,
    pub total: u64,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct System {
    pub cpu: u32,
    pub ram: u64,
    pub ram_total: u64,
    pub gpu: Option<Gpu>,
    /// Minutes since Windows started.
    pub uptime: u64,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Network {
    pub on: bool,
    pub name: String,
    pub mbps: u64,
    pub ip: String,
    pub down: f64,
    pub up: f64,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Sound {
    pub level: u32,
    pub muted: bool,
    pub device: String,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Battery {
    pub percent: u32,
    pub charging: bool,
    pub minutes_left: Option<u32>,
}

#[derive(Default)]
pub struct State {
    /// Executable name and display name of the app in front.
    pub app: (String, String),
    pub agents: Vec<Agent>,
    pub media: Option<Media>,
    pub docker: Docker,
    pub servers: Vec<Server>,
    pub tailnet: Tailnet,
    /// One entry per service in the settings.
    pub services: Vec<bool>,
    pub system: System,
    pub network: Network,
    pub sound: Sound,
    pub battery: Option<Battery>,
    pub past: Past,
}

#[derive(Default)]
pub struct Past {
    pub cpu: VecDeque<f32>,
    pub gpu: VecDeque<f32>,
    pub down: VecDeque<f32>,
    pub up: VecDeque<f32>,
}

pub fn remember(list: &mut VecDeque<f32>, value: f32) {
    if list.len() == HISTORY {
        list.pop_front();
    }
    list.push_back(value);
}

impl State {
    pub fn working(&self) -> usize {
        self.agents.iter().filter(|a| a.working).count()
    }

    /// What needs attention: only things that were up and are now down.
    pub fn trouble(&self) -> Vec<String> {
        let down = self.servers.iter().filter(|s| s.up == Some(false)).map(|s| format!("{} is not answering", s.name));
        let sick = self.docker.containers.iter().filter(|c| c.health == Health::Bad).map(|c| format!("{} is unhealthy", c.name));
        down.chain(sick).collect()
    }
}

static MAIN: AtomicIsize = AtomicIsize::new(0);
static CHANGED: AtomicU32 = AtomicU32::new(0);

pub fn set_main_window(hwnd: HWND) {
    MAIN.store(hwnd.0 as isize, SeqCst);
}

pub fn read() -> MutexGuard<'static, State> {
    static STATE: OnceLock<Mutex<State>> = OnceLock::new();
    // A worker that panicked cannot leave the state half-written in a way that matters here.
    STATE.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner())
}

/// Tells the window thread that `topic` changed. Several changes before it looks count as one.
pub fn announce(topic: Topic) {
    if CHANGED.fetch_or(topic as u32, SeqCst) == 0 {
        let main = HWND(MAIN.load(SeqCst) as *mut _);
        if !main.is_invalid() {
            unsafe {
                let _ = PostMessageW(Some(main), WM_CHANGED, WPARAM(0), LPARAM(0));
            }
        }
    }
}

/// Replaces one part of the state, and announces it only if it is different.
pub fn put<T: PartialEq>(topic: Topic, value: T, part: impl FnOnce(&mut State) -> &mut T) {
    let mut state = read();
    let slot = part(&mut state);
    if *slot != value {
        *slot = value;
        drop(state);
        announce(topic);
    }
}

pub fn take_changes() -> u32 {
    CHANGED.swap(0, SeqCst)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_known_outages_are_trouble() {
        let server = |name: &str, up| Server { name: name.into(), url: String::new(), ms: None, up };
        let state = State {
            servers: vec![server("a", None), server("b", Some(true)), server("c", Some(false))],
            docker: Docker {
                installed: true,
                on: true,
                containers: vec![
                    Container { id: "1".into(), name: "db".into(), health: Health::Bad },
                    Container { id: "2".into(), name: "old".into(), health: Health::Off },
                ],
            },
            ..Default::default()
        };
        assert_eq!(state.trouble(), ["c is not answering", "db is unhealthy"]);
    }

    #[test]
    fn history_is_bounded() {
        let mut list = VecDeque::new();
        for i in 0..200 {
            remember(&mut list, i as f32);
        }
        assert_eq!((list.len(), list[0]), (HISTORY, 140.0));
    }
}
