//! Text: two typefaces carried inside the program, with Windows' fonts for every other script.
use super::{Gfx, Ink};
use windows::core::{w, Interface, Result, PCWSTR};
use windows::Win32::Graphics::DirectWrite::*;

static GEIST: &[u8] = include_bytes!("../../assets/fonts/Geist.ttf");
static MONO: &[u8] = include_bytes!("../../assets/fonts/JetBrainsMono.ttf");

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Style {
    /// Tenths of a logical pixel, so a style can be a map key.
    size: u16,
    weight: u16,
    mono: bool,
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

/// One line, measured and ready to paint.
pub struct Text {
    pub layout: IDWriteTextLayout,
    pub w: f32,
    base: f32,
    rise: f32,
}

pub fn load_fonts() -> Result<(IDWriteFactory6, IDWriteFontCollection2)> {
    unsafe {
        let write: IDWriteFactory6 = DWriteCreateFactory(DWRITE_FACTORY_TYPE_ISOLATED)?;
        let loader = write.CreateInMemoryFontFileLoader()?;
        write.RegisterFontFileLoader(&loader)?;
        let set = write.CreateFontSetBuilder()?;
        for font in [GEIST, MONO] {
            // Naming an owner tells DirectWrite the bytes stay put, so it reads them in place instead of copying.
            let file = loader.CreateInMemoryFontFileReference(&write, font.as_ptr() as *const _, font.len() as u32, &loader)?;
            set.cast::<IDWriteFontSetBuilder1>()?.AddFontFile(&file)?;
        }
        let fonts = write.CreateFontCollectionFromFontSet(&set.CreateFontSet()?, DWRITE_FONT_FAMILY_MODEL_WEIGHT_STRETCH_STYLE)?;
        Ok((write, fonts))
    }
}

impl Gfx {
    fn format(&self, s: Style) -> Result<IDWriteTextFormat> {
        if let Some(f) = self.formats.borrow().get(&s) {
            return Ok(f.clone());
        }
        let family: PCWSTR = if s.mono { w!("JetBrains Mono") } else { w!("Geist") };
        let axes = [DWRITE_FONT_AXIS_VALUE { axisTag: DWRITE_FONT_AXIS_TAG_WEIGHT, value: s.weight as f32 }];
        let f: IDWriteTextFormat = unsafe {
            let f = self.write.CreateTextFormat(family, &self.fonts, &axes, s.size(), w!("en"))?;
            f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            let dots = self.write.CreateEllipsisTrimmingSign(&f)?;
            f.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() }, &dots)?;
            f.cast()?
        };
        self.formats.borrow_mut().insert(s, f.clone());
        Ok(f)
    }

    /// Lays out one line, ending in "…" if it is wider than `max`.
    pub fn text(&self, text: &str, s: Style, max: f32) -> Text {
        self.try_text(text, s, max).expect("DirectWrite could not lay out text")
    }

    fn try_text(&self, text: &str, s: Style, max: f32) -> Result<Text> {
        // Titles come from other programs; a line break would hide the rest of the line.
        let clean: String = text.chars().take(400).map(|c| if c.is_control() { ' ' } else { c }).collect();
        let letters: Vec<u16> = clean.encode_utf16().collect();
        unsafe {
            let layout = self.write.CreateTextLayout(&letters, &self.format(s)?, max.max(0.0), 200.0)?;
            let all = DWRITE_TEXT_RANGE { startPosition: 0, length: letters.len() as u32 };
            if s.mono {
                layout.cast::<IDWriteTextLayout1>()?.SetCharacterSpacing(0.0, s.size() * -0.03, 0.0, all)?;
            }
            // Digits of one width, so a clock does not shuffle as it counts.
            let features = self.write.CreateTypography()?;
            features.AddFontFeature(DWRITE_FONT_FEATURE { nameTag: DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES, parameter: 1 })?;
            features.AddFontFeature(DWRITE_FONT_FEATURE { nameTag: DWRITE_FONT_FEATURE_TAG_KERNING, parameter: 1 })?;
            layout.SetTypography(&features, all)?;
            let mut m = DWRITE_TEXT_METRICS::default();
            layout.GetMetrics(&mut m)?;
            let (mut line, mut count) = ([DWRITE_LINE_METRICS::default()], 0);
            let _ = layout.GetLineMetrics(Some(&mut line), &mut count);
            Ok(Text { layout, w: m.widthIncludingTrailingWhitespace, base: line[0].baseline, rise: s.size() * 0.71 })
        }
    }

    /// Splits text into two lines at a word, the second ending in "…" if there is more.
    pub fn two_lines(&self, text: &str, s: Style, max: f32) -> Vec<Text> {
        let whole = self.text(text, s, 4000.0);
        if whole.w <= max {
            return vec![whole];
        }
        let words: Vec<&str> = text.split_whitespace().collect();
        let fits = (1..=words.len()).take_while(|n| self.text(&words[..*n].join(" "), s, 4000.0).w <= max).last();
        match fits {
            Some(n) if n < words.len() => vec![self.text(&words[..n].join(" "), s, max), self.text(&words[n..].join(" "), s, max)],
            _ => vec![self.text(text, s, max)],
        }
    }
}

impl Text {
    /// Where to put the layout so its capital letters are centred on `middle`.
    pub fn top(&self, middle: f32) -> f32 {
        middle + self.rise / 2.0 - self.base
    }
}

impl super::Pen {
    pub fn text(&self, t: &Text, x: f32, middle: f32, ink: Ink) {
        self.text_at(t, x, t.top(middle), ink);
    }

    /// Text with a soft halo under it, for a bar with nothing behind it but the wallpaper.
    pub fn text_with_halo(&self, t: &Text, x: f32, middle: f32, ink: Ink, halo: Ink) {
        if halo.a > 0.0 {
            for (r, share) in [(0.8, 0.16), (1.7, 0.09), (2.8, 0.045)] {
                for i in 0..8 {
                    let (s, c) = (i as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
                    self.text_at(t, x + c * r, t.top(middle) + s * r, halo.dim(share));
                }
            }
        }
        self.text(t, x, middle, ink);
    }
}
