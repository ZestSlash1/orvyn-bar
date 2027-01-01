//! The painter: what a panel or an icon is drawn with. Logical pixels, from the top left.
use super::svg::{Paint, Step};
use super::text::Text;
use super::{colour_space, image_of, svg, Ink, Rect};
use objc2_core_foundation::{CFRetained, CGFloat, CGPoint, CGRect, CGSize};
use objc2_core_graphics::*;

pub struct Pen {
    pub c: CFRetained<CGContext>,
    pub k: f32,
    /// How far `at` has moved the start.
    pub at: (f32, f32),
}

fn f(v: f32) -> CGFloat {
    v as CGFloat
}

fn cg(r: Rect) -> CGRect {
    CGRect::new(CGPoint::new(f(r.x), f(r.y)), CGSize::new(f(r.w.max(0.0)), f(r.h.max(0.0))))
}

fn round(r: Rect, radius: f32) -> CFRetained<CGPath> {
    // Core Graphics stops the program if the corners are larger than the shape.
    let most = (r.w.min(r.h) / 2.0).max(0.0);
    let radius = f(radius.clamp(0.0, most));
    unsafe { CGPath::with_rounded_rect(cg(r), radius, radius, std::ptr::null()) }
}

impl Pen {
    /// Paints with everything moved to (`x`, `y`).
    pub fn at(&self, x: f32, y: f32, paint: impl FnOnce(&Pen)) {
        let c = Some(&*self.c);
        CGContext::save_g_state(c);
        CGContext::translate_ctm(c, f(x), f(y));
        paint(&Pen { c: self.c.clone(), k: self.k, at: (self.at.0 + x, self.at.1 + y) });
        CGContext::restore_g_state(c);
    }

    fn ink(&self, ink: Ink) {
        CGContext::set_rgb_fill_color(Some(&self.c), f(ink.r), f(ink.g), f(ink.b), f(ink.a));
        CGContext::set_rgb_stroke_color(Some(&self.c), f(ink.r), f(ink.g), f(ink.b), f(ink.a));
    }

    fn stops(&self, stops: &[(f32, Ink)]) -> Option<CFRetained<CGGradient>> {
        let colours: Vec<CGFloat> = stops.iter().flat_map(|(_, i)| [f(i.r), f(i.g), f(i.b), f(i.a)]).collect();
        let places: Vec<CGFloat> = stops.iter().map(|(at, _)| f(*at)).collect();
        unsafe { CGGradient::with_color_components(Some(&colour_space()), colours.as_ptr(), places.as_ptr(), stops.len()) }
    }

    pub fn fill(&self, r: Rect, radius: f32, ink: Ink) {
        self.ink(ink);
        CGContext::add_path(Some(&self.c), Some(&round(r, radius)));
        CGContext::fill_path(Some(&self.c));
    }

    /// A line of `width` just inside the edge.
    pub fn edge(&self, r: Rect, radius: f32, width: f32, ink: Ink) {
        self.ink(ink);
        CGContext::set_line_width(Some(&self.c), f(width));
        CGContext::add_path(Some(&self.c), Some(&round(r.inset(width / 2.0), radius - width / 2.0)));
        CGContext::stroke_path(Some(&self.c));
    }

    pub fn dot(&self, x: f32, y: f32, r: f32, ink: Ink) {
        self.ink(ink);
        CGContext::fill_ellipse_in_rect(Some(&self.c), cg(Rect::new(x - r, y - r, r * 2.0, r * 2.0)));
    }

    /// A round glow or ball.
    pub fn ball(&self, x: f32, y: f32, r: f32, light: (f32, f32), stops: &[(f32, Ink)]) {
        let c = Some(&*self.c);
        let Some(paint) = self.stops(stops) else { return };
        let from = CGPoint::new(f(x + light.0), f(y + light.1));
        CGContext::save_g_state(c);
        CGContext::add_path(c, Some(&round(Rect::new(x - r, y - r, r * 2.0, r * 2.0), r)));
        CGContext::clip(c);
        CGContext::draw_radial_gradient(c, Some(&paint), from, 0.0, from, f(r * 1.3), CGGradientDrawingOptions::DrawsAfterEndLocation);
        CGContext::restore_g_state(c);
    }

    /// To the display's own pixels, so letters stay sharp.
    fn snap(&self, v: f32, moved: f32) -> f32 {
        ((v + moved) * self.k).round() / self.k - moved
    }

    /// Paints a line of text with its letters standing on `base`.
    pub fn text_on(&self, t: &Text, x: f32, base: f32, ink: Ink) {
        let c = Some(&*self.c);
        self.ink(ink);
        CGContext::save_g_state(c);
        CGContext::translate_ctm(c, f(self.snap(x, self.at.0)), f(self.snap(base, self.at.1)));
        // Letters are drawn upwards, and here down is up.
        CGContext::scale_ctm(c, 1.0, -1.0);
        CGContext::set_text_position(c, 0.0, 0.0);
        unsafe { t.line.draw(&self.c) };
        CGContext::restore_g_state(c);
    }

    pub fn icon(&self, body: &str, x: f32, y: f32, size: f32, ink: Ink) {
        let c = Some(&*self.c);
        let glyph = svg::parse(body);
        let by = f(size / glyph.side.max(1.0));
        CGContext::save_g_state(c);
        CGContext::translate_ctm(c, f(self.snap(x, self.at.0)), f(self.snap(y, self.at.1)));
        CGContext::scale_ctm(c, by, by);
        CGContext::set_line_join(c, CGLineJoin::Round);
        // Where a fill and a line overlap, a see-through icon must not get darker, so it is faded as a whole.
        let whole = ink.a < 1.0;
        if whole {
            CGContext::set_alpha(c, f(ink.a));
            unsafe { CGContext::begin_transparency_layer(c, None) };
        }
        let colour = |p: Paint, a: f32| match p {
            Paint::None => None,
            Paint::Own => Some(Ink { a, ..ink }),
            Paint::Hex(v) => Some(Ink::hex(v).a(a)),
        };
        for shape in &glyph.shapes {
            let trace = || {
                CGContext::begin_path(c);
                for s in &shape.steps {
                    match *s {
                        Step::Move(x, y) => CGContext::move_to_point(c, f(x), f(y)),
                        Step::Line(x, y) => CGContext::add_line_to_point(c, f(x), f(y)),
                        Step::Curve(a) => {
                            CGContext::add_curve_to_point(c, f(a[0]), f(a[1]), f(a[2]), f(a[3]), f(a[4]), f(a[5]));
                        }
                        Step::Close => CGContext::close_path(c),
                    }
                }
            };
            if let Some(i) = colour(shape.fill, shape.fill_opacity) {
                self.ink(i);
                trace();
                CGContext::fill_path(c);
            }
            if let Some(i) = colour(shape.stroke, shape.stroke_opacity).filter(|_| shape.width > 0.0) {
                self.ink(i);
                trace();
                CGContext::set_line_width(c, f(shape.width));
                CGContext::set_line_cap(c, if shape.round_ends { CGLineCap::Round } else { CGLineCap::Butt });
                let dash: Vec<CGFloat> = shape.dash.iter().map(|v| f(*v)).collect();
                unsafe { CGContext::set_line_dash(c, 0.0, if dash.is_empty() { std::ptr::null() } else { dash.as_ptr() }, dash.len()) };
                CGContext::stroke_path(c);
            }
        }
        if whole {
            CGContext::end_transparency_layer(c);
        }
        CGContext::restore_g_state(c);
    }

    /// Premultiplied BGRA pixels, with rounded corners.
    pub fn pixels(&self, pixels: &[u8], w: u32, h: u32, to: Rect, radius: f32) {
        self.image(&image_of(pixels.to_vec(), w as usize, h as usize), to, radius);
    }

    pub fn image(&self, picture: &CGImage, to: Rect, radius: f32) {
        let c = Some(&*self.c);
        CGContext::save_g_state(c);
        if radius > 0.0 {
            CGContext::add_path(c, Some(&round(to, radius)));
            CGContext::clip(c);
        }
        CGContext::set_interpolation_quality(c, CGInterpolationQuality::High);
        CGContext::translate_ctm(c, f(to.x), f(to.y + to.h));
        CGContext::scale_ctm(c, 1.0, -1.0);
        CGContext::draw_image(c, cg(Rect::new(0.0, 0.0, to.w, to.h)), Some(picture));
        CGContext::restore_g_state(c);
    }

    /// A graph of up to `slots` readings, newest at the right, with a soft fill below the line.
    pub fn graph(&self, r: Rect, values: &[f32], slots: usize, top: f32, ink: Ink) {
        if values.len() < 2 {
            return;
        }
        let c = Some(&*self.c);
        let step = r.w / (slots - 1) as f32;
        let point = |(i, v): (usize, &f32)| {
            let x = r.x + r.w - (values.len() - 1 - i) as f32 * step;
            (x, r.y + r.h - 1.0 - (v / top).clamp(0.0, 1.0) * (r.h - 4.0))
        };
        let points: Vec<(f32, f32)> = values.iter().enumerate().map(point).collect();
        let trace = || {
            CGContext::begin_path(c);
            CGContext::move_to_point(c, f(points[0].0), f(points[0].1));
            // Smooth through the middle of each step, so one busy second is a hill and not a spike.
            for p in points.windows(2) {
                let half = (p[1].0 - p[0].0) / 2.0;
                CGContext::add_curve_to_point(c, f(p[0].0 + half), f(p[0].1), f(p[1].0 - half), f(p[1].1), f(p[1].0), f(p[1].1));
            }
        };
        if let Some(fade) = self.stops(&[(0.0, ink.a(0.34)), (1.0, ink.a(0.0))]) {
            CGContext::save_g_state(c);
            trace();
            CGContext::add_line_to_point(c, f(r.x + r.w), f(r.y + r.h));
            CGContext::add_line_to_point(c, f(points[0].0), f(r.y + r.h));
            CGContext::close_path(c);
            CGContext::clip(c);
            let (from, to) = (CGPoint::new(0.0, f(r.y)), CGPoint::new(0.0, f(r.y + r.h)));
            CGContext::draw_linear_gradient(c, Some(&fade), from, to, CGGradientDrawingOptions(0));
            CGContext::restore_g_state(c);
        }
        self.ink(ink);
        CGContext::set_line_width(c, 1.5);
        trace();
        CGContext::stroke_path(c);
    }
}
