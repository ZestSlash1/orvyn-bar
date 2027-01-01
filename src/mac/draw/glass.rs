//! The three materials on a Mac: Obsidian (solid), Frosted (deep blur) and Clear (almost nothing).
//!
//! The bar covers the Mac's own menu bar, so it has to be opaque: its glass is a strip of the wallpaper, prepared once.
//! A panel lies over other apps, so its glass is the system's live one, kept under the card while that moves.
use super::api::{h, ContainerVisual, Property, Result, SpriteVisual, Visual};
use super::shapes::{self, outside, Kind, SHADOW};
use super::{put_on_top, px, v2, v3, Brush, Ease, Frame, Gfx, Ink, Part};
use crate::config::Material;
use crate::theme::Theme;
use objc2::rc::Retained;
use objc2_app_kit::*;
use objc2_core_foundation::{CFRetained, CGPoint, CGRect, CGSize};
use objc2_core_graphics::CGImage;
use objc2_foundation::{ns_string, NSNumber, NSString, NSValue};
use objc2_quartz_core::{CALayer, CATransform3D, NSValueCATransform3DAdditions as _};
use std::cell::Cell;
use std::rc::Weak;

/// The wallpaper behind one bar, and whatever shows it.
#[derive(Default)]
pub struct Wall {
    picture: Option<CFRetained<CGImage>>,
    who: Vec<Weak<super::api::Node>>,
}

/// The system's glass under the open panel. It is a view, not a layer of the tree, so it copies what the card does.
pub struct Glass {
    clip: Retained<NSView>,
    effect: Retained<NSVisualEffectView>,
    /// The top of the panel window's tree; the card is its direct child.
    root: Visual,
    k: f64,
    /// Where the card is and how large, in points from the top left.
    at: Cell<(f64, f64)>,
    size: Cell<(f64, f64)>,
}

impl Glass {
    pub fn new(over: &NSView, root: &Visual, k: f32) -> Glass {
        let mtm = objc2::MainThreadMarker::from(over);
        let clip = NSView::new(mtm);
        clip.setWantsLayer(true);
        let effect = NSVisualEffectView::new(mtm);
        effect.setBlendingMode(NSVisualEffectBlendingMode::BehindWindow);
        effect.setState(NSVisualEffectState::Active);
        effect.setAppearance(NSAppearance::appearanceNamed(unsafe { NSAppearanceNameVibrantDark }).as_deref());
        clip.addSubview(&effect);
        clip.setHidden(true);
        over.addSubview_positioned_relativeTo(&clip, NSWindowOrderingMode::Below, None);
        if let Some(layer) = clip.layer() {
            layer.setMasksToBounds(true);
        }
        Glass { clip, effect, root: root.clone(), k: k as f64, at: Default::default(), size: Default::default() }
    }

    pub fn scaled(&mut self, k: f32) {
        self.k = k as f64;
    }

    fn holds(&self, what: &Visual) -> bool {
        what.layer().superlayer().is_some_and(|l| std::ptr::eq(&*l, self.root.layer()))
    }

    fn show(&self, material: Material, radius: f32) {
        self.clip.setHidden(material == Material::Obsidian);
        self.effect.setMaterial(match material {
            Material::Clear => NSVisualEffectMaterial::FullScreenUI,
            _ => NSVisualEffectMaterial::HUDWindow,
        });
        // The blurred copy laid thinly over the desktop itself: see-through, but a page of text behind stays calm.
        self.effect.setAlphaValue(if material == Material::Clear { 0.72 } else { 1.0 });
        if let Some(layer) = self.clip.layer() {
            layer.setCornerRadius(radius as f64);
        }
    }

    /// Views count from the bottom of the window.
    fn place(&self) {
        let ((x, y), (w, h)) = (self.at.get(), self.size.get());
        let tall = unsafe { self.clip.superview() }.map_or(0.0, |v| v.bounds().size.height);
        self.clip.setFrame(CGRect::new(CGPoint::new(x, tall - y - h), CGSize::new(w, h)));
    }

    fn change(&self, g: &Gfx, change: impl FnOnce(), path: &NSString, read: impl Fn(&CALayer) -> Retained<NSValue>, ms: u32, e: Ease) {
        let Some(layer) = self.clip.layer() else { return change() };
        let was = read(&Gfx::shown(&layer));
        change();
        g.change(&layer, path, Some(&was), &read(&layer), ms, 0, e);
    }

    fn position(&self, g: &Gfx, ms: u32, e: Ease, change: impl FnOnce()) {
        self.change(g, change, Property::Offset.path(), |l| unsafe { NSValue::valueWithPoint(l.position()) }, ms, e);
    }

    fn resized(&self, g: &Gfx, w: f32, h: f32, ms: u32, e: Ease) {
        let old = self.size.replace((w as f64 / self.k, h as f64 / self.k));
        let new = self.size.get();
        // While the card shrinks, the glass must still fill what is left of its old size.
        let large = CGSize::new(old.0.max(new.0), old.1.max(new.1));
        let path = ns_string!("bounds.size");
        self.position(g, ms, e, || self.change(g, || self.place(), path, |l| unsafe { NSValue::valueWithSize(l.bounds().size) }, ms, e));
        self.effect.setFrame(CGRect::new(CGPoint::new(0.0, new.1 - large.height), large));
    }

    /// The card moved.
    pub fn moved(&self, g: &Gfx, what: &Visual, ms: u32, e: Ease) {
        if self.holds(what) {
            let o = what.offset();
            self.at.set((o.x / self.k, o.y / self.k));
            self.position(g, ms, e, || self.place());
        }
    }

    pub fn faded(&self, g: &Gfx, what: &Visual, from: Option<f32>, to: f32, ms: u32, e: Ease) {
        let Some(layer) = self.clip.layer().filter(|_| self.holds(what)) else { return };
        let was = from.unwrap_or_else(|| Gfx::shown(&layer).opacity());
        self.clip.setAlphaValue(to as f64);
        g.change(&layer, ns_string!("opacity"), Some(&NSNumber::new_f64(was as f64)), &NSNumber::new_f64(to as f64), ms, 0, e);
    }

    /// The card grew or shrank around its centre.
    pub fn scaled_to(&self, g: &Gfx, what: &Visual, from: f64, to: f64, ms: u32, e: Ease) {
        let Some(layer) = self.clip.layer().filter(|_| self.holds(what)) else { return };
        // A card that opens was put in its place without moving there.
        let o = what.offset();
        self.at.set((o.x / self.k, o.y / self.k));
        self.place();
        let middle = what.centre();
        let (x, y) = (middle.x / self.k, self.size.get().1 - middle.y / self.k);
        // A view's layer turns around its bottom left corner.
        let around = |s: f64| CATransform3D::new_scale(s, s, 1.0).concat(CATransform3D::new_translation(x * (1.0 - s), y * (1.0 - s), 0.0));
        layer.setTransform(around(to));
        let value = |s: f64| unsafe { NSValue::valueWithCATransform3D(around(s)) };
        g.change(&layer, ns_string!("transform"), Some(&value(from)), &value(to), ms, 0, e);
    }
}

impl Gfx {
    /// The panel's glass takes the card's new size, with everything else that keeps to its frame.
    pub(super) fn glass_resized(&self, w: f32, h: f32, ms: u32, e: Ease) {
        if let Some(glass) = &*self.glass.borrow() {
            glass.resized(self, w, h, ms, e);
        }
    }

    /// Gives a bar another piece of wallpaper. What already shows the old one changes over to it.
    pub fn set_wall(&self, desk: usize, picture: Option<CFRetained<CGImage>>) {
        let mut walls = self.walls.borrow_mut();
        let wall = walls.entry(desk).or_default();
        wall.who.retain(|w| w.strong_count() > 0);
        for v in wall.who.iter().filter_map(Weak::upgrade).map(Visual) {
            match (&picture, &wall.picture) {
                (Some(new), Some(old)) => {
                    v.show(new);
                    self.change(v.layer(), ns_string!("contents"), Some((**old).as_ref()), (**new).as_ref(), 320, 0, Ease::Out);
                }
                (Some(new), None) => {
                    v.show(new);
                    let _ = self.scalar(&v, h!("Opacity"), Some(0.0), 1.0, 320, 0, Ease::Out);
                }
                (None, _) => {
                    let _ = v.SetOpacity(0.0);
                }
            }
        }
        wall.picture = picture;
    }

    /// The wallpaper behind the bar that is being dressed. Nothing where it could not be read; the window below is dark.
    fn wall(&self) -> SpriteVisual {
        let v = Visual::new();
        let mut walls = self.walls.borrow_mut();
        let wall = walls.entry(self.desk.get()).or_default();
        match &wall.picture {
            Some(p) => v.show(p),
            None => v.layer().setOpacity(0.0),
        }
        wall.who.push(v.weak());
        v
    }

    fn stack(&self, root: &ContainerVisual, frame: &Frame, v: SpriteVisual) -> Result<()> {
        self.fill(&v, frame, 0.0)?;
        put_on_top(root, &v)
    }

    /// Fine grain. It keeps a large blur from showing bands, and is what makes glass look frosted.
    fn grain(&self, strength: f32) -> Result<SpriteVisual> {
        let tile = match self.picture("grain", 96, 96, |x, y| [shapes::grain(x, y); 4])? {
            Brush::Picture(p) => Brush::Tiled(p),
            other => other,
        };
        let v = self.sprite(&tile)?;
        v.SetOpacity(strength)?;
        Ok(v)
    }

    /// A one-pixel edge that is brightest where light from above would catch it.
    fn rim_line(&self, radius: f32, k: f32, top: f32, side: f32, bottom: f32) -> Result<SpriteVisual> {
        let corner = px(radius, k) + 2.0;
        let n = corner * 2.0 + 1.0;
        let key = format!("line {radius} {k} {top} {bottom}");
        let lit = (top, side, bottom);
        let line = self.picture(&key, n as i32, n as i32, |x, y| [shapes::rim_line(x, y, n, px(radius, k), k, lit); 4])?;
        self.sprite(&self.nine(line, corner, 1.0))
    }

    /// The body of a bar, card or pill. It keeps to `frame` while that changes size.
    pub fn material(&self, kind: Kind, theme: Theme, frame: &Frame, radius: f32, k: f32) -> Result<ContainerVisual> {
        let root = self.group()?;
        let shade = |stops: &[(f32, Ink)]| self.sprite(&self.gradient(v2(0.0, 0.0), v2(0.0, 1.0), stops)?);
        let flat = |ink: Ink| self.sprite(&self.colour(ink)?);
        let (white, black) = (Ink::WHITE, Ink::BLACK);
        let body = self.group()?;
        self.fill(&body, frame, 0.0)?;
        if radius > 0.0 {
            self.round(&body, frame, px(radius, k))?;
        }
        put_on_top(&root, &body)?;
        if kind == Kind::Card {
            // Part of the card, so that the glass is only told about sizes while this card lives.
            frame.add(&body, Part::Glass);
            if let Some(glass) = &*self.glass.borrow() {
                glass.show(theme.material, radius);
            }
            let (w, h) = frame.size.get();
            self.glass_resized(w, h, 0, Ease::Out);
        }

        match (kind, theme.material) {
            (Kind::Bar, Material::Obsidian) => {
                self.stack(&body, frame, self.wall())?;
                self.stack(&body, frame, shade(&[(0.0, black.a(0.93)), (1.0, black.a(0.84))])?)?;
            }
            (Kind::Card | Kind::Pill, Material::Obsidian) => self.stack(&body, frame, flat(Ink::hex(0x0E0F13))?)?,

            (Kind::Bar | Kind::Card, Material::Frosted) => {
                if kind == Kind::Bar {
                    self.stack(&body, frame, self.wall())?;
                }
                self.stack(&body, frame, flat(Ink::hex(0x12131C).a(0.22))?)?;
                self.stack(&body, frame, self.grain(0.032)?)?;
                let sheen: &[(f32, Ink)] = if kind == Kind::Bar {
                    &[(0.0, white.a(0.07)), (1.0, white.a(0.02))]
                } else {
                    &[(0.0, white.a(0.10)), (0.22, white.a(0.03)), (1.0, white.a(0.015))]
                };
                self.stack(&body, frame, shade(sheen)?)?;
            }
            (Kind::Card, Material::Clear) => {
                self.stack(&body, frame, flat(Ink::hex(0x0A0B12).a(0.27))?)?;
                let sheen = [(0.0, white.a(0.12)), (0.12, white.a(0.03)), (0.8, white.a(0.0)), (1.0, white.a(0.05))];
                self.stack(&body, frame, shade(&sheen)?)?;
            }
            // Only a breath of shade, strongest at the top edge of the display.
            (Kind::Bar, Material::Clear) => {
                self.stack(&body, frame, self.wall())?;
                let breath = if theme.dark_text {
                    shade(&[(0.0, white.a(0.30)), (1.0, white.a(0.0))])?
                } else {
                    shade(&[(0.0, black.a(0.34)), (0.6, black.a(0.12)), (1.0, black.a(0.0))])?
                };
                self.stack(&body, frame, breath)?;
            }

            (Kind::Pill, Material::Frosted) => self.stack(&body, frame, shade(&[(0.0, white.a(0.17)), (1.0, white.a(0.09))])?)?,
            (Kind::Pill, Material::Clear) if theme.dark_text => self.stack(&body, frame, flat(white.a(0.42))?)?,
            (Kind::Pill, Material::Clear) => self.stack(&body, frame, flat(Ink::hex(0x0A0B12).a(0.34))?)?,
        }

        match (kind, theme.material) {
            (Kind::Bar, Material::Clear) => {}
            (Kind::Bar, m) => {
                // The hairline between the bar and the desktop.
                let line = flat(white.a(if m == Material::Obsidian { 0.07 } else { 0.13 }))?;
                line.SetOffset(v3(0.0, frame.size.get().1 - k.max(1.0).floor()))?;
                line.SetSize(v2(frame.size.get().0, k.max(1.0).floor()))?;
                put_on_top(&root, &line)?;
            }
            (_, Material::Obsidian) => self.stack(&root, frame, self.rim_line(radius, k, 0.17, 0.14, 0.13)?)?,
            (Kind::Card, Material::Frosted) => self.stack(&root, frame, self.rim_line(radius, k, 0.42, 0.16, 0.22)?)?,
            (Kind::Card, _) => self.stack(&root, frame, self.rim_line(radius, k, 0.58, 0.20, 0.34)?)?,
            (_, _) => self.stack(&root, frame, self.rim_line(radius, k, 0.36, 0.18, 0.16)?)?,
        }
        Ok(root)
    }

    /// The shadow around a card, empty inside so it cannot darken the glass.
    pub fn shadow(&self, frame: &Frame, radius: f32, k: f32) -> Result<SpriteVisual> {
        let corner = SHADOW + radius + 26.0;
        let n = corner * 2.0 + 1.0;
        let picture =
            self.picture(&format!("shadow {radius}"), n as i32, n as i32, |x, y| [0.0, 0.0, 0.0, shapes::shadow(x, y, n, radius)])?;
        let v = self.sprite(&self.nine(picture, corner, k))?;
        self.fill(&v, frame, SHADOW * k)?;
        Ok(v)
    }

    /// A soft rounded shape used for highlights.
    pub fn plate(&self, frame: &Frame, radius: f32, k: f32, ink: Ink) -> Result<SpriteVisual> {
        let corner = px(radius, k) + 1.0;
        let n = corner * 2.0 + 1.0;
        let key = format!("plate {radius} {k} {ink:?}");
        let shape =
            self.picture(&key, n as i32, n as i32, |x, y| ink.dim((0.5 - outside(x, y, n, n, px(radius, k))).clamp(0.0, 1.0)).bgra())?;
        let v = self.sprite(&self.nine(shape, corner, 1.0))?;
        self.fill(&v, frame, 0.0)?;
        Ok(v)
    }
}
