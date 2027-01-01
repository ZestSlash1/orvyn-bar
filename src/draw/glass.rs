//! The three materials: Obsidian (solid), Frosted (deep blur) and Clear (almost nothing).
use super::shapes::{self, outside, Kind, SHADOW};
use super::{put_on_top, px, v2, Frame, Gfx, Ink};
use crate::config::Material;
use crate::theme::Theme;
use windows::core::Result;
use windows::UI::Composition::{ContainerVisual, SpriteVisual};

impl Gfx {
    fn stack(&self, root: &ContainerVisual, frame: &Frame, v: SpriteVisual) -> Result<()> {
        self.fill(&v, frame, 0.0)?;
        put_on_top(root, &v)
    }

    /// Fine grain. It keeps a large blur from showing bands, and is what makes glass look frosted.
    fn grain(&self, strength: f32) -> Result<SpriteVisual> {
        let tile = self.again(&self.picture("grain", 96, 96, |x, y| [shapes::grain(x, y); 4])?)?;
        tile.SetStretch(windows::UI::Composition::CompositionStretch::None)?;
        tile.SetHorizontalAlignmentRatio(0.0)?;
        tile.SetVerticalAlignmentRatio(0.0)?;
        let v = self.sprite(&self.tiled(&tile)?)?;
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
        self.sprite(&self.nine(&line, corner)?)
    }

    /// The body of a bar, card or pill. It keeps to `frame` while that changes size.
    pub fn material(&self, kind: Kind, theme: Theme, frame: &Frame, radius: f32, k: f32) -> Result<ContainerVisual> {
        let root = self.group()?;
        let down = (v2(0.0, 0.0), v2(0.0, 1.0));
        let shade = |stops: &[(f32, Ink)]| self.sprite(&self.gradient(down.0, down.1, stops)?);
        let flat = |ink: Ink| self.sprite(&self.colour(ink)?);
        let (white, black) = (Ink::WHITE, Ink::BLACK);
        let body = self.group()?;
        self.fill(&body, frame, 0.0)?;
        if radius > 0.0 {
            self.round(&body, frame, px(radius, k))?;
        }
        put_on_top(&root, &body)?;

        match (kind, theme.material) {
            (Kind::Bar, Material::Obsidian) => self.stack(&body, frame, shade(&[(0.0, black.a(0.93)), (1.0, black.a(0.84))])?)?,
            (Kind::Card, Material::Obsidian) => self.stack(&body, frame, flat(Ink::hex(0x0E0F13))?)?,
            (Kind::Pill, Material::Obsidian) => self.stack(&body, frame, flat(Ink::hex(0x0E0F13))?)?,

            (Kind::Bar | Kind::Card, Material::Frosted) => {
                self.stack(&body, frame, self.sprite(&self.backdrop(px(34.0, k), 1.8, 0.38, 0.60)?)?)?;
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
                // Windows only hands out a backdrop it has already blurred. To be see-through, this lets the desktop itself
                // show and lays that blurred copy thinly over it, which calms a page of text behind the panel.
                let haze = self.sprite(&self.backdrop(px(2.4, k), 1.5, 0.34, 0.58)?)?;
                haze.SetOpacity(0.83)?;
                self.stack(&body, frame, haze)?;
                self.stack(&body, frame, flat(Ink::hex(0x0A0B12).a(0.27))?)?;
                self.stack(
                    &body,
                    frame,
                    shade(&[(0.0, white.a(0.12)), (0.12, white.a(0.03)), (0.8, white.a(0.0)), (1.0, white.a(0.05))])?,
                )?;
            }
            // Only a breath of shade, strongest at the top edge of the display.
            (Kind::Bar, Material::Clear) if theme.dark_text => {
                self.stack(&body, frame, shade(&[(0.0, white.a(0.30)), (1.0, white.a(0.0))])?)?
            }
            (Kind::Bar, Material::Clear) => {
                self.stack(&body, frame, shade(&[(0.0, black.a(0.34)), (0.6, black.a(0.12)), (1.0, black.a(0.0))])?)?
            }

            (Kind::Pill, Material::Frosted) => self.stack(&body, frame, shade(&[(0.0, white.a(0.17)), (1.0, white.a(0.09))])?)?,
            (Kind::Pill, Material::Clear) if theme.dark_text => self.stack(&body, frame, flat(white.a(0.42))?)?,
            (Kind::Pill, Material::Clear) => {
                self.stack(&body, frame, self.sprite(&self.backdrop(px(8.0, k), 1.5, 0.40, 0.62)?)?)?;
                self.stack(&body, frame, flat(black.a(0.16))?)?;
            }
        }

        match (kind, theme.material) {
            (Kind::Bar, Material::Clear) => {}
            (Kind::Bar, m) => {
                // The hairline between the bar and the desktop.
                let line = flat(white.a(if m == Material::Obsidian { 0.07 } else { 0.13 }))?;
                line.SetOffset(super::v3(0.0, frame.size.get().1 - k.max(1.0).floor()))?;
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
        let nine = self.nine(&picture, corner)?;
        nine.SetInsetScales(k)?;
        let v = self.sprite(&nine)?;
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
        let v = self.sprite(&self.nine(&shape, corner)?)?;
        self.fill(&v, frame, 0.0)?;
        Ok(v)
    }
}
