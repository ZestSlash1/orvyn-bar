//! The bar on one display: what is on it, where it goes, and how it moves.
use crate::config::{Config, Material};
use crate::draw::glass::Kind;
use crate::draw::ignite::Line;
use crate::draw::rim::{Rim, Shape};
use crate::draw::{icon, put_on_top, px, v2, v3, Ease, Frame, Gfx, Ink, Layer, Pen, Rect, Style};
use crate::focus::{self, Focus};
use crate::format::{gb, rate};
use crate::menus;
use crate::state::{Health, State};
use crate::theme::{self, Theme};
use std::cell::Cell;
use windows::core::{h, Interface, Result};
use windows::Win32::Foundation::{HWND, RECT};
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::{ContainerVisual, SpriteVisual};

/// Height of the bar, and how far its light may fall below it, in logical pixels.
pub const HEIGHT: f32 = 32.0;
pub const SPILL: f32 = 46.0;
const MIDDLE: f32 = HEIGHT / 2.0;
const EDGE: f32 = 8.0;
const PILL: f32 = 24.0;
const PILL_Y: f32 = 4.0;

const LABEL: Style = Style::new(130, 460);
const NAME: Style = Style::new(130, 660);
const TITLE: Style = Style::new(125, 530);
const SUB: Style = Style::new(125, 430);
const DIGITS: Style = Style::mono(110);
const TINY: Style = Style::mono(95);

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Panel {
    Orvyn,
    App,
    Menu(usize),
    Agents,
    Media,
    Servers,
    Compute,
    Network,
    Battery,
    Sound,
    Control,
    Calendar,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Id {
    Panel(Panel),
    App(usize),
    /// The large and small things in the middle.
    Pill(Panel),
    Bubble(Panel),
}

impl Id {
    pub fn panel(self) -> Option<Panel> {
        match self {
            Id::Panel(p) | Id::Pill(p) | Id::Bubble(p) => Some(p),
            Id::App(_) => None,
        }
    }
}

/// Things every bar needs to know besides the state.
pub struct Desk<'a> {
    pub config: &'a Config,
    pub theme: Theme,
    /// Which bar's display the front window is on.
    pub front_display: usize,
    pub open: Option<(Panel, usize)>,
    pub running: &'a [bool],
    pub day: &'a str,
    pub time: &'a str,
    /// The volume changed a moment ago, so its number shows.
    pub volume_changed: bool,
}

struct Item {
    id: Id,
    root: ContainerVisual,
    layer: Layer,
    key: String,
    x: f32,
    w: f32,
    shown: bool,
    /// The mark under a running app.
    mark: Option<(SpriteVisual, Frame)>,
}

/// The bold name of the app in front.
#[derive(Default)]
struct Name {
    text: String,
    visual: Option<ContainerVisual>,
    w: f32,
    stale: bool,
}

struct Orb {
    root: ContainerVisual,
    ball: Layer,
    eyes: ContainerVisual,
    mood: Option<Focus>,
}

struct Pill {
    root: ContainerVisual,
    back: ContainerVisual,
    body: Option<ContainerVisual>,
    front: ContainerVisual,
    content: Option<ContainerVisual>,
    rim: Rim,
    frame: Frame,
    key: String,
    /// The room it was laid out in, if something had to be shortened. More room is of no use otherwise.
    cut_at: f32,
    /// The colours changed, so the same words have to be painted again.
    stale: bool,
    id: Option<Id>,
    x: f32,
    moving: bool,
}

/// What a pill shows, ready to put in.
struct Face {
    root: ContainerVisual,
    w: f32,
    moving: bool,
    shortened: bool,
}

/// A rounded highlight that glides from item to item.
struct Highlight {
    root: ContainerVisual,
    plate: Option<SpriteVisual>,
    frame: Frame,
    on: Cell<Option<Id>>,
}

pub struct Bar {
    /// Takes the pointer, and is what Windows reserves the strip for.
    pub input: HWND,
    /// Shows everything. Clicks fall through it, because it reaches below the bar.
    pub view: HWND,
    pub screen: RECT,
    pub k: f32,
    pub index: usize,
    pub hidden: bool,
    _target: DesktopWindowTarget,
    w: f32,
    back: ContainerVisual,
    body: Option<ContainerVisual>,
    follow: ContainerVisual,
    sides: ContainerVisual,
    hover: Highlight,
    open: Highlight,
    frame: Frame,
    theme: Option<Theme>,
    items: Vec<Item>,
    name: Name,
    orb: Orb,
    pill: Pill,
    bubble: Pill,
    over: bool,
    pressed: Option<Id>,
}

/// What the middle always keeps free, so that nothing moves aside when a song starts.
const MIDDLE_SPACE: f32 = 210.0;
/// Between the middle and its neighbours.
const AIR: f32 = 12.0;

/// Which items have to go so that everything fits. Menus are shortcuts to shortcuts, so they go first, down to three;
/// then apps, down to three; then the network; then the rest.
fn drop_order(width: f32, items: &[(Id, f32, bool)]) -> Vec<Id> {
    let menus = |id: &Id, from: usize| matches!(id, Id::Panel(Panel::Menu(i)) if *i >= from);
    let apps = |id: &Id, from: usize| matches!(id, Id::App(i) if *i >= from);
    let steps: [&dyn Fn(&Id) -> bool; 5] =
        [&|id| menus(id, 3), &|id| apps(id, 3), &|id| *id == Id::Panel(Panel::Network), &|id| menus(id, 0), &|id| apps(id, 0)];
    let mut over = items.iter().map(|i| i.1).sum::<f32>() + 2.0 * EDGE + 2.0 * AIR + MIDDLE_SPACE - width;
    let mut gone = Vec::new();
    for step in steps {
        for (id, w, _) in items.iter().rev().filter(|i| step(&i.0)) {
            if over <= 0.0 {
                return gone;
            }
            if !gone.contains(id) {
                gone.push(*id);
                over -= w;
            }
        }
    }
    gone
}

/// Where the middle goes: its left edge, and how wide it may be. In the centre if it can be, or else beside it.
fn middle_space(width: f32, left: f32, right: f32) -> (f32, f32) {
    let centred = width - 2.0 * (left.max(right) + AIR);
    if centred >= MIDDLE_SPACE {
        ((width - centred) / 2.0, centred)
    } else {
        (left + AIR, width - left - right - 2.0 * AIR)
    }
}

impl Highlight {
    fn new(g: &Gfx, parent: &ContainerVisual) -> Result<Highlight> {
        let root = g.group()?;
        root.SetOpacity(0.0)?;
        put_on_top(parent, &root)?;
        Ok(Highlight { root, plate: None, frame: g.frame(24.0, 24.0)?, on: Cell::new(None) })
    }

    fn colour(&mut self, g: &Gfx, ink: Ink, k: f32) -> Result<()> {
        let plate = g.plate(&self.frame, 7.0, k, ink)?;
        if let Some(old) = self.plate.replace(plate.clone()) {
            self.root.Children()?.Remove(&old)?;
        }
        put_on_top(&self.root, &plate)
    }

    fn show(&self, g: &Gfx, at: Option<(Id, f32, f32)>, k: f32) -> Result<()> {
        let was = self.on.replace(at.map(|a| a.0));
        let Some((_, x, w)) = at else {
            return if was.is_some() { g.fade(&self.root, 0.0, 180) } else { Ok(()) };
        };
        let (to, ms) = (v3(px(x, k), px(4.0, k)), if was.is_some() { 240 } else { 0 });
        self.frame.resize(g, px(w, k), px(24.0, k), ms, Ease::Out)?;
        if was.is_some() {
            g.vector3(&self.root, h!("Offset"), None, to, ms, 0, Ease::Out)
        } else {
            self.root.StopAnimation(h!("Offset"))?;
            self.root.SetOffset(to)?;
            g.fade(&self.root, 1.0, 120)
        }
    }
}

impl Orb {
    fn new(g: &Gfx, k: f32) -> Result<Orb> {
        let root = g.group()?;
        let (ball, eyes) = (g.layer()?, g.group()?);
        root.SetSize(v2(px(20.0, k), px(20.0, k)))?;
        root.SetCenterPoint(v3(px(10.0, k), px(10.0, k)))?;
        eyes.SetSize(v2(px(20.0, k), px(20.0, k)))?;
        eyes.SetCenterPoint(v3(px(10.0, k), px(10.0, k)))?;
        put_on_top(&root, &ball.visual)?;
        put_on_top(&root, &eyes)?;
        let shine = g.layer()?;
        g.draw(&shine, 20.0, 20.0, k, |p| orb_eyes(p, 20.0))?;
        put_on_top(&eyes, &shine.visual)?;
        Ok(Orb { root, ball, eyes, mood: Some(Focus::Media) })
    }

    fn feel(&mut self, g: &Gfx, mood: Option<Focus>, k: f32) -> Result<()> {
        if self.mood != mood {
            self.mood = mood;
            g.draw(&self.ball, 20.0, 20.0, k, |p| orb_ball(p, 0.0, 0.0, 20.0, mood))?;
        }
        Ok(())
    }
}

/// Orvyn's face, also used large in its menu.
pub fn orb_ball(p: &Pen, x: f32, y: f32, size: f32, mood: Option<Focus>) {
    let r = size / 2.0;
    let (cx, cy, light) = (x + r, y + r, (-0.15 * size, -0.18 * size));
    let ink = Ink::hex;
    if mood == Some(Focus::Trouble) {
        p.ball(cx, cy, r, light, &[(0.0, ink(0x7D2740)), (0.45, ink(0x631730)), (0.88, ink(0x1C0D14)), (1.0, ink(0x0C0A10))]);
        return p.edge(Rect::new(x, y, size, size), r, size * 0.05, ink(0xF43F5E).a(0.6));
    }
    p.ball(
        cx,
        cy,
        r,
        light,
        &[(0.0, ink(0x2D6A92)), (0.34, ink(0x2C4C8A)), (0.6, ink(0x4A2F70)), (0.88, ink(0x171A26)), (1.0, ink(0x0C0E15))],
    );
    let busy = mood == Some(Focus::Agent);
    p.ball(
        cx,
        cy,
        r,
        (0.0, -r * 0.9),
        &[(0.0, ink(0x38BDF8).a(if busy { 0.62 } else { 0.30 })), (0.55, ink(0x38BDF8).a(0.0)), (1.0, ink(0x38BDF8).a(0.0))],
    );
    p.ball(
        cx,
        cy,
        r,
        (0.0, r * 1.1),
        &[(0.0, ink(0xA855F7).a(if busy { 0.6 } else { 0.32 })), (0.55, ink(0xA855F7).a(0.0)), (1.0, ink(0xA855F7).a(0.0))],
    );
    p.edge(Rect::new(x, y, size, size), r, (size * 0.045).max(1.0), if busy { ink(0x38BDF8).a(0.55) } else { Ink::WHITE.a(0.2) });
}

pub fn orb_eyes(p: &Pen, size: f32) {
    let (w, h, gap) = (size * 0.135, size * 0.32, size * 0.15);
    for x in [size / 2.0 - gap / 2.0 - w, size / 2.0 + gap / 2.0] {
        let eye = Rect::new(x, (size - h) / 2.0, w, h);
        for (grow, a) in [(size * 0.09, 0.07), (size * 0.05, 0.12)] {
            p.fill(eye.inset(-grow), w / 2.0 + grow, Ink::WHITE.a(a));
        }
        p.fill(eye, w / 2.0, Ink::hex(0xF5F6F8));
    }
}

impl Pill {
    fn new(g: &Gfx, parent: &ContainerVisual, k: f32) -> Result<Pill> {
        let frame = g.frame(px(PILL, k), px(PILL, k))?;
        let (root, back, front) = (g.group()?, g.group()?, g.group()?);
        let rim = Rim::new(g, Shape::Pill, &frame, k)?;
        put_on_top(&root, &back)?;
        put_on_top(&root, &rim.root)?;
        put_on_top(&root, &front)?;
        g.fill(&front, &frame, 0.0)?;
        g.round(&front, &frame, px(PILL / 2.0, k))?;
        root.SetOpacity(0.0)?;
        put_on_top(parent, &root)?;
        Ok(Pill {
            root,
            back,
            body: None,
            front,
            content: None,
            rim,
            frame,
            key: String::new(),
            cut_at: f32::MAX,
            stale: false,
            id: None,
            x: 0.0,
            moving: false,
        })
    }

    fn dress(&mut self, g: &Gfx, theme: Theme, k: f32) -> Result<()> {
        let body = g.material(Kind::Pill, theme, &self.frame, PILL / 2.0, k)?;
        put_on_top(&self.back, &body)?;
        if let Some(old) = self.body.replace(body) {
            g.retire(&self.back, &old, 260)?;
        }
        self.stale = true;
        Ok(())
    }

    /// Places the pill, moving and stretching together so that it stays centred on the way.
    fn place(&mut self, g: &Gfx, x: f32, w: f32, k: f32) -> Result<()> {
        let was_shown = self.id.is_some() && self.root.Opacity()? > 0.0;
        let ms = if was_shown { 460 } else { 0 };
        let to = v3(px(x, k), px(PILL_Y, k));
        self.frame.resize(g, px(w, k), px(PILL, k), ms, Ease::Out)?;
        if was_shown && self.x != x {
            g.vector3(&self.root, h!("Offset"), None, to, ms, 0, Ease::Out)?;
        } else if !was_shown {
            self.root.StopAnimation(h!("Offset"))?;
            self.root.SetOffset(to)?;
            self.root.SetCenterPoint(v3(px(w / 2.0, k), px(PILL / 2.0, k)))?;
            g.vector3(
                &self.root,
                h!("Scale"),
                Some(windows_numerics::Vector3 { X: 0.7, Y: 0.7, Z: 1.0 }),
                windows_numerics::Vector3 { X: 1.0, Y: 1.0, Z: 1.0 },
                480,
                0,
                Ease::Spring,
            )?;
            g.fade(&self.root, 1.0, 180)?;
        }
        self.x = x;
        Ok(())
    }

    fn hide(&mut self, g: &Gfx) -> Result<()> {
        if self.id.take().is_some() {
            self.key.clear();
            self.moving = false;
            g.fade(&self.root, 0.0, 200)?;
        }
        Ok(())
    }
}

impl Bar {
    pub fn new(g: &Gfx, input: HWND, view: HWND, screen: RECT, k: f32, index: usize) -> Result<Bar> {
        let (target, root) = g.attach(view)?;
        let (back, follow, sides, middle) = (g.group()?, g.group()?, g.group()?, g.group()?);
        for v in [&back, &follow, &middle, &sides] {
            put_on_top(&root, v)?;
        }
        let w = (screen.right - screen.left) as f32 / k;
        let (open, hover) = (Highlight::new(g, &sides)?, Highlight::new(g, &sides)?);

        // The light along the lower edge that keeps under the pointer.
        let glow = g.sprite(&g.picture("under the pointer", 170, 40, |x, y| {
            // It fades to nothing before the picture ends, so no edge can show.
            let (u, v) = ((x - 85.0) / 85.0, y / 40.0);
            let a = 0.34 * (1.0 - u * u).max(0.0).powi(3) * (1.0 - v).powi(3);
            Ink::hex(0x7C86FF).a(a).bgra()
        })?)?;
        glow.SetSize(v2(px(340.0, k), px(40.0, k)))?;
        glow.SetOffset(v3(-px(170.0, k), 0.0))?;
        let line = g.sprite(&g.gradient(
            v2(0.0, 0.0),
            v2(1.0, 0.0),
            &[
                (0.0, Ink::hex(0xA456EA).a(0.0)),
                (0.24, Ink::hex(0xA456EA)),
                (0.4, Ink::hex(0xF0A6DE)),
                (0.5, Ink::hex(0xF0FBFF)),
                (0.6, Ink::hex(0x7DBBFF)),
                (0.76, Ink::hex(0x2F5BEA)),
                (1.0, Ink::hex(0x2F5BEA).a(0.0)),
            ],
        )?)?;
        line.SetSize(v2(px(340.0, k), k.max(1.0).floor()))?;
        line.SetOffset(v3(-px(170.0, k), 0.0))?;
        put_on_top(&follow, &glow)?;
        put_on_top(&follow, &line)?;
        follow.SetOpacity(0.0)?;

        let orb = Orb::new(g, k)?;
        orb.root.SetOffset(v3(px(EDGE + 6.0, k), px(6.0, k)))?;
        put_on_top(&sides, &orb.root)?;
        let (bubble, pill) = (Pill::new(g, &middle, k)?, Pill::new(g, &middle, k)?);
        let frame = g.frame(px(w, k), px(HEIGHT, k))?;
        Ok(Bar {
            input,
            view,
            screen,
            k,
            index,
            hidden: false,
            _target: target,
            w,
            back,
            body: None,
            follow,
            sides,
            hover,
            open,
            frame,
            theme: None,
            items: vec![],
            name: Default::default(),
            orb,
            pill,
            bubble,
            over: false,
            pressed: None,
        })
    }

    /// Whether anything on this bar turns with the clock.
    pub fn needs_clock(&self) -> bool {
        !self.hidden && (self.pill.rim.is_lit() || self.pill.moving || self.bubble.moving)
    }

    // ---------- What is on the bar ----------
    fn wanted(&self, s: &State, d: &Desk) -> Vec<(Id, bool)> {
        let mut out = vec![(Id::Panel(Panel::Orvyn), true), (Id::Panel(Panel::App), true)];
        out.extend((0..menus::for_app(&s.app.0, &d.config.menus).len()).map(|i| (Id::Panel(Panel::Menu(i)), true)));
        out.extend((0..d.config.apps.len()).map(|i| (Id::App(i), false)));
        let mut right = |p: Panel, on: bool| {
            if on {
                out.push((Id::Panel(p), false))
            }
        };
        right(Panel::Servers, !d.config.servers.is_empty() || s.docker.installed || s.docker.on || s.tailnet.installed);
        right(Panel::Compute, true);
        right(Panel::Network, true);
        right(Panel::Battery, s.battery.is_some());
        right(Panel::Sound, true);
        right(Panel::Control, true);
        right(Panel::Calendar, true);
        out
    }

    /// Everything that decides how an item looks. When it is the same as last time, nothing is painted.
    fn key(id: Id, s: &State, d: &Desk) -> String {
        match id {
            Id::Panel(Panel::Menu(i)) => format!("{} {i}", menus::for_app(&s.app.0, &d.config.menus)[i].title),
            Id::App(i) => format!("{:?}", d.config.apps[i]),
            Id::Panel(Panel::Servers) => format!("{:?}", lamps(s)),
            Id::Panel(Panel::Compute) => match &s.system.gpu {
                Some(u) => {
                    format!("{} {} {} {}", gb(u.used, 1), (u.used * 60).checked_div(u.total).unwrap_or(0), u.load.min(60) / 12, is_hot(s))
                }
                None => format!("cpu {}", s.system.cpu),
            },
            Id::Panel(Panel::Network) => format!("{} {} {}", s.network.on, rate(s.network.up), rate(s.network.down)),
            Id::Panel(Panel::Battery) => format!("{:?}", s.battery.map(|b| (b.percent, b.charging))),
            Id::Panel(Panel::Sound) => {
                let shown = if d.volume_changed { s.sound.level as i32 } else { -1 - (s.sound.level.div_ceil(33)) as i32 };
                format!("{shown} {}", s.sound.muted)
            }
            Id::Panel(Panel::Calendar) => format!("{} {}", d.day, d.time),
            _ => String::from("fixed"),
        }
    }

    /// Paints an item and returns its width.
    fn paint(g: &Gfx, layer: &Layer, id: Id, s: &State, d: &Desk, k: f32) -> Result<f32> {
        let (ink, halo) = (d.theme.ink(), d.theme.halo());
        let glyph = |svg: String, w: f32| -> Result<f32> {
            g.draw(layer, w, HEIGHT, k, |p| {
                shade(p, &svg, 8.0, 7.0, 18.0, halo);
                p.icon(&svg, 8.0, 7.0, 18.0, ink);
            })?;
            Ok(w)
        };
        match id {
            Id::Panel(Panel::Orvyn) => Ok(33.0),
            Id::Panel(Panel::App) => Ok(0.0), // the name has its own visuals
            Id::Panel(Panel::Menu(i)) => {
                let t = g.text(&menus::for_app(&s.app.0, &d.config.menus)[i].title, LABEL, 200.0);
                g.draw(layer, t.w + 18.0, HEIGHT, k, |p| p.text_with_halo(&t, 9.0, MIDDLE, ink.dim(0.94), halo))?;
                Ok(t.w + 18.0)
            }
            Id::App(i) => {
                let app = &d.config.apps[i];
                let letter = app.name.chars().next().unwrap_or('?').to_uppercase().to_string();
                let t = g.text(&letter, Style::new(105, 650), 20.0);
                g.draw(layer, 31.0, HEIGHT, k, |p| match icon::app(app) {
                    Some(svg) => {
                        shade(p, &svg, 6.5, 7.0, 18.0, halo);
                        p.icon(&svg, 6.5, 7.0, 18.0, ink);
                    }
                    None => {
                        p.edge(Rect::new(8.8, 9.3, 13.4, 13.4), 4.0, 1.4, ink);
                        p.text_with_halo(&t, 15.5 - t.w / 2.0, MIDDLE, ink, halo);
                    }
                })?;
                Ok(31.0)
            }
            Id::Panel(Panel::Servers) => {
                let svg = icon::servers();
                g.draw(layer, 34.0, HEIGHT, k, |p| {
                    shade(p, &svg, 8.0, 7.0, 18.0, halo);
                    p.icon(&svg, 8.0, 7.0, 18.0, ink);
                    for (lamp, y) in lamps(s).into_iter().zip([12.6, 19.4]) {
                        let c = lamp.map_or(ink.a(0.5), health_ink);
                        if lamp.is_some_and(|h| h != Health::Ok) {
                            p.dot(13.2, y, 2.6, c.a(0.35));
                        }
                        p.dot(13.2, y, 1.3, c);
                    }
                })?;
                Ok(34.0)
            }
            Id::Panel(Panel::Compute) => {
                let (share, load, label) = match &s.system.gpu {
                    Some(u) => (u.used as f32 / u.total.max(1) as f32, u.load as f32 / 60.0, format!("{} GB", gb(u.used, 1))),
                    None => (s.system.cpu as f32 / 100.0, s.system.cpu as f32 / 60.0, format!("{}%", s.system.cpu)),
                };
                let t = g.text(&label, DIGITS, 80.0);
                // A fixed width, so the neighbours do not shuffle as the number changes.
                let w = 8.0 + 18.0 + 6.0 + t.w.max(42.0) + 8.0;
                let c = if is_hot(s) { theme::BAD } else { ink };
                g.draw(layer, w, HEIGHT, k, |p| {
                    shade(p, &icon::chip(share, load), 8.0, 7.0, 18.0, halo);
                    p.icon(&icon::chip(share, load), 8.0, 7.0, 18.0, c);
                    p.text_with_halo(&t, w - 8.0 - t.w, MIDDLE, ink, halo);
                })?;
                Ok(w)
            }
            Id::Panel(Panel::Network) => {
                let n = &s.network;
                let w = 63.0;
                g.draw(layer, w, HEIGHT, k, |p| {
                    for (up, value, y, tint) in [(true, n.up, 10.6, theme::PINK), (false, n.down, 21.4, theme::BLUE)] {
                        let live = value > 20.0 * 1024.0;
                        let t = g.text(&if n.on { rate(value) } else { "–".into() }, TINY, 60.0);
                        let tint = if d.theme.dark_text { ink } else { tint };
                        p.icon(icon::arrow(up), 8.0, y - 4.0, 8.0, if live { tint } else { ink.dim(0.45) });
                        p.text_with_halo(&t, w - 8.0 - t.w, y, if live { ink } else { ink.dim(0.62) }, halo);
                    }
                })?;
                Ok(w)
            }
            Id::Panel(Panel::Battery) => {
                let b = s.battery.unwrap_or(crate::state::Battery { percent: 0, charging: false, minutes_left: None });
                let t = g.text(&format!("{}%", b.percent), DIGITS, 60.0);
                let w = 8.0 + 18.0 + 5.0 + t.w + 8.0;
                let c = if b.charging {
                    theme::OK
                } else if b.percent <= 15 {
                    theme::BAD
                } else {
                    ink
                };
                g.draw(layer, w, HEIGHT, k, |p| {
                    p.icon(&icon::battery(b.percent, b.charging), 8.0, 7.0, 18.0, if d.theme.dark_text { ink } else { c });
                    p.text_with_halo(&t, 31.0, MIDDLE, ink, halo);
                })?;
                Ok(w)
            }
            Id::Panel(Panel::Sound) => {
                let svg = icon::speaker(s.sound.level, s.sound.muted);
                if !d.volume_changed {
                    return glyph(svg, 34.0);
                }
                let t = g.text(&s.sound.level.to_string(), DIGITS, 40.0);
                g.draw(layer, 58.0, HEIGHT, k, |p| {
                    shade(p, &svg, 8.0, 7.0, 18.0, halo);
                    p.icon(&svg, 8.0, 7.0, 18.0, ink);
                    p.text_with_halo(&t, 50.0 - t.w, MIDDLE, ink, halo);
                })?;
                Ok(58.0)
            }
            Id::Panel(Panel::Control) => glyph(icon::ui("control").into(), 34.0),
            Id::Panel(Panel::Calendar) => {
                let (day, time) = (g.text(d.day, LABEL, 200.0), g.text(d.time, Style::new(130, 560), 120.0));
                let w = 9.0 + day.w + 9.0 + time.w + 9.0;
                g.draw(layer, w, HEIGHT, k, |p| {
                    p.text_with_halo(&day, 9.0, MIDDLE, ink.dim(0.9), halo);
                    p.text_with_halo(&time, 18.0 + day.w, MIDDLE, ink, halo);
                })?;
                Ok(w)
            }
            _ => Ok(0.0),
        }
    }

    // ---------- Keeping it current ----------
    pub fn refresh(&mut self, g: &Gfx, s: &State, d: &Desk) -> Result<()> {
        let k = self.k;
        let new_theme = self.theme != Some(d.theme);
        if new_theme {
            self.dress(g, d.theme)?;
        }
        self.name(g, s, d)?;
        self.orb.feel(g, focus::choose(s).0.filter(|f| *f != Focus::Media), k)?;

        let wanted = self.wanted(s, d);
        for i in (0..self.items.len()).rev() {
            if !wanted.iter().any(|(id, _)| *id == self.items[i].id) {
                let gone = self.items.remove(i);
                g.retire(&self.sides, &gone.root, 120)?;
            }
        }
        for (id, _) in &wanted {
            if !self.items.iter().any(|i| i.id == *id) {
                let (root, layer) = (g.group()?, g.layer()?);
                put_on_top(&root, &layer.visual)?;
                root.SetOpacity(0.0)?;
                put_on_top(&self.sides, &root)?;
                let mark = match id {
                    Id::App(_) => Some(app_mark(g, &root, k)?),
                    _ => None,
                };
                self.items.push(Item { id: *id, root, layer, key: String::new(), x: 0.0, w: 0.0, shown: false, mark });
            }
        }
        let mut repainted = Vec::new();
        for item in &mut self.items {
            let key = Self::key(item.id, s, d);
            if new_theme || item.key != key {
                let first = item.key.is_empty();
                item.w = Self::paint(g, &item.layer, item.id, s, d, k)?;
                item.key = key;
                if matches!(item.id, Id::Panel(Panel::Menu(_))) && !first && !new_theme {
                    repainted.push(item.id);
                }
            }
            if item.id == Id::Panel(Panel::App) {
                item.w = self.name.w + 18.0;
            }
        }
        self.arrange(g, &wanted, &repainted)?;
        self.centre(g, s, d)?;
        self.apps(g, s, d)?;
        self.attention(g, d)
    }

    fn dress(&mut self, g: &Gfx, theme: Theme) -> Result<()> {
        let k = self.k;
        let body = g.material(Kind::Bar, theme, &self.frame, 0.0, k)?;
        body.SetOpacity(0.0)?;
        put_on_top(&self.back, &body)?;
        g.fade(&body, 1.0, 320)?;
        if let Some(old) = self.body.replace(body) {
            g.retire(&self.back, &old, 420)?;
        }
        self.hover.colour(g, theme.wash(0.10), k)?;
        self.open.colour(g, theme.wash(if theme.material == Material::Obsidian { 0.17 } else { 0.20 }), k)?;
        self.pill.dress(g, theme, k)?;
        self.bubble.dress(g, theme, k)?;
        self.name.stale = true;
        self.theme = Some(theme);
        Ok(())
    }

    /// The bold name of the app in front. The old name leaves quickly; the new one arrives as light, in place.
    fn name(&mut self, g: &Gfx, s: &State, d: &Desk) -> Result<()> {
        let new = self.name.text != s.app.1;
        if !new && !self.name.stale {
            return Ok(());
        }
        // Only a change of app is worth the light; new colours simply appear.
        let spark = new && self.name.visual.is_some() && d.theme.light != crate::config::Light::Off;
        let how = Line { ink: d.theme.ink(), halo: d.theme.halo(), height: HEIGHT, spark };
        let (line, w) = g.line(&s.app.1, NAME, 230.0, self.k, how)?;
        line.SetOffset(v3(px(EDGE + 33.0 + 9.0, self.k), 0.0))?;
        put_on_top(&self.sides, &line)?;
        if let Some(old) = self.name.visual.replace(line) {
            g.retire(&self.sides, &old, 90)?;
        }
        (self.name.text, self.name.w, self.name.stale) = (s.app.1.clone(), w, false);
        Ok(())
    }

    fn arrange(&mut self, g: &Gfx, wanted: &[(Id, bool)], repainted: &[Id]) -> Result<()> {
        let k = self.k;
        let width = |id: Id| self.items.iter().find(|i| i.id == id).map_or(0.0, |i| i.w);
        let sizes: Vec<(Id, f32, bool)> = wanted.iter().map(|(id, left)| (*id, width(*id), *left)).collect();
        let gone = drop_order(self.w, &sizes);
        let shown = |id: &Id| !gone.contains(id);
        let mut places = Vec::new();
        let mut x = EDGE;
        for (id, w, _) in sizes.iter().filter(|s| s.2 && shown(&s.0)) {
            places.push((*id, x));
            x += w;
        }
        let mut x = self.w - EDGE;
        let mut apps_done = false;
        for (id, w, _) in sizes.iter().rev().filter(|s| !s.2 && shown(&s.0)) {
            if matches!(id, Id::App(_)) && !apps_done {
                apps_done = true;
                x -= 9.0; // a breath between the apps and the readings
            }
            x -= w;
            places.push((*id, x));
        }
        for item in &mut self.items {
            let place = places.iter().find(|(id, _)| *id == item.id).map(|(_, x)| (*x * k).round() / k);
            match place {
                None => {
                    if item.shown {
                        g.fade(&item.root, 0.0, 140)?;
                    }
                    item.shown = false;
                }
                Some(x) => {
                    let to = v3(px(x, k), 0.0);
                    let menu = if let Id::Panel(Panel::Menu(i)) = item.id { Some(i as u32) } else { None };
                    if let Some(i) = menu.filter(|_| !item.shown || repainted.contains(&item.id)) {
                        // New menu titles follow the name in, one after another.
                        let from = v3(px(x, k) - (7.0 * k).round(), 0.0);
                        g.vector3(&item.root, h!("Offset"), Some(from), to, 420, 60 + i * 34, Ease::Out)?;
                        g.scalar(&item.root, h!("Opacity"), Some(0.0), 1.0, 260, 60 + i * 34, Ease::Out)?;
                    } else if !item.shown {
                        item.root.StopAnimation(h!("Offset"))?;
                        item.root.SetOffset(to)?;
                        g.scalar(&item.root, h!("Opacity"), Some(0.0), 1.0, 240, 0, Ease::Out)?;
                    } else if item.x != x {
                        g.vector3(&item.root, h!("Offset"), None, to, 380, 0, Ease::Out)?;
                    }
                    (item.x, item.shown) = (x, true);
                }
            }
        }
        Ok(())
    }

    fn apps(&mut self, g: &Gfx, s: &State, d: &Desk) -> Result<()> {
        for item in &self.items {
            let (Id::App(i), Some((mark, frame))) = (item.id, &item.mark) else { continue };
            let front = crate::apps::is_app(&d.config.apps[i].exe, &s.app.0, "") || d.config.apps[i].name == s.app.1;
            let on = front || d.running.get(i).copied().unwrap_or(false);
            g.fade(
                &item.layer.visual,
                if front {
                    1.0
                } else if on {
                    0.9
                } else {
                    0.56
                },
                260,
            )?;
            let w = px(if front { 11.0 } else { 3.0 }, self.k);
            frame.resize(g, w, px(2.0, self.k).max(2.0), 380, Ease::Spring)?;
            g.vector3(mark, h!("Offset"), None, v3((px(31.0, self.k) - w) / 2.0, px(28.0, self.k)), 380, 0, Ease::Spring)?;
            g.fade(
                mark,
                if front {
                    1.0
                } else if on {
                    0.6
                } else {
                    0.0
                },
                260,
            )?;
        }
        Ok(())
    }

    /// Dims the bar on the displays a person is not working on, and shows which menu is open.
    fn attention(&mut self, g: &Gfx, d: &Desk) -> Result<()> {
        let away = d.front_display != self.index && !self.over && d.open.is_none_or(|(_, at)| at != self.index);
        g.fade(&self.sides, if away { 0.55 } else { 1.0 }, 300)?;
        let open = d
            .open
            .filter(|(_, at)| *at == self.index)
            .and_then(|(p, _)| self.items.iter().find(|i| i.id == Id::Panel(p) && i.shown))
            .map(|i| (i.id, i.x, i.w));
        self.open.show(g, open.map(plate_for), self.k)
    }

    // ---------- The middle ----------
    fn centre(&mut self, g: &Gfx, s: &State, d: &Desk) -> Result<()> {
        let k = self.k;
        let (first, second) = focus::choose(s);
        let is_left = |i: &&Item| matches!(i.id, Id::Panel(Panel::Orvyn | Panel::App | Panel::Menu(_)));
        let left = self.items.iter().filter(|i| i.shown).filter(is_left).map(|i| i.x + i.w).fold(0.0, f32::max);
        let right = self.items.iter().filter(|i| i.shown && !is_left(i)).map(|i| self.w - i.x).fold(0.0, f32::max);
        let extra = if second.is_some() { PILL + 6.0 } else { 0.0 };
        let (from, space) = middle_space(self.w, left, right);
        let room = (space - extra).clamp(120.0, 390.0);
        let place = |w: f32| from + ((space - w - extra) / 2.0).max(0.0);
        let lit = first.is_some_and(Focus::is_lit) && d.open.is_none();

        if let Some(f) = first {
            let key = face_key(f, s);
            let new = self.pill.key != key;
            let mut w = self.pill.frame.size.get().0 / k;
            if new || self.pill.stale || w > room + 1.0 || room > self.pill.cut_at + 8.0 {
                let face = self.face(g, f, s, d, room, new)?;
                put_on_top(&self.pill.front, &face.root)?;
                if let Some(old) = self.pill.content.replace(face.root) {
                    g.retire(&self.pill.front, &old, 90)?;
                }
                (self.pill.key, self.pill.stale, self.pill.moving) = (key, false, face.moving);
                self.pill.cut_at = if face.shortened { room } else { f32::MAX };
                w = face.w;
            }
            self.pill.place(g, place(w), w, k)?;
            self.pill.id = Some(Id::Pill(face_panel(f)));
        } else {
            self.pill.hide(g)?;
        }
        self.pill.rim.light(g, &self.pill.frame, lit, d.theme.light, first == Some(Focus::Trouble))?;

        if let Some(f) = second {
            let key = format!("small {}", face_key(f, s));
            if self.bubble.key != key || self.bubble.stale {
                let content = g.group()?;
                let (mark, moving) = self.mark(g, f, s, d, true)?;
                put_on_top(&content, &mark)?;
                put_on_top(&self.bubble.front, &content)?;
                if let Some(old) = self.bubble.content.replace(content) {
                    g.retire(&self.bubble.front, &old, 90)?;
                }
                (self.bubble.key, self.bubble.stale, self.bubble.moving) = (key, false, moving);
            }
            let w = self.pill.frame.size.get().0 / k;
            self.bubble.place(g, place(w) + w + 6.0, PILL, k)?;
            self.bubble.id = Some(Id::Bubble(face_panel(f)));
        } else {
            self.bubble.hide(g)?;
        }
        Ok(())
    }

    /// The small picture at the start of the pill, or alone in the circle.
    fn mark(&self, g: &Gfx, f: Focus, s: &State, d: &Desk, alone: bool) -> Result<(ContainerVisual, bool)> {
        let (k, ink, root, layer) = (self.k, d.theme.ink(), g.group()?, g.layer()?);
        put_on_top(&root, &layer.visual)?;
        let (x, size) = if alone { (4.0, 16.0) } else { (7.0, 17.0) };
        match f {
            Focus::Trouble => g.draw(&layer, PILL, PILL, k, |p| {
                p.dot(12.0, 12.0, 5.5, theme::BAD.a(0.3));
                p.dot(12.0, 12.0, 3.0, theme::BAD);
            })?,
            Focus::Agent => {
                g.draw(&layer, size, size, k, |p| {
                    p.icon(
                        icon::app(&crate::config::AppEntry { icon: "claude".into(), ..Default::default() }).as_deref().unwrap_or(""),
                        0.0,
                        0.0,
                        size,
                        ink,
                    )
                })?;
                layer.visual.SetOffset(v3(px(x, k), px((PILL - size) / 2.0, k)))?;
                layer.visual.SetCenterPoint(v3(size * k / 2.0, size * k / 2.0))?;
                g.tick(&layer.visual, h!("RotationAngle"), "c.t * 1.2566")?;
            }
            Focus::Media => {
                let art = s.media.as_ref().and_then(|m| m.art.clone());
                g.draw(&layer, PILL, PILL, k, |p| match &art {
                    Some(a) if alone => p.pixels(&a.pixels, a.side, a.side, Rect::new(1.5, 1.5, 21.0, 21.0), 10.5),
                    Some(a) => p.pixels(&a.pixels, a.side, a.side, Rect::new(6.0, 3.5, 17.0, 17.0), 5.0),
                    None => p.icon(icon::ui("music"), if alone { 4.0 } else { 6.0 }, 4.0, 16.0, ink),
                })?;
            }
        }
        Ok((root, f == Focus::Agent))
    }

    /// Everything inside the pill. `new` words arrive as light; the same words in a new layout do not.
    fn face(&self, g: &Gfx, f: Focus, s: &State, d: &Desk, room: f32, new: bool) -> Result<Face> {
        let (k, ink) = (self.k, d.theme.ink());
        let root = g.group()?;
        let (mark, mut moving) = self.mark(g, f, s, d, false)?;
        put_on_top(&root, &mark)?;
        let (title, sub) = match f {
            Focus::Trouble => (s.trouble().remove(0), String::new()),
            Focus::Agent => (s.agents.first().map(|a| a.title.clone()).unwrap_or_default(), "Working".to_string()),
            Focus::Media => s.media.as_ref().map(|m| (m.title.clone(), m.artist.clone())).unwrap_or_default(),
        };
        let more = if f == Focus::Agent && s.working() > 1 { s.working() } else { 0 };
        let tail = if f == Focus::Media || more > 0 { 25.0 } else { 0.0 };
        let start = if f == Focus::Trouble { 24.0 } else { 32.0 };
        let space = room - start - 12.0 - tail;
        let (whole, whole_sub) = (g.text(&title, TITLE, 4000.0).w, g.text(&sub, SUB, 4000.0).w);
        let sub = g.text(&sub, SUB, space * 0.42);
        let sub_w = if sub.w > 0.0 && space > 170.0 { sub.w + 7.0 } else { 0.0 };
        let shortened = whole > space - sub_w || whole_sub > sub_w;

        let how = Line { ink, halo: d.theme.halo(), height: PILL, spark: new && d.theme.light != crate::config::Light::Off };
        let (line, w) = g.line(&title, TITLE, space - sub_w, k, how)?;
        line.SetOffset(v3(px(start, k), 0.0))?;
        put_on_top(&root, &line)?;
        if sub_w > 0.0 {
            let l = g.layer()?;
            g.draw(&l, sub.w + 2.0, PILL, k, |p| p.text_with_halo(&sub, 0.0, PILL / 2.0, ink.dim(0.62), d.theme.halo().dim(0.6)))?;
            l.visual.SetOffset(v3(px(start + w + 7.0, k), 0.0))?;
            put_on_top(&root, &l.visual)?;
        }
        let end = start + w + sub_w;
        if more > 0 {
            let (l, t) = (g.layer()?, g.text(&more.to_string(), Style::mono(105), 20.0));
            g.draw(&l, 17.0, PILL, k, |p| {
                p.fill(Rect::new(0.0, 4.0, 17.0, 16.0), 6.0, ink.a(0.15));
                p.text(&t, 8.5 - t.w / 2.0, PILL / 2.0, ink);
            })?;
            l.visual.SetOffset(v3(px(end + 8.0, k), 0.0))?;
            put_on_top(&root, &l.visual)?;
        }
        if f == Focus::Media {
            moving = true;
            for (i, speed) in [5.7, 8.3, 6.9].into_iter().enumerate() {
                let b = g.sprite(&g.gradient(v2(0.0, 0.0), v2(0.0, 1.0), &[(0.0, Ink::hex(0xF0A6DE)), (1.0, Ink::hex(0x7DBBFF))])?)?;
                b.SetSize(v2(px(2.0, k), px(12.0, k)))?;
                b.SetCenterPoint(v3(0.0, px(6.0, k)))?;
                b.SetOffset(v3(px(end + 10.0 + i as f32 * 4.0, k), px(6.0, k)))?;
                g.tick(&b, h!("Scale.Y"), &format!("0.6 + 0.24 * Sin(c.t * {speed:.1}) + 0.14 * Sin(c.t * 11.3 + {speed:.1})"))?;
                put_on_top(&root, &b)?;
            }
        }
        Ok(Face { root, w: end + tail + 12.0, moving, shortened })
    }

    // ---------- The pointer ----------
    pub fn hit(&self, x: f32) -> Option<Id> {
        for p in [&self.pill, &self.bubble] {
            if let Some(id) = p.id.filter(|_| x >= p.x && x < p.x + p.frame.size.get().0 / self.k) {
                return Some(id);
            }
        }
        // The very first and last pixels count too, so a throw into the corner lands.
        let x = x.clamp(EDGE, self.w - EDGE - 0.1);
        self.items.iter().find(|i| i.shown && x >= i.x && x < i.x + i.w).map(|i| i.id)
    }

    /// Where a panel should hang from.
    pub fn anchor(&self, id: Id) -> (f32, f32) {
        let pill = [&self.pill, &self.bubble].into_iter().find(|p| p.id == Some(id));
        if let Some(p) = pill {
            return (p.x, p.frame.size.get().0 / self.k);
        }
        self.items.iter().find(|i| i.id == id && i.shown).map_or((self.w / 2.0, 0.0), |i| (i.x, i.w))
    }

    /// Every panel on this bar from left to right, for the arrow keys.
    pub fn panels(&self) -> Vec<Id> {
        let mut all: Vec<(f32, Id)> = self.items.iter().filter(|i| i.shown && i.id.panel().is_some()).map(|i| (i.x, i.id)).collect();
        all.extend([&self.pill, &self.bubble].into_iter().filter_map(|p| Some((p.x, p.id?))));
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        all.into_iter().map(|(_, id)| id).collect()
    }

    pub fn point(&mut self, g: &Gfx, x: f32, d: &Desk) -> Result<()> {
        let k = self.k;
        let first = !std::mem::replace(&mut self.over, true);
        let id = self.hit(x);
        let was = self.hover.on.get();
        let item = self.items.iter().find(|i| Some(i.id) == id).map(|i| (i.id, i.x, i.w));
        if first || was != item.map(|i| i.0) {
            self.hover.show(g, item.map(plate_for), k)?;
            for p in [&self.pill, &self.bubble] {
                let s = if p.id.is_some() && p.id == id { 1.03 } else { 1.0 };
                grow(g, &p.root, p.frame.size.get(), s)?;
            }
            // The app under the pointer hops.
            if let Some(i) = self.items.iter().find(|i| Some(i.id) == id && matches!(i.id, Id::App(_)) && was != id) {
                g.vector3(&i.layer.visual, h!("Offset"), Some(v3(0.0, -2.5 * k)), v3(0.0, 0.0), 520, 0, Ease::Spring)?;
            }
        }
        let to = v3(x * k, px(HEIGHT, k) - k.max(1.0).floor());
        if first {
            self.follow.StopAnimation(h!("Offset.X"))?;
            self.follow.SetOffset(to)?;
            self.attention(g, d)?;
        } else {
            g.follow(&self.follow, to.X)?;
        }
        let lit = d.open.is_none() && d.theme.light != crate::config::Light::Off;
        g.fade(
            &self.follow,
            if !lit {
                0.0
            } else if d.theme.light == crate::config::Light::Soft {
                0.5
            } else {
                1.0
            },
            320,
        )?;
        // The Orb looks at the pointer.
        let dx = x - EDGE - 16.0;
        self.look(g, dx.signum() * (dx.abs() / 26.0).min(3.2), 0.8)
    }

    pub fn leave(&mut self, g: &Gfx, d: &Desk) -> Result<()> {
        self.over = false;
        self.release(g)?;
        self.hover.show(g, None, self.k)?;
        g.fade(&self.follow, 0.0, 420)?;
        for p in [&self.pill, &self.bubble] {
            grow(g, &p.root, p.frame.size.get(), 1.0)?;
        }
        self.look(g, 0.0, 0.0)?;
        self.attention(g, d)
    }

    fn look(&self, g: &Gfx, x: f32, y: f32) -> Result<()> {
        g.vector3(&self.orb.eyes, h!("Offset"), None, v3(x * self.k, y * self.k), 300, 0, Ease::Out)
    }

    pub fn blink(&self, g: &Gfx) -> Result<()> {
        if self.hidden || g.still.get() {
            return Ok(());
        }
        let a = g.c.CreateScalarKeyFrameAnimation()?;
        for (at, v) in [(0.0, 1.0), (0.45, 0.14), (1.0, 1.0)] {
            a.InsertKeyFrame(at, v)?;
        }
        a.SetDuration(windows::Foundation::TimeSpan { Duration: 2_400_000 })?;
        self.orb.eyes.cast::<windows::UI::Composition::CompositionObject>()?.StartAnimation(h!("Scale.Y"), &a)
    }

    pub fn press(&mut self, g: &Gfx, id: Id) -> Result<()> {
        self.pressed = Some(id);
        if id == Id::Panel(Panel::Orvyn) {
            return g.vector3(
                &self.orb.root,
                h!("Scale"),
                Some(windows_numerics::Vector3 { X: 0.82, Y: 0.82, Z: 1.0 }),
                windows_numerics::Vector3 { X: 1.0, Y: 1.0, Z: 1.0 },
                460,
                0,
                Ease::Spring,
            );
        }
        match self.items.iter().find(|i| i.id == id) {
            Some(i) => grow(g, &i.root, (i.w * self.k, HEIGHT * self.k), 0.93),
            None => Ok(()),
        }
    }

    pub fn release(&mut self, g: &Gfx) -> Result<()> {
        match self.pressed.take().and_then(|id| self.items.iter().find(|i| i.id == id)) {
            Some(i) => grow(g, &i.root, (i.w * self.k, HEIGHT * self.k), 1.0),
            None => Ok(()),
        }
    }
}

fn plate_for((id, x, w): (Id, f32, f32)) -> (Id, f32, f32) {
    match id {
        Id::Panel(Panel::Orvyn) => (id, x, w - 1.0),
        Id::App(_) => (id, x + 1.0, w - 2.0),
        _ => (id, x, w),
    }
}

fn grow(g: &Gfx, what: &ContainerVisual, size: (f32, f32), to: f32) -> Result<()> {
    what.SetCenterPoint(v3(size.0 / 2.0, size.1 / 2.0))?;
    let to = windows_numerics::Vector3 { X: to, Y: to, Z: 1.0 };
    g.vector3(what, h!("Scale"), None, to, if to.X < 1.0 { 90 } else { 340 }, 0, if to.X < 1.0 { Ease::Out } else { Ease::Spring })
}

fn app_mark(g: &Gfx, root: &ContainerVisual, k: f32) -> Result<(SpriteVisual, Frame)> {
    let frame = g.frame(px(3.0, k), px(2.0, k).max(2.0))?;
    let v = g.sprite(&g.gradient(
        v2(0.0, 0.0),
        v2(1.0, 0.0),
        &[(0.0, Ink::hex(0xC765FA)), (0.5, Ink::hex(0xF0FBFF)), (1.0, Ink::hex(0x7DBBFF))],
    )?)?;
    g.fill(&v, &frame, 0.0)?;
    g.round(&v, &frame, k)?;
    v.SetOffset(v3(px(14.0, k), px(28.0, k)))?;
    v.SetOpacity(0.0)?;
    put_on_top(root, &v)?;
    Ok((v, frame))
}

/// A faint copy around a glyph, so that it holds up over a wallpaper.
fn shade(p: &Pen, svg: &str, x: f32, y: f32, size: f32, halo: Ink) {
    if halo.a > 0.0 {
        for (dx, dy) in [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0), (0.0, 1.8)] {
            p.icon(svg, x + dx, y + dy, size, halo.dim(0.14));
        }
    }
}

pub fn health_ink(h: Health) -> Ink {
    match h {
        Health::Bad => theme::BAD,
        Health::Starting => theme::WAIT,
        Health::Ok => theme::OK,
        Health::Off => Ink::WHITE.a(0.4),
    }
}

/// The two lamps: the servers far away, and the containers here.
fn lamps(s: &State) -> [Option<Health>; 2] {
    let far = if s.servers.iter().any(|v| v.up == Some(false)) {
        Some(Health::Bad)
    } else if s.servers.iter().any(|v| v.up == Some(true)) || s.tailnet.on {
        Some(Health::Ok)
    } else {
        None
    };
    let here = s.docker.containers.iter().map(|c| c.health).filter(|h| *h != Health::Off).min().or(s.docker.on.then_some(Health::Ok));
    [far, here]
}

/// Nearly out of video memory, or hotter than a card should run.
fn is_hot(s: &State) -> bool {
    s.system.gpu.as_ref().is_some_and(|g| g.used * 100 > g.total * 92 || g.temperature > 84)
}

fn face_panel(f: Focus) -> Panel {
    match f {
        Focus::Trouble => Panel::Servers,
        Focus::Agent => Panel::Agents,
        Focus::Media => Panel::Media,
    }
}

fn face_key(f: Focus, s: &State) -> String {
    match f {
        Focus::Trouble => format!("trouble {}", s.trouble().first().cloned().unwrap_or_default()),
        Focus::Agent => format!("agent {} {}", s.agents.first().map(|a| a.title.as_str()).unwrap_or(""), s.working()),
        Focus::Media => s.media.as_ref().map(|m| format!("media {} {} {}", m.title, m.artist, m.art.is_some())).unwrap_or_default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items(menus: usize, apps: usize) -> Vec<(Id, f32, bool)> {
        let mut v = vec![(Id::Panel(Panel::Orvyn), 33.0, true), (Id::Panel(Panel::App), 110.0, true)];
        v.extend((0..menus).map(|i| (Id::Panel(Panel::Menu(i)), 52.0, true)));
        v.extend((0..apps).map(|i| (Id::App(i), 31.0, false)));
        v.extend(
            [
                (Panel::Servers, 34.0),
                (Panel::Compute, 82.0),
                (Panel::Network, 63.0),
                (Panel::Sound, 34.0),
                (Panel::Control, 34.0),
                (Panel::Calendar, 140.0),
            ]
            .map(|(p, w)| (Id::Panel(p), w, false)),
        );
        v
    }

    #[test]
    fn a_wide_display_keeps_everything() {
        assert!(drop_order(1920.0, &items(6, 6)).is_empty());
        assert_eq!(middle_space(1920.0, 460.0, 590.0), (602.0, 716.0));
    }

    #[test]
    fn a_narrow_display_drops_menus_before_apps() {
        let all = items(6, 6);
        let gone = drop_order(1080.0, &all);
        // Three menus are not enough here, so the last apps follow, and only as many as it takes.
        assert_eq!(gone[..3], [5, 4, 3].map(|i| Id::Panel(Panel::Menu(i))));
        assert!(!gone[3..].is_empty() && gone[3..].iter().all(|id| matches!(id, Id::App(3..))), "{gone:?}");
        let side = |left: bool, gone: &[Id]| EDGE + all.iter().filter(|i| i.2 == left && !gone.contains(&i.0)).map(|i| i.1).sum::<f32>();
        let room = |gone: &[Id]| 1080.0 - side(true, gone) - side(false, gone) - 2.0 * AIR;
        assert!(room(&gone) >= MIDDLE_SPACE && room(&gone[..gone.len() - 1]) < MIDDLE_SPACE);
        // The middle moves aside rather than shrink.
        let (from, space) = middle_space(1080.0, side(true, &gone), side(false, &gone));
        assert!(from >= side(true, &gone) && from + space <= 1080.0 - side(false, &gone) && space >= MIDDLE_SPACE);
    }

    #[test]
    fn a_tiny_display_keeps_the_essentials() {
        let gone = drop_order(400.0, &items(6, 6));
        for id in [Panel::Orvyn, Panel::App, Panel::Control, Panel::Calendar] {
            assert!(!gone.contains(&Id::Panel(id)));
        }
        assert_eq!(gone.len(), 13);
    }
}
