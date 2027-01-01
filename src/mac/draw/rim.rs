//! Orvyn's light: an aurora that turns around the edge of the one thing that is active.
//!
//! It opens from the left and runs along both sides, then turns slowly. A disc of colour turns behind a shape that
//! only lets the edge through. The window server turns it, so the program does nothing meanwhile.
use super::api::{ContainerVisual, Result, Visual};
use super::light::{colours, disc, edge, front, look, Shape, DISC};
use super::{put_on_top, px, v3, Frame, Gfx, Part, Property};
use crate::config::Light;
use std::cell::{Cell, RefCell};

pub struct Rim {
    pub root: ContainerVisual,
    glow: Visual,
    line: Visual,
    /// The two turning discs.
    discs: RefCell<Vec<Visual>>,
    shape: Shape,
    k: f32,
    lit: Cell<Option<Light>>,
    trouble: Cell<bool>,
}

impl Rim {
    pub fn new(g: &Gfx, shape: Shape, frame: &Frame, k: f32) -> Result<Rim> {
        let rim = Rim {
            root: g.group()?,
            glow: g.group()?,
            line: g.group()?,
            discs: RefCell::new(vec![]),
            shape,
            k,
            lit: Cell::new(None),
            trouble: Cell::new(false),
        };
        let (r, line) = (px(look(shape).1, k), 1.0);
        for (v, more, part) in [(&rim.glow, rim.spill(), "glow"), (&rim.line, line, "line")] {
            v.SetOpacity(0.0)?;
            put_on_top(&rim.root, v)?;
            // What the light is seen through: a soft halo outside the edge, or the edge itself.
            let corner = more + r + 1.0;
            let n = corner * 2.0 + 1.0;
            let key = format!("rim {shape:?} {part} {k}");
            let shape = g.picture(&key, n as i32, n as i32, |x, y| [edge(part == "line", n, more, r, k, x, y); 4])?;
            let mask = g.sprite(&g.nine(shape, corner, 1.0))?;
            g.fill(&mask, frame, more)?;
            unsafe { v.layer().setMask(Some(mask.layer())) };
            // The mask has no other owner that the frame could reach it through.
            rim.discs.borrow_mut().push(mask);
        }
        rim.colour(g, frame)?;
        Ok(rim)
    }

    fn spill(&self) -> f32 {
        px(look(self.shape).0, self.k)
    }

    fn colour(&self, g: &Gfx, frame: &Frame) -> Result<()> {
        let stretch = look(self.shape).3;
        let (line, glow, name) = colours(self.shape, self.trouble.get());
        let mut discs = self.discs.borrow_mut();
        for old in discs.drain(2..) {
            old.layer().removeFromSuperlayer();
        }
        for (part, stops, called) in [(&self.glow, glow, "glow"), (&self.line, line, "line")] {
            let light = g.sprite(&g.picture(&format!("disc {name} {called}"), DISC as i32, DISC as i32, |x, y| disc(stops, x, y))?)?;
            // Wider than tall, and turning inside that.
            let wide = g.group()?;
            wide.layer().setAnchorPoint(objc2_core_foundation::CGPoint::new(0.5, 0.5));
            frame.add(&wide, Part::Disc(1.08, 92.0 * self.k));
            wide.set_scale(stretch as f64, 1.0);
            light.layer().setAnchorPoint(objc2_core_foundation::CGPoint::new(0.5, 0.5));
            frame.add(&light, Part::Within(1.08, 92.0 * self.k));
            put_on_top(part, &wide)?;
            put_on_top(&wide, &light)?;
            discs.extend([wide, light]);
        }
        drop(discs);
        if self.is_lit() {
            self.turn(g, true)?;
        }
        Ok(())
    }

    fn turn(&self, g: &Gfx, on: bool) -> Result<()> {
        for light in self.discs.borrow().iter().skip(3).step_by(2) {
            if on {
                g.turn(light, std::f32::consts::TAU / look(self.shape).2)?;
            } else {
                light.layer().removeAnimationForKey(Property::Angle.path());
            }
        }
        Ok(())
    }

    pub fn is_lit(&self) -> bool {
        self.lit.get().is_some()
    }

    pub fn light(&self, g: &Gfx, frame: &Frame, on: bool, light: Light, trouble: bool) -> Result<()> {
        let want = (on && light != Light::Off).then_some(light);
        if self.trouble.replace(trouble) != trouble {
            self.colour(g, frame)?;
        }
        let was = self.lit.replace(want);
        if was == want {
            return Ok(());
        }
        let strength = look(self.shape).4 * if light == Light::Soft { 0.42 } else { 1.0 };
        let ms = if want.is_some() { 260 } else { 380 };
        g.fade(&self.glow, if want.is_some() { strength } else { 0.0 }, ms)?;
        g.fade(&self.line, if want.is_some() { 1.0 } else { 0.0 }, ms)?;
        self.turn(g, want.is_some())?;
        if was.is_none() {
            let ((w, h), spill) = (frame.size.get(), self.spill());
            let (wide, tall) = ((w + spill * 2.0) * 1.34, h + spill * 2.0);
            let door = g.sprite(&g.picture("sweep", 128, 1, |x, _| [front(x / 128.0); 4])?)?;
            door.set_size(wide as f64, tall as f64);
            door.SetOffset(v3(-spill, -spill))?;
            g.sweep(&self.root, door, wide, if self.shape == Shape::Card { 1050 } else { 760 });
        }
        Ok(())
    }
}
