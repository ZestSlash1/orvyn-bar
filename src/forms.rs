//! How the settings window looks: its tabs, its lists and the lines a person types into. What they do is in `settings`.
use crate::act::Act;
use crate::config::{AppEntry, Config, Light, Material};
use crate::draw::{icon, Gfx, Ink, Rect, Style};
use crate::menus::{self, Entry};
use crate::page::{Area, Builder, Dot, Page, BODY};
use crate::panels::Local;
use crate::settings::{lacks, list, own, text, Do, Editor, Kind, Line, Place, Tab};
use crate::state::State;
use crate::theme::{self, Theme, TEXT};
use serde_json::{Map, Value};

const WIDTH: f32 = 484.0;
const SMALL: Style = Style::new(115, 440);
const NAME: Style = Style::new(130, 520);
/// Where a line's place to write in begins, from the left edge of the content.
const LABEL: f32 = 104.0;
/// More apps than this are only found by typing.
const MANY: usize = 40;

pub fn build(g: &Gfx, theme: Theme, s: &State, c: &Config, l: &Local, v: &Value) -> Page {
    let (mut b, e) = (Builder::panel(g, theme, WIDTH), &l.editor);
    if v["unreadable"] == true {
        b.title("Settings", "", false);
        b.space(6.0);
        words(&mut b, "There is a mistake in your settings file, so the bar runs on its defaults and leaves the file alone.");
        words(&mut b, "Once the file is right again, this window works too.");
        b.buttons(vec![("Open the File".into(), Act::EditSettings)]);
        return b.finish();
    }
    match &e.place {
        Place::List => {
            b.choices(Tab::ALL.into_iter().map(|(t, label)| (label, go(Do::Tab(t)), t == e.tab)).collect());
            b.space(10.0);
            match e.tab {
                Tab::General => general(&mut b, c, l),
                Tab::Menus => programs(&mut b, s, c, e, v),
                tab => entries(&mut b, tab, s, l, v),
            }
        }
        Place::Find => find(&mut b, e, l, v),
        Place::Item(at) => item(&mut b, e, *at, s, v),
        Place::Program(exe) => program(&mut b, exe, e, c, l, v),
        Place::Entry(exe, ..) => entry(&mut b, exe, e, c),
    }
    b.finish()
}

fn go(d: Do) -> Act {
    Act::Settings(d)
}

/// A sentence or two, over two lines if it needs them.
fn words(b: &mut Builder, text: &str) {
    let soft = b.theme.soft();
    for t in b.g.two_lines(text, BODY, b.inner()) {
        let (x, y) = (b.pad, b.y + 10.0);
        b.draw(move |p| p.text(&t, x, y, soft));
        b.y += 19.0;
    }
    b.y += 6.0;
}

/// The way back, and what the page is about.
fn head(b: &mut Builder, title: &str, from: &str) {
    let dim = b.theme.dim();
    let t = b.g.text(from, Style::new(125, 500), 130.0);
    let r = Rect::new(b.pad - 6.0, b.y - 4.0, t.w + 30.0, 28.0);
    b.hit(r, 9.0, go(Do::Back));
    b.glyph("back", r.x + 3.0, r.middle() - 8.0, 16.0, dim);
    b.draw(move |p| p.text(&t, r.x + 20.0, r.middle(), dim));
    let x = r.x + r.w + 10.0;
    let t = b.g.text(title, Style::new(135, 620), b.w - 2.0 * x);
    // In the middle, as far as the way back leaves room for it.
    let at = (b.w - t.w) / 2.0;
    b.draw(move |p| p.text(&t, at, r.middle(), TEXT));
    b.y += 34.0;
}

/// Something that is on or off.
pub fn switch(b: &mut Builder, label: &str, about: &str, on: bool, act: Act) {
    let r = Rect::new(6.0, b.y, b.w - 12.0, 46.0);
    b.hit(r, 12.0, act);
    let dim = b.theme.dim();
    b.text(label, NAME, b.pad, r.middle() - 8.0, b.inner() - 56.0, TEXT);
    b.text(about, SMALL, b.pad, r.middle() + 9.0, b.inner() - 56.0, dim);
    let s = Rect::new(b.w - b.pad - 36.0, r.middle() - 10.5, 36.0, 21.0);
    b.draw(move |p| {
        let (track, knob) = if on { (TEXT, Ink::hex(0x0B0C10)) } else { (Ink::WHITE.a(0.13), Ink::WHITE.a(0.78)) };
        p.fill(s, 10.5, track);
        if !on {
            p.edge(s, 10.5, 1.0, Ink::WHITE.a(0.14));
        }
        p.dot(if on { s.x + s.w - 10.5 } else { s.x + 10.5 }, s.middle(), 7.5, knob);
    });
    b.y += 46.0;
}

fn general(b: &mut Builder, c: &Config, l: &Local) {
    b.y -= 4.0;
    switch(b, "Open at login", "Start Orvyn Bar when you sign in", l.at_login, Act::OpenAtLogin);
    switch(b, "All displays", "A bar on every display, not only on the main one", c.all_displays, Act::AllDisplays);
    switch(b, "Claude Code", "Show the sessions that are at work, if you use it", c.claude, go(Do::Claude));
    b.section("Material", "", false);
    b.choices(Material::ALL.into_iter().map(|(v, label)| (label, Act::Material(v), c.material == v)).collect());
    b.section("Light", "", false);
    b.choices(Light::ALL.into_iter().map(|(v, label)| (label, Act::Light(v), c.light == v)).collect());
    b.space(4.0);
    b.buttons(vec![("Open the Settings File".into(), Act::EditSettings)]);
}

/// An app's picture, or its first letter.
fn picture(b: &mut Builder, app: &AppEntry, x: f32, middle: f32, size: f32, ink: Ink) {
    if let Some(svg) = icon::app(app) {
        return b.draw(move |p| p.icon(&svg, x, middle - size / 2.0, size, ink));
    }
    let letter = app.name.chars().next().unwrap_or('?').to_uppercase().to_string();
    let t = b.g.text(&letter, Style::new((size * 6.0) as u16, 650), size);
    let r = Rect::new(x, middle - size / 2.0, size, size).inset(size * 0.1);
    b.draw(move |p| {
        p.edge(r, r.w * 0.3, 1.4, ink);
        p.text(&t, r.x + (r.w - t.w) / 2.0, middle, ink);
    });
}

fn app_of(v: &Value) -> AppEntry {
    let of = |key: &str| text(v, key).to_string();
    AppEntry { name: of("name"), exe: of("exe").to_lowercase(), icon: of("icon"), ..Default::default() }
}

/// How a server or service is doing, from the last look at it.
fn health(tab: Tab, v: &Value, s: &State) -> (Dot, String) {
    let (name, port) = (text(v, "name"), v["port"].as_u64().unwrap_or(0));
    let config = crate::config::get();
    if tab == Tab::Services {
        let on = config.services.iter().position(|o| o.port as u64 == port && o.name == name).and_then(|i| s.services.get(i));
        return match on {
            Some(true) => (Dot::Ink(theme::OK), "Running".into()),
            Some(false) => (Dot::Idle, "Not running".into()),
            None => (Dot::Idle, String::new()),
        };
    }
    match s.servers.iter().find(|o| o.name == name).map(|o| (o.up, o.ms)) {
        Some((Some(false), _)) => (Dot::Glow(theme::BAD), "Not answering".into()),
        Some((_, Some(ms))) => (Dot::Ink(theme::OK), format!("{ms} ms")),
        _ => (Dot::Ink(theme::WAIT), "Checking".into()),
    }
}

fn dot(b: &mut Builder, d: Dot, x: f32, y: f32) {
    b.draw(move |p| match d {
        Dot::Idle => p.dot(x, y, 3.5, Ink::WHITE.a(0.26)),
        Dot::Ink(c) => p.dot(x, y, 3.5, c),
        Dot::Glow(c) => {
            p.dot(x, y, 7.5, c.a(0.12));
            p.dot(x, y, 5.5, c.a(0.22));
            p.dot(x, y, 3.5, c);
        }
    });
}

/// How high a list may be, so the whole window fits on the display.
fn tallest(l: &Local, rest: f32) -> f32 {
    (l.tallest - rest - 28.0).clamp(120.0, 430.0)
}

/// The apps, servers or services.
fn entries(b: &mut Builder, tab: Tab, s: &State, l: &Local, v: &Value) {
    let (key, about, add) = match tab {
        Tab::Apps => ("apps", "The apps you go to most, each one click away on the bar.", "Add an App…"),
        Tab::Servers => ("servers", "Add a server or website, and the bar tells you when it stops answering.", "Add a Server…"),
        _ => (
            "services",
            "Programs on this computer that listen on a port, such as a database. See whether they run, and start them from the bar.",
            "Add a Service…",
        ),
    };
    let all = list(v, key);
    if all.is_empty() {
        b.space(6.0);
        words(b, about);
    }
    b.scrolling(tallest(l, 34.0 + 10.0 + 41.0), |b| {
        for (i, e) in all.iter().enumerate() {
            entry_row(b, tab, i, all.len(), e, s);
        }
    });
    b.buttons(vec![(add.into(), go(Do::Add))]);
}

fn entry_row(b: &mut Builder, tab: Tab, i: usize, n: usize, e: &Value, s: &State) {
    let r = Rect::new(6.0, b.y, b.w - 12.0, 44.0);
    let (middle, dim) = (r.middle(), b.theme.dim());
    b.hit(r, 12.0, go(Do::Show(i)));
    let mut right = r.x + r.w - 8.0;
    for (glyph, up, can) in [("down", false, i + 1 < n), ("up", true, i > 0)] {
        let a = Rect::new(right - 26.0, middle - 13.0, 26.0, 26.0);
        if can {
            b.hit(a, 8.0, go(Do::Move(i, up)));
        }
        b.glyph(glyph, a.x + 5.0, a.y + 5.0, 16.0, if can { dim } else { dim.dim(0.28) });
        right -= 27.0;
    }
    right -= 8.0;
    let port = e["port"].as_u64().unwrap_or(0);
    let below = match tab {
        Tab::Apps => text(e, "exe").trim_end_matches('_').to_string(),
        Tab::Servers if port > 0 => format!("{}:{port}", text(e, "host")),
        Tab::Servers => text(e, "host").to_string(),
        _ => format!("Port {port}"),
    };
    let missing = lacks(tab, e);
    let x = if tab == Tab::Apps {
        picture(b, &app_of(e), b.pad, middle, 20.0, TEXT);
        b.pad + 32.0
    } else {
        let (lamp, end) = if missing.is_some() { (Dot::Idle, String::new()) } else { health(tab, e, s) };
        dot(b, lamp, b.pad + 4.0, middle);
        let style = if end.ends_with(" ms") { Style::mono(110) } else { SMALL };
        right -= b.text_end(&end, style, right, middle, 130.0, dim) + 12.0;
        b.pad + 20.0
    };
    let name = Some(text(e, "name")).filter(|n| !n.is_empty()).unwrap_or("Without a name");
    b.text(name, NAME, x, middle - 8.0, right - x, TEXT);
    match missing {
        Some(why) => b.text(why, SMALL, x, middle + 9.0, right - x, theme::WAIT),
        None => b.text(&below, SMALL, x, middle + 9.0, right - x, dim),
    };
    b.y += 44.0;
}

// ---------- Writing ----------
/// The letters on show in a field, from the first one that fits, and how far the caret and the selection are along.
struct Shown {
    text: String,
    caret: f32,
    marked: (f32, f32),
}

fn measure(g: &Gfx, text: &str) -> f32 {
    if text.is_empty() {
        0.0
    } else {
        g.text(text, BODY, 20_000.0).w
    }
}

/// The steps a caret can stand on from `from` on, each with its distance, until `room` is used up.
fn steps(g: &Gfx, text: &str, from: usize, room: f32) -> Vec<(usize, f32)> {
    let ends = text[from..].char_indices().map(|(i, c)| from + i + c.len_utf8());
    let mut all = vec![(from, 0.0)];
    for end in ends {
        let w = measure(g, &text[from..end]);
        if w > room {
            break;
        }
        all.push((end, w));
    }
    all
}

fn shown(g: &Gfx, l: &Line, room: f32) -> Shown {
    let (all, caret, marked) = (l.field.text(), l.field.caret(), l.field.selection());
    let mut from = l.from.get().min(caret);
    while !all.is_char_boundary(from) {
        from -= 1;
    }
    while measure(g, &all[from..caret]) > room {
        from += all[from..].chars().next().map_or(1, char::len_utf8);
    }
    // Letters taken away at the end leave room for the ones before.
    while let Some(c) = all[..from].chars().next_back() {
        if measure(g, &all[from - c.len_utf8()..]) > room {
            break;
        }
        from -= c.len_utf8();
    }
    l.from.set(from);
    let to = steps(g, all, from, room).last().map_or(from, |s| s.0);
    let along = |i: usize| measure(g, &all[from..i.clamp(from, to)]);
    Shown { text: all[from..to].to_string(), caret: along(caret), marked: (along(marked.start), along(marked.end)) }
}

/// The place between two letters that is nearest to `x`, counted from the left edge of the field.
pub fn letter_at(g: &Gfx, l: &Line, x: f32) -> usize {
    let all = steps(g, l.field.text(), l.from.get(), x.max(0.0) + 40.0);
    all.iter().min_by(|a, b| (a.1 - x).abs().total_cmp(&(b.1 - x).abs())).map_or(0, |s| s.0)
}

/// The place to write in. `glyph` stands at its start.
fn field(b: &mut Builder, i: usize, l: &Line, r: Rect, focus: bool, glyph: Option<&'static str>) {
    b.draw(move |p| {
        p.fill(r, 9.0, Ink::BLACK.a(0.26));
        if focus {
            p.edge(r.inset(-2.5), 11.5, 2.5, theme::BLUE.a(0.28));
            p.edge(r, 9.0, 1.0, theme::BLUE.a(0.95));
        } else {
            p.edge(r, 9.0, 1.0, Ink::WHITE.a(0.11));
        }
    });
    b.hit(r, 9.0, go(Do::Field(i)));
    let (dim, middle) = (b.theme.dim(), r.middle());
    let mut t = Rect::new(r.x + 10.0, r.y, r.w - 20.0, r.h);
    if let Some(name) = glyph {
        b.glyph(name, r.x + 8.0, middle - 8.0, 16.0, dim);
        t = Rect::new(t.x + 19.0, t.y, t.w - 19.0, t.h);
    }
    if l.kind == Kind::Keys {
        let (say, ink) = if focus {
            (l.hint.to_string(), theme::BLUE)
        } else if l.field.is_empty() {
            ("Press here, then the keys".into(), dim.dim(0.7))
        } else {
            (menus::pretty(l.text()), TEXT)
        };
        b.text(&say, BODY, t.x, middle, t.w, ink);
        return;
    }
    let mut caret = None;
    if focus {
        let s = shown(b.g, l, t.w);
        if s.marked.1 > s.marked.0 {
            let m = Rect::new(t.x + s.marked.0, r.y + 6.0, s.marked.1 - s.marked.0, r.h - 12.0);
            b.draw(move |p| p.fill(m, 3.0, theme::BLUE.a(0.38)));
        }
        caret = Some(Rect::new(t.x + s.caret - 0.75, r.y + 6.5, 1.5, r.h - 13.0));
        let letters = b.g.text(&s.text, BODY, 20_000.0);
        b.draw(move |p| p.text(&letters, t.x, middle, TEXT));
    } else {
        l.from.set(0);
        b.text(l.field.text(), BODY, t.x, middle, t.w, TEXT);
    }
    if l.field.is_empty() {
        b.text(l.hint, BODY, t.x, middle, t.w, dim.dim(0.62));
    }
    b.areas.push(Area { line: i, r: t, caret });
}

fn lines(b: &mut Builder, e: &Editor, only: impl Fn(&Line) -> bool) {
    for (i, l) in e.lines.iter().enumerate().filter(|(_, l)| only(l)) {
        let soft = b.theme.soft();
        let r = Rect::new(b.pad + LABEL, b.y, b.inner() - LABEL, 32.0);
        b.text(l.label, BODY, b.pad, r.middle(), LABEL - 10.0, soft);
        field(b, i, l, r, e.focus == Some(i), None);
        b.y += 40.0;
    }
}

/// "Remove" and "Done" under what was filled in.
fn end(b: &mut Builder, e: &Editor) {
    b.space(4.0);
    let w = (b.inner() - 8.0) / 2.0;
    let all = [
        (
            if e.is_new() {
                "Cancel"
            } else if e.sure {
                "Click Again to Remove"
            } else {
                "Remove"
            },
            Do::Remove,
            e.sure,
            e.is_new(),
        ),
        ("Done", Do::Back, false, true),
    ];
    for (i, (label, act, hot, plain)) in all.into_iter().enumerate() {
        let r = Rect::new(b.pad + i as f32 * (w + 8.0), b.y, w, 30.0);
        if hot {
            b.draw(move |p| p.fill(r, 9.0, Ink::hex(0xF43F5E).a(0.26)));
        }
        b.button(r, 9.0, go(act));
        let t = b.g.text(label, Style::new(125, 520), w - 12.0);
        let ink = if plain { TEXT } else { theme::BAD };
        b.draw(move |p| p.text(&t, r.x + (r.w - t.w) / 2.0, r.middle(), ink));
    }
    b.y += 30.0;
}

fn item(b: &mut Builder, e: &Editor, at: Option<usize>, s: &State, v: &Value) {
    let (key, one, all) = match e.tab {
        Tab::Apps => ("apps", "New App", "Apps"),
        Tab::Servers => ("servers", "New Server", "Servers"),
        _ => ("services", "New Service", "Services"),
    };
    let now = at.and_then(|i| list(v, key).get(i));
    let name = now.map(|n| text(n, "name")).filter(|n| !n.is_empty()).unwrap_or(one);
    head(b, name, all);
    b.space(4.0);
    lines(b, e, |_| true);
    if let Some(now) = now.filter(|n| e.tab != Tab::Apps && lacks(e.tab, n).is_none()) {
        let (lamp, say) = health(e.tab, now, s);
        let say = match say.strip_suffix(" ms") {
            Some(ms) => format!("Answers in {ms} ms"),
            None => say,
        };
        let soft = b.theme.soft();
        dot(b, lamp, b.pad + LABEL + 5.0, b.y + 8.0);
        b.text(&say, SMALL, b.pad + LABEL + 17.0, b.y + 8.0, 200.0, soft);
        b.y += 24.0;
    }
    if let Some(now) = now.filter(|_| e.tab == Tab::Apps) {
        glyphs(b, now);
    }
    end(b, e);
}

/// Every built-in picture, after the one that the bar would choose.
fn glyphs(b: &mut Builder, now: &Value) {
    b.y -= 6.0;
    b.section("Picture", "", false);
    b.space(3.0);
    let app = app_of(now);
    let free = AppEntry { icon: String::new(), ..app.clone() };
    let (across, soft) = (13, b.theme.soft());
    let side = b.inner() / across as f32;
    let top = b.y;
    let left = b.pad;
    let cell = move |n: usize| Rect::new(left + (n % across) as f32 * side, top + (n / across) as f32 * side, side, side).inset(2.0);
    let mark = |b: &mut Builder, r: Rect, on: bool| {
        if on {
            b.draw(move |p| {
                p.fill(r, 9.0, Ink::WHITE.a(0.17));
                p.edge(r, 9.0, 1.0, Ink::WHITE.a(0.34));
            });
        }
    };
    let known = icon::for_apps().any(|(name, _)| name == app.icon);
    let own = !known && !app.icon.is_empty();
    let first = cell(0);
    mark(b, first, app.icon.is_empty());
    b.hit(first, 9.0, go(Do::Glyph("")));
    picture(b, &free, first.x + first.w / 2.0 - 9.0, first.middle() - 4.0, 16.0, TEXT);
    let t = b.g.text("Auto", Style::new(90, 520), side);
    b.draw(move |p| p.text(&t, first.x + (first.w - t.w) / 2.0, first.y + first.h - 7.0, soft));
    let mut n = 1;
    if own {
        let r = cell(n);
        mark(b, r, true);
        picture(b, &app, r.x + r.w / 2.0 - 9.0, r.middle(), 18.0, TEXT);
        n += 1;
    }
    for (name, svg) in icon::for_apps() {
        let (r, on) = (cell(n), name == app.icon);
        mark(b, r, on);
        b.hit(r, 9.0, go(Do::Glyph(name)));
        b.draw(move |p| p.icon(svg, r.x + r.w / 2.0 - 9.0, r.middle() - 9.0, 18.0, if on { TEXT } else { soft }));
        n += 1;
    }
    b.y = top + n.div_ceil(across) as f32 * side + 8.0;
}

/// The apps on this computer, to choose one from.
fn find(b: &mut Builder, e: &Editor, l: &Local, v: &Value) {
    head(b, "Add an App", "Apps");
    b.space(2.0);
    let r = Rect::new(b.pad, b.y, b.inner(), 34.0);
    if let Some(line) = e.lines.first() {
        field(b, 0, line, r, e.focus == Some(0), Some("search"));
    }
    b.y += 42.0;
    let all = e.matches(v);
    let (dim, typed) = (b.theme.dim(), e.lines.first().map_or("", Line::text));
    let high = tallest(l, 34.0 + 44.0 + 41.0).min(340.0);
    b.scrolling(high, |b| {
        for a in all.iter().take(MANY) {
            let r = Rect::new(6.0, b.y, b.w - 12.0, 34.0);
            b.hit(r, 11.0, go(Do::Take(Box::new((*a).clone()))));
            picture(b, a, b.pad + 2.0, r.middle(), 18.0, TEXT);
            b.text(&a.name, NAME, b.pad + 32.0, r.middle(), b.inner() - 40.0, TEXT);
            b.y += 34.0;
        }
        let say = if e.found.is_none() {
            "Looking for your apps…".to_string()
        } else if all.is_empty() && !typed.is_empty() {
            format!("No app here is called “{typed}”.")
        } else if all.len() > MANY {
            format!("And {} more. Type a name to find them.", all.len() - MANY)
        } else {
            String::new()
        };
        if !say.is_empty() {
            b.text(&say, BODY, b.pad + 2.0, b.y + 15.0, b.inner(), dim);
            b.y += 30.0;
        }
        // The same height while the list gets shorter, so the window does not jump with every letter.
        b.y = b.y.max(high);
    });
    b.buttons(vec![("Something Else…".into(), go(Do::Blank))]);
}

// ---------- Menus ----------
/// What a program is called: as on the bar, or as its own file says.
fn name_of(exe: &str, e: &Editor, c: &Config) -> String {
    let same = |name: &str| name.eq_ignore_ascii_case(exe);
    let shown = c.apps.iter().find(|a| same(&a.exe)).map(|a| a.name.clone());
    let open = || e.programs.iter().find(|(p, _)| same(p)).map(|(_, name)| name.clone());
    shown.or_else(open).filter(|n| !n.is_empty()).unwrap_or_else(|| {
        let stem = exe.trim_end_matches(".exe").rsplit('.').next().unwrap_or(exe);
        let mut letters = stem.chars();
        letters.next().map(|f| f.to_uppercase().collect::<String>() + letters.as_str()).unwrap_or_default()
    })
}

/// The programs whose menus can be changed: the ones with a window, the ones on the bar and the ones in the file.
fn programs(b: &mut Builder, s: &State, c: &Config, e: &Editor, v: &Value) {
    let mut all: Vec<String> = Vec::new();
    let mine = v["menus"].as_object().into_iter().flat_map(Map::keys).cloned();
    let open = e.programs.iter().map(|(exe, _)| exe.clone());
    // A Store app is on the bar by the name of its folder, but its menus go by its program. So it has to be open.
    let kept = c.apps.iter().map(|a| a.exe.clone()).filter(|exe| !exe.ends_with('_'));
    let front = Some(s.app.0.clone()).filter(|exe| !exe.is_empty());
    for exe in mine.chain(front).chain(open).chain(kept) {
        if !all.iter().any(|o| o.eq_ignore_ascii_case(&exe)) && !exe.is_empty() {
            all.push(exe);
        }
    }
    words(
        b,
        if cfg!(windows) {
            "The menus beside an app's name press that app's own shortcuts. Choose an app to change its menus or add one."
        } else {
            "The bar shows an app's real menus once you allow it to. Until then, it shows the ones that you add here."
        },
    );
    let dim = b.theme.dim();
    b.scrolling(340.0, |b| {
        for exe in all {
            let r = Rect::new(6.0, b.y, b.w - 12.0, 36.0);
            let name = name_of(&exe, e, c);
            b.hit(r, 11.0, go(Do::Program(exe.clone())));
            let app = c.apps.iter().find(|a| a.exe.eq_ignore_ascii_case(&exe)).cloned();
            let app = app.unwrap_or(AppEntry { name: name.clone(), exe: exe.to_lowercase(), ..Default::default() });
            picture(b, &app, b.pad + 2.0, r.middle(), 18.0, TEXT);
            b.glyph("forward", b.w - b.pad - 15.0, r.middle() - 8.0, 16.0, dim);
            let end = match own(v, &exe).map_or(0, Map::len) {
                0 => String::new(),
                1 => "1 menu of your own".into(),
                n => format!("{n} menus of your own"),
            };
            let used = b.text_end(&end, SMALL, b.w - b.pad - 22.0, r.middle(), 160.0, dim);
            b.text(&name, NAME, b.pad + 32.0, r.middle(), b.inner() - 70.0 - used, TEXT);
            b.y += 36.0;
        }
    });
}

fn program(b: &mut Builder, exe: &str, e: &Editor, c: &Config, l: &Local, v: &Value) {
    head(b, &name_of(exe, e, c), "Menus");
    let all = menus::for_app(exe, v["menus"].as_object().unwrap_or(&Map::new()));
    if all.is_empty() {
        b.space(4.0);
        words(b, "No menus yet. Each entry presses a shortcut of the app, or does something with its window.");
    }
    let mine = own(v, exe);
    let (dim, last) = (b.theme.dim(), all.last().map_or("File".to_string(), |m| m.title.clone()));
    b.scrolling(tallest(l, 34.0 + 41.0), |b| {
        b.y -= 8.0;
        for menu in all {
            let changed = mine.is_some_and(|m| m.contains_key(&menu.title));
            b.section(&menu.title, if changed { "Yours" } else { "" }, false);
            for entry in menu.entries {
                let Entry::Item { label, act } = entry else {
                    b.rule();
                    continue;
                };
                let end = match &act {
                    Act::Keys(combo) => menus::pretty(combo),
                    _ => "Window".into(),
                };
                let r = Rect::new(6.0, b.y, b.w - 12.0, 29.0);
                b.hit(r, 10.0, go(Do::Entry(menu.title.clone(), label.clone())));
                let used = b.text_end(&end, Style::new(115, 450), b.w - b.pad - 4.0, r.middle(), 160.0, dim);
                b.text(&label, BODY, b.pad, r.middle(), b.inner() - used - 20.0, TEXT);
                b.y += 29.0;
            }
        }
        b.y = b.y.max(0.0);
    });
    let mut buttons = vec![("Add an Entry…".to_string(), go(Do::Entry(last, String::new())))];
    if mine.is_some() {
        buttons.push((if cfg!(windows) { "Back to the Built-in Menus" } else { "Remove These Menus" }.into(), go(Do::BuiltIn)));
    }
    b.buttons(buttons);
}

fn entry(b: &mut Builder, exe: &str, e: &Editor, c: &Config) {
    head(b, if e.is_new() { "New Entry" } else { "Menu Entry" }, &name_of(exe, e, c));
    b.space(4.0);
    lines(b, e, |l| l.kind != Kind::Keys);
    let kinds = [("Shortcut", ""), ("Minimise", "!minimise"), ("Zoom", "!zoom"), ("Close", "!close"), ("Quit", "!quit")];
    b.choices(kinds.into_iter().map(|(label, does)| (label, go(Do::Does(does)), e.does == does)).collect());
    b.space(8.0);
    lines(b, e, |l| l.kind == Kind::Keys && e.does.is_empty());
    end(b, e);
}
