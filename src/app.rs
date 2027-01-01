//! The loop, and everything between what a person does and what the bar shows.
use crate::act::{Act, Power, WindowAct};
use crate::bar::{Bar, Desk, Id, Panel, Strip, HEIGHT, SPILL};
use crate::config::{self, Config, Light, Material};
use crate::draw::Gfx;
use crate::field::Step;
use crate::panels::{self, Local};
use crate::settings::{self, Do, Then};
use crate::sheet::{Open, Sheet};
use crate::sources::{self, homelab, sound, Controls};
use crate::state::{self, Topic};
use crate::theme::Theme;
use crate::window::{self, Display, Held, Kind, Message, Waiter, WM_BEHIND, WM_CHANGED, WM_DEMO, WM_FRONT};
use crate::{appbar, apps, clipboard, format, forms, image, setup};
use serde_json::json;
use std::time::{Duration, Instant, SystemTime};
use windows::core::{w, Result, BOOL, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Globalization::*;
use windows::Win32::Graphics::Gdi::{MonitorFromWindow, MONITOR_DEFAULTTONEAREST};
use windows::Win32::System::Power::*;
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows::Win32::System::Shutdown::LockWorkStation;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::SystemServices::GUID_CONSOLE_DISPLAY_STATE;
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

// Timers on the main window.
const POLL: usize = 1;
const SECOND: usize = 2;
const CLOSED: usize = 3;
const REARRANGE: usize = 4;
const QUIET: usize = 5;
const CARET: usize = 6;

/// Milliseconds between steps of the light. 30 a second looks continuous at the speed it turns.
const BEAT: u32 = 33;

/// How to run: normally, or as a demo with made-up data that touches nothing outside its own windows.
#[derive(Default)]
pub struct Start {
    pub demo: Option<Display>,
}

/// What the bars and panels need to know besides the machine's state.
struct Facts {
    config: Config,
    glass: bool,
    behind: Vec<Option<f32>>,
    running: Vec<bool>,
    front_display: usize,
    day: String,
    time: String,
    loud_until: Option<Instant>,
}

impl Facts {
    fn theme(&self, display: usize) -> Theme {
        Theme::new(&self.config, self.glass, self.behind.get(display).copied().flatten())
    }

    fn desk(&self, display: usize, open: Option<(Panel, usize)>) -> Desk<'_> {
        Desk {
            config: &self.config,
            theme: self.theme(display),
            front_display: self.front_display,
            open,
            running: &self.running,
            day: &self.day,
            time: &self.time,
            volume_changed: self.loud_until.is_some(),
        }
    }
}

pub struct App {
    g: Gfx,
    main: HWND,
    demo: Option<Display>,
    displays: Vec<Display>,
    bars: Vec<Bar>,
    sheet: Sheet,
    facts: Facts,
    local: Local,
    controls: Option<Controls>,
    /// The window the person was last working in. Menus act on this one.
    target: isize,
    /// Which bar the pointer is on.
    over: Option<usize>,
    /// Last place of the pointer in the sheet, because Windows also reports moves that did not happen.
    at: (i32, i32),
    dragging: bool,
    /// A press in a field is still down, so moving marks letters.
    marking: bool,
    /// The last press in a field: when, and between which letters. Two close together mark a word.
    pressed: Option<(Instant, usize)>,
    /// The selection came from the keys, so Enter is meant for it and not for the field.
    by_keys: bool,
    caret_on: bool,
    /// The first half of a letter that Windows sends in two.
    half: Option<u16>,
    waiter: Waiter,
    beat: Instant,
    t: f32,
    display_off: bool,
    polls: u32,
    settings_written: Option<SystemTime>,
    done: bool,
}

fn setting_on(key: PCWSTR, name: PCWSTR) -> bool {
    let (mut v, mut n) = (1u32, 4u32);
    unsafe {
        let _ = RegGetValueW(HKEY_CURRENT_USER, key, name, RRF_RT_REG_DWORD, None, Some(&mut v as *mut _ as *mut _), Some(&mut n));
    }
    v != 0
}

/// Whether Windows blurs what is behind windows, and whether it should move things.
pub fn look_at_effects() -> (bool, bool) {
    let glass = setting_on(w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"), w!("EnableTransparency"));
    let mut moves = BOOL::from(true);
    unsafe {
        let _ = SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some(&mut moves as *mut _ as *mut _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
    }
    (glass, moves.as_bool())
}

fn date(t: &SYSTEMTIME, flags: ENUM_DATE_FORMATS_FLAGS, pattern: PCWSTR) -> String {
    let mut buf = [0u16; 96];
    unsafe { GetDateFormatEx(PCWSTR::null(), flags, Some(t), pattern, Some(&mut buf), PCWSTR::null()) };
    apps::wide(&buf)
}

fn clock(t: &SYSTEMTIME) -> String {
    let mut buf = [0u16; 48];
    unsafe { GetTimeFormatEx(PCWSTR::null(), TIME_NOSECONDS, Some(t), PCWSTR::null(), Some(&mut buf)) };
    apps::wide(&buf).replace(['\u{202f}', '\u{a0}'], " ")
}

fn written() -> Option<SystemTime> {
    std::fs::metadata(config::file()).ok()?.modified().ok()
}

impl App {
    pub fn new(start: Start) -> Result<App> {
        let g = Gfx::new()?;
        let main = window::create(Kind::Main, if start.demo.is_some() { "Orvyn Bar demo" } else { "Orvyn Bar" }, RECT::default())?;
        window::set_main(main);
        let sheet = Sheet::new(&g, window::create(Kind::Sheet, "Orvyn Bar panel", RECT::default())?)?;
        let (glass, moves) = look_at_effects();
        g.still.set(!moves);
        let config = config::get();
        let facts = Facts {
            config,
            glass,
            behind: vec![],
            running: vec![],
            front_display: 0,
            day: String::new(),
            time: String::new(),
            loud_until: None,
        };
        let mut app = App {
            g,
            main,
            demo: start.demo,
            displays: vec![],
            bars: vec![],
            sheet,
            facts,
            local: Local::default(),
            controls: None,
            target: 0,
            over: None,
            at: (-1, -1),
            dragging: false,
            marking: false,
            pressed: None,
            by_keys: false,
            caret_on: false,
            half: None,
            waiter: Waiter::new()?,
            beat: Instant::now(),
            t: 0.0,
            display_off: false,
            polls: 0,
            settings_written: written(),
            done: false,
        };
        app.look_at_time();
        if app.demo.is_none() {
            app.look_at_front(unsafe { GetForegroundWindow() });
            app.controls = Some(sources::start());
            window::watch_front();
            unsafe {
                let _ = RegisterPowerSettingNotification(HANDLE(main.0), &GUID_CONSOLE_DISPLAY_STATE, DEVICE_NOTIFY_WINDOW_HANDLE);
                SetTimer(Some(main), POLL, 400, None);
            }
        }
        app.arrange()?;
        app.next_second();
        Ok(app)
    }

    pub fn run(&mut self) {
        loop {
            Waiter::dispatch();
            for m in window::take_messages() {
                if let Err(e) = self.handle(m) {
                    // Nothing here is worth stopping for; the next refresh paints it again.
                    debug_assert!(false, "{e:?} at {m:?}");
                }
            }
            if self.done {
                break;
            }
            let leaving = self.g.tidy();
            let lit = !self.display_off && (self.sheet.is_lit() || self.bars.iter().any(Bar::needs_clock)) && !self.g.still.get();
            if self.waiter.wait(lit.then_some(BEAT), if leaving { 60 } else { u32::MAX }) {
                // After a pause the light goes on from where it stopped.
                self.t += self.beat.elapsed().as_secs_f32().min(0.1);
                self.beat = Instant::now();
                let _ = self.g.clock.InsertScalar(windows::core::h!("t"), self.t);
            }
        }
        self.take_down();
    }

    fn take_down(&mut self) {
        for b in self.bars.drain(..) {
            if self.demo.is_none() {
                appbar::release(b.input);
            }
            unsafe {
                let _ = DestroyWindow(b.view);
                let _ = DestroyWindow(b.input);
            }
        }
    }

    // ---------- Displays ----------
    /// Builds the bars again if the displays are not what they were.
    fn arrange(&mut self) -> Result<()> {
        let mut now = self.demo.map_or_else(window::displays, |d| vec![d]);
        if !self.facts.config.all_displays {
            now.truncate(1);
        }
        if now == self.displays && !self.bars.is_empty() {
            return Ok(());
        }
        // A panel stays open while its own display does.
        let under = self.sheet.open.as_ref().map(|o| o.display);
        if under.is_some_and(|i| now.get(i) != self.displays.get(i)) {
            self.close_now()?;
        }
        self.take_down();
        for (i, d) in now.iter().enumerate() {
            let s = d.screen;
            let strip = RECT { bottom: s.top + (HEIGHT * d.k).round() as i32, ..s };
            let view = RECT { bottom: strip.bottom + (SPILL * d.k).round() as i32, ..s };
            let (input, shown) =
                (window::create(Kind::Strip, "Orvyn Bar strip", strip)?, window::create(Kind::View, "Orvyn Bar light", view)?);
            self.bars.push(Bar::new(&self.g, input, shown, s, Strip { tall: HEIGHT, notch: None }, d.k, i)?);
            if self.demo.is_none() {
                appbar::reserve(input, s, strip.bottom - s.top);
            }
        }
        self.displays = now;
        self.over = None;
        self.facts.behind = vec![None; self.bars.len()];
        self.measure_wallpaper();
        self.refresh()?;
        for b in &self.bars {
            unsafe {
                let _ = ShowWindow(b.input, SW_SHOWNOACTIVATE);
                let _ = ShowWindow(b.view, SW_SHOWNOACTIVATE);
            }
        }
        // The new bars lie on top of it otherwise.
        if let Some(o) = &self.sheet.open {
            self.put_sheet(o.display);
        }
        Ok(())
    }

    fn put_sheet(&self, display: usize) {
        let b = &self.bars[display];
        window::place(self.sheet.hwnd, RECT { top: b.screen.top + (HEIGHT * b.k).round() as i32, ..b.screen });
    }

    /// Clear has no surface of its own, so its text colour depends on the wallpaper. Reading that takes a moment,
    /// so it happens on another thread.
    fn measure_wallpaper(&self) {
        if self.facts.config.material != Material::Clear || self.demo.is_some() {
            return;
        }
        let (main, all) = (self.main.0 as isize, self.displays.clone());
        std::thread::spawn(move || {
            for (i, d) in all.into_iter().enumerate() {
                if let Some(v) = image::wallpaper_brightness(d.screen, (HEIGHT * d.k) as i32) {
                    unsafe {
                        let _ = PostMessageW(Some(apps::h(main)), WM_BEHIND, WPARAM(i), LPARAM(v.to_bits() as isize));
                    }
                }
            }
        });
    }

    // ---------- Looking around ----------
    fn look_at_time(&mut self) {
        let t = unsafe { GetLocalTime() };
        let l = &mut self.local;
        l.now = t;
        l.millis = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
        #[cfg(feature = "demo")]
        crate::demo::set_clock(&mut l.now);
        let t = l.now;
        self.facts.day = date(&t, ENUM_DATE_FORMATS_FLAGS(0), w!("ddd d MMM"));
        self.facts.time = clock(&t);
        l.time = self.facts.time.clone();
    }

    /// The parts only an open panel needs.
    fn look_closer(&mut self) {
        self.look_at_time();
        let l = &mut self.local;
        l.at_login = if self.demo.is_some() { true } else { setup::opens_at_login() };
        l.long_date = date(&l.now, DATE_LONGDATE, PCWSTR::null());
        // Some regions leave the weekday out of their long date.
        let weekday = date(&l.now, ENUM_DATE_FORMATS_FLAGS(0), w!("dddd"));
        if !l.long_date.contains(&weekday) {
            l.long_date = format!("{weekday}, {}", l.long_date);
        }
        let (y, m) = format::shift_month(l.now.wYear as i32, l.now.wMonth as i32, l.month);
        let first = SYSTEMTIME { wYear: y as u16, wMonth: m as u16, wDay: 1, ..Default::default() };
        l.month_name = date(&first, ENUM_DATE_FORMATS_FLAGS(0), w!("MMMM yyyy"));
        if l.weekdays.is_empty() {
            // 4 January 2027 is a Monday.
            l.weekdays = (4..11)
                .map(|d| date(&SYSTEMTIME { wYear: 2027, wMonth: 1, wDay: d, ..Default::default() }, ENUM_DATE_FORMATS_FLAGS(0), w!("ddd")))
                .collect();
        }
    }

    fn look_at_front(&mut self, mut hwnd: HWND) {
        let passing = |hwnd: HWND| hwnd.is_invalid() || apps::pid_of(hwnd) == unsafe { GetCurrentProcessId() } || apps::is_transient(hwnd);
        if passing(hwnd) {
            // The taskbar, a menu or the bar itself: the app from before still counts, if it is still there. At login
            // there is none yet, so the frontmost window stands in, or else the desktop.
            let before = HWND(self.target as *mut _);
            let still_there = |h: &HWND| unsafe { IsWindow(Some(*h)) }.as_bool();
            let frontmost = || {
                let shown = |h: &HWND| !passing(*h) && !unsafe { IsIconic(*h) }.as_bool();
                apps::windows().into_iter().map(|h| HWND(h as *mut _)).find(shown)
            };
            let Some(next) = Some(before).filter(still_there).or_else(frontmost) else {
                self.target = 0;
                state::put(Topic::App, ("explorer.exe".into(), "Desktop".into()), |s| &mut s.app);
                return;
            };
            hwnd = next;
        }
        self.target = hwnd.0 as isize;
        let (exe, path) = apps::exe_of(hwnd);
        let name = apps::name_of(hwnd, &exe, &path);
        // Programs that share an executable name are told apart by where they live, as the settings do.
        let exe = self.facts.config.apps.iter().find(|a| apps::is_app(&a.exe, &exe, &path)).map_or(exe.clone(), |a| {
            if a.exe.ends_with('_') {
                exe.clone()
            } else {
                a.exe.clone()
            }
        });
        state::put(Topic::App, (exe, name), |s| &mut s.app);
        let at = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST).0 as isize };
        let display = self.displays.iter().position(|d| d.monitor == at).unwrap_or(self.facts.front_display);
        if std::mem::replace(&mut self.facts.front_display, display) != display {
            state::announce(Topic::App);
        }
    }

    fn poll(&mut self) -> Result<()> {
        self.polls += 1;
        self.look_at_front(unsafe { GetForegroundWindow() });
        let all = apps::windows();
        for (b, d) in self.bars.iter_mut().zip(&self.displays) {
            let full = apps::cover(&all, d.screen, d.monitor).full;
            if full != b.hidden {
                b.hidden = full;
                unsafe {
                    for hwnd in [b.input, b.view] {
                        let _ = ShowWindow(hwnd, if full { SW_HIDE } else { SW_SHOWNOACTIVATE });
                    }
                }
            }
        }
        if self.polls % 4 == 1 {
            if self.look_at_running(&all) {
                self.refresh()?;
            }
            if written() != self.settings_written {
                config::reload();
                self.new_settings()?;
            }
        }
        if self.polls % 10 == 0 {
            for b in &self.bars {
                let height = (HEIGHT * b.k).round() as i32;
                if !b.hidden && !appbar::is_reserved(b.input, height) {
                    appbar::release(b.input);
                    appbar::reserve(b.input, b.screen, height);
                }
            }
        }
        Ok(())
    }

    /// Which of the apps on the bar have a window. Returns whether that is news.
    fn look_at_running(&mut self, all: &[isize]) -> bool {
        let open: Vec<(String, String)> = all.iter().map(|w| apps::exe_of(apps::h(*w))).collect();
        let on: Vec<bool> = self.facts.config.apps.iter().map(|a| open.iter().any(|(exe, path)| apps::is_app(&a.exe, exe, path))).collect();
        let news = on != self.facts.running;
        self.facts.running = on;
        news
    }

    fn next_second(&self) {
        let rest = 1000 - unsafe { GetLocalTime() }.wMilliseconds as u32;
        unsafe { SetTimer(Some(self.main), SECOND, rest + 8, None) };
    }

    fn second(&mut self) -> Result<()> {
        let before = self.facts.time.clone();
        self.look_at_time();
        if self.facts.time != before {
            self.refresh()?;
        }
        if self.showing().is_some_and(|p| matches!(p, Panel::Calendar | Panel::Media | Panel::Sound)) {
            self.update_panel()?;
        }
        // A blink every few seconds, never on a fixed beat.
        let s = self.local.now.wSecond;
        if !self.display_off && [3, 9, 14, 22, 27, 35, 38, 46, 53, 58].contains(&s) {
            for b in &self.bars {
                b.blink(&self.g)?;
            }
        }
        if s % 10 == 5 && self.sheet.open.is_none() {
            self.g.rest();
        }
        self.next_second();
        Ok(())
    }

    /// Someone else changed the settings file.
    fn new_settings(&mut self) -> Result<()> {
        config::look(|v| self.local.editor.start_over(v));
        self.apply_settings()?;
        self.update_panel()
    }

    fn apply_settings(&mut self) -> Result<()> {
        self.facts.config = config::get();
        self.settings_written = written();
        if self.demo.is_none() {
            self.look_at_running(&apps::windows());
            homelab::look_again();
        }
        self.facts.running.resize(self.facts.config.apps.len(), false);
        self.measure_wallpaper();
        self.arrange()?;
        self.refresh()
    }

    // ---------- Showing ----------
    fn showing(&self) -> Option<Panel> {
        self.sheet.open.as_ref().filter(|_| !self.sheet.closing).map(|o| o.panel)
    }

    fn open_at(&self) -> Option<(Panel, usize)> {
        self.sheet.open.as_ref().filter(|_| !self.sheet.closing).map(|o| (o.panel, o.display))
    }

    fn refresh(&mut self) -> Result<()> {
        let (s, open) = (state::read(), self.open_at());
        for (i, b) in self.bars.iter_mut().enumerate() {
            b.refresh(&self.g, &s, &self.facts.desk(i, open))?;
        }
        Ok(())
    }

    fn update_panel(&mut self) -> Result<()> {
        let Some((panel, display)) = self.open_at() else { return Ok(()) };
        self.look_closer();
        let theme = self.facts.theme(display);
        let page = panels::build(&self.g, theme, panel, &state::read(), &self.facts.config, &self.local);
        self.sheet.update(&self.g, theme, page)
    }

    fn open(&mut self, id: Id, display: usize) -> Result<()> {
        let Some(panel) = id.panel() else { return Ok(()) };
        if self.open_at() == Some((panel, display)) {
            return self.close();
        }
        if panel != Panel::Settings {
            self.leave_settings()?;
        }
        (self.local.month, self.local.confirming, self.local.show_stopped) = (0, None, false);
        self.local.restarting.clear();
        self.look_closer();
        let theme = self.facts.theme(display);
        let b = &self.bars[display];
        let (r, k) = (b.screen, b.k);
        let room = ((r.right - r.left) as f32 / k, (r.bottom - r.top) as f32 / k);
        self.local.tallest = room.1 - HEIGHT - 2.0 * crate::sheet::GAP;
        let page = panels::build(&self.g, theme, panel, &state::read(), &self.facts.config, &self.local);
        let fresh = self.sheet.open.as_ref().is_none_or(|o| o.display != display) || self.sheet.closing;
        self.sheet.show(&self.g, theme, k, Open { panel, from: id, display, anchor: b.anchor(id) }, page, room)?;
        if fresh {
            self.put_sheet(display);
            if self.demo.is_none() {
                apps::bring_forward(self.sheet.hwnd);
            }
        }
        self.at = (-1, -1);
        self.refresh()
    }

    fn close(&mut self) -> Result<()> {
        if self.showing().is_some() {
            self.leave_settings()?;
            self.sheet.close(&self.g)?;
            self.dragging = false;
            unsafe { SetTimer(Some(self.main), CLOSED, 150, None) };
            self.refresh()?;
        }
        Ok(())
    }

    /// Ends the closing: the window goes, and the keyboard returns to where it was.
    fn close_now(&mut self) -> Result<()> {
        if self.showing() == Some(Panel::Settings) {
            config::edit(|v| self.local.editor.leave(v));
            self.facts.config = config::get();
        }
        unsafe {
            let _ = KillTimer(Some(self.main), CLOSED);
            let had_keys = GetForegroundWindow() == self.sheet.hwnd;
            let _ = ShowWindow(self.sheet.hwnd, SW_HIDE);
            self.sheet.finish(&self.g)?;
            if had_keys && self.demo.is_none() {
                apps::bring_forward(apps::h(self.target));
            }
        }
        Ok(())
    }

    // ---------- What happened ----------
    fn handle(&mut self, m: Message) -> Result<()> {
        if m.hwnd == self.sheet.hwnd && m.what != WM_FRONT {
            return self.on_sheet(m);
        }
        if let Some(i) = self.bars.iter().position(|b| b.input == m.hwnd) {
            return self.on_strip(i, m);
        }
        match m.what {
            WM_CLOSE if m.hwnd == self.main => self.done = true,
            WM_CHANGED => return self.news(),
            WM_FRONT => self.look_at_front(m.hwnd),
            WM_TIMER => {
                let once = |id| unsafe {
                    let _ = KillTimer(Some(self.main), id);
                };
                match m.w.0 {
                    POLL => return self.poll(),
                    SECOND => return self.second(),
                    CLOSED if self.sheet.closing => return self.close_now(),
                    REARRANGE => {
                        once(REARRANGE);
                        return self.arrange();
                    }
                    QUIET => {
                        once(QUIET);
                        self.facts.loud_until = None;
                        return self.refresh();
                    }
                    CARET if self.local.editor.is_writing() && self.showing() == Some(Panel::Settings) => {
                        self.caret_on = !self.caret_on;
                        return self.sheet.show_caret(self.caret_on);
                    }
                    id => once(id),
                }
            }
            // Displays settle over a few messages.
            WM_DISPLAYCHANGE | WM_DPICHANGED if self.demo.is_none() => unsafe {
                SetTimer(Some(self.main), REARRANGE, 350, None);
            },
            WM_SETTINGCHANGE => {
                let (glass, moves) = look_at_effects();
                self.g.still.set(!moves);
                self.facts.glass = glass;
                self.measure_wallpaper();
                self.look_at_time();
                self.refresh()?;
                return self.update_panel();
            }
            WM_POWERBROADCAST => self.display_off = m.w.0 == 0,
            WM_BEHIND => {
                if let Some(b) = self.facts.behind.get_mut(m.w.0) {
                    *b = Some(f32::from_bits(m.l.0 as u32));
                    return self.refresh();
                }
            }
            WM_DEMO => {
                #[cfg(feature = "demo")]
                self.demo_step(m.w.0, m.l.0)?;
            }
            what if what == window::taskbar_created() && self.demo.is_none() => {
                for b in &self.bars {
                    appbar::reserve(b.input, b.screen, (HEIGHT * b.k).round() as i32);
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// A worker changed something.
    fn news(&mut self) -> Result<()> {
        let what = state::take_changes();
        let has = |t: Topic| what & t as u32 != 0;
        if has(Topic::Sound) && self.controls.is_some() {
            // The first reading is not a change.
            if self.t > 0.0 || self.polls > 4 {
                self.facts.loud_until = Some(Instant::now() + Duration::from_millis(1400));
                unsafe { SetTimer(Some(self.main), QUIET, 1400, None) };
            }
        }
        if has(Topic::Docker) {
            self.local.restarting.clear();
        }
        self.refresh()?;
        if has(Topic::Found) {
            self.local.editor.take_found();
        }
        let needs = match self.showing() {
            Some(Panel::Orvyn) => has(Topic::Agents) || has(Topic::Remote) || has(Topic::Docker),
            Some(Panel::Agents) => has(Topic::Agents),
            Some(Panel::Media) => has(Topic::Media),
            Some(Panel::Servers) => has(Topic::Docker) || has(Topic::Remote),
            Some(Panel::Compute) => has(Topic::System) || has(Topic::Services),
            Some(Panel::Network) => has(Topic::Network) || has(Topic::Remote),
            Some(Panel::Battery) => has(Topic::Battery),
            Some(Panel::Sound) => has(Topic::Sound) || has(Topic::Media),
            Some(Panel::Settings) => has(Topic::Remote) || has(Topic::Services) || has(Topic::Found),
            _ => false,
        };
        if needs {
            self.update_panel()?;
        }
        Ok(())
    }

    fn track(&self, hwnd: HWND) {
        // The demo's pointer is made of messages, and Windows would say at once that it left.
        if self.demo.is_none() {
            let mut t =
                TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
            unsafe {
                let _ = TrackMouseEvent(&mut t);
            }
        }
    }

    fn on_strip(&mut self, i: usize, m: Message) -> Result<()> {
        let open = self.open_at();
        let x = m.at().0 as f32 / self.bars[i].k;
        match m.what {
            WM_MOUSEMOVE => {
                if self.over != Some(i) {
                    self.over = Some(i);
                    self.track(m.hwnd);
                }
                let desk = self.facts.desk(i, open);
                self.bars[i].point(&self.g, x, &desk)?;
                // With a panel open, moving along the bar goes from panel to panel. The settings are there to stay.
                if let (Some((panel, at)), Some(id)) = (open, self.bars[i].hit(x)) {
                    if at == i && panel != Panel::Settings && id.panel().is_some_and(|p| p != panel) {
                        return self.open(id, i);
                    }
                }
            }
            WM_MOUSELEAVE => {
                self.over = None;
                let desk = self.facts.desk(i, open);
                self.bars[i].leave(&self.g, &desk)?;
            }
            WM_LBUTTONDOWN | WM_RBUTTONDOWN => match self.bars[i].hit(x) {
                Some(id) => {
                    self.bars[i].press(&self.g, id)?;
                    if id.panel().is_some() {
                        self.open(id, i)?;
                    }
                }
                None => self.close()?,
            },
            WM_LBUTTONUP => {
                self.bars[i].release(&self.g)?;
                if let Some(Id::App(n)) = self.bars[i].hit(x) {
                    self.close()?;
                    if let (Some(a), None) = (self.facts.config.apps.get(n), self.demo) {
                        apps::open_or_focus(&a.exe, &config::expand(&a.launch), &config::expand(&a.args));
                    }
                }
            }
            WM_MOUSEWHEEL => {
                let mut p = POINT { x: m.at().0, y: m.at().1 };
                unsafe {
                    let _ = windows::Win32::Graphics::Gdi::ScreenToClient(m.hwnd, &mut p);
                }
                if self.bars[i].hit(p.x as f32 / self.bars[i].k) == Some(Id::Panel(Panel::Sound)) {
                    self.sound(sound::Command::Step(m.wheel() * 0.02));
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn on_sheet(&mut self, m: Message) -> Result<()> {
        let Some((_, display)) = self.open_at() else { return Ok(()) };
        let k = self.bars[display].k;
        let (x, y) = (m.at().0 as f32 / k, m.at().1 as f32 / k);
        match m.what {
            WM_ACTIVATE if m.w.0 & 0xffff == WA_INACTIVE as usize => return self.close(),
            WM_MOUSEMOVE if self.dragging => return self.set_volume(x),
            WM_MOUSEMOVE => {
                if std::mem::replace(&mut self.at, m.at()) != m.at() {
                    self.track(m.hwnd);
                    if self.marking {
                        return self.mark_to(x);
                    }
                    let hit = self.sheet.hit(x, y);
                    window::point_at_text(self.sheet.is_on_text(hit));
                    self.by_keys = false;
                    if hit != self.sheet.selected() {
                        return self.sheet.select(&self.g, hit);
                    }
                }
            }
            WM_MOUSELEAVE => {
                window::point_at_text(false);
                return self.sheet.select(&self.g, None);
            }
            WM_LBUTTONDOWN if !self.sheet.covers(x, y) => return self.close(),
            WM_LBUTTONDOWN => {
                self.sheet.pressed(true)?;
                match self.sheet.hit(x, y).and_then(|i| self.sheet.act(i)) {
                    Some(Act::Volume) => {
                        self.dragging = true;
                        unsafe { SetCapture(m.hwnd) };
                        return self.set_volume(x);
                    }
                    Some(Act::Settings(Do::Field(i))) => return self.press_field(i, x, &m),
                    _ => {}
                }
            }
            WM_LBUTTONUP => {
                self.sheet.pressed(false)?;
                if std::mem::take(&mut self.dragging) || std::mem::take(&mut self.marking) {
                    unsafe {
                        let _ = ReleaseCapture();
                    }
                } else if let Some(act) = self.sheet.hit(x, y).and_then(|i| self.sheet.act(i)) {
                    return self.perform(act);
                }
            }
            WM_MOUSEWHEEL => {
                if self.showing() == Some(Panel::Sound) {
                    self.sound(sound::Command::Step(m.wheel() * 0.02));
                } else {
                    return self.sheet.wheel(&self.g, m.wheel());
                }
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => return self.key(VIRTUAL_KEY(m.w.0 as u16), m.held),
            WM_CHAR => return self.letter(m.w.0 as u16),
            _ => {}
        }
        Ok(())
    }

    // ---------- The settings window ----------
    fn in_settings(&mut self, d: Do) -> Result<()> {
        let display = self.open_at().map_or(self.facts.front_display, |o| o.1);
        let opening = self.showing() != Some(Panel::Settings);
        let (then, changed) = config::edit(|v| self.local.editor.act(d, v));
        if !opening {
            return self.settled(then, changed);
        }
        self.look_around();
        self.open(Id::Panel(Panel::Settings), display)?;
        self.show_caret()
    }

    /// Shows what a press, a letter or a key in the settings did.
    fn settled(&mut self, then: Then, changed: bool) -> Result<()> {
        if changed {
            self.apply_settings()?;
        }
        match then {
            Then::Nothing => {}
            Then::Changed => self.update_panel()?,
            Then::Close => return self.close(),
            Then::Turned => {
                self.look_around();
                self.by_keys = false;
                let Some((panel, display)) = self.open_at() else { return Ok(()) };
                self.look_closer();
                let theme = self.facts.theme(display);
                let page = panels::build(&self.g, theme, panel, &state::read(), &self.facts.config, &self.local);
                self.sheet.turn(&self.g, theme, page)?;
            }
        }
        self.show_caret()
    }

    /// What the page that opens needs to know about this PC.
    fn look_around(&mut self) {
        let e = &mut self.local.editor;
        #[cfg(feature = "demo")]
        if self.demo.is_some() {
            return crate::demo::look_around(e);
        }
        if e.is_looking() {
            settings::look_for_apps();
        }
        if e.tab == settings::Tab::Menus {
            e.programs = apps::programs();
        }
    }

    /// Keeps what was typed when the settings window goes away.
    fn leave_settings(&mut self) -> Result<()> {
        if self.showing() != Some(Panel::Settings) {
            return Ok(());
        }
        window::point_at_text(false);
        self.marking = false;
        if config::edit(|v| self.local.editor.leave(v)).1 {
            self.apply_settings()?;
        }
        Ok(())
    }

    /// The caret stands still while someone types, then blinks as the person has set it.
    fn show_caret(&mut self) -> Result<()> {
        self.caret_on = self.showing() == Some(Panel::Settings) && self.local.editor.is_writing();
        let rhythm = unsafe { GetCaretBlinkTime() };
        if self.caret_on && (1..5000).contains(&rhythm) {
            unsafe { SetTimer(Some(self.main), CARET, rhythm, None) };
        }
        if let (true, Some(r), Some((_, display))) = (self.caret_on, self.sheet.caret(), self.open_at()) {
            let k = self.bars[display].k;
            let at = |v: f32| (v * k).round() as i32;
            let r = RECT { left: at(r.x), top: at(r.y), right: at(r.x + r.w), bottom: at(r.y + r.h) };
            window::place_input_method(self.sheet.hwnd, r);
        }
        self.sheet.show_caret(self.caret_on)
    }

    /// After a field or its caret changed.
    fn wrote(&mut self) -> Result<()> {
        if std::mem::take(&mut self.by_keys) {
            self.sheet.select(&self.g, None)?;
        }
        self.update_panel()?;
        self.show_caret()
    }

    fn letter(&mut self, unit: u16) -> Result<()> {
        let pair = match (self.half.take(), unit) {
            (_, 0xD800..=0xDBFF) => {
                self.half = Some(unit);
                return Ok(());
            }
            (Some(first), _) => vec![first, unit],
            _ => vec![unit],
        };
        let text = String::from_utf16_lossy(&pair);
        let writes = self.showing() == Some(Panel::Settings) && !text.chars().all(char::is_control);
        if writes && self.local.editor.insert(&text) != Then::Nothing {
            return self.wrote();
        }
        Ok(())
    }

    /// Between which letters of a line a point is.
    fn letter_at(&self, line: usize, x: f32) -> Option<usize> {
        Some(forms::letter_at(&self.g, self.local.editor.lines.get(line)?, self.sheet.along(line, x)?))
    }

    /// A press in a field: one places the caret, two mark a word, and with Shift it marks up to there.
    fn press_field(&mut self, i: usize, x: f32, m: &Message) -> Result<()> {
        let at = self.letter_at(i, x);
        if self.local.editor.focus != Some(i) {
            self.in_settings(Do::Field(i))?;
        }
        let (Some(at), Some(l)) = (at, self.local.editor.line()) else { return Ok(()) };
        let quick = unsafe { GetDoubleClickTime() } as u128;
        if self.pressed.take().is_some_and(|(t, was)| was.abs_diff(at) < 3 && t.elapsed().as_millis() < quick) {
            l.field.select_word(at);
        } else {
            l.field.go(Step::To(at), m.held.shift);
            (self.pressed, self.marking) = (Some((Instant::now(), at)), true);
            unsafe { SetCapture(m.hwnd) };
        }
        self.wrote()
    }

    fn mark_to(&mut self, x: f32) -> Result<()> {
        let Some(at) = self.local.editor.focus.and_then(|i| self.letter_at(i, x)) else { return Ok(()) };
        match self.local.editor.line() {
            Some(l) if l.field.caret() != at => l.field.go(Step::To(at), true),
            _ => return Ok(()),
        }
        self.wrote()
    }

    /// Goes through the window with the keys. A field that is reached this way can be written in at once.
    fn walk(&mut self, by: isize) -> Result<()> {
        let e = &self.local.editor;
        let (focus, finding) = (e.focus, e.place == settings::Place::Find);
        if let (Some(i), false) = (focus, self.by_keys) {
            self.sheet.stand_on(&Act::Settings(Do::Field(i)));
        }
        self.sheet.step(&self.g, by)?;
        self.by_keys = true;
        if let Some(Act::Settings(Do::Field(i))) = self.sheet.selected().and_then(|i| self.sheet.act(i)) {
            self.by_keys = false;
            return self.in_settings(Do::Field(i));
        }
        // While an app is looked for, letters keep going into the search.
        if focus.is_some() && !finding {
            let (_, changed) = config::edit(|v| self.local.editor.blur(v));
            return self.settled(Then::Changed, changed);
        }
        Ok(())
    }

    /// The keys that mean something of their own in the settings. Returns false for one that does not.
    fn settings_key(&mut self, key: VIRTUAL_KEY, held: Held) -> Result<bool> {
        // Alt Gr arrives as Ctrl and Alt together, and types letters.
        let (command, plain) = (held.ctrl && !held.alt, !held.ctrl && !held.alt && !held.win);
        let is = |c: u8| command && key.0 == c as u16;
        let chosen = self.by_keys && self.sheet.selected().is_some();
        let e = &mut self.local.editor;
        match key {
            VK_ESCAPE if plain && e.is_listening() => {
                e.focus_on(None);
                self.update_panel()?;
                return Ok(true);
            }
            VK_ESCAPE if plain => {
                let (then, changed) = config::edit(|v| e.escape(v));
                self.settled(then, changed)?;
                return Ok(true);
            }
            VK_TAB if plain => {
                self.walk(if held.shift { -1 } else { 1 })?;
                return Ok(true);
            }
            VK_RETURN if plain && !chosen && e.focus.is_some() => {
                let (then, changed) = config::edit(|v| e.enter(v));
                self.settled(then, changed)?;
                return Ok(true);
            }
            _ if e.is_listening() => {
                if let Some(combo) = apps::combo(key, [held.ctrl, held.shift, held.alt, held.win]) {
                    let (then, changed) = config::edit(|v| e.hear(&combo, v));
                    self.settled(then, changed)?;
                }
                return Ok(true);
            }
            VK_UP | VK_DOWN => {
                self.walk(if key == VK_UP { -1 } else { 1 })?;
                return Ok(true);
            }
            _ => {}
        }
        let Some(l) = e.line() else { return Ok(matches!(key, VK_LEFT | VK_RIGHT)) };
        let f = &mut l.field;
        match key {
            VK_LEFT => f.go(if held.ctrl { Step::WordLeft } else { Step::Left }, held.shift),
            VK_RIGHT => f.go(if held.ctrl { Step::WordRight } else { Step::Right }, held.shift),
            VK_HOME => f.go(Step::Start, held.shift),
            VK_END => f.go(Step::End, held.shift),
            VK_BACK => {
                f.remove(if held.ctrl { Step::WordLeft } else { Step::Left });
            }
            VK_DELETE => {
                f.remove(if held.ctrl { Step::WordRight } else { Step::Right });
            }
            _ if is(b'A') => f.select_all(),
            _ if is(b'Z') => {
                f.undo(held.shift);
            }
            _ if is(b'Y') => {
                f.undo(true);
            }
            _ if is(b'V') => {
                let text = clipboard::paste(self.main).unwrap_or_default();
                e.insert(text.trim());
            }
            _ if is(b'C') || is(b'X') => {
                if f.selected().is_empty() {
                    return Ok(true);
                }
                clipboard::copy(self.main, f.selected());
                if is(b'X') {
                    f.remove(Step::Left);
                }
            }
            VK_RETURN => return Ok(false),
            // Everything else arrives once more, as a letter.
            _ => return Ok(true),
        }
        self.wrote()?;
        Ok(true)
    }

    fn key(&mut self, key: VIRTUAL_KEY, held: Held) -> Result<()> {
        if self.showing() == Some(Panel::Settings) && self.settings_key(key, held)? {
            return Ok(());
        }
        let chosen = self.sheet.selected().and_then(|i| self.sheet.act(i));
        let along = match key {
            VK_LEFT => -1,
            VK_RIGHT => 1,
            _ => 0,
        };
        match key {
            VK_ESCAPE => self.close(),
            VK_DOWN => self.sheet.step(&self.g, 1),
            VK_UP => self.sheet.step(&self.g, -1),
            VK_TAB => self.sheet.step(&self.g, if held.shift { -1 } else { 1 }),
            VK_RETURN | VK_SPACE => match chosen {
                Some(Act::Volume) => self.perform(Act::Mute),
                Some(act) => self.perform(act),
                None => Ok(()),
            },
            _ if along != 0 && chosen == Some(Act::Volume) => {
                self.sound(sound::Command::Step(along as f32 * 0.02));
                Ok(())
            }
            _ if along != 0 => {
                let Some(o) = &self.sheet.open else { return Ok(()) };
                let (from, display) = (o.from, o.display);
                let all = self.bars[display].panels();
                let at = all.iter().position(|id| *id == from).unwrap_or(0) as isize;
                match all.get((at + along).rem_euclid(all.len().max(1) as isize) as usize) {
                    Some(id) => self.open(*id, display),
                    None => Ok(()),
                }
            }
            _ => Ok(()),
        }
    }

    // ---------- Doing ----------
    fn sound(&self, c: sound::Command) {
        if let Some(to) = &self.controls {
            let _ = to.sound.send(c);
        }
    }

    fn set_volume(&mut self, x: f32) -> Result<()> {
        if let Some(v) = self.sheet.along_volume(x) {
            self.sound(sound::Command::Set(v));
        }
        Ok(())
    }

    /// Gives the keyboard back to the app the panel was opened over, then acts there.
    fn in_target(&mut self, act: impl FnOnce(isize) + Send + 'static) -> Result<()> {
        let target = self.target;
        self.close()?;
        self.close_now()?;
        apps::bring_forward(apps::h(target));
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(70));
            act(target);
        });
        Ok(())
    }

    fn perform(&mut self, act: Act) -> Result<()> {
        if !act.stays() && !matches!(act, Act::Keys(_) | Act::Window(_)) {
            self.close()?;
        }
        if self.demo.is_some()
            && !matches!(act, Act::Confirm(_) | Act::ShowStopped | Act::Month(_) | Act::Material(_) | Act::Light(_) | Act::Settings(_))
        {
            return Ok(());
        }
        match act {
            Act::Open(url) if url.starts_with("http") || url.starts_with("ms-settings:") => apps::shell_open(&url, "", ""),
            Act::Open(_) => {}
            Act::TaskManager => apps::shell_open("taskmgr.exe", "", ""),
            Act::DockerDesktop => {
                apps::open_or_focus("docker desktop.exe", &config::expand("%ProgramFiles%\\Docker\\Docker\\Docker Desktop.exe"), "")
            }
            Act::EditSettings => apps::shell_open("notepad.exe", &format!("\"{}\"", config::file().display()), ""),
            Act::Settings(d) => return self.in_settings(d),
            Act::Keys(combo) => return self.in_target(move |_| apps::press(&combo)),
            Act::Window(w) => {
                return self.in_target(move |target| match w {
                    WindowAct::Minimise => apps::minimise(target),
                    WindowAct::Zoom => apps::zoom(target),
                    WindowAct::Close => apps::close_window(target),
                    WindowAct::Quit => apps::quit_app(target),
                })
            }
            Act::Confirm(p) => {
                self.local.confirming = Some(p);
                return self.update_panel();
            }
            Act::Power(p) => match p {
                Power::Lock => unsafe {
                    let _ = LockWorkStation();
                },
                Power::Sleep => {
                    std::thread::spawn(|| unsafe {
                        std::thread::sleep(Duration::from_millis(400));
                        SetSuspendState(false, false, false);
                    });
                }
                Power::Restart => apps::shell_open("shutdown.exe", "/r /t 0", ""),
                Power::ShutDown => apps::shell_open("shutdown.exe", "/s /t 0", ""),
            },
            Act::Media(c) => {
                if let Some(to) = &self.controls {
                    let _ = to.media.send(c);
                }
            }
            Act::GoTo(name) => {
                let known = self.facts.config.apps.iter().find(|a| a.exe.trim_end_matches(".exe").trim_end_matches('_') == name).cloned();
                let a =
                    known.unwrap_or(config::AppEntry { exe: format!("{name}.exe"), launch: format!("{name}.exe"), ..Default::default() });
                apps::open_or_focus(&a.exe, &config::expand(&a.launch), &config::expand(&a.args));
            }
            Act::Service(i, on) => {
                if let Some(s) = self.facts.config.services.get(i) {
                    let command = config::expand(if on { &s.start } else { &s.stop });
                    let folder = std::path::Path::new(&command).parent().map(|p| p.display().to_string()).unwrap_or_default();
                    apps::run_aside(&command, &folder);
                }
            }
            Act::RestartContainer(id) => {
                self.local.restarting.insert(id.clone());
                homelab::restart(id);
                return self.update_panel();
            }
            Act::ShowStopped => {
                self.local.show_stopped = !self.local.show_stopped;
                return self.update_panel();
            }
            Act::Month(by) => {
                self.local.month = if by == 0 { 0 } else { self.local.month + by };
                return self.update_panel();
            }
            Act::Material(v) => return self.choose("material", name_in(&Material::ALL, v)),
            Act::Light(v) => return self.choose("light", name_in(&Light::ALL, v)),
            Act::AllDisplays => {
                config::set("all_displays", json!(!self.facts.config.all_displays));
                self.apply_settings()?;
                return self.update_panel();
            }
            Act::Awake => {
                self.local.awake = !self.local.awake;
                unsafe {
                    SetThreadExecutionState(if self.local.awake {
                        ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED
                    } else {
                        ES_CONTINUOUS
                    })
                };
                return self.update_panel();
            }
            Act::OpenAtLogin => {
                if let Ok(exe) = std::env::current_exe() {
                    setup::open_at_login(!setup::opens_at_login(), &exe);
                }
                return self.update_panel();
            }
            Act::Mute => self.sound(sound::Command::Mute),
            Act::Volume | Act::Setup(_) => {}
            Act::Quit => self.done = true,
        }
        Ok(())
    }

    fn choose(&mut self, key: &str, name: String) -> Result<()> {
        config::set(key, json!(name));
        self.facts.config = config::get();
        self.settings_written = written();
        self.measure_wallpaper();
        self.refresh()?;
        self.update_panel()
    }

    #[cfg(feature = "demo")]
    fn demo_step(&mut self, what: usize, detail: isize) -> Result<()> {
        match what {
            0 => {
                crate::demo::scene(detail);
                self.facts.running = crate::demo::RUNNING.to_vec();
            }
            1 => {
                let name = name_in(&Material::ALL, Material::ALL[detail as usize % 3].0);
                self.facts.behind = vec![Some(0.2); self.bars.len()];
                return self.choose("material", name);
            }
            2 => {
                let name = name_in(&Light::ALL, Light::ALL[detail as usize % 3].0);
                return self.choose("light", name);
            }
            3 => self.facts.behind = vec![Some(detail as f32 / 100.0); self.bars.len()],
            4 => return self.key(VIRTUAL_KEY(detail as u16), Held::default()),
            6 => return self.perform(Act::Settings(crate::demo::press(detail))),
            7 => return self.letter(detail as u16),
            // The pointer leaves.
            5 => {
                self.over = None;
                let desk = self.facts.desk(0, self.open_at());
                self.bars[0].leave(&self.g, &desk)?;
            }
            _ => {}
        }
        self.refresh()?;
        self.update_panel()
    }
}

fn name_in<T: Copy + PartialEq>(all: &[(T, &str)], v: T) -> String {
    all.iter().find(|(t, _)| *t == v).map_or(String::new(), |(_, name)| name.to_lowercase())
}
