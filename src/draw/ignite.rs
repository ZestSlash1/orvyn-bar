//! Text that arrives as light.
//!
//! The finished line is painted once. Each letter is then a window onto its own columns of that one picture, so when
//! the letters come to rest they *are* the finished line. Nothing is swapped at the end, and nothing can jump.
use super::letters::{columns, Line, GLOW, PAD, SPARK};
use super::{put_on_top, px, v2, v3, Ease, Gfx, Style, Text};
use windows::core::{h, Result};
use windows::Win32::Graphics::DirectWrite::DWRITE_CLUSTER_METRICS;
use windows::UI::Composition::ContainerVisual;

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
            self.keys(&hot, h!("Opacity"), &[(0.0, 1.0), (0.34, 1.0), (1.0, 0.0)], 640, delay)?;
        }
        Ok((root, t.w))
    }
}
