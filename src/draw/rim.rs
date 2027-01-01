//! Orvyn's light: an aurora that turns around the edge of the one thing that is active.
//!
//! It opens from the left and runs along both sides, then turns slowly. Only a matrix changes while it turns, so the
//! program paints nothing.
use super::light::{colours, disc, edge, front, look, Shape, DISC};
use super::{put_on_top, px, Ease, Frame, Gfx};
use crate::config::Light;
use std::cell::Cell;
use windows::core::{h, Interface, Result};
use windows::UI::Composition::*;

pub struct Rim {
    pub root: ContainerVisual,
    glow: SpriteVisual,
    line: SpriteVisual,
    sweep: CompositionPropertySet,
    shape: Shape,
    k: f32,
    lit: Cell<Option<Light>>,
    trouble: Cell<bool>,
}

impl Rim {
    pub fn new(g: &Gfx, shape: Shape, frame: &Frame, k: f32) -> Result<Rim> {
        let sweep = g.c.CreatePropertySet()?;
        sweep.InsertScalar(h!("v"), 0.0)?;
        let rim = Rim {
            root: g.group()?,
            glow: g.c.CreateSpriteVisual()?,
            line: g.c.CreateSpriteVisual()?,
            sweep,
            shape,
            k,
            lit: Cell::new(None),
            trouble: Cell::new(false),
        };
        for (v, more) in [(&rim.glow, rim.spill()), (&rim.line, 1.0)] {
            g.fill(v, frame, more)?;
            v.SetOpacity(0.0)?;
            put_on_top(&rim.root, v)?;
        }
        rim.colour(g, frame)?;
        Ok(rim)
    }

    fn spill(&self) -> f32 {
        px(look(self.shape).0, self.k)
    }

    fn colour(&self, g: &Gfx, frame: &Frame) -> Result<()> {
        let (_, radius, turn, stretch, _) = look(self.shape);
        let (spill, r, k) = (self.spill(), px(radius, self.k), self.k);
        let (line, glow, name) = colours(self.shape, self.trouble.get());
        for (visual, stops, more, part) in [(&self.glow, glow, spill, "glow"), (&self.line, line, 1.0, "line")] {
            // The light: a disc of colour, turned and stretched behind the shape.
            let picture = g.picture(&format!("disc {name} {part}"), DISC as i32, DISC as i32, |x, y| disc(stops, x, y))?;
            let light = g.again(&picture)?;
            light.SetStretch(CompositionStretch::None)?;
            light.SetHorizontalAlignmentRatio(0.0)?;
            light.SetVerticalAlignmentRatio(0.0)?;
            let (a, s) =
                (format!("(c.t * {:.5})", std::f32::consts::TAU / turn), format!("((f.disc * 1.08 + {:.1}) / {DISC:.1})", 92.0 * k));
            let (half, st) = (DISC / 2.0, stretch);
            let formula = format!(
                "Matrix3x2({st:.3} * {s} * Cos({a}), {s} * Sin({a}), -{st:.3} * {s} * Sin({a}), {s} * Cos({a}), \
                 f.size.X / 2 + {more:.1} - {half:.1} * {st:.3} * {s} * (Cos({a}) - Sin({a})), f.size.Y / 2 + {more:.1} - {half:.1} * {s} * (Sin({a}) + Cos({a})))"
            );
            g.bind(&light, h!("TransformMatrix"), &formula, &[(h!("c"), &|| g.clock.cast()), (h!("f"), &|| frame.set.cast())])?;

            // The shape: a soft halo outside the edge, or the edge itself.
            let corner = more + r + 1.0;
            let n = corner * 2.0 + 1.0;
            let key = format!("rim {:?} {part} {k}", self.shape);
            let shape = g.picture(&key, n as i32, n as i32, |x, y| [edge(part == "line", n, more, r, k, x, y); 4])?;

            // The opening: a soft front that crosses from left to right.
            let front = g.again(&g.picture("sweep", 128, 1, |x, _| [front(x / 128.0); 4])?)?;
            front.SetStretch(CompositionStretch::Fill)?;
            g.bind(
                &front,
                h!("TransformMatrix"),
                &format!("Matrix3x2(1.34, 0, 0, 1, (s.v - 1) * 1.34 * (f.size.X + {:.1}), 0)", more * 2.0),
                &[(h!("s"), &|| self.sweep.cast()), (h!("f"), &|| frame.set.cast())],
            )?;
            visual.SetBrush(&g.through(&light, &g.nine(&shape, corner)?, &front)?)?;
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
        if was.is_none() {
            g.scalar(&self.sweep, h!("v"), Some(0.0), 1.0, if self.shape == Shape::Card { 1050 } else { 760 }, 0, Ease::Sweep)?;
        }
        Ok(())
    }
}
