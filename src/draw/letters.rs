//! How text is set, and how a line of it is cut into letters that can move on their own.
use super::{px, Ink};

/// Room around the text for its halo.
pub const PAD: f32 = 6.0;
pub const SPARK: Ink = Ink::hex(0xD9FFFF);
pub const GLOW: Ink = Ink::hex(0x22D3EE);

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Style {
    /// Tenths of a logical pixel, so a style can be a map key.
    size: u16,
    pub weight: u16,
    pub mono: bool,
}

impl Style {
    pub const fn new(size: u16, weight: u16) -> Style {
        Style { size, weight, mono: false }
    }
    pub const fn mono(size: u16) -> Style {
        Style { size, weight: 450, mono: true }
    }
    pub fn size(&self) -> f32 {
        self.size as f32 / 10.0
    }
}

/// Where each letter starts, in device pixels from the left of the picture. The first starts at the very left and the
/// end is the picture's right edge, so together the letters cover all of it exactly once.
pub fn columns(widths: &[(f32, bool)], text: f32, k: f32) -> Vec<f32> {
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

/// How a line of text is shown.
pub struct Line {
    pub ink: Ink,
    pub halo: Ink,
    pub height: f32,
    /// Whether the letters arrive as light, or are simply there.
    pub spark: bool,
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
