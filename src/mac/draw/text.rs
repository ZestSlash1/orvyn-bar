//! Text: two typefaces carried inside the program, with the Mac's fonts for every other script.
pub use super::letters::Style;
use super::{Gfx, Ink, Pen};
use objc2_core_foundation::{
    kCFAllocatorNull, CFArray, CFAttributedString, CFBoolean, CFData, CFDictionary, CFMutableAttributedString, CFNumber, CFRange,
    CFRetained, CFString, CFType, CGFloat,
};
use objc2_core_text::*;
use std::ptr::{null, null_mut, NonNull};

static GEIST: &[u8] = include_bytes!("../../../assets/fonts/Geist.ttf");
static MONO: &[u8] = include_bytes!("../../../assets/fonts/JetBrainsMono.ttf");

pub struct Fonts {
    geist: Option<CFRetained<CTFontDescriptor>>,
    mono: Option<CFRetained<CTFontDescriptor>>,
}

impl Fonts {
    pub fn load() -> Fonts {
        let read = |bytes: &'static [u8]| unsafe {
            // The bytes are part of the program, so nobody has to copy or free them.
            let data = CFData::with_bytes_no_copy(None, bytes.as_ptr(), bytes.len() as isize, kCFAllocatorNull)?;
            CTFontManagerCreateFontDescriptorFromData(&data)
        };
        Fonts { geist: read(GEIST), mono: read(MONO) }
    }
}

/// One line, measured and ready to paint.
pub struct Text {
    pub line: CFRetained<CTLine>,
    pub w: f32,
    rise: f32,
    words: String,
}

fn dict(all: &[(&CFString, &CFType)]) -> CFRetained<CFDictionary<CFString, CFType>> {
    let (keys, values): (Vec<_>, Vec<_>) = all.iter().copied().unzip();
    CFDictionary::from_slices(&keys, &values)
}

impl Gfx {
    fn font(&self, s: Style) -> CFRetained<CTFont> {
        if let Some(f) = self.made.borrow().get(&s) {
            return f.clone();
        }
        let size = s.size() as CGFloat;
        let base = if s.mono { &self.fonts.mono } else { &self.fonts.geist };
        let font = unsafe {
            match base {
                Some(base) => {
                    let weight = CFNumber::new_cgfloat(s.weight as CGFloat);
                    let axis = CFNumber::new_i32(i32::from_be_bytes(*b"wght"));
                    let axes = CFDictionary::<CFNumber, CFNumber>::from_slices(&[&axis], &[&weight]);
                    // Digits of one width, so a clock does not shuffle as it counts.
                    let (tag, one) = (CFString::from_static_str("tnum"), CFNumber::new_i32(1));
                    let digits = dict(&[(kCTFontOpenTypeFeatureTag, &tag), (kCTFontOpenTypeFeatureValue, &one)]);
                    let features = CFArray::from_objects(&[&*digits]);
                    let all =
                        dict(&[(kCTFontVariationAttribute, (*axes).as_ref()), (kCTFontFeatureSettingsAttribute, (*features).as_ref())]);
                    CTFont::with_font_descriptor(&base.copy_with_attributes((*all).as_ref()), size, null())
                }
                None => CTFont::with_name(&CFString::from_static_str("Helvetica Neue"), size, null()),
            }
        };
        self.made.borrow_mut().insert(s, font.clone());
        font
    }

    /// Lays out one line, ending in "…" if it is wider than `max`.
    pub fn text(&self, text: &str, s: Style, max: f32) -> Text {
        // Titles come from other programs; a line break would hide the rest of the line.
        let words: String = text.chars().take(400).map(|c| if c.is_control() { ' ' } else { c }).collect();
        let font = self.font(s);
        let set = |words: &str| unsafe {
            let text = CFMutableAttributedString::new(None, 0).expect("an empty text");
            CFMutableAttributedString::replace_string(Some(&text), CFRange { location: 0, length: 0 }, Some(&CFString::from_str(words)));
            let all = CFRange { location: 0, length: CFAttributedString::length(&text) };
            let give = |key: &CFString, value: &CFType| {
                CFMutableAttributedString::set_attribute(Some(&text), all, Some(key), Some(value));
            };
            give(kCTFontAttributeName, (*font).as_ref());
            give(kCTForegroundColorFromContextAttributeName, CFBoolean::new(true).as_ref());
            if s.mono {
                give(kCTKernAttributeName, (*CFNumber::new_cgfloat(s.size() as CGFloat * -0.03)).as_ref());
            }
            CTLine::with_attributed_string(&text)
        };
        let width = |line: &CTLine| unsafe { line.typographic_bounds(null_mut(), null_mut(), null_mut()) as f32 };
        let mut line = set(&words);
        let mut w = width(&line);
        if w > max {
            let cut = unsafe { line.truncated_line(max.max(0.0) as f64, CTLineTruncationType::End, Some(&set("…"))) };
            // Nothing at all fits: an empty line, as nothing is better than half a letter.
            line = cut.unwrap_or_else(|| set(""));
            w = width(&line);
        }
        Text { line, w, rise: s.size() * 0.71, words }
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
    /// How wide each letter is, from left to right, and whether it is a space.
    pub fn letters(&self) -> Vec<(f32, bool)> {
        let units: Vec<u16> = self.words.encode_utf16().collect();
        let space = |i: isize| units.get(i as usize).is_some_and(|u| char::from_u32(*u as u32).is_some_and(char::is_whitespace));
        let mut starts: Vec<(f32, bool)> = Vec::new();
        unsafe {
            let runs = self.line.glyph_runs();
            for i in 0..runs.count() {
                let run = &*(runs.value_at_index(i) as *const CTRun);
                let n = run.glyph_count() as usize;
                let mut at = vec![objc2_core_foundation::CGPoint::ZERO; n];
                let mut from = vec![0isize; n];
                let all = CFRange { location: 0, length: 0 };
                if let (Some(at), Some(from)) = (NonNull::new(at.as_mut_ptr()), NonNull::new(from.as_mut_ptr())) {
                    run.positions(all, at);
                    run.string_indices(all, from);
                }
                starts.extend(at.iter().zip(&from).map(|(p, i)| (p.x as f32, space(*i))));
            }
        }
        starts.sort_by(|a, b| a.0.total_cmp(&b.0));
        // An accent sits on its letter and moves with it.
        starts.dedup_by(|b, a| b.0 - a.0 < 0.5);
        let ends = starts.iter().skip(1).map(|s| s.0).chain([self.w]).collect::<Vec<_>>();
        starts.iter().zip(ends).map(|((x, space), end)| (end - x, *space)).collect()
    }
}

impl Pen {
    pub fn text(&self, t: &Text, x: f32, middle: f32, ink: Ink) {
        // Capital letters are centred on `middle`.
        self.text_on(t, x, middle + t.rise / 2.0, ink);
    }

    /// Text with a soft halo under it, for a bar with nothing behind it but the wallpaper.
    pub fn text_with_halo(&self, t: &Text, x: f32, middle: f32, ink: Ink, halo: Ink) {
        if halo.a > 0.0 {
            for (r, share) in [(0.8, 0.16), (1.7, 0.09), (2.8, 0.045)] {
                for i in 0..8 {
                    let (s, c) = (i as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
                    self.text(t, x + c * r, middle + s * r, halo.dim(share));
                }
            }
        }
        self.text(t, x, middle, ink);
    }
}
