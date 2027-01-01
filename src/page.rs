//! Laying out a panel. A page is a list of things to paint and a list of places that can be pressed.
use crate::act::Act;
use crate::draw::{icon, Gfx, Ink, Pen, Rect, Style};
use crate::theme::{self, Theme, TEXT};

pub const BODY: Style = Style::new(130, 450);
const HEAD: Style = Style::new(130, 620);
const SMALL: Style = Style::new(115, 480);
const KEY: Style = Style::new(115, 450);
const VALUE: Style = Style::mono(120);
const ROW: f32 = 28.0;
/// Room for a tick in front of a label.
const TICK: f32 = 19.0;

pub struct Hit {
    pub r: Rect,
    pub act: Act,
    pub radius: f32,
    /// Inside the part that scrolls.
    pub scrolls: bool,
}

/// A bar that moves on its own when its value changes.
pub struct Meter {
    pub id: &'static str,
    pub r: Rect,
    /// 0 to 1.
    pub share: f32,
    pub white: bool,
}

/// A place to write in.
pub struct Area {
    /// Which line of the settings it is, and where its letters go.
    pub line: usize,
    pub r: Rect,
    /// Where the caret is, if this one has the keyboard.
    pub caret: Option<Rect>,
}

type Paint = Box<dyn Fn(&Pen)>;

pub struct Scroll {
    pub view: Rect,
    pub h: f32,
    pub paint: Vec<Paint>,
}

pub struct Page {
    pub w: f32,
    pub h: f32,
    pub paint: Vec<Paint>,
    pub hits: Vec<Hit>,
    pub meters: Vec<Meter>,
    pub scroll: Option<Scroll>,
    pub areas: Vec<Area>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Dot {
    Idle,
    Ink(Ink),
    /// With a glow: something is happening here.
    Glow(Ink),
}

#[derive(Clone, Default)]
pub struct Row {
    pub label: String,
    pub act: Option<Act>,
    /// A shortcut, printed at the end.
    pub key: String,
    pub end: String,
    pub digits: bool,
    pub dot: Option<Dot>,
    pub button: Option<(&'static str, Act)>,
    /// Shows that it opens something outside the bar.
    pub leaves: bool,
    pub danger: bool,
    /// Cannot be chosen now.
    pub faint: bool,
    /// Leaves room for a tick at the start, and shows it if this is true.
    pub tick: Option<bool>,
    /// Shows that it opens a further list, or leads back from one.
    pub further: Option<Further>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
#[cfg_attr(windows, allow(dead_code))]
pub enum Further {
    Into,
    Back,
}

impl Row {
    pub fn new(label: impl Into<String>) -> Row {
        Row { label: label.into(), ..Default::default() }
    }
    pub fn act(self, act: Act) -> Row {
        Row { act: Some(act), ..self }
    }
    pub fn key(self, key: impl Into<String>) -> Row {
        Row { key: key.into(), ..self }
    }
    pub fn end(self, end: impl Into<String>) -> Row {
        Row { end: end.into(), ..self }
    }
    pub fn dot(self, dot: Dot) -> Row {
        Row { dot: Some(dot), ..self }
    }
}

#[derive(Clone)]
// A menu has a few dozen of these at most, so their size does not matter.
#[allow(clippy::large_enum_variant)]
pub enum Part {
    Rule,
    Row(Row),
}

pub struct Builder<'a> {
    pub g: &'a Gfx,
    pub theme: Theme,
    pub w: f32,
    pub y: f32,
    /// Space at the left and right of the content.
    pub pad: f32,
    paint: Vec<Paint>,
    pub hits: Vec<Hit>,
    pub meters: Vec<Meter>,
    pub areas: Vec<Area>,
    scroll: Option<Scroll>,
    /// While a scrolling part is being built: where it started, and what was painted before it.
    outer: Option<(f32, Vec<Paint>)>,
}

impl<'a> Builder<'a> {
    /// A panel of a fixed width.
    pub fn panel(g: &'a Gfx, theme: Theme, w: f32) -> Self {
        let (paint, hits, meters, areas) = (vec![], vec![], vec![], vec![]);
        Builder { g, theme, w, y: 14.0, pad: 14.0, paint, hits, meters, areas, scroll: None, outer: None }
    }

    /// A list as wide as its longest row.
    pub fn list(g: &'a Gfx, theme: Theme, parts: &[Part]) -> Self {
        let widest = parts.iter().map(|p| match p {
            Part::Rule => 0.0,
            Part::Row(r) => {
                let key = if r.key.is_empty() { 0.0 } else { g.text(&r.key, KEY, 300.0).w + 34.0 };
                let end = if r.end.is_empty() { 0.0 } else { g.text(&r.end, BODY, 300.0).w + 24.0 };
                let start = if r.tick.is_some() || r.further == Some(Further::Back) { TICK } else { 0.0 };
                let further = if r.leaves || r.further == Some(Further::Into) { 34.0 } else { 0.0 };
                g.text(&r.label, BODY, 420.0).w + start + key + end + further
            }
        });
        let w = widest.fold(0.0, f32::max) + 32.0;
        Builder { w: w.max(224.0).ceil(), y: 6.0, pad: 16.0, ..Builder::panel(g, theme, 0.0) }
    }

    pub fn finish(mut self) -> Page {
        self.y += if self.pad > 14.0 { 6.0 } else { 14.0 };
        let Builder { paint, hits, meters, scroll, areas, .. } = self;
        Page { w: self.w.ceil(), h: self.y.ceil(), paint, hits, meters, scroll, areas }
    }

    pub fn inner(&self) -> f32 {
        self.w - self.pad * 2.0
    }

    pub fn draw(&mut self, f: impl Fn(&Pen) + 'static) {
        self.paint.push(Box::new(f));
    }

    pub fn hit(&mut self, r: Rect, radius: f32, act: Act) {
        self.hits.push(Hit { r, act, radius, scrolls: self.outer.is_some() });
    }

    pub fn text(&mut self, text: &str, style: Style, x: f32, middle: f32, max: f32, ink: Ink) -> f32 {
        let t = self.g.text(text, style, max);
        let w = t.w;
        self.draw(move |p| p.text(&t, x, middle, ink));
        w
    }

    /// Text that ends at `right`.
    pub fn text_end(&mut self, text: &str, style: Style, right: f32, middle: f32, max: f32, ink: Ink) -> f32 {
        let t = self.g.text(text, style, max);
        let w = t.w;
        self.draw(move |p| p.text(&t, right - w, middle, ink));
        w
    }

    pub fn glyph(&mut self, name: &str, x: f32, y: f32, size: f32, ink: Ink) {
        let svg = icon::ui(name);
        self.draw(move |p| p.icon(svg, x, y, size, ink));
    }

    pub fn space(&mut self, h: f32) {
        self.y += h;
    }

    pub fn title(&mut self, text: &str, end: &str, digits: bool) {
        let (right, dim) = (self.w - self.pad, self.theme.dim());
        let used = self.text_end(end, if digits { VALUE } else { BODY }, right, self.y + 9.0, self.inner() * 0.6, dim);
        self.text(text, HEAD, self.pad, self.y + 9.0, self.inner() - used - 12.0, TEXT);
        self.y += 18.0;
    }

    pub fn section(&mut self, text: &str, end: &str, digits: bool) {
        self.y += 13.0;
        let dim = self.theme.dim();
        self.text(text, SMALL, self.pad, self.y + 8.0, self.inner() * 0.6, dim);
        self.text_end(end, if digits { Style::mono(110) } else { SMALL }, self.w - self.pad, self.y + 8.0, self.inner() * 0.6, dim);
        self.y += 21.0;
    }

    pub fn note(&mut self, text: &str) {
        let dim = self.theme.dim();
        self.text(text, BODY, self.pad, self.y + 12.0, self.inner(), dim);
        self.y += 24.0;
    }

    pub fn rule(&mut self) {
        let (x, w, y) = (self.pad, self.inner(), self.y + 5.0);
        self.draw(move |p| p.fill(Rect::new(x, y, w, 1.0), 0.0, Ink::WHITE.a(0.10)));
        self.y += 11.0;
    }

    pub fn parts(&mut self, parts: Vec<Part>) {
        for p in parts {
            match p {
                Part::Rule => self.rule(),
                Part::Row(r) => self.row(r),
            }
        }
    }

    pub fn row(&mut self, r: Row) {
        let list = self.pad > 14.0;
        let h = if list { ROW } else { ROW + 1.0 };
        let plate = Rect::new(6.0, self.y, self.w - 12.0, h);
        let (middle, dim, soft) = (plate.middle(), self.theme.dim(), self.theme.soft());
        if let Some(act) = &r.act {
            self.hit(plate, 11.0, act.clone());
        }
        if r.danger {
            self.draw(move |p| p.fill(plate, 11.0, Ink::hex(0xF43F5E).a(0.24)));
        }
        let mut right = self.w - self.pad;
        if let Some((label, act)) = r.button {
            let t = self.g.text(label, SMALL, 120.0);
            let b = Rect::new(right - t.w - 18.0, middle - 11.0, t.w + 18.0, 22.0);
            self.button(b, 7.0, act);
            self.draw(move |p| p.text(&t, b.x + 9.0, middle, TEXT));
            right = b.x - 9.0;
        }
        if r.leaves {
            self.glyph("out", right - 14.0, middle - 7.0, 14.0, dim);
            right -= 21.0;
        }
        if r.further == Some(Further::Into) {
            self.glyph("forward", right - 13.0, middle - 7.0, 14.0, dim);
            right -= 21.0;
        }
        if !r.end.is_empty() {
            let style = if r.digits { Style::mono(115) } else { BODY };
            right -= self.text_end(&r.end, style, right, middle, 160.0, if r.danger { theme::BAD } else { dim }) + 14.0;
        }
        if !r.key.is_empty() {
            right -= self.text_end(&r.key, KEY, right, middle, 160.0, if r.faint { dim.dim(0.5) } else { dim }) + 14.0;
        }
        let mut x = self.pad;
        if let Some(dot) = r.dot {
            let cx = x + 3.5;
            self.draw(move |p| match dot {
                Dot::Idle => p.dot(cx, middle, 3.5, Ink::WHITE.a(0.26)),
                Dot::Ink(c) => p.dot(cx, middle, 3.5, c),
                Dot::Glow(c) => {
                    p.dot(cx, middle, 7.5, c.a(0.12));
                    p.dot(cx, middle, 5.5, c.a(0.22));
                    p.dot(cx, middle, 3.5, c);
                }
            });
            x += 17.0;
        }
        if r.further == Some(Further::Back) {
            self.glyph("back", x - 3.0, middle - 7.0, 14.0, dim);
            x += TICK;
        } else if let Some(on) = r.tick {
            if on {
                self.glyph("tick", x - 3.0, middle - 7.0, 14.0, TEXT);
            }
            x += TICK;
        }
        let ink = if r.danger {
            theme::BAD
        } else if r.faint {
            dim.dim(0.55)
        } else if list || r.dot.is_none() || r.act.is_some() {
            TEXT
        } else {
            soft
        };
        self.text(&r.label, BODY, x, middle, right - x, ink);
        self.y += h;
    }

    /// The raised plate behind a button.
    pub fn button(&mut self, r: Rect, radius: f32, act: Act) {
        self.draw(move |p| {
            p.fill(r, radius, Ink::WHITE.a(0.085));
            p.edge(r, radius, 1.0, Ink::WHITE.a(0.13));
        });
        self.hit(r, radius, act);
    }

    /// Buttons that share the width.
    pub fn buttons(&mut self, all: Vec<(String, Act)>) {
        self.y += 12.0;
        let w = (self.inner() - 8.0 * (all.len() - 1) as f32) / all.len() as f32;
        for (i, (label, act)) in all.into_iter().enumerate() {
            let r = Rect::new(self.pad + i as f32 * (w + 8.0), self.y, w, 29.0);
            self.button(r, 9.0, act);
            let t = self.g.text(&label, Style::new(125, 500), w - 12.0);
            self.draw(move |p| p.text(&t, r.x + (r.w - t.w) / 2.0, r.middle(), TEXT));
        }
        self.y += 29.0;
    }

    /// A labelled value over a meter.
    pub fn gauge(&mut self, id: &'static str, label: &str, value: &str, share: f32) {
        self.y += 12.0;
        let soft = self.theme.soft();
        self.text(label, Style::new(125, 460), self.pad, self.y + 8.0, self.inner() * 0.6, TEXT);
        self.text_end(value, VALUE, self.w - self.pad, self.y + 8.0, self.inner() * 0.6, soft);
        let r = Rect::new(self.pad, self.y + 22.0, self.inner(), 6.0);
        self.meter(id, r, share, false);
        self.y += 28.0;
    }

    pub fn meter(&mut self, id: &'static str, r: Rect, share: f32, white: bool) {
        let radius = if white { 10.0 } else { r.h / 2.0 };
        self.draw(move |p| p.fill(r, radius, Ink::WHITE.a(0.12)));
        self.meters.push(Meter { id, r, share: share.clamp(0.0, 1.0), white });
    }

    pub fn graph(&mut self, lines: Vec<(Vec<f32>, Ink)>, least: f32) {
        self.y += 10.0;
        let r = Rect::new(self.pad, self.y, self.inner(), 56.0);
        let top = lines.iter().flat_map(|(v, _)| v.iter().copied()).fold(least, f32::max);
        self.draw(move |p| {
            for i in 0..3 {
                p.fill(Rect::new(r.x, r.y + 2.0 + i as f32 * 26.5, r.w, 1.0), 0.0, Ink::WHITE.a(0.05));
            }
            for (values, ink) in &lines {
                p.graph(r, values, crate::state::HISTORY, top, *ink);
            }
        });
        self.y += 56.0;
    }

    /// A row of choices of which one is on.
    pub fn choices(&mut self, all: Vec<(&'static str, Act, bool)>) {
        let r = Rect::new(self.pad, self.y, self.inner(), 34.0);
        self.draw(move |p| {
            p.fill(r, 11.0, Ink::BLACK.a(0.26));
            p.edge(r, 11.0, 1.0, Ink::WHITE.a(0.09));
        });
        let w = (r.w - 6.0) / all.len() as f32;
        let soft = self.theme.soft();
        for (i, (label, act, on)) in all.into_iter().enumerate() {
            let c = Rect::new(r.x + 3.0 + i as f32 * w, r.y + 3.0, w, 28.0);
            if on {
                self.draw(move |p| {
                    p.fill(c, 8.5, Ink::WHITE.a(0.17));
                    p.edge(c, 8.5, 1.0, Ink::WHITE.a(0.16));
                });
            }
            self.hit(c, 8.5, act);
            let t = self.g.text(label, Style::new(125, 500), w);
            self.draw(move |p| p.text(&t, c.x + (c.w - t.w) / 2.0, c.middle(), if on { TEXT } else { soft }));
        }
        self.y += 34.0;
    }

    /// Everything built by `f` goes in a part at most `tallest` high, which scrolls when it is taller.
    pub fn scrolling(&mut self, tallest: f32, f: impl FnOnce(&mut Self)) {
        let start = self.y;
        self.outer = Some((start, std::mem::take(&mut self.paint)));
        self.y = 0.0;
        let first_hit = self.hits.len();
        f(self);
        let h = self.y;
        let (start, before) = self.outer.take().unwrap_or((start, vec![]));
        let inside = std::mem::replace(&mut self.paint, before);
        let view = Rect::new(0.0, start, self.w, h.min(tallest));
        for hit in &mut self.hits[first_hit..] {
            hit.r.y += start; // hits are kept in the page's own coordinates, as if nothing had scrolled
        }
        self.scroll = Some(Scroll { view, h, paint: inside });
        self.y = start + view.h;
    }
}
