//! Everything between what a person does and what the bar shows. It runs only when something happened.
use crate::act::{Act, Power};
use crate::bar::{Bar, Desk, Id, Panel, Strip, SPILL};
use crate::config::{self, Config, Light, Material};
use crate::draw::api::{Result, SYSTEMTIME};
use crate::draw::{all_at_once, image_of, v3, Ease, Gfx};
use crate::field::Step;
use crate::image::{self, Source};
use crate::page::Part;
use crate::panels::{self, Local};
use crate::settings::{self, Do, Then};
use crate::sheet::{Open, Sheet, GAP};
use crate::sources::{self, homelab, media, sound, Controls};
use crate::state::{self, Topic};
use crate::theme::Theme;
use crate::window::{self, Display, Event, Kind, Stroke, Timer};
use crate::{apps, clipboard, format, forms, setup};
use objc2::rc::Retained;
use objc2::{sel, AnyThread, MainThreadMarker};
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy, NSEvent, NSEventModifierFlags, NSWorkspace};
use objc2_core_foundation::{CFString, CGPoint, CGRect, CGSize};
use objc2_foundation::*;
use serde_json::json;
use std::cell::RefCell;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant, SystemTime};

/// The seconds at which the Orb blinks: every few, never on a fixed beat.
const BLINKS: [u16; 10] = [3, 9, 14, 22, 27, 35, 38, 46, 53, 58];

// Keys by their number.
const RETURN: [u16; 2] = [36, 76];
const TAB: u16 = 48;
const SPACE: u16 = 49;
const ESCAPE: u16 = 53;
const LEFT: u16 = 123;
const RIGHT: u16 = 124;
const DOWN: u16 = 125;
const UP: u16 = 126;
const BACKSPACE: u16 = 51;
const DELETE: u16 = 117;
const HOME: u16 = 115;
const END: u16 = 119;

/// Milliseconds between the caret's blinks, as in other apps.
const BLINK: u32 = 530;

/// How to run: normally, or as a demo with made-up data that touches nothing outside its own windows.
#[derive(Default)]
pub struct Start {
    #[cfg(feature = "demo")]
    pub demo: Option<crate::demo::Tour>,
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
    loud: bool,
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
            volume_changed: self.loud,
        }
    }
}

/// The bar has slid away, so that the Mac's own menu bar can be used.
struct Peek {
    since: Instant,
    /// The pointer has been on the menu bar.
    been: bool,
}

/// Dates and times as this person writes them. Making one of these is slow, so they are kept.
struct Clock {
    day: Retained<NSDateFormatter>,
    time: Retained<NSDateFormatter>,
    long: Retained<NSDateFormatter>,
    month: Retained<NSDateFormatter>,
    calendar: Retained<NSCalendar>,
}

impl Clock {
    fn new() -> Clock {
        let calendar = NSCalendar::initWithCalendarIdentifier(NSCalendar::alloc(), unsafe { NSCalendarIdentifierGregorian });
        let calendar = calendar.unwrap_or_else(NSCalendar::currentCalendar);
        let made = |set: &dyn Fn(&NSDateFormatter)| {
            let f = NSDateFormatter::new();
            f.setCalendar(Some(&calendar));
            set(&f);
            f
        };
        Clock {
            day: made(&|f| f.setDateFormat(Some(ns_string!("EEE d MMM")))),
            time: made(&|f| f.setTimeStyle(NSDateFormatterStyle::ShortStyle)),
            long: made(&|f| f.setDateStyle(NSDateFormatterStyle::FullStyle)),
            month: made(&|f| f.setDateFormat(Some(ns_string!("LLLL yyyy")))),
            calendar: calendar.clone(),
        }
    }

    fn date(&self, t: &SYSTEMTIME) -> Retained<NSDate> {
        let c = NSDateComponents::new();
        c.setYear(t.wYear as isize);
        c.setMonth(t.wMonth as isize);
        c.setDay(t.wDay as isize);
        c.setHour(t.wHour as isize);
        c.setMinute(t.wMinute as isize);
        self.calendar.dateFromComponents(&c).unwrap_or_else(NSDate::now)
    }
}

fn say(f: &NSDateFormatter, date: &NSDate) -> String {
    f.stringFromDate(date).to_string().replace(['\u{202f}', '\u{a0}'], " ")
}

/// The time on the person's own clock.
fn now() -> SYSTEMTIME {
    unsafe {
        let (mut t, seconds) = (std::mem::zeroed::<libc::tm>(), libc::time(std::ptr::null_mut()));
        libc::localtime_r(&seconds, &mut t);
        SYSTEMTIME {
            wYear: (t.tm_year + 1900) as u16,
            wMonth: (t.tm_mon + 1) as u16,
            wDayOfWeek: t.tm_wday as u16,
            wDay: t.tm_mday as u16,
            wHour: t.tm_hour as u16,
            wMinute: t.tm_min as u16,
            wSecond: t.tm_sec.min(59) as u16,
        }
    }
}

fn written() -> Option<SystemTime> {
    std::fs::metadata(config::file()).ok()?.modified().ok()
}

fn is_dark() -> bool {
    let style = NSUserDefaults::standardUserDefaults().stringForKey(ns_string!("AppleInterfaceStyle"));
    style.is_some_and(|s| s.to_string() == "Dark")
}

pub struct App {
    mtm: MainThreadMarker,
    g: Gfx,
    #[cfg(feature = "demo")]
    demo: Option<crate::demo::Tour>,
    displays: Vec<Display>,
    bars: Vec<Bar>,
    sheet: Sheet,
    facts: Facts,
    local: Local,
    clock: Clock,
    controls: Option<Controls>,
    teller: Sender<apps::App>,
    /// The app the person is working in. Menus act on this one.
    target: i32,
    /// Where in that app's menus the open panel is.
    path: Vec<usize>,
    trusted: bool,
    dragging: bool,
    /// A press in a field is still down, so moving marks letters.
    marking: bool,
    /// The last press in a field: when, and between which letters. Two close together mark a word.
    pressed: Option<(Instant, usize)>,
    /// The selection came from the keys, so Enter is meant for it and not for the field.
    by_keys: bool,
    caret_on: bool,
    dark: bool,
    polls: u32,
    /// The first reading of the volume is not a change of it.
    heard: bool,
    /// What each bar's wallpaper was made from.
    walls: Vec<Option<(Source, Material)>>,
    settings_written: Option<SystemTime>,
    peek: Option<Peek>,
    awake: Option<u32>,
    done: bool,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// Acts on what happened. Called on the main queue, never from inside a handler.
pub fn act_on(events: Vec<Event>) {
    APP.with_borrow_mut(|app| {
        let Some(app) = app else { return };
        all_at_once(|| {
            for e in events {
                let Ok(()) = app.handle(e);
            }
        });
        if app.done {
            app.take_down();
            std::process::exit(0);
        }
        if let Some(ms) = app.g.tidy() {
            window::after(Timer::Tidy, ms);
        }
    });
}

pub fn run(start: Start) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let ns = NSApplication::sharedApplication(mtm);
    // No place in the Dock, and never the active app.
    ns.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    let Ok(app) = all_at_once(|| App::new(mtm, start));
    APP.set(Some(app));
    ns.run();
}

impl App {
    fn new(mtm: MainThreadMarker, start: Start) -> Result<App> {
        let g = Gfx::new();
        let sheet = Sheet::new(&g, window::create(mtm, Kind::Sheet))?;
        let facts = Facts {
            config: config::get(),
            glass: true,
            behind: vec![],
            running: vec![],
            front_display: 0,
            day: String::new(),
            time: String::new(),
            loud: false,
        };
        #[cfg(not(feature = "demo"))]
        let _ = start;
        let mut app = App {
            mtm,
            g,
            #[cfg(feature = "demo")]
            demo: start.demo,
            displays: vec![],
            bars: vec![],
            sheet,
            facts,
            local: Local::default(),
            clock: Clock::new(),
            controls: None,
            teller: apps::teller(),
            target: 0,
            path: vec![],
            trusted: apps::trusted(),
            dragging: false,
            marking: false,
            pressed: None,
            by_keys: false,
            caret_on: false,
            dark: false,
            polls: 0,
            heard: false,
            walls: vec![],
            settings_written: written(),
            peek: None,
            awake: None,
            done: false,
        };
        app.look_at_time();
        if app.is_demo() {
            #[cfg(feature = "demo")]
            {
                app.facts.running = crate::demo::RUNNING.to_vec();
                window::after(Timer::Demo, 800);
            }
        } else {
            app.look_at_effects();
            app.look_at_front();
            app.look_at_running();
            app.controls = Some(sources::start());
            window::watch();
            window::after(Timer::Poll, 2000);
        }
        app.arrange()?;
        app.next_second();
        Ok(app)
    }

    fn is_demo(&self) -> bool {
        #[cfg(feature = "demo")]
        return self.demo.is_some();
        #[cfg(not(feature = "demo"))]
        false
    }

    fn take_down(&mut self) {
        for b in self.bars.drain(..) {
            window::destroy(b.view);
            window::destroy(b.input);
        }
    }

    // ---------- Displays ----------
    /// Builds the bars again if the displays are not what they were.
    fn arrange(&mut self) -> Result<()> {
        let mut now = window::displays(self.mtm);
        if !self.facts.config.all_displays || self.is_demo() {
            now.truncate(1);
        }
        #[cfg(feature = "demo")]
        if let Some(tour) = &self.demo {
            now.iter_mut().for_each(|d| tour.change(d));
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
        self.displays = now;
        self.facts.behind = vec![None; self.displays.len()];
        self.walls = vec![None; self.displays.len()];
        for i in 0..self.displays.len() {
            let d = self.displays[i];
            self.g.set_wall(i, None);
            let (input, view) = (window::create(self.mtm, Kind::Strip), window::create(self.mtm, Kind::View));
            self.bars.push(Bar::new(&self.g, input, view, d.screen, Strip { tall: d.tall, notch: d.notch }, d.k, i)?);
            let top = |tall: f64| {
                let y = d.frame.origin.y + d.frame.size.height - tall;
                CGRect::new(CGPoint::new(d.frame.origin.x, y), CGSize::new(d.frame.size.width, tall))
            };
            window::place(input, top(d.tall as f64), d.k);
            window::place(view, top((d.tall + SPILL) as f64), d.k);
        }
        self.measure_wallpaper();
        self.look_at_display();
        self.refresh()?;
        if self.peek.is_none() {
            self.show_bars(true);
        }
        // The new bars lie on top of it otherwise.
        if self.sheet.open.is_some() {
            window::show(self.sheet.hwnd, true);
        }
        Ok(())
    }

    fn show_bars(&self, on: bool) {
        for b in &self.bars {
            window::show(b.input, on);
            window::show(b.view, on);
        }
    }

    fn wallpaper_of(&self, d: &Display) -> Option<Source> {
        #[cfg(feature = "demo")]
        if let Some(tour) = &self.demo {
            return Some(tour.wallpaper.clone());
        }
        let url = NSWorkspace::sharedWorkspace().desktopImageURLForScreen(&*window::screen(self.mtm, d.monitor)?)?;
        Some(Source::File(url.path()?.to_string().into(), is_dark()))
    }

    /// The glass of the bar is made of the wallpaper. Reading that takes a moment, so it happens on another thread, and
    /// only when the picture or the material is another one.
    fn measure_wallpaper(&mut self) {
        let material = self.facts.theme(0).material;
        if material == Material::Obsidian {
            return;
        }
        for i in 0..self.displays.len() {
            let d = self.displays[i];
            let want = self.wallpaper_of(&d).map(|s| (s, material));
            if self.walls[i] == want {
                continue;
            }
            self.walls[i].clone_from(&want);
            std::thread::spawn(move || {
                let size = (d.screen.right as f32, d.screen.bottom as f32);
                let wall = want.and_then(|(from, m)| image::wall(&from, size, (d.tall * d.k).round(), d.k, m));
                window::post(move || Event::Wall(i, wall));
            });
        }
    }

    // ---------- Looking around ----------
    fn look_at_effects(&mut self) {
        let w = NSWorkspace::sharedWorkspace();
        self.facts.glass = !w.accessibilityDisplayShouldReduceTransparency();
        self.g.still.set(w.accessibilityDisplayShouldReduceMotion());
        let p = NSProcessInfo::processInfo();
        // Low Power Mode came to Macs with macOS 12.
        self.g.saving.set(p.respondsToSelector(sel!(isLowPowerModeEnabled)) && p.isLowPowerModeEnabled());
    }

    fn look_at_time(&mut self) {
        let l = &mut self.local;
        l.now = now();
        l.millis = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
        #[cfg(feature = "demo")]
        if self.demo.is_some() {
            crate::demo::set_clock(&mut l.now);
        }
        let date = self.clock.date(&l.now);
        self.facts.day = say(&self.clock.day, &date);
        self.facts.time = say(&self.clock.time, &date);
        l.time = self.facts.time.clone();
    }

    /// The parts only an open panel needs.
    fn look_closer(&mut self) {
        self.look_at_time();
        self.local.at_login = self.is_demo() || setup::opens_at_login();
        self.local.rows = self.rows();
        let (l, c) = (&mut self.local, &self.clock);
        l.long_date = say(&c.long, &c.date(&l.now));
        let (y, m) = format::shift_month(l.now.wYear as i32, l.now.wMonth as i32, l.month);
        l.month_name = say(&c.month, &c.date(&SYSTEMTIME { wYear: y as u16, wMonth: m as u16, wDay: 1, ..Default::default() }));
        if l.weekdays.is_empty() {
            let names = c.day.shortWeekdaySymbols();
            // They start on Sunday; the calendar starts on Monday.
            l.weekdays = (0..names.len()).map(|i| names.objectAtIndex((i + 1) % names.len()).to_string()).collect();
        }
    }

    /// The open menu as the app in front describes it.
    fn rows(&self) -> Option<Vec<Part>> {
        if self.path.is_empty() {
            return None;
        }
        #[cfg(feature = "demo")]
        if self.demo.is_some() {
            return crate::demo::menu(&self.path);
        }
        if self.trusted {
            apps::rows(self.target, &self.path)
        } else {
            None
        }
    }

    /// The menu that a panel shows: the app's own, or one of the titles beside it.
    fn path_of(&self, panel: Panel) -> Vec<usize> {
        match panel {
            Panel::App => vec![0],
            // Titles from the settings are in the way only while the app shares none of its own.
            Panel::Menu(i) if !state::read().menus.is_empty() => vec![i + 1],
            _ => vec![],
        }
    }

    fn look_at_front(&mut self) {
        // The bar itself never is in front. While one app hands over to the next, the one from before still counts.
        let Some(mut app) = apps::front() else { return };
        self.target = app.pid;
        if let Some(a) = self.facts.config.apps.iter().find(|a| apps::is_app(&a.exe, &app.id, "")) {
            app.id.clone_from(&a.exe);
        }
        let _ = self.teller.send(app);
    }

    fn look_at_display(&mut self) {
        let front = window::front_display(self.mtm);
        let display = self.displays.iter().position(|d| d.monitor == front).unwrap_or(0);
        if std::mem::replace(&mut self.facts.front_display, display) != display {
            state::announce(Topic::App);
        }
    }

    fn look_at_running(&mut self) {
        let open = apps::running();
        if media::player().is_some_and(|id| !open.iter().any(|a| a.id == id)) {
            media::player().inspect(|id| media::gone(id));
        }
        self.facts.running = self.facts.config.apps.iter().map(|a| open.iter().any(|o| apps::is_app(&a.exe, &o.id, ""))).collect();
    }

    /// What nothing announces.
    fn poll(&mut self) -> Result<()> {
        self.polls += 1;
        self.look_at_display();
        if written() != self.settings_written {
            config::reload();
            self.new_settings()?;
        }
        if self.polls % 2 == 0 {
            self.measure_wallpaper();
        }
        if !self.trusted && apps::trusted() {
            self.trusted = true;
            self.look_at_front();
        }
        if !self.dark {
            window::after(Timer::Poll, 2000);
        }
        Ok(())
    }

    /// Wakes at the next second that matters, which is every one only while a panel counts them.
    fn next_second(&self) {
        let counts = self.showing().is_some_and(|p| matches!(p, Panel::Calendar | Panel::Media | Panel::Sound));
        let since = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
        let (second, rest) = ((since.as_secs() % 60) as u16, 1000 - since.subsec_millis());
        let next = if counts { second + 1 } else { BLINKS.into_iter().find(|s| *s > second).unwrap_or(60) };
        window::after(Timer::Second, (next - second - 1) as u32 * 1000 + rest + 8);
    }

    fn second(&mut self) -> Result<()> {
        let before = (self.facts.time.clone(), self.facts.day.clone());
        self.look_at_time();
        if (&self.facts.time, &self.facts.day) != (&before.0, &before.1) {
            self.refresh()?;
        }
        if self.showing().is_some_and(|p| matches!(p, Panel::Calendar | Panel::Media | Panel::Sound)) {
            self.update_panel()?;
        }
        if BLINKS.contains(&self.local.now.wSecond) {
            for b in &self.bars {
                b.blink(&self.g)?;
            }
        }
        if !self.dark {
            self.next_second();
        }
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
        if self.is_demo() {
            self.facts.running.resize(self.facts.config.apps.len(), false);
        } else {
            self.look_at_running();
            homelab::look_again();
        }
        self.arrange()?;
        self.measure_wallpaper();
        self.refresh()
    }

    // ---------- Showing ----------
    fn showing(&self) -> Option<Panel> {
        self.open_at().map(|o| o.0)
    }

    fn open_at(&self) -> Option<(Panel, usize)> {
        self.sheet.open.as_ref().filter(|_| !self.sheet.closing).map(|o| (o.panel, o.display))
    }

    fn refresh(&mut self) -> Result<()> {
        let (s, open) = (state::read(), self.open_at());
        for (i, b) in self.bars.iter_mut().enumerate() {
            self.g.desk.set(i);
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
        window::stop(Timer::Closed);
        (self.local.month, self.local.confirming, self.local.show_stopped) = (0, None, false);
        self.local.restarting.clear();
        self.path = self.path_of(panel);
        self.look_closer();
        let theme = self.facts.theme(display);
        let (b, d) = (&self.bars[display], self.displays[display]);
        let room = (d.frame.size.width as f32, d.frame.size.height as f32);
        self.local.tallest = room.1 - d.tall - 2.0 * GAP;
        let page = panels::build(&self.g, theme, panel, &state::read(), &self.facts.config, &self.local);
        let fresh = self.sheet.open.as_ref().is_none_or(|o| o.display != display) || self.sheet.closing;
        if fresh {
            if let Some(glass) = &mut *self.g.glass.borrow_mut() {
                glass.scaled(d.k);
            }
            let below = CGSize::new(d.frame.size.width, d.frame.size.height - d.tall as f64);
            window::place(self.sheet.hwnd, CGRect::new(d.frame.origin, below), d.k);
        }
        self.sheet.show(&self.g, theme, d.k, Open { panel, from: id, display, anchor: b.anchor(id) }, page, room)?;
        if fresh {
            window::show(self.sheet.hwnd, true);
            window::watch_elsewhere(true);
        }
        self.next_second();
        self.refresh()
    }

    fn close(&mut self) -> Result<()> {
        if self.showing().is_some() {
            self.leave_settings()?;
            self.sheet.close(&self.g)?;
            self.dragging = false;
            window::after(Timer::Closed, 150);
            window::watch_elsewhere(false);
            self.refresh()?;
        }
        Ok(())
    }

    /// Ends the closing. The keyboard goes back to the app in front by itself, because that was never another one.
    fn close_now(&mut self) -> Result<()> {
        if self.showing() == Some(Panel::Settings) {
            config::edit(|v| self.local.editor.leave(v));
            self.facts.config = config::get();
            window::write_at(None);
        }
        window::stop(Timer::Closed);
        window::watch_elsewhere(false);
        window::show(self.sheet.hwnd, false);
        self.local.rows = None;
        self.sheet.finish(&self.g)
    }

    // ---------- The Mac's own menu bar ----------
    fn peek(&mut self) -> Result<()> {
        if self.peek.is_some() || self.is_demo() {
            return Ok(());
        }
        self.close()?;
        self.peek = Some(Peek { since: Instant::now(), been: false });
        for b in &self.bars {
            window::show(b.input, false);
        }
        self.slide(true)?;
        window::after(Timer::Peek, 300);
        Ok(())
    }

    /// Moves the bars out over the top edge, or back.
    fn slide(&self, away: bool) -> Result<()> {
        for (b, d) in self.bars.iter().zip(&self.displays) {
            let to = if away { -(d.tall + SPILL) } else { 0.0 };
            let root = window::stage(b.view).0;
            let (ms, how) = if away { (240, Ease::In) } else { (320, Ease::Out) };
            self.g.vector3(&root, crate::draw::api::h!("Offset"), None, v3(0.0, to), ms, 0, how)?;
        }
        Ok(())
    }

    /// The bar comes back once the pointer has left the top of the display and no menu is open there.
    fn still_peeking(&mut self) -> Result<()> {
        let Some(peek) = &mut self.peek else { return Ok(()) };
        let p = window::pointer();
        let inside = self.displays.iter().any(|d| {
            let (x, y) = (p.x - d.frame.origin.x, d.frame.origin.y + d.frame.size.height - p.y);
            (0.0..d.frame.size.width).contains(&x) && (-1.0..d.tall as f64 + 2.0).contains(&y)
        });
        peek.been |= inside;
        let waited = peek.been || peek.since.elapsed() > Duration::from_secs(5);
        if inside || !waited || window::menu_is_open() {
            window::after(Timer::Peek, 200);
            return Ok(());
        }
        self.peek = None;
        for b in &self.bars {
            window::show(b.view, true);
        }
        window::after(Timer::Back, 340);
        self.slide(false)
    }

    // ---------- What happened ----------
    fn handle(&mut self, e: Event) -> Result<()> {
        match e {
            Event::Changed => return self.news(),
            Event::Front => {
                self.look_at_front();
                self.look_at_display();
                // An app that has just started may not have its menus yet.
                window::after(Timer::Menus, 1200);
            }
            Event::Running => {
                let before = self.facts.running.clone();
                self.look_at_running();
                if before != self.facts.running {
                    return self.refresh();
                }
            }
            Event::Displays => window::after(Timer::Rearrange, 350),
            Event::Look => {
                self.look_at_effects();
                self.clock = Clock::new();
                self.local.weekdays.clear();
                self.look_at_time();
                self.measure_wallpaper();
                self.refresh()?;
                return self.update_panel();
            }
            Event::Dark(dark) => {
                self.dark = dark;
                if !dark {
                    self.second()?;
                    return self.poll();
                }
            }
            Event::Timer(t) => return self.timer(t),
            Event::Wall(i, wall) => {
                let Some(behind) = self.facts.behind.get_mut(i) else { return Ok(()) };
                *behind = wall.as_ref().map(|w| w.brightness);
                self.g.set_wall(i, wall.map(|w| image_of(w.pixels, w.w, w.h)));
                return self.refresh();
            }
            Event::Away(sure) => {
                if sure || !window::has_keys(self.sheet.hwnd) && !self.is_demo() {
                    return self.close();
                }
            }
            Event::Key(k) => return self.key(k),
            Event::Text(text) => return self.letters(&text),
            Event::Move(w, x, y) if w == self.sheet.hwnd => return self.over_sheet(x, y),
            Event::Leave(w) if w == self.sheet.hwnd => {
                window::point_at_text(false);
                return self.sheet.select(&self.g, None);
            }
            Event::Press(w, x, y) if w == self.sheet.hwnd => return self.press_sheet(x, y),
            Event::Release(w, x, y) if w == self.sheet.hwnd => return self.release_sheet(x, y),
            Event::Other(w) if w == self.sheet.hwnd => return self.close(),
            Event::Wheel(w, _, by) if w == self.sheet.hwnd => {
                if self.showing() != Some(Panel::Sound) {
                    return self.sheet.wheel(&self.g, by);
                }
                self.sound(sound::Command::Step(by * 0.06));
            }
            Event::Move(w, ..) | Event::Leave(w) | Event::Press(w, ..) | Event::Release(w, ..) | Event::Other(w) | Event::Wheel(w, ..) => {
                if let Some(i) = self.bars.iter().position(|b| b.input == w) {
                    return self.on_strip(i, e);
                }
            }
        }
        Ok(())
    }

    fn timer(&mut self, t: Timer) -> Result<()> {
        match t {
            Timer::Poll => return self.poll(),
            Timer::Second => return self.second(),
            Timer::Closed if self.sheet.closing => return self.close_now(),
            Timer::Rearrange => return self.arrange(),
            Timer::Quiet => {
                self.facts.loud = false;
                return self.refresh();
            }
            Timer::Menus => self.look_at_front(),
            Timer::Caret if self.local.editor.is_writing() && self.showing() == Some(Panel::Settings) => {
                self.caret_on = !self.caret_on;
                window::after(Timer::Caret, BLINK);
                return self.sheet.show_caret(self.caret_on);
            }
            Timer::Peek => return self.still_peeking(),
            Timer::Back if self.peek.is_none() => self.show_bars(true),
            #[cfg(feature = "demo")]
            Timer::Demo => return self.demo_step(),
            // `act_on` tidies after everything that happens.
            Timer::Closed | Timer::Back | Timer::Tidy | Timer::Caret => {}
        }
        Ok(())
    }

    /// A worker changed something.
    fn news(&mut self) -> Result<()> {
        let what = state::take_changes();
        let has = |t: Topic| what & t as u32 != 0;
        if has(Topic::Sound) && self.controls.is_some() && std::mem::replace(&mut self.heard, true) {
            self.facts.loud = true;
            window::after(Timer::Quiet, 1400);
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
            // Another app came to the front, so the menu that is open is no longer its own.
            Some(Panel::App | Panel::Menu(_)) if has(Topic::App) => return self.close(),
            _ => false,
        };
        if needs {
            self.update_panel()?;
        }
        Ok(())
    }

    fn on_strip(&mut self, i: usize, e: Event) -> Result<()> {
        let open = self.open_at();
        match e {
            Event::Move(_, x, _) => {
                let desk = self.facts.desk(i, open);
                self.bars[i].point(&self.g, x, &desk)?;
                // With a panel open, moving along the bar goes from panel to panel. The settings are there to stay.
                if let (Some((panel, at)), Some(id)) = (open, self.bars[i].hit(x)) {
                    if at == i && panel != Panel::Settings && id.panel().is_some_and(|p| p != panel) {
                        return self.open(id, i);
                    }
                }
            }
            Event::Leave(_) => {
                let desk = self.facts.desk(i, open);
                self.bars[i].leave(&self.g, &desk)?;
            }
            Event::Press(_, x, _) => match self.bars[i].hit(x) {
                Some(id) => {
                    self.bars[i].press(&self.g, id)?;
                    if id.panel().is_some() {
                        self.open(id, i)?;
                    }
                }
                None => self.close()?,
            },
            Event::Release(_, x, _) => {
                self.bars[i].release(&self.g)?;
                if let Some(Id::App(n)) = self.bars[i].hit(x) {
                    self.close()?;
                    if let (Some(a), false) = (self.facts.config.apps.get(n), self.is_demo()) {
                        apps::open_or_focus(&a.exe, &config::expand(&a.launch), &config::expand(&a.args));
                    }
                }
            }
            Event::Other(_) => return self.peek(),
            Event::Wheel(_, x, by) if self.bars[i].hit(x) == Some(Id::Panel(Panel::Sound)) => {
                self.sound(sound::Command::Step(by * 0.06));
            }
            _ => {}
        }
        Ok(())
    }

    fn over_sheet(&mut self, x: f32, y: f32) -> Result<()> {
        if self.showing().is_none() {
            return Ok(());
        }
        if self.dragging {
            self.set_volume(x);
            return Ok(());
        }
        if self.marking {
            return self.mark_to(x);
        }
        let hit = self.sheet.hit(x, y);
        window::point_at_text(self.sheet.is_on_text(hit));
        self.by_keys = false;
        if hit != self.sheet.selected() {
            self.sheet.select(&self.g, hit)?;
        }
        Ok(())
    }

    fn press_sheet(&mut self, x: f32, y: f32) -> Result<()> {
        if !self.sheet.covers(x, y) {
            return self.close();
        }
        self.sheet.pressed(true)?;
        match self.sheet.hit(x, y).and_then(|i| self.sheet.act(i)) {
            Some(Act::Volume) => {
                self.dragging = true;
                self.set_volume(x);
            }
            Some(Act::Settings(Do::Field(i))) => {
                return self.press_field(i, x, NSEvent::modifierFlags_class().contains(NSEventModifierFlags::Shift))
            }
            _ => {}
        }
        Ok(())
    }

    fn release_sheet(&mut self, x: f32, y: f32) -> Result<()> {
        self.sheet.pressed(false)?;
        if std::mem::take(&mut self.dragging) || std::mem::take(&mut self.marking) || self.showing().is_none() {
            return Ok(());
        }
        match self.sheet.hit(x, y).and_then(|i| self.sheet.act(i)) {
            Some(act) => self.perform(act),
            None => Ok(()),
        }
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

    /// What the page that opens needs to know about this Mac.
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

    /// The caret stands still while someone types, then blinks.
    fn show_caret(&mut self) -> Result<()> {
        self.caret_on = self.showing() == Some(Panel::Settings) && self.local.editor.is_writing();
        let at = |r: crate::draw::Rect| CGRect::new(CGPoint::new(r.x as f64, r.y as f64), CGSize::new(r.w as f64, r.h as f64));
        window::write_at(if self.caret_on { self.sheet.caret().map(at) } else { None });
        if self.caret_on {
            window::after(Timer::Caret, BLINK);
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

    fn letters(&mut self, text: &str) -> Result<()> {
        let writes = self.showing() == Some(Panel::Settings) && !text.chars().all(char::is_control);
        if writes && self.local.editor.insert(text) != Then::Nothing {
            return self.wrote();
        }
        Ok(())
    }

    /// Between which letters of a line a point is.
    fn letter_at(&self, line: usize, x: f32) -> Option<usize> {
        Some(forms::letter_at(&self.g, self.local.editor.lines.get(line)?, self.sheet.along(line, x)?))
    }

    /// A press in a field: one places the caret, two mark a word, and with Shift it marks up to there.
    fn press_field(&mut self, i: usize, x: f32, shift: bool) -> Result<()> {
        let at = self.letter_at(i, x);
        if self.local.editor.focus != Some(i) {
            self.in_settings(Do::Field(i))?;
        }
        let (Some(at), Some(l)) = (at, self.local.editor.line()) else { return Ok(()) };
        let quick = (NSEvent::doubleClickInterval() * 1000.0) as u128;
        if self.pressed.take().is_some_and(|(t, was)| was.abs_diff(at) < 3 && t.elapsed().as_millis() < quick) {
            l.field.select_word(at);
        } else {
            l.field.go(Step::To(at), shift);
            (self.pressed, self.marking) = (Some((Instant::now(), at)), true);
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
    fn settings_key(&mut self, k: Stroke) -> Result<bool> {
        let plain = !k.ctrl && !k.alt && !k.cmd;
        let is = |c: char| k.cmd && !k.ctrl && k.letter == Some(c);
        let chosen = self.by_keys && self.sheet.selected().is_some();
        let e = &mut self.local.editor;
        match k.code {
            ESCAPE if plain && e.is_listening() => {
                e.focus_on(None);
                self.update_panel()?;
                return Ok(true);
            }
            ESCAPE if plain => {
                let (then, changed) = config::edit(|v| e.escape(v));
                self.settled(then, changed)?;
                return Ok(true);
            }
            TAB if plain => {
                self.walk(if k.shift { -1 } else { 1 })?;
                return Ok(true);
            }
            _ if RETURN.contains(&k.code) && plain && !chosen && e.focus.is_some() => {
                let (then, changed) = config::edit(|v| e.enter(v));
                self.settled(then, changed)?;
                return Ok(true);
            }
            _ if e.is_listening() => {
                if let Some(combo) = apps::combo(k.code, [k.ctrl, k.alt, k.shift, k.cmd]) {
                    let (then, changed) = config::edit(|v| e.hear(&combo, v));
                    self.settled(then, changed)?;
                }
                return Ok(true);
            }
            UP | DOWN => {
                self.walk(if k.code == UP { -1 } else { 1 })?;
                return Ok(true);
            }
            _ => {}
        }
        let Some(l) = e.line() else { return Ok(k.cmd || matches!(k.code, LEFT | RIGHT)) };
        let f = &mut l.field;
        let far = |end, word, near| {
            if k.cmd {
                end
            } else if k.alt {
                word
            } else {
                near
            }
        };
        let (left, right) = (far(Step::Start, Step::WordLeft, Step::Left), far(Step::End, Step::WordRight, Step::Right));
        match k.code {
            LEFT => f.go(left, k.shift),
            RIGHT => f.go(right, k.shift),
            HOME => f.go(Step::Start, k.shift),
            END => f.go(Step::End, k.shift),
            BACKSPACE => {
                f.remove(left);
            }
            DELETE => {
                f.remove(right);
            }
            _ if is('a') => f.select_all(),
            _ if is('z') => {
                f.undo(k.shift);
            }
            _ if is('v') => {
                let text = clipboard::paste().unwrap_or_default();
                e.insert(text.trim());
            }
            _ if is('c') || is('x') => {
                if f.selected().is_empty() {
                    return Ok(true);
                }
                clipboard::copy(f.selected());
                if is('x') {
                    f.remove(Step::Left);
                }
            }
            _ => return Ok(!RETURN.contains(&k.code)),
        }
        self.wrote()?;
        Ok(true)
    }

    fn key(&mut self, k: Stroke) -> Result<()> {
        if self.showing().is_none() || self.showing() == Some(Panel::Settings) && self.settings_key(k)? {
            return Ok(());
        }
        let Stroke { code: key, shift, .. } = k;
        let chosen = self.sheet.selected().and_then(|i| self.sheet.act(i));
        match key {
            ESCAPE => self.close(),
            DOWN => self.sheet.step(&self.g, 1),
            UP => self.sheet.step(&self.g, -1),
            TAB => self.sheet.step(&self.g, if shift { -1 } else { 1 }),
            _ if RETURN.contains(&key) || key == SPACE => match chosen {
                Some(Act::Volume) => self.perform(Act::Mute),
                Some(act) => self.perform(act),
                None => Ok(()),
            },
            LEFT | RIGHT => {
                let along = if key == LEFT { -1 } else { 1 };
                match chosen {
                    Some(Act::Volume) => {
                        self.sound(sound::Command::Step(along as f32 * 0.02));
                        return Ok(());
                    }
                    // Into a submenu and out of it, as in any menu.
                    Some(Act::Into(to)) if key == RIGHT && to.len() > self.path.len() => return self.perform(Act::Into(to)),
                    _ if key == LEFT && self.path.len() > 1 => {
                        let up = self.path[..self.path.len() - 1].to_vec();
                        return self.perform(Act::Into(up));
                    }
                    _ => {}
                }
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

    fn set_volume(&self, x: f32) {
        if let Some(v) = self.sheet.along_volume(x) {
            self.sound(sound::Command::Set(v));
        }
    }

    fn perform(&mut self, act: Act) -> Result<()> {
        if !act.stays() {
            self.close()?;
        }
        // The keyboard has to be back with the app in front before anything is pressed or chosen there.
        if matches!(act, Act::Keys(_) | Act::Window(_) | Act::Pick(_)) {
            self.close_now()?;
        }
        let harmless = matches!(
            act,
            Act::Confirm(_) | Act::ShowStopped | Act::Month(_) | Act::Material(_) | Act::Light(_) | Act::Into(_) | Act::Settings(_)
        );
        if self.is_demo() && !harmless {
            return Ok(());
        }
        match act {
            Act::Open(url) if url.starts_with("http") => apps::open_url(&url),
            Act::Open(url) => {
                if let Some(page) = url.strip_prefix(crate::words::SETTINGS) {
                    open_settings(page);
                }
            }
            Act::TaskManager => apps::open_or_focus("com.apple.activitymonitor", "", ""),
            Act::DockerDesktop => apps::open_or_focus("com.docker.docker", "", ""),
            Act::EditSettings => apps::run("/usr/bin/open", &["-t", &config::file().display().to_string()]),
            Act::Settings(d) => return self.in_settings(d),
            Act::Keys(combo) => apps::press(&combo),
            Act::Window(w) => apps::act_on(self.target, w),
            Act::Pick(path) => apps::pick(self.target, path),
            Act::Into(path) => {
                self.path = path;
                return self.update_panel();
            }
            Act::AllowMenus => apps::ask_for_trust(),
            Act::Peek => return self.peek(),
            Act::Confirm(p) => {
                self.local.confirming = Some(p);
                return self.update_panel();
            }
            Act::Power(p) => match p {
                Power::Lock => lock(),
                Power::Sleep => apps::run("/usr/bin/pmset", &["sleepnow"]),
                Power::Restart => apps::ask("tell application \"System Events\" to restart"),
                Power::ShutDown => apps::ask("tell application \"System Events\" to shut down"),
            },
            Act::Media(c) => media::run(c),
            Act::GoTo(name) => {
                let known = self.facts.config.apps.iter().find(|a| a.exe.contains(&name)).cloned();
                let id = if name == "claude" { "com.anthropic.claudefordesktop".to_string() } else { name };
                let a = known.unwrap_or(config::AppEntry { exe: id, ..Default::default() });
                apps::open_or_focus(&a.exe, &config::expand(&a.launch), &config::expand(&a.args));
            }
            Act::Service(i, on) => {
                if let Some(s) = self.facts.config.services.get(i) {
                    apps::run("/bin/sh", &["-c", &config::expand(if on { &s.start } else { &s.stop })]);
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
                match self.awake.take() {
                    Some(id) => unsafe {
                        IOPMAssertionRelease(id);
                    },
                    None => self.awake = stay_awake(),
                }
                self.local.awake = self.awake.is_some();
                return self.update_panel();
            }
            Act::OpenAtLogin => {
                if let Ok(exe) = std::env::current_exe() {
                    setup::open_at_login(!setup::opens_at_login(), &exe);
                }
                return self.update_panel();
            }
            Act::Mute => self.sound(sound::Command::Mute),
            Act::Volume => {}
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

    /// Takes the picture that the last step was for, then does the next one.
    #[cfg(feature = "demo")]
    fn demo_step(&mut self) -> Result<()> {
        use crate::demo::Step as Show;
        let Some(tour) = &mut self.demo else { return Ok(()) };
        let Some((step, ms)) = tour.next() else {
            self.done = tour.ends;
            return Ok(());
        };
        window::after(Timer::Demo, ms);
        match step {
            Show::Wait => {}
            Show::Scene(n) => crate::demo::scene(n),
            Show::Open(panel) => return self.open(Id::Panel(panel), 0),
            Show::Into(path) => return self.perform(Act::Into(path)),
            Show::Close => return self.close(),
            Show::Point(x) => {
                let desk = self.facts.desk(0, self.open_at());
                return self.bars[0].point(&self.g, x, &desk);
            }
            Show::Leave => {
                let desk = self.facts.desk(0, self.open_at());
                return self.bars[0].leave(&self.g, &desk);
            }
            Show::Key(code) => return self.key(Stroke { code, ..Default::default() }),
            Show::Settings(n) => return self.perform(Act::Settings(crate::demo::press(n))),
            Show::Write(text) => return self.letters(text),
            Show::Material(m) => return self.choose("material", name_in(&Material::ALL, m)),
        }
        self.refresh()?;
        self.update_panel()
    }
}

fn name_in<T: Copy + PartialEq>(all: &[(T, &str)], v: T) -> String {
    all.iter().find(|(t, _)| *t == v).map_or(String::new(), |(_, name)| name.to_lowercase())
}

/// Opens a page of the system's settings. macOS 13 gave all of them new names.
fn open_settings(page: &str) {
    let new = NSProcessInfo::processInfo().operatingSystemVersion().majorVersion >= 13;
    let id = match (page, new) {
        ("about", true) => "com.apple.SystemProfiler.AboutExtension",
        ("about", false) => return apps::open_or_focus("com.apple.systemprofiler", "", ""),
        ("display", true) => "com.apple.Displays-Settings.extension",
        ("display", false) => "com.apple.preference.displays",
        ("network", true) => "com.apple.Network-Settings.extension",
        ("network", false) => "com.apple.preference.network",
        ("powersleep", true) => "com.apple.Battery-Settings.extension",
        ("powersleep", false) => "com.apple.preference.battery",
        ("sound", true) => "com.apple.Sound-Settings.extension",
        ("sound", false) => "com.apple.preference.sound",
        _ => return apps::open_or_focus("com.apple.systempreferences", "", ""),
    };
    apps::open_url(&format!("x-apple.systempreferences:{id}"));
}

/// Locks the screen at once, the way the Apple menu does. There is no public call for it; if this one is ever gone,
/// the display sleeps instead, which locks as the person has set it.
fn lock() {
    const PLACE: &std::ffi::CStr = c"/System/Library/PrivateFrameworks/login.framework/Versions/Current/login";
    unsafe {
        let login = libc::dlopen(PLACE.as_ptr(), libc::RTLD_LAZY);
        let call = if login.is_null() { login } else { libc::dlsym(login, c"SACLockScreenImmediate".as_ptr()) };
        if call.is_null() {
            return apps::run("/usr/bin/pmset", &["displaysleepnow"]);
        }
        let call: unsafe extern "C" fn() -> i32 = std::mem::transmute(call);
        call();
    }
}

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C-unwind" {
    fn IOPMAssertionCreateWithName(kind: &CFString, level: u32, name: &CFString, id: *mut u32) -> i32;
    fn IOPMAssertionRelease(id: u32) -> i32;
}

/// Keeps the display on until it is released, or until the program ends.
fn stay_awake() -> Option<u32> {
    const ON: u32 = 255;
    let (kind, name) = (CFString::from_static_str("PreventUserIdleDisplaySleep"), CFString::from_static_str("Orvyn Bar: Keep Awake"));
    let mut id = 0;
    let r = unsafe { IOPMAssertionCreateWithName(&kind, ON, &name, &mut id) };
    (r == 0).then_some(id)
}
