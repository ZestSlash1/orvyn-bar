//! What each panel contains.
use crate::act::{Act, Power, WindowAct};
use crate::bar::{health_ink, orb_ball, orb_eyes, Panel};
use crate::config::{Config, Light, Material};
use crate::draw::api::SYSTEMTIME;
use crate::draw::{Gfx, Ink, Rect, Style};
use crate::focus::{self, Focus};
use crate::format::{gb, month_shape, play_time, rate, shift_month, uptime};
use crate::forms;
use crate::menus::{self, Entry};
use crate::page::{Builder, Dot, Page, Part, Row, BODY};
use crate::settings::{Do, Editor};
use crate::sources::media::Command;
use crate::state::{Health, State};
use crate::theme::{self, Theme, TEXT};
use crate::words;
use std::collections::HashSet;

/// What a panel remembers while it is open, and the switches the bar keeps itself.
#[derive(Default)]
pub struct Local {
    /// How tall a card can be on the display it opens on, in logical pixels.
    pub tallest: f32,
    pub month: i32,
    pub confirming: Option<Power>,
    pub show_stopped: bool,
    pub restarting: HashSet<String>,
    pub awake: bool,
    pub at_login: bool,
    pub now: SYSTEMTIME,
    /// Names of the weekdays from Monday, and of the shown month, in the person's language.
    pub weekdays: Vec<String>,
    pub month_name: String,
    pub long_date: String,
    pub time: String,
    /// Milliseconds since 1970.
    pub millis: i64,
    /// The open menu as the app in front describes it, where apps do that.
    pub rows: Option<Vec<Part>>,
    /// Where the settings window is, and what is being written there.
    pub editor: Editor,
}

pub fn build(g: &Gfx, theme: Theme, panel: Panel, s: &State, c: &Config, l: &Local) -> Page {
    match panel {
        Panel::Orvyn => orvyn(g, theme, s, c, l),
        Panel::App => app(g, theme, s, l),
        Panel::Menu(i) => menu(g, theme, s, c, l, i),
        Panel::Agents => agents(g, theme, s),
        Panel::Media => {
            let mut b = Builder::panel(g, theme, 328.0);
            song(&mut b, s, l);
            b.finish()
        }
        Panel::Servers => servers(g, theme, s, l),
        Panel::Compute => compute(g, theme, s, c),
        Panel::Network => network(g, theme, s),
        Panel::Battery => battery(g, theme, s),
        Panel::Sound => sound(g, theme, s, l),
        Panel::Control => control(g, theme, c, l),
        Panel::Calendar => calendar(g, theme, l),
        Panel::Settings => crate::config::look(|v| forms::build(g, theme, s, c, l, v)),
    }
}

fn settings(page: &str) -> Act {
    Act::Open(format!("{}{page}", words::SETTINGS))
}

fn orvyn(g: &Gfx, theme: Theme, s: &State, c: &Config, l: &Local) -> Page {
    let row = |label: &str, act: Act| Part::Row(Row::new(label).act(act));
    let sure = |label: &str, p: Power| {
        if l.confirming == Some(p) {
            Part::Row(Row { danger: true, ..Row::new(format!("{label} now?")).act(Act::Power(p)).end("Click again") })
        } else {
            row(&format!("{label}…"), Act::Confirm(p))
        }
    };
    let mut parts = Vec::new();
    if let Some(home) = c.servers.iter().find(|v| v.url.starts_with("http")) {
        parts.push(Part::Row(Row { leaves: true, ..Row::new(format!("Open {}", home.name)).act(Act::Open(home.url.clone())) }));
        parts.push(Part::Rule);
    }
    parts.extend([
        row(words::ABOUT, settings("about")),
        row("System Settings…", settings("")),
        row(words::TASKS, Act::TaskManager),
        Part::Rule,
        Part::Row(Row::new("Lock Screen").act(Act::Power(Power::Lock)).key(words::LOCK_KEYS)),
        row("Sleep", Act::Power(Power::Sleep)),
        sure("Restart", Power::Restart),
        sure("Shut Down", Power::ShutDown),
        Part::Rule,
        #[cfg(target_os = "macos")]
        row("Show the Mac Menu Bar", Act::Peek),
        row("Bar Settings…", Act::Settings(Do::Open)),
        Part::Row(Row::new("Quit Orvyn Bar").act(Act::Quit).end(env!("CARGO_PKG_VERSION"))),
    ]);
    let mood = focus::choose(s).0.filter(|f| *f != Focus::Media);
    let working = s.working();
    let says = match mood {
        Some(Focus::Trouble) => s.trouble().remove(0),
        _ if working == 1 => "1 Claude session is working".into(),
        _ if working > 1 => format!("{working} Claude sessions are working"),
        _ => "Everything is running".into(),
    };
    let mut b = Builder::list(g, theme, &parts);
    b.w = b.w.max(266.0);
    b.draw(move |p| {
        orb_ball(p, 15.0, 14.0, 42.0, mood);
        // The eyes are drawn around the middle of a square; that square goes onto the ball.
        p.at(15.0, 14.0, |p| orb_eyes(p, 42.0));
    });
    let (w, dim) = (b.w - 70.0 - 14.0, theme.dim());
    b.text("Orvyn", Style::new(150, 640), 70.0, 27.0, w, TEXT);
    b.text(&says, Style::new(120, 440), 70.0, 45.0, w, dim);
    b.y = 66.0;
    b.parts(parts);
    b.finish()
}

fn list(g: &Gfx, theme: Theme, l: &Local, parts: Vec<Part>) -> Page {
    let mut b = Builder::list(g, theme, &parts);
    // Some apps have more fonts in a menu than a display has lines.
    if parts.len() > 14 {
        b.scrolling((l.tallest - 12.0).max(120.0), |b| b.parts(parts));
    } else {
        b.parts(parts);
    }
    b.finish()
}

fn app(g: &Gfx, theme: Theme, s: &State, l: &Local) -> Page {
    let name = &s.app.1;
    let mut parts = l.rows.clone().unwrap_or_default();
    if parts.is_empty() {
        parts.push(Part::Row(Row::new(format!("Hide {name}")).act(Act::Window(WindowAct::Minimise)).key(words::HIDE_KEYS)));
        #[cfg(windows)]
        parts.extend([
            Part::Row(Row::new("Show Desktop").act(Act::Keys("win+d".into())).key("⊞ D")),
            Part::Rule,
            Part::Row(Row::new("Close Window").act(Act::Window(WindowAct::Close)).key("Alt F4")),
        ]);
        parts.push(Part::Row(Row::new(format!("Quit {name}")).act(Act::Window(WindowAct::Quit)).key(words::QUIT_KEYS)));
        #[cfg(target_os = "macos")]
        parts.extend([Part::Rule, Part::Row(Row::new("Show This App's Menus…").act(Act::AllowMenus))]);
    }
    list(g, theme, l, parts)
}

fn menu(g: &Gfx, theme: Theme, s: &State, c: &Config, l: &Local, i: usize) -> Page {
    if let Some(rows) = &l.rows {
        return list(g, theme, l, rows.clone());
    }
    let title = menus::titles(s, &c.menus).into_iter().nth(i).unwrap_or_default();
    let entries = menus::for_app(&s.app.0, &c.menus).into_iter().find(|m| m.title == title).map(|m| m.entries).unwrap_or_default();
    let parts: Vec<Part> = entries
        .into_iter()
        .map(|e| match e {
            Entry::Rule => Part::Rule,
            Entry::Item { label, act } => {
                let key = if let Act::Keys(k) = &act { menus::pretty(k) } else { String::new() };
                Part::Row(Row::new(label).act(act).key(key))
            }
        })
        .collect();
    list(g, theme, l, parts)
}

fn agents(g: &Gfx, theme: Theme, s: &State) -> Page {
    let mut b = Builder::panel(g, theme, 344.0);
    b.title("Claude", &format!("{} working", s.working()), false);
    b.section("Sessions in the last half hour", "", false);
    if s.agents.is_empty() {
        b.note("No recent sessions.");
    }
    for a in &s.agents {
        let end = if a.working {
            "Working".into()
        } else if a.age < 1 {
            "Just now".into()
        } else {
            format!("{} min", a.age)
        };
        let dot = if a.working { Dot::Glow(theme::ICE) } else { Dot::Idle };
        b.row(Row::new(&a.title).act(Act::GoTo("claude".into())).dot(dot).end(end));
    }
    b.finish()
}

fn song(b: &mut Builder, s: &State, l: &Local) {
    let Some(m) = &s.media else { return b.note("Nothing is playing.") };
    let (x, y, theme) = (b.pad, b.y, b.theme);
    let art = m.art.clone();
    b.draw(move |p| {
        let r = Rect::new(x, y, 72.0, 72.0);
        match &art {
            Some(a) => p.pixels(&a.pixels, a.side, a.side, r, 12.0),
            None => {
                p.fill(r, 12.0, Ink::WHITE.a(0.10));
                p.icon(crate::draw::icon::ui("music"), x + 23.0, y + 23.0, 26.0, theme.dim());
            }
        }
        p.edge(r, 12.0, 1.0, Ink::WHITE.a(0.14));
    });
    let (tx, w) = (x + 86.0, b.inner() - 86.0);
    let lines = b.g.two_lines(&m.title, Style::new(135, 600), w);
    let mut middle = y + 36.0 - 9.0 * lines.len() as f32;
    for t in lines {
        b.draw(move |p| p.text(&t, tx, middle, TEXT));
        middle += 18.0;
    }
    let dim = theme.dim();
    b.text(&m.artist, Style::new(125, 440), tx, middle + 1.0, w, dim);
    b.y += 72.0;
    if m.duration > 1.0 {
        let since = if m.playing && m.at > 0 { (l.millis - m.at) as f64 / 1000.0 } else { 0.0 };
        let at = (m.position + since.max(0.0)).min(m.duration);
        let digits = Style::mono(105);
        let middle = b.y + 20.0;
        let a = b.text(&play_time(at), digits, x, middle, 60.0, dim);
        let z = b.text_end(&play_time(m.duration), digits, b.w - b.pad, middle, 60.0, dim);
        // As wide as the longer time, so the line does not twitch when the minutes roll over.
        let side = a.max(z) + 10.0;
        b.meter("song", Rect::new(x + side, middle - 2.0, b.inner() - side * 2.0, 4.0), (at / m.duration) as f32, false);
        b.y += 30.0;
    }
    b.y += 6.0;
    let all = [("previous", Command::Previous), (if m.playing { "pause" } else { "play" }, Command::Toggle), ("next", Command::Next)];
    for (i, (name, c)) in all.into_iter().enumerate() {
        let r = Rect::new(b.w / 2.0 - 70.0 + i as f32 * 50.0, b.y, 40.0, 36.0);
        b.hit(r, 12.0, Act::Media(c));
        b.glyph(name, r.x + 10.0, r.y + 8.0, 20.0, TEXT);
    }
    b.y += 36.0;
}

fn servers(g: &Gfx, theme: Theme, s: &State, l: &Local) -> Page {
    let mut b = Builder::panel(g, theme, 344.0);
    let all = &s.docker.containers;
    let running = all.iter().filter(|c| c.health != Health::Off).count();
    let button = if s.docker.installed { 46.0 } else { 0.0 };
    // The list is as long as the person's homelab, so it scrolls once it would leave the display.
    b.scrolling((l.tallest - 28.0 - button).clamp(120.0, 560.0), |b| {
        if !s.servers.is_empty() {
            b.title("Servers", "", false);
            b.space(5.0);
            for v in &s.servers {
                let (ink, end) = match (v.up, v.ms) {
                    (Some(false), _) => (Dot::Glow(theme::BAD), "Not answering".to_string()),
                    (_, Some(ms)) => (Dot::Ink(theme::OK), format!("{ms} ms")),
                    _ => (Dot::Ink(theme::WAIT), "Checking".into()),
                };
                let opens = v.url.starts_with("http");
                b.row(Row {
                    act: opens.then(|| Act::Open(v.url.clone())),
                    digits: v.ms.is_some(),
                    leaves: opens,
                    ..Row::new(&v.name).dot(ink).end(end)
                });
            }
        }
        if s.docker.installed || s.docker.on {
            let end = if s.docker.on { format!("{running} running") } else { "Not running".into() };
            if s.servers.is_empty() {
                b.title("Docker", &end, false)
            } else {
                b.section("Docker", &end, false)
            }
            {
                for c in all.iter().filter(|c| c.health != Health::Off || l.show_stopped) {
                    let (end, button) = match c.health {
                        Health::Ok => ("", None),
                        Health::Starting => ("Starting", None),
                        Health::Bad => ("Unhealthy", Some("Restart")),
                        Health::Off => ("Stopped", Some("Start")),
                    };
                    let button = button
                        .map(|label| (if l.restarting.contains(&c.id) { "Working…" } else { label }, Act::RestartContainer(c.id.clone())));
                    let dot = match c.health {
                        Health::Off => Dot::Idle,
                        Health::Bad => Dot::Glow(theme::BAD),
                        h => Dot::Ink(health_ink(h)),
                    };
                    b.row(Row { button, ..Row::new(&c.name).dot(dot).end(end) });
                }
            }
            let stopped = all.len() - running;
            if stopped > 0 {
                b.row(Row::new(format!("{stopped} stopped")).act(Act::ShowStopped).dot(Dot::Idle).end(if l.show_stopped {
                    "Hide"
                } else {
                    "Show"
                }));
            }
        }
        if s.tailnet.installed {
            b.section("Tailscale", if s.tailnet.on { &s.tailnet.ip } else { "Off" }, s.tailnet.on);
            for p in s.tailnet.peers.iter().take(8) {
                b.row(Row::new(&p.name).dot(if p.online { Dot::Ink(theme::OK) } else { Dot::Idle }).end(if p.online {
                    ""
                } else {
                    "Offline"
                }));
            }
        }
    });
    if s.docker.installed {
        b.buttons(vec![("Open Docker Desktop".into(), Act::DockerDesktop)]);
    }
    b.finish()
}

fn percent(v: u32) -> String {
    format!("{v}%")
}

fn compute(g: &Gfx, theme: Theme, s: &State, c: &Config) -> Page {
    let mut b = Builder::panel(g, theme, 332.0);
    let y = &s.system;
    let list = |v: &std::collections::VecDeque<f32>| v.iter().copied().collect::<Vec<_>>();
    match &y.gpu {
        Some(u) => b.title(&u.name, &if u.temperature > 0 { format!("{}°", u.temperature) } else { String::new() }, true),
        None => b.title("Processor", "", false),
    }
    b.graph(vec![(list(&s.past.gpu), theme::VIOLET), (list(&s.past.cpu), theme::BLUE)], 100.0);
    b.space(2.0);
    if let Some(u) = &y.gpu {
        b.gauge("load", "Graphics", &percent(u.load), u.load as f32 / 100.0);
    }
    if let Some(u) = y.card() {
        b.gauge("vram", "Video memory", &format!("{} of {} GB", gb(u.used, 1), gb(u.total, 0)), u.used as f32 / u.total.max(1) as f32);
    }
    b.gauge("cpu", "Processor", &percent(y.cpu), y.cpu as f32 / 100.0);
    b.gauge("ram", "Memory", &format!("{} of {} GB", gb(y.ram, 1), gb(y.ram_total, 0)), y.ram as f32 / y.ram_total.max(1) as f32);
    if !c.services.is_empty() {
        b.space(3.0);
        b.section("Local services", "", false);
        for (i, v) in c.services.iter().enumerate() {
            let on = s.services.get(i) == Some(&true);
            let does = if on { &v.stop } else { &v.start };
            let button = (!does.is_empty()).then_some((if on { "Stop" } else { "Start" }, Act::Service(i, !on)));
            b.row(Row {
                button,
                ..Row::new(&v.name).dot(if on { Dot::Ink(theme::OK) } else { Dot::Idle }).end(if on { "Running" } else { "Off" })
            });
        }
    }
    b.section(&format!("On for {}", uptime(y.uptime)), "", false);
    b.space(-6.0);
    b.finish()
}

fn network(g: &Gfx, theme: Theme, s: &State) -> Page {
    let mut b = Builder::panel(g, theme, 320.0);
    let n = &s.network;
    let list = |v: &std::collections::VecDeque<f32>| v.iter().copied().collect::<Vec<_>>();
    b.title(if n.on { &n.name } else { "Offline" }, &if n.on && n.mbps > 0 { format!("{} Mbps", n.mbps) } else { String::new() }, true);
    b.graph(vec![(list(&s.past.down), theme::BLUE), (list(&s.past.up), theme::PINK)], 200.0 * 1024.0);
    b.space(9.0);
    for (label, value, ink) in [("Download", n.down, theme::BLUE), ("Upload", n.up, theme::PINK)] {
        b.row(Row { digits: true, ..Row::new(label).dot(Dot::Ink(ink)).end(format!("{}B/s", rate(value))) });
    }
    b.section(words::THIS, &n.ip, true);
    if s.tailnet.installed {
        b.space(-10.0);
        b.section("Tailscale", if s.tailnet.on { &s.tailnet.ip } else { "Off" }, true);
    }
    b.space(-6.0);
    b.buttons(vec![("Network Settings".into(), settings("network"))]);
    b.finish()
}

fn battery(g: &Gfx, theme: Theme, s: &State) -> Page {
    let mut b = Builder::panel(g, theme, 296.0);
    if let Some(v) = s.battery {
        b.title("Battery", if v.charging { "Plugged in" } else { "" }, false);
        let left = v.minutes_left.filter(|_| !v.charging).map(|m| format!("{} left", uptime(m as u64)));
        b.gauge("battery", left.as_deref().unwrap_or("Charge"), &percent(v.percent), v.percent as f32 / 100.0);
    }
    b.buttons(vec![("Power Settings".into(), settings("powersleep"))]);
    b.finish()
}

fn sound(g: &Gfx, theme: Theme, s: &State, l: &Local) -> Page {
    let mut b = Builder::panel(g, theme, 320.0);
    let v = &s.sound;
    b.title("Sound", &if v.muted { "Muted".into() } else { v.level.to_string() }, true);
    b.space(10.0);
    let r = Rect::new(b.pad, b.y, b.inner() - 40.0, 32.0);
    b.meter("volume", r, if v.muted { 0.0 } else { v.level as f32 / 100.0 }, true);
    b.hit(r, 10.0, Act::Volume);
    let m = Rect::new(b.w - b.pad - 32.0, b.y, 32.0, 32.0);
    b.button(m, 10.0, Act::Mute);
    let svg = crate::draw::icon::speaker(if v.muted { 0 } else { v.level }, v.muted);
    b.draw(move |p| p.icon(&svg, m.x + 7.0, m.y + 7.0, 18.0, TEXT));
    b.y += 32.0;
    b.section("Output", "", false);
    b.row(Row::new(&v.device).dot(Dot::Ink(theme::OK)));
    if s.media.is_some() {
        b.space(4.0);
        b.rule();
        b.space(8.0);
        song(&mut b, s, l);
    }
    b.buttons(vec![("Sound Settings".into(), settings("sound"))]);
    b.finish()
}

/// A tiny desktop with the material laid over it.
fn swatch(b: &mut Builder, r: Rect, m: Material, on: bool) {
    b.draw(move |p| {
        let small = Rect::new(r.x + 12.0, r.y + 17.0, r.w - 24.0, r.h - 25.0);
        p.fill(r, 10.0, Ink::hex(0x1B2350));
        // A little aurora, kept inside the rounded corners by staying small.
        for (x, y, size, ink) in [(0.24, 0.62, 19.0f32, 0x7B3FE4), (0.72, 0.36, 18.0, 0x2F8CFF), (0.60, 0.68, 14.0, 0xF08CC0)] {
            p.ball(
                r.x + r.w * x,
                r.y + r.h * y,
                size.min(r.h * 0.36),
                (0.0, 0.0),
                &[(0.0, Ink::hex(ink)), (0.75, Ink::hex(ink).a(0.0)), (1.0, Ink::hex(ink).a(0.0))],
            );
        }
        let (bar, card, edge) = match m {
            Material::Obsidian => (Ink::BLACK, Ink::hex(0x0E0F13), 0.16),
            Material::Frosted => (Ink::hex(0xB9C2E8).a(0.42), Ink::hex(0xB9C2E8).a(0.42), 0.5),
            Material::Clear => (Ink::BLACK.a(0.10), Ink::WHITE.a(0.10), 0.72),
        };
        p.fill(Rect::new(r.x + 4.0, r.y + 4.0, r.w - 8.0, 7.0), 3.5, bar);
        p.fill(small, 6.0, card);
        p.edge(small, 6.0, 1.0, Ink::WHITE.a(edge));
        for (i, w) in [0.62, 0.4].into_iter().enumerate() {
            p.fill(
                Rect::new(small.x + 7.0, small.y + 7.0 + i as f32 * 7.0, (small.w - 14.0) * w, 2.0),
                1.0,
                Ink::WHITE.a(0.8 - i as f32 * 0.3),
            );
        }
        if on {
            p.edge(r.inset(-3.0), 13.0, 2.0, Ink::WHITE);
        } else {
            p.edge(r, 10.0, 1.0, Ink::WHITE.a(0.16));
        }
    });
}

fn control(g: &Gfx, theme: Theme, c: &Config, l: &Local) -> Page {
    let mut b = Builder::panel(g, theme, 336.0);
    let on = |v: bool| if v { "On" } else { "Off" };
    let tiles = [
        ("awake", "Keep Awake", on(l.awake), Act::Awake, Some(l.awake)),
        ("startup", "Open at Login", on(l.at_login), Act::OpenAtLogin, Some(l.at_login)),
        ("displays", "All Displays", if c.all_displays { "On" } else { "Main only" }, Act::AllDisplays, Some(c.all_displays)),
        ("shot", "Screenshot", "Select an area", Act::Keys(words::SHOT.into()), None),
        ("project", "Displays", words::DISPLAYS, words::displays(), None),
        ("lock", "Lock Screen", words::LOCK_KEYS, Act::Power(Power::Lock), None),
    ];
    let w = (b.inner() - 8.0) / 2.0;
    let dim = theme.dim();
    let top = b.y;
    for (i, (glyph, label, state, act, checked)) in tiles.into_iter().enumerate() {
        let r = Rect::new(b.pad + (i % 2) as f32 * (w + 8.0), top + (i / 2) as f32 * 59.0, w, 51.0);
        b.button(r, 14.0, act);
        let lit = checked == Some(true);
        b.draw(move |p| p.dot(r.x + 25.0, r.middle(), 15.0, if lit { TEXT } else { Ink::WHITE.a(0.12) }));
        b.glyph(glyph, r.x + 16.0, r.middle() - 9.0, 18.0, if lit { Ink::hex(0x0B0C10) } else { TEXT });
        b.text(label, Style::new(125, 520), r.x + 49.0, r.middle() - 8.0, w - 55.0, TEXT);
        b.text(state, Style::new(115, 430), r.x + 49.0, r.middle() + 9.0, w - 55.0, dim);
    }
    b.y = top + 3.0 * 59.0 - 8.0;

    b.section("Material", "", false);
    b.space(3.0);
    let w = (b.inner() - 24.0) / 3.0;
    for (i, (m, label)) in Material::ALL.into_iter().enumerate() {
        let r = Rect::new(b.pad + i as f32 * (w + 12.0), b.y, w, 58.0);
        let chosen = c.material == m;
        b.hit(Rect { h: 80.0, ..r }.inset(-3.0), 13.0, Act::Material(m));
        swatch(&mut b, r, m, chosen);
        let t = g.text(label, Style::new(120, if chosen { 600 } else { 460 }), w);
        let soft = theme.soft();
        b.draw(move |p| p.text(&t, r.x + (r.w - t.w) / 2.0, r.y + 69.0, if chosen { TEXT } else { soft }));
    }
    b.y += 78.0;

    b.section("Light", "", false);
    b.choices(Light::ALL.into_iter().map(|(v, label)| (label, Act::Light(v), c.light == v)).collect());
    b.buttons(vec![("All Settings…".into(), Act::Settings(Do::Open))]);
    b.finish()
}

fn calendar(g: &Gfx, theme: Theme, l: &Local) -> Page {
    let mut b = Builder::panel(g, theme, 300.0);
    let dim = theme.dim();
    // "20:21" with small seconds, or "8:21" with a small "PM".
    let (time, half) = l.time.split_once(' ').unwrap_or((&l.time, ""));
    let small = if half.is_empty() { format!(":{:02}", l.now.wSecond) } else { half.to_string() };
    let w = b.text(time, Style::new(460, 320), b.pad - 2.0, b.y + 17.0, 200.0, TEXT);
    b.text(&small, Style::new(170, 420), b.pad + w + 5.0, b.y + 28.0, 60.0, dim);
    b.y += 44.0;
    b.text(&l.long_date, BODY, b.pad, b.y + 7.0, b.inner(), dim);
    b.y += 22.0;
    b.rule();
    b.space(5.0);

    let (year, month) = shift_month(l.now.wYear as i32, l.now.wMonth as i32, l.month);
    let middle = b.y + 13.0;
    b.text(&l.month_name, Style::new(130, 620), b.pad, middle, 160.0, TEXT);
    let right = b.w - b.pad;
    for (r, glyph, by) in
        [(Rect::new(right - 26.0, b.y, 26.0, 26.0), "forward", 1), (Rect::new(right - 104.0, b.y, 26.0, 26.0), "back", -1)]
    {
        b.hit(r, 8.0, Act::Month(by));
        b.glyph(glyph, r.x + 5.0, r.y + 5.0, 16.0, theme.soft());
    }
    let today = Rect::new(right - 76.0, b.y, 48.0, 26.0);
    b.hit(today, 8.0, Act::Month(0));
    let t = g.text("Today", Style::new(120, 500), 48.0);
    let soft = theme.soft();
    b.draw(move |p| p.text(&t, today.x + (48.0 - t.w) / 2.0, today.middle(), soft));
    b.y += 34.0;

    let cell = b.inner() / 7.0;
    let centred = |b: &mut Builder, text: &str, style: Style, col: i32, middle: f32, ink: Ink| {
        let t = b.g.text(text, style, cell);
        let x = b.pad + cell * (col as f32 + 0.5) - t.w / 2.0;
        b.draw(move |p| p.text(&t, x, middle, ink));
    };
    for (i, name) in l.weekdays.iter().enumerate() {
        let y = b.y + 9.0;
        centred(&mut b, name, Style::new(110, 500), i as i32, y, dim);
    }
    b.y += 22.0;
    let (lead, days) = month_shape(year, month);
    let (py, pm) = shift_month(year, month, -1);
    let before = month_shape(py, pm).1;
    let weeks = (lead + days + 6) / 7;
    for i in 0..weeks * 7 {
        let day = i - lead + 1;
        let (col, y) = (i % 7, b.y + (i / 7) as f32 * 32.0 + 16.0);
        let (shown, inside) = if day < 1 {
            (before + day, false)
        } else if day > days {
            (day - days, false)
        } else {
            (day, true)
        };
        let now = inside && l.month == 0 && day == l.now.wDay as i32;
        if now {
            let r = Rect::new(b.pad + cell * (col as f32 + 0.5) - 15.0, y - 15.0, 30.0, 30.0);
            b.draw(move |p| p.fill(r, 10.0, TEXT));
        }
        let ink = if now {
            Ink::hex(0x0B0C10)
        } else if !inside {
            dim.dim(0.5)
        } else if col > 4 {
            soft
        } else {
            TEXT
        };
        centred(&mut b, &shown.to_string(), Style::new(125, if now { 650 } else { 470 }), col, y, ink);
    }
    b.y += weeks as f32 * 32.0 - 4.0;
    b.finish()
}
