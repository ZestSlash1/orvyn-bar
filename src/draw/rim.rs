//! Orvyn's light: an aurora that turns around the edge of the one thing that is active.
//!
//! It opens from the left and runs along both sides, then turns slowly. Only a matrix changes while it turns, so the
//! program paints nothing.
use super::glass::outside;
use super::{put_on_top, px, Ease, Frame, Gfx, Ink};
use crate::config::Light;
use std::cell::Cell;
use windows::core::{h, Interface, Result};
use windows::UI::Composition::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Shape {
    Card,
    Pill,
}

type Stops = &'static [(f32, u32, f32)];

// (degrees clockwise from the top, colour, opacity)
const CARD: Stops = &[
    (0.0, 0xC765FA, 1.0),
    (38.0, 0xDB80FF, 1.0),
    (72.0, 0xC08CFF, 1.0),
    (94.0, 0xE9D8FF, 1.0),
    (116.0, 0xF0A6DE, 1.0),
    (136.0, 0xB04FA8, 1.0),
    (172.0, 0xB04FA8, 0.0),
    (198.0, 0x2F5BEA, 0.0),
    (228.0, 0x2F5BEA, 1.0),
    (248.0, 0x7DBBFF, 1.0),
    (266.0, 0xF0FBFF, 1.0),
    (284.0, 0x8CE4FF, 1.0),
    (300.0, 0x2E93D6, 1.0),
    (322.0, 0x2E93D6, 0.0),
    (326.0, 0x8A48D8, 0.0),
    (342.0, 0xA456EA, 1.0),
    (360.0, 0xC765FA, 1.0),
];
const CARD_GLOW: Stops = &[
    (0.0, 0x8E38E4, 1.0),
    (40.0, 0xA344EE, 1.0),
    (76.0, 0x7D45E4, 1.0),
    (98.0, 0x7D58D0, 1.0),
    (124.0, 0x9A3F92, 1.0),
    (170.0, 0x9A3F92, 0.0),
    (198.0, 0x1E48C4, 0.0),
    (230.0, 0x1E48C4, 1.0),
    (256.0, 0x2F78D6, 1.0),
    (280.0, 0x2F93C4, 1.0),
    (298.0, 0x1F6FA6, 1.0),
    (322.0, 0x1F6FA6, 0.0),
    (326.0, 0x6C2AB8, 0.0),
    (344.0, 0x7C32CE, 1.0),
    (360.0, 0x8E38E4, 1.0),
];
const PILL: Stops = &[
    (0.0, 0xF2D5FF, 1.0),
    (26.0, 0xFFFFFF, 1.0),
    (52.0, 0xCFE2FF, 1.0),
    (84.0, 0x4C9BEA, 1.0),
    (140.0, 0x2F86E0, 1.0),
    (176.0, 0x17407E, 1.0),
    (204.0, 0x17407E, 0.0),
    (230.0, 0x6A1D5A, 0.0),
    (250.0, 0x6A1D5A, 1.0),
    (282.0, 0xC94BD0, 1.0),
    (318.0, 0xF08CC0, 1.0),
    (360.0, 0xF2D5FF, 1.0),
];
const PILL_GLOW: Stops = &[
    (0.0, 0x7A5FC0, 1.0),
    (26.0, 0x8C93E8, 1.0),
    (52.0, 0x5C8FE6, 1.0),
    (84.0, 0x2B7BE0, 1.0),
    (140.0, 0x1C62C4, 1.0),
    (176.0, 0x0E2C62, 1.0),
    (206.0, 0x0E2C62, 0.0),
    (228.0, 0x55154A, 0.0),
    (250.0, 0x55154A, 1.0),
    (282.0, 0xA42FB0, 1.0),
    (318.0, 0xB4508E, 1.0),
    (360.0, 0x7A5FC0, 1.0),
];
const TROUBLE: Stops = &[
    (0.0, 0xF43F5E, 1.0),
    (60.0, 0xFDA4AF, 1.0),
    (120.0, 0xE11D48, 1.0),
    (170.0, 0xE11D48, 0.0),
    (200.0, 0xE11D48, 0.0),
    (240.0, 0xE11D48, 1.0),
    (300.0, 0xFB7185, 1.0),
    (360.0, 0xF43F5E, 1.0),
];

/// How the glow falls away outside the edge, as shares of the spill.
const FALL: [(f32, f32); 8] =
    [(0.0, 0.82), (0.09, 0.52), (0.19, 0.33), (0.31, 0.20), (0.46, 0.11), (0.66, 0.045), (0.84, 0.012), (1.0, 0.0)];

const DISC: f32 = 128.0;

fn around(stops: Stops, degrees: f32) -> [f32; 4] {
    let i = stops.windows(2).position(|p| degrees <= p[1].0).unwrap_or(stops.len() - 2);
    let (a, b) = (stops[i], stops[i + 1]);
    let f = ((degrees - a.0) / (b.0 - a.0)).clamp(0.0, 1.0);
    let (a, b) = (Ink::hex(a.1).a(a.2).bgra(), Ink::hex(b.1).a(b.2).bgra());
    std::array::from_fn(|c| a[c] + (b[c] - a[c]) * f)
}

fn fall(share: f32) -> f32 {
    let i = FALL.windows(2).position(|p| share <= p[1].0).unwrap_or(FALL.len() - 2);
    let (a, b) = (FALL[i], FALL[i + 1]);
    a.1 + (b.1 - a.1) * ((share - a.0) / (b.0 - a.0)).clamp(0.0, 1.0)
}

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

    /// (spill, corner radius, seconds a turn takes, how much wider than tall the light is, strength)
    fn look(&self) -> (f32, f32, f32, f32, f32) {
        match self.shape {
            Shape::Card => (46.0, 18.0, 15.0, 1.25, 0.66),
            Shape::Pill => (38.0, 12.0, 4.2, 2.1, 0.92),
        }
    }

    fn spill(&self) -> f32 {
        px(self.look().0, self.k)
    }

    fn colour(&self, g: &Gfx, frame: &Frame) -> Result<()> {
        let (_, radius, turn, stretch, _) = self.look();
        let (spill, r, k) = (self.spill(), px(radius, self.k), self.k);
        let (line, glow, name) = match (self.trouble.get(), self.shape) {
            (true, _) => (TROUBLE, TROUBLE, "trouble"),
            (_, Shape::Card) => (CARD, CARD_GLOW, "card"),
            (_, Shape::Pill) => (PILL, PILL_GLOW, "pill"),
        };
        for (visual, stops, more, part) in [(&self.glow, glow, spill, "glow"), (&self.line, line, 1.0, "line")] {
            // The light: a disc of colour, turned and stretched behind the shape.
            let disc = g.picture(&format!("disc {name} {part}"), DISC as i32, DISC as i32, |x, y| {
                around(stops, (x - DISC / 2.0).atan2(DISC / 2.0 - y).to_degrees().rem_euclid(360.0))
            })?;
            let light = g.again(&disc)?;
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
            let shape = g.picture(&format!("rim {:?} {part} {k}", self.shape), n as i32, n as i32, |x, y| {
                let d = outside(x - more, y - more, n - more * 2.0, n - more * 2.0, r);
                let a = if part == "line" {
                    (0.75 * k.max(1.0) + 0.5 - (d - 0.25 * k).abs()).clamp(0.0, 1.0)
                } else if d > 0.0 {
                    fall(d / spill)
                } else {
                    0.62 * (d / (5.0 * k)).exp()
                };
                [a; 4]
            })?;

            // The opening: a soft front that crosses from left to right.
            let front = g.again(&g.picture("sweep", 128, 1, |x, _| {
                let f = ((1.0 - x / 128.0) / 0.25).clamp(0.0, 1.0);
                [f * f * (3.0 - 2.0 * f); 4]
            })?)?;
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
        let strength = self.look().4 * if light == Light::Soft { 0.42 } else { 1.0 };
        let ms = if want.is_some() { 260 } else { 380 };
        g.fade(&self.glow, if want.is_some() { strength } else { 0.0 }, ms)?;
        g.fade(&self.line, if want.is_some() { 1.0 } else { 0.0 }, ms)?;
        if was.is_none() {
            g.scalar(&self.sweep, h!("v"), Some(0.0), 1.0, if self.shape == Shape::Card { 1050 } else { 760 }, 0, Ease::Sweep)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn light_closes_its_circle() {
        for stops in [CARD, CARD_GLOW, PILL, PILL_GLOW, TROUBLE] {
            assert_eq!((stops[0].0, stops[stops.len() - 1].0), (0.0, 360.0));
            assert_eq!(around(stops, 0.0), around(stops, 360.0));
            assert!(stops.windows(2).all(|p| p[0].0 < p[1].0));
        }
        assert_eq!((fall(0.0), fall(1.0)), (0.82, 0.0));
    }
}
