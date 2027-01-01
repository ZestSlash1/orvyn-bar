//! The one window that shows whichever panel is open. It covers its display below the bar, so that a click anywhere
//! else closes the panel, as on a Mac.
use crate::act::Act;
use crate::bar::{Id, Panel};
use crate::config::Light;
use crate::draw::api::{h, ContainerVisual, DesktopWindowTarget, Result, SpriteVisual, HWND};
use crate::draw::light::Shape;
use crate::draw::rim::Rim;
use crate::draw::shapes::Kind;
use crate::draw::{put_on_top, px, scale, take_off, v2, v3, Ease, Frame, Gfx, Ink, Layer, Plate, Rect};
use crate::page::Page;
use crate::settings::Do;
use crate::theme::{Theme, METER};
use std::collections::HashMap;

const RADIUS: f32 = 18.0;
/// Between the bar and the panel.
pub const GAP: f32 = 7.0;

pub struct Open {
    pub panel: Panel,
    pub from: Id,
    pub display: usize,
    /// Left edge and width of what it hangs from.
    pub anchor: (f32, f32),
}

struct Gauge {
    root: ContainerVisual,
    frame: Frame,
}

/// The parts that depend on the material and the display's scale.
struct Dress {
    theme: Theme,
    k: f32,
    root: ContainerVisual,
    rim: Rim,
    plate: Plate,
    gauges: ContainerVisual,
    pages: ContainerVisual,
    scroller: ContainerVisual,
    thumb: SpriteVisual,
    /// Blinks where the next letter goes.
    caret: SpriteVisual,
}

pub struct Sheet {
    pub hwnd: HWND,
    _target: DesktopWindowTarget,
    stage: ContainerVisual,
    frame: Frame,
    dress: Option<Dress>,
    page: Option<Page>,
    layer: Option<Layer>,
    scroll_layer: Option<Layer>,
    gauges: HashMap<&'static str, Gauge>,
    pub open: Option<Open>,
    pub closing: bool,
    x: f32,
    /// From the top of its window to the panel.
    pub gap: f32,
    selected: Option<usize>,
    scroll: f32,
}

impl Sheet {
    pub fn new(g: &Gfx, hwnd: HWND) -> Result<Sheet> {
        let (target, root) = g.attach(hwnd)?;
        let stage = g.group()?;
        stage.SetOpacity(0.0)?;
        put_on_top(&root, &stage)?;
        Ok(Sheet {
            hwnd,
            _target: target,
            stage,
            frame: g.frame(10.0, 10.0)?,
            dress: None,
            page: None,
            layer: None,
            scroll_layer: None,
            gauges: HashMap::new(),
            open: None,
            closing: false,
            x: 0.0,
            gap: GAP,
            selected: None,
            scroll: 0.0,
        })
    }

    #[cfg(windows)]
    pub fn is_lit(&self) -> bool {
        self.open.is_some() && self.dress.as_ref().is_some_and(|d| d.rim.is_lit())
    }

    fn put_on(&mut self, g: &Gfx, theme: Theme, k: f32) -> Result<()> {
        if self.dress.as_ref().is_some_and(|d| d.theme == theme && d.k == k) {
            return Ok(());
        }
        let root = g.group()?;
        put_on_top(&root, &g.shadow(&self.frame, RADIUS, k)?)?;
        put_on_top(&root, &g.material(Kind::Card, theme, &self.frame, RADIUS, k)?)?;
        let rim = Rim::new(g, Shape::Card, &self.frame, k)?;
        put_on_top(&root, &rim.root)?;
        let inner = g.group()?;
        g.fill(&inner, &self.frame, 0.0)?;
        g.round(&inner, &self.frame, px(RADIUS - 1.0, k))?;
        put_on_top(&root, &inner)?;

        let plate = g.plate_of(Ink::WHITE.a(0.11))?;
        plate.visual.SetOpacity(0.0)?;

        let (pages, scroller, gauges) = (g.group()?, g.group()?, g.group()?);
        g.clip(&scroller)?;
        let thumb = g.sprite(&g.colour(Ink::WHITE.a(0.34))?)?;
        thumb.SetOpacity(0.0)?;
        put_on_top(&inner, &plate.visual)?;
        for v in [&pages, &scroller, &gauges] {
            put_on_top(&inner, v)?;
        }
        put_on_top(&inner, &thumb)?;
        let caret = g.sprite(&g.colour(Ink::hex(0xB9DCFF))?)?;
        caret.SetOpacity(0.0)?;
        put_on_top(&inner, &caret)?;
        put_on_top(&self.stage, &root)?;
        let lit = self.open.is_some() && !self.closing;
        rim.light(g, &self.frame, lit, theme.light, false)?;
        if let Some(old) = self.dress.replace(Dress { theme, k, root: root.clone(), rim, plate, gauges, pages, scroller, thumb, caret }) {
            // The new material fades in over the old one, which then leaves.
            g.scalar(&root, h!("Opacity"), Some(0.0), 1.0, 260, 0, Ease::Out)?;
            g.scalar(&old.root, h!("Opacity"), Some(1.0), 0.0, 260, 140, Ease::Out)?;
            g.remove_after(&self.stage, &old.root, 480)?;
        }
        (self.layer, self.scroll_layer) = (None, None);
        self.gauges.clear();
        Ok(())
    }

    /// Opens a panel, or turns the open one into it.
    pub fn show(&mut self, g: &Gfx, theme: Theme, k: f32, open: Open, page: Page, room: (f32, f32)) -> Result<()> {
        let morph = self.open.as_ref().is_some_and(|o| o.display == open.display) && !self.closing;
        self.put_on(g, theme, k)?;
        self.closing = false;
        let list = matches!(open.panel, Panel::Orvyn | Panel::App | Panel::Menu(_));
        let middle = open.anchor.0 + open.anchor.1 / 2.0;
        let x = if list { open.anchor.0 } else { middle - page.w / 2.0 }.min(room.0 - page.w - 8.0).max(8.0).round();
        let to = v3(px(x, k), px(self.gap, k));
        self.x = x;
        self.open = Some(open);
        self.scroll = 0.0;
        self.select(g, None)?;
        self.frame.resize(g, px(page.w, k), px(page.h, k), if morph { 400 } else { 0 }, Ease::Out)?;
        if morph {
            g.vector3(&self.stage, h!("Offset"), None, to, 400, 0, Ease::Out)?;
        } else {
            self.stage.StopAnimation(h!("Offset"))?;
            self.stage.SetOffset(to)?;
            // It grows out of the thing that was pressed.
            self.stage.SetCenterPoint(v3(px(middle - x, k), px(-self.gap, k)))?;
            g.vector3(&self.stage, h!("Scale"), Some(scale(0.93)), scale(1.0), 380, 0, Ease::Spring)?;
            g.scalar(&self.stage, h!("Opacity"), Some(0.0), 1.0, 150, 0, Ease::Out)?;
        }
        self.clear(g)?;
        if let Some(d) = &self.dress {
            if !morph {
                d.rim.light(g, &self.frame, false, theme.light, false)?;
            }
            d.rim.light(g, &self.frame, true, theme.light, false)?;
        }
        self.fill(g, page, morph)
    }

    /// What the last page painted fades out.
    fn clear(&mut self, g: &Gfx) -> Result<()> {
        let Some(d) = &self.dress else { return Ok(()) };
        for (layer, parent) in [(self.layer.take(), &d.pages), (self.scroll_layer.take(), &d.scroller)] {
            if let Some(old) = layer {
                g.retire(parent, &old.visual, 110)?;
            }
        }
        for (_, gauge) in self.gauges.drain() {
            g.retire(&d.gauges, &gauge.root, 110)?;
        }
        Ok(())
    }

    /// Goes on to another page of the panel that is already open.
    pub fn turn(&mut self, g: &Gfx, theme: Theme, page: Page) -> Result<()> {
        let Some(k) = self.dress.as_ref().map(|d| d.k) else { return Ok(()) };
        self.put_on(g, theme, k)?;
        self.select(g, None)?;
        self.scroll = 0.0;
        self.clear(g)?;
        self.frame.resize(g, px(page.w, k), px(page.h, k), 320, Ease::Out)?;
        self.fill(g, page, true)
    }

    /// Shows new contents of the panel that is already open.
    pub fn update(&mut self, g: &Gfx, theme: Theme, page: Page) -> Result<()> {
        let Some(d) = &self.dress else { return Ok(()) };
        let k = d.k;
        self.put_on(g, theme, k)?;
        self.frame.resize(g, px(page.w, k), px(page.h, k), 300, Ease::Out)?;
        let was = self.selected.and_then(|i| Some((i, self.act(i)?)));
        self.fill(g, page, false)?;
        // What was under the pointer may have moved or gone.
        let still = was.and_then(|(i, act)| {
            let hits = &self.page.as_ref()?.hits;
            let same = |i: &usize| hits.get(*i).is_some_and(|h| h.act == act);
            Some(i).filter(same).or_else(|| (0..hits.len()).find(same)).or(Some(i).filter(|i| *i < hits.len()))
        });
        self.select(g, still)
    }

    fn fill(&mut self, g: &Gfx, page: Page, fade: bool) -> Result<()> {
        let Some(d) = &self.dress else { return Ok(()) };
        let k = d.k;
        let fresh = |parent: &ContainerVisual| -> Result<Layer> {
            let l = g.layer()?;
            put_on_top(parent, &l.visual)?;
            if fade {
                g.scalar(&l.visual, h!("Opacity"), Some(0.0), 1.0, 260, 50, Ease::Out)?;
                g.vector3(&l.visual, h!("Offset"), Some(v3(0.0, -4.0 * k)), v3(0.0, 0.0), 320, 50, Ease::Out)?;
            }
            Ok(l)
        };
        if self.layer.is_none() {
            self.layer = Some(fresh(&d.pages)?);
        }
        if let Some(l) = &self.layer {
            g.draw(l, page.w, page.h, k, |p| page.paint.iter().for_each(|f| f(p)))?;
        }
        match &page.scroll {
            Some(s) => {
                d.scroller.SetOffset(v3(0.0, px(s.view.y, k)))?;
                d.scroller.SetSize(v2(px(s.view.w, k), px(s.view.h, k)))?;
                if self.scroll_layer.is_none() {
                    self.scroll_layer = Some(fresh(&d.scroller)?);
                }
                if let Some(l) = &self.scroll_layer {
                    g.draw(l, s.view.w, s.h.max(1.0), k, |p| s.paint.iter().for_each(|f| f(p)))?;
                }
            }
            None => {
                if let Some(old) = self.scroll_layer.take() {
                    g.retire(&d.scroller, &old.visual, 60)?;
                }
            }
        }
        for m in &page.meters {
            let w = if m.share <= 0.0 { 0.0 } else { (m.r.w * m.share).max(m.r.h.min(8.0)) };
            let (w, h) = (px(w, k), px(m.r.h, k));
            let known = self.gauges.contains_key(m.id);
            if !known {
                let root = g.group()?;
                let frame = g.frame(0.0, h)?;
                g.fill(&root, &frame, 0.0)?;
                g.round(&root, &frame, px(if m.white { 10.0 } else { m.r.h / 2.0 }, k))?;
                let white = [(0.0, Ink::hex(0xC9D3E6)), (1.0, Ink::WHITE)];
                let paint = g.sprite(&g.gradient(v2(0.0, 0.0), v2(1.0, 0.0), if m.white { &white } else { &METER })?)?;
                paint.SetSize(v2(px(m.r.w, k), h))?;
                put_on_top(&root, &paint)?;
                put_on_top(&d.gauges, &root)?;
                self.gauges.insert(m.id, Gauge { root, frame });
            }
            if let Some(gauge) = self.gauges.get(m.id) {
                gauge.root.SetOffset(v3(px(m.r.x, k), px(m.r.y, k)))?;
                gauge.frame.resize(
                    g,
                    w,
                    h,
                    if m.white {
                        160
                    } else if known {
                        700
                    } else {
                        900
                    },
                    Ease::Out,
                )?;
            }
        }
        let gone: Vec<_> = self.gauges.keys().filter(|id| !page.meters.iter().any(|m| m.id == **id)).copied().collect();
        for id in gone {
            if let Some(gauge) = self.gauges.remove(id) {
                g.retire(&d.gauges, &gauge.root, 80)?;
            }
        }
        match page.areas.iter().find_map(|a| a.caret) {
            Some(r) => {
                d.caret.SetOffset(v3(px(r.x, k), px(r.y, k)))?;
                d.caret.SetSize(v2(px(r.w, k).max(1.0), px(r.h, k)))?;
            }
            None => d.caret.SetOpacity(0.0)?,
        }
        self.page = Some(page);
        let scroll = self.scroll;
        self.scroll_to(g, scroll, false)
    }

    /// Starts closing. `finish` follows once it has faded.
    pub fn close(&mut self, g: &Gfx) -> Result<()> {
        if self.open.is_none() || self.closing {
            return Ok(());
        }
        self.closing = true;
        g.vector3(&self.stage, h!("Scale"), None, scale(0.97), 140, 0, Ease::In)?;
        g.scalar(&self.stage, h!("Opacity"), None, 0.0, 130, 0, Ease::In)
    }

    pub fn finish(&mut self, g: &Gfx) -> Result<()> {
        if let Some(d) = &self.dress {
            d.rim.light(g, &self.frame, false, Light::Off, false)?;
            d.caret.SetOpacity(0.0)?;
            for (layer, parent) in [(self.layer.take(), &d.pages), (self.scroll_layer.take(), &d.scroller)] {
                if let Some(old) = layer {
                    take_off(parent, &old.visual)?;
                }
            }
            for (_, gauge) in self.gauges.drain() {
                take_off(&d.gauges, &gauge.root)?;
            }
        }
        (self.page, self.open, self.closing, self.selected) = (None, None, false, None);
        Ok(())
    }

    // ---------- The pointer and the keys ----------
    /// Whether a point in the window, in logical pixels, is on the card.
    pub fn covers(&self, x: f32, y: f32) -> bool {
        self.page.as_ref().is_some_and(|p| Rect::new(self.x, self.gap, p.w, p.h).has(x, y))
    }

    pub fn hit(&self, x: f32, y: f32) -> Option<usize> {
        let (x, y) = (x - self.x, y - self.gap);
        let page = self.page.as_ref()?;
        // Later ones lie on top: a button in a row comes after the row.
        page.hits
            .iter()
            .enumerate()
            .rev()
            .find(|(_, h)| {
                if h.scrolls {
                    page.scroll.as_ref().is_some_and(|s| s.view.has(x, y)) && h.r.has(x, y + self.scroll)
                } else {
                    h.r.has(x, y)
                }
            })
            .map(|(i, _)| i)
    }

    pub fn act(&self, i: usize) -> Option<Act> {
        Some(self.page.as_ref()?.hits.get(i)?.act.clone())
    }

    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    pub fn select(&mut self, g: &Gfx, i: Option<usize>) -> Result<()> {
        let Some(d) = &self.dress else { return Ok(()) };
        let was = std::mem::replace(&mut self.selected, i);
        let Some(hit) = i.and_then(|i| self.page.as_ref()?.hits.get(i)).filter(|h| !h.act.shows_itself()) else {
            self.selected = i.filter(|_| self.page.is_some());
            return g.fade(&d.plate.visual, 0.0, 120);
        };
        let y = hit.r.y - if hit.scrolls { self.scroll } else { 0.0 };
        let (to, w, h) = (v3(px(hit.r.x, d.k), px(y, d.k)), px(hit.r.w, d.k), px(hit.r.h, d.k));
        d.plate.round(px(hit.radius, d.k))?;
        // Short steps glide. Long ones would sweep across the panel, so they jump.
        let page_hits = self.page.as_ref().map(|p| &p.hits);
        let near = was
            .and_then(|w| page_hits?.get(w))
            .is_some_and(|o| (o.r.y - hit.r.y).abs() < 64.0 && (o.r.w - hit.r.w).abs() < 60.0 && o.scrolls == hit.scrolls);
        let ms = if near && was != i { 170 } else { 0 };
        d.plate.frame.resize(g, w, h, ms, Ease::Out)?;
        if ms > 0 {
            g.vector3(&d.plate.visual, h!("Offset"), None, to, ms, 0, Ease::Out)?;
        } else {
            d.plate.visual.StopAnimation(h!("Offset"))?;
            d.plate.visual.SetOffset(to)?;
        }
        g.fade(&d.plate.visual, 1.0, 80)
    }

    pub fn pressed(&self, down: bool) -> Result<()> {
        match &self.dress {
            Some(d) => d.plate.colour(Ink::WHITE.a(if down { 0.2 } else { 0.11 })),
            None => Ok(()),
        }
    }

    /// Moves the selection with the arrow keys.
    pub fn step(&mut self, g: &Gfx, by: isize) -> Result<()> {
        let Some(page) = &self.page else { return Ok(()) };
        let n = page.hits.len() as isize;
        if n == 0 {
            return Ok(());
        }
        let next = match self.selected {
            Some(i) => (i as isize + by).rem_euclid(n),
            None if by > 0 => 0,
            None => n - 1,
        } as usize;
        // Bring it into view first, so the highlight lands where the row is.
        if let (Some(s), true) = (&page.scroll, page.hits[next].scrolls) {
            let r = page.hits[next].r;
            let (top, bottom) = (r.y - s.view.y, r.y + r.h - s.view.y - s.view.h);
            let to = self.scroll.clamp(bottom.max(0.0), top.max(0.0));
            self.scroll_to(g, to, true)?;
        }
        self.select(g, Some(next))
    }

    pub fn wheel(&mut self, g: &Gfx, notches: f32) -> Result<()> {
        self.scroll_to(g, self.scroll - notches * 84.0, true)
    }

    fn scroll_to(&mut self, g: &Gfx, to: f32, smooth: bool) -> Result<()> {
        let (Some(d), Some(page)) = (&self.dress, &self.page) else { return Ok(()) };
        // The panel before this one may have left its mark behind.
        let Some(s) = &page.scroll else { return g.fade(&d.thumb, 0.0, 80) };
        let most = (s.h - s.view.h).max(0.0);
        let from = std::mem::replace(&mut self.scroll, to.clamp(0.0, most));
        if let Some(l) = &self.scroll_layer {
            let at = v3(0.0, -px(self.scroll, d.k));
            if smooth {
                g.vector3(&l.visual, h!("Offset"), None, at, 220, 0, Ease::Out)?;
            } else if most > 0.0 || from != 0.0 {
                l.visual.StopAnimation(h!("Offset"))?;
                l.visual.SetOffset(at)?;
            }
        }
        if most > 0.0 {
            let long = (s.view.h * s.view.h / s.h).max(26.0);
            let y = s.view.y + (s.view.h - long) * self.scroll / most;
            d.thumb.SetSize(v2(px(3.0, d.k), px(long, d.k)))?;
            g.vector3(&d.thumb, h!("Offset"), None, v3(px(page.w - 6.0, d.k), px(y, d.k)), if smooth { 220 } else { 1 }, 0, Ease::Out)?;
        }
        g.fade(&d.thumb, if most > 0.0 { 1.0 } else { 0.0 }, 200)
    }

    /// Starts the keys from the thing that does `act`.
    pub fn stand_on(&mut self, act: &Act) {
        self.selected = self.page.as_ref().and_then(|p| p.hits.iter().position(|h| h.act == *act));
    }

    // ---------- Writing ----------
    fn area(&self) -> Option<(Rect, Rect)> {
        self.page.as_ref()?.areas.iter().find_map(|a| Some((a.r, a.caret?)))
    }

    pub fn show_caret(&self, on: bool) -> Result<()> {
        match &self.dress {
            Some(d) => d.caret.SetOpacity(if on && self.area().is_some() { 1.0 } else { 0.0 }),
            None => Ok(()),
        }
    }

    /// Where the caret is in the window, in logical pixels from its top left.
    pub fn caret(&self) -> Option<Rect> {
        self.area().map(|(_, c)| Rect { x: c.x + self.x, y: c.y + self.gap, ..c })
    }

    /// How far into a line's letters a point is, for the line that it was pressed on.
    pub fn along(&self, line: usize, x: f32) -> Option<f32> {
        self.page.as_ref()?.areas.iter().find(|a| a.line == line).map(|a| x - self.x - a.r.x)
    }

    /// Whether the pointer is over something to write in.
    pub fn is_on_text(&self, i: Option<usize>) -> bool {
        i.and_then(|i| self.act(i)).is_some_and(|a| matches!(a, Act::Settings(Do::Field(_))))
    }

    /// Where along the volume slider a point is, from 0 to 1.
    pub fn along_volume(&self, x: f32) -> Option<f32> {
        let r = self.page.as_ref()?.hits.iter().find(|h| h.act == Act::Volume)?.r;
        Some(((x - self.x - r.x) / r.w).clamp(0.0, 1.0))
    }
}
