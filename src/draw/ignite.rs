//! Text that arrives as light.
//!
//! The finished line is painted once. Each letter is then a window onto its own columns of that one picture, so when
//! the letters come to rest they *are* the finished line. Nothing is swapped at the end, and nothing can jump.
use super::{put_on_top, px, v2, v3, Ease, Gfx, Ink, Style, Text};
use windows::core::{h, Interface, Result};
use windows::Win32::Graphics::DirectWrite::DWRITE_CLUSTER_METRICS;
use windows::UI::Composition::{AnimationDelayBehavior, CompositionObject, ContainerVisual};

/// Room around the text for its halo.
const PAD: f32 = 6.0;
const SPARK: Ink = Ink::hex(0xD9FFFF);
const GLOW: Ink = Ink::hex(0x22D3EE);

/// Where each letter starts, in device pixels from the left of the picture. The first starts at the very left and the
/// end is the picture's right edge, so together the letters cover all of it exactly once.
fn columns(widths: &[(f32, bool)], text: f32, k: f32) -> Vec<f32> {
    let mut starts = vec![0.0];
    let mut x = 0.0;
    for (i, (w, space)) in widths.iter().enumerate() {
        // A space travels with the letter before it. Letters past the end were replaced by "…".
        if i > 0 && !space && x < text - 1.0 {
            let at = px(PAD + x, k);
            if at > starts[starts.len() - 1] {
                starts.push(at);
            }
        }
        x += w;
    }
    starts.push(((text + PAD * 2.0) * k).ceil());
    starts
}

fn letters(t: &Text) -> Vec<(f32, bool)> {
    unsafe {
        let mut count = 0;
        let _ = t.layout.GetClusterMetrics(None, &mut count);
        let mut list = vec![DWRITE_CLUSTER_METRICS::default(); count as usize];
        if t.layout.GetClusterMetrics(Some(&mut list), &mut count).is_err() {
            return vec![];
        }
        // Bit 1 of the flags: white space.
        list.iter().map(|c| (c.width, c._bitfield & 2 != 0)).collect()
    }
}

/// How a line of text is shown.
pub struct Line {
    pub ink: Ink,
    pub halo: Ink,
    pub height: f32,
    /// Whether the letters arrive as light, or are simply there.
    pub spark: bool,
}

impl Gfx {
    /// One line of text and its width. The visual's origin is the left end of the text at the top of `height`.
    pub fn line(&self, text: &str, style: Style, max: f32, k: f32, how: Line) -> Result<(ContainerVisual, f32)> {
        let t = self.text(text, style, max);
        let (w, middle) = (t.w + PAD * 2.0, how.height / 2.0);
        let root = self.group()?;
        let inner = self.group()?;
        inner.SetOffset(v3(-px(PAD, k), 0.0))?;
        put_on_top(&root, &inner)?;

        let plain = self.layer()?;
        self.draw(&plain, w, how.height, k, |p| p.text_with_halo(&t, PAD, middle, how.ink, how.halo))?;
        if !how.spark || self.still.get() {
            put_on_top(&inner, &plain.visual)?;
            return Ok((root, t.w));
        }
        let bright = self.layer()?;
        self.draw(&bright, w, how.height, k, |p| p.text_with_halo(&t, PAD, middle, SPARK, GLOW))?;

        let starts = columns(&letters(&t), t.w, k);
        let (h, count) = (px(how.height, k), starts.len() - 1);
        // Long titles take no longer to arrive than short names.
        let gap = (22.0f32).min(420.0 / count as f32);
        for (i, edge) in starts.windows(2).enumerate() {
            let (x, wide, delay) = (edge[0], edge[1] - edge[0], (i as f32 * gap) as u32);
            let letter = self.group()?;
            letter.SetSize(v2(wide, h))?;
            letter.SetOffset(v3(x, 0.0))?;
            letter.SetCenterPoint(v3((wide / 2.0).round(), (h / 2.0).round()))?;
            let cool = self.sprite(&plain.window(self, x)?)?;
            let hot = self.sprite(&bright.window(self, x)?)?;
            for v in [&cool, &hot] {
                v.SetSize(v2(wide, h))?;
                put_on_top(&letter, v)?;
            }
            put_on_top(&inner, &letter)?;
            self.vector3(&letter, h!("Offset"), Some(v3(x + 1.6 * k, -4.4 * k)), v3(x, 0.0), 560, delay, Ease::Out)?;
            self.scalar(&letter, h!("RotationAngleInDegrees"), Some(11.0), 0.0, 520, delay, Ease::Out)?;
            self.scalar(&letter, h!("Opacity"), Some(0.0), 1.0, 200, delay, Ease::Out)?;
            let cooling = self.c.CreateScalarKeyFrameAnimation()?;
            for (at, value) in [(0.0, 1.0), (0.34, 1.0), (1.0, 0.0)] {
                cooling.InsertKeyFrame(at, value)?;
            }
            cooling.SetDuration(super::span(640))?;
            cooling.SetDelayTime(super::span(delay))?;
            cooling.SetDelayBehavior(AnimationDelayBehavior::SetInitialValueBeforeDelay)?;
            hot.cast::<CompositionObject>()?.StartAnimation(h!("Opacity"), &cooling)?;
        }
        Ok((root, t.w))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_cover_the_picture_exactly_once() {
        for k in [1.0, 1.25, 1.5, 2.0] {
            let widths = [(8.3, false), (6.1, false), (3.2, true), (9.9, false), (2.7, false)];
            let text = widths.iter().map(|w| w.0).sum::<f32>();
            let c = columns(&widths, text, k);
            assert_eq!((c[0], c[c.len() - 1]), (0.0, ((text + PAD * 2.0) * k).ceil()));
            assert!(c.windows(2).all(|p| p[0] < p[1]), "{c:?}");
            // Whole device pixels, so a letter at rest is copied and never resampled.
            assert!(c.iter().all(|x| x.fract() == 0.0), "{c:?}");
            assert_eq!(c.len(), 5, "the space joins the letter before it");
        }
    }

    #[test]
    fn a_shortened_title_keeps_its_ending() {
        let widths = [(10.0, false); 10];
        let c = columns(&widths, 45.0, 1.0);
        assert_eq!(c[c.len() - 1], 57.0);
        assert!(c[c.len() - 2] < 51.0);
    }
}
