//! What a picture is painted with. All positions are logical pixels.
use super::Text;
use windows::core::{Interface, Result};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows_numerics::{Matrix3x2, Vector2};

/// A colour, not premultiplied.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Ink {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Ink {
    pub const WHITE: Ink = Ink::hex(0xFFFFFF);
    pub const BLACK: Ink = Ink::hex(0x000000);
    pub const CLEAR: Ink = Ink { r: 0.0, g: 0.0, b: 0.0, a: 0.0 };

    pub const fn hex(v: u32) -> Ink {
        Ink { r: (v >> 16 & 255) as f32 / 255.0, g: (v >> 8 & 255) as f32 / 255.0, b: (v & 255) as f32 / 255.0, a: 1.0 }
    }
    pub const fn a(self, a: f32) -> Ink {
        Ink { a, ..self }
    }
    pub fn dim(self, by: f32) -> Ink {
        Ink { a: self.a * by, ..self }
    }
    pub fn color(self) -> windows::UI::Color {
        let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        windows::UI::Color { A: byte(self.a), R: byte(self.r), G: byte(self.g), B: byte(self.b) }
    }
    /// Premultiplied BGRA, for `Gfx::picture`.
    pub fn bgra(self) -> [f32; 4] {
        [self.b * self.a, self.g * self.a, self.r * self.a, self.a]
    }
    pub fn css(self) -> String {
        let c = self.color();
        format!("#{:02x}{:02x}{:02x}", c.R, c.G, c.B)
    }
    fn d2d(self) -> D2D1_COLOR_F {
        D2D1_COLOR_F { r: self.r, g: self.g, b: self.b, a: self.a }
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect { x, y, w, h }
    }
    pub fn has(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
    pub fn inset(self, by: f32) -> Rect {
        Rect { x: self.x + by, y: self.y + by, w: self.w - by * 2.0, h: self.h - by * 2.0 }
    }
    pub fn middle(&self) -> f32 {
        self.y + self.h / 2.0
    }
    fn round(self, r: f32) -> D2D1_ROUNDED_RECT {
        D2D1_ROUNDED_RECT { rect: self.into(), radiusX: r, radiusY: r }
    }
}

impl From<Rect> for D2D_RECT_F {
    fn from(r: Rect) -> Self {
        D2D_RECT_F { left: r.x, top: r.y, right: r.x + r.w, bottom: r.y + r.h }
    }
}

pub struct Pen {
    pub dc: ID2D1DeviceContext,
    pub base: Matrix3x2,
    pub k: f32,
}

// Painting failures are not worth stopping for: the next change paints again. So these return nothing.
impl Pen {
    fn solid(&self, ink: Ink) -> ID2D1SolidColorBrush {
        unsafe { self.dc.CreateSolidColorBrush(&ink.d2d(), None).expect("a solid brush") }
    }

    fn stops(&self, stops: &[(f32, Ink)]) -> Result<ID2D1GradientStopCollection> {
        let list: Vec<_> = stops.iter().map(|(position, ink)| D2D1_GRADIENT_STOP { position: *position, color: ink.d2d() }).collect();
        unsafe { self.dc.cast::<ID2D1RenderTarget>()?.CreateGradientStopCollection(&list, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) }
    }

    pub fn fill(&self, r: Rect, radius: f32, ink: Ink) {
        unsafe { self.dc.FillRoundedRectangle(&r.round(radius), &self.solid(ink)) }
    }

    /// A line of `width` just inside the edge.
    pub fn edge(&self, r: Rect, radius: f32, width: f32, ink: Ink) {
        unsafe { self.dc.DrawRoundedRectangle(&r.inset(width / 2.0).round(radius - width / 2.0), &self.solid(ink), width, None) }
    }

    pub fn dot(&self, x: f32, y: f32, r: f32, ink: Ink) {
        unsafe { self.dc.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: x, Y: y }, radiusX: r, radiusY: r }, &self.solid(ink)) }
    }

    /// A round glow or ball.
    pub fn ball(&self, x: f32, y: f32, r: f32, light: (f32, f32), stops: &[(f32, Ink)]) {
        let paint = || -> Result<()> {
            let p = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
                center: Vector2 { X: x + light.0, Y: y + light.1 },
                gradientOriginOffset: Vector2::zero(),
                radiusX: r * 1.3,
                radiusY: r * 1.3,
            };
            unsafe {
                let b = self.dc.CreateRadialGradientBrush(&p, None, &self.stops(stops)?)?;
                self.dc.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: x, Y: y }, radiusX: r, radiusY: r }, &b);
            }
            Ok(())
        };
        let _ = paint();
    }

    pub fn text_at(&self, t: &Text, x: f32, top: f32, ink: Ink) {
        unsafe {
            let options = D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT | D2D1_DRAW_TEXT_OPTIONS_NO_SNAP;
            self.dc.DrawTextLayout(Vector2 { X: self.snap(x), Y: self.snap(top) }, &t.layout, &self.solid(ink), options);
        }
    }

    /// To the display's own pixels, so letters stay sharp.
    fn snap(&self, v: f32) -> f32 {
        (v * self.k).round() / self.k
    }

    pub fn icon(&self, svg: &str, x: f32, y: f32, size: f32, ink: Ink) {
        let paint = || -> Result<()> {
            let body = svg.replace("currentColor", &ink.css());
            unsafe {
                let dc: ID2D1DeviceContext5 = self.dc.cast()?;
                let stream = SHCreateMemStream(Some(body.as_bytes()));
                let picture = dc.CreateSvgDocument(stream.as_ref(), D2D_SIZE_F { width: size, height: size })?;
                let at = Matrix3x2 { M31: self.base.M31 + self.snap(x) * self.k, M32: self.base.M32 + self.snap(y) * self.k, ..self.base };
                dc.SetTransform(&at);
                if ink.a < 1.0 {
                    let all = D2D1_LAYER_PARAMETERS1 {
                        contentBounds: Rect::new(-2.0, -2.0, size + 4.0, size + 4.0).into(),
                        maskTransform: Matrix3x2::identity(),
                        opacity: ink.a,
                        ..Default::default()
                    };
                    dc.PushLayer(&all, None);
                }
                dc.DrawSvgDocument(&picture);
                if ink.a < 1.0 {
                    dc.PopLayer();
                }
                dc.SetTransform(&self.base);
            }
            Ok(())
        };
        let _ = paint();
    }

    /// Premultiplied BGRA pixels, with rounded corners.
    pub fn pixels(&self, pixels: &[u8], w: u32, h: u32, to: Rect, radius: f32) {
        let paint = || -> Result<()> {
            let format = D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED };
            let p = D2D1_BITMAP_PROPERTIES1 { pixelFormat: format, dpiX: 96.0, dpiY: 96.0, ..Default::default() };
            unsafe {
                let b = self.dc.CreateBitmap(D2D_SIZE_U { width: w, height: h }, Some(pixels.as_ptr() as *const _), w * 4, &p)?;
                if radius == 0.0 {
                    self.dc.DrawBitmap(&b, Some(&to.into()), 1.0, D2D1_INTERPOLATION_MODE_LINEAR, None, None);
                    return Ok(());
                }
                let fit = Matrix3x2 { M11: to.w / w as f32, M12: 0.0, M21: 0.0, M22: to.h / h as f32, M31: to.x, M32: to.y };
                let brush = self.dc.CreateBitmapBrush(
                    &b,
                    Some(&D2D1_BITMAP_BRUSH_PROPERTIES1 {
                        interpolationMode: D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                        ..Default::default()
                    }),
                    Some(&D2D1_BRUSH_PROPERTIES { opacity: 1.0, transform: fit }),
                )?;
                self.dc.FillRoundedRectangle(&to.round(radius), &brush);
            }
            Ok(())
        };
        let _ = paint();
    }

    /// A graph of up to `slots` readings, newest at the right, with a soft fill below the line.
    pub fn graph(&self, r: Rect, values: &[f32], slots: usize, top: f32, ink: Ink) {
        if values.len() < 2 {
            return;
        }
        let step = r.w / (slots - 1) as f32;
        let point = |(i, v): (usize, &f32)| Vector2 {
            X: r.x + r.w - (values.len() - 1 - i) as f32 * step,
            Y: r.y + r.h - 1.0 - (v / top).clamp(0.0, 1.0) * (r.h - 4.0),
        };
        let points: Vec<Vector2> = values.iter().enumerate().map(point).collect();
        let paint = || -> Result<()> {
            unsafe {
                let factory = self.dc.GetFactory()?;
                let shape = |closed: bool| -> Result<ID2D1PathGeometry> {
                    let g = factory.CreatePathGeometry()?;
                    let s = g.Open()?;
                    s.BeginFigure(points[0], if closed { D2D1_FIGURE_BEGIN_FILLED } else { D2D1_FIGURE_BEGIN_HOLLOW });
                    // Smooth through the middle of each step, so one busy second is a hill and not a spike.
                    for p in points.windows(2) {
                        let half = (p[1].X - p[0].X) / 2.0;
                        s.AddBezier(&D2D1_BEZIER_SEGMENT {
                            point1: Vector2 { X: p[0].X + half, Y: p[0].Y },
                            point2: Vector2 { X: p[1].X - half, Y: p[1].Y },
                            point3: p[1],
                        });
                    }
                    if closed {
                        s.AddLine(Vector2 { X: r.x + r.w, Y: r.y + r.h });
                        s.AddLine(Vector2 { X: points[0].X, Y: r.y + r.h });
                    }
                    s.EndFigure(if closed { D2D1_FIGURE_END_CLOSED } else { D2D1_FIGURE_END_OPEN });
                    s.Close()?;
                    Ok(g)
                };
                let line = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                    startPoint: Vector2 { X: 0.0, Y: r.y },
                    endPoint: Vector2 { X: 0.0, Y: r.y + r.h },
                };
                let fade = self.dc.CreateLinearGradientBrush(&line, None, &self.stops(&[(0.0, ink.a(0.34)), (1.0, ink.a(0.0))])?)?;
                self.dc.FillGeometry(&shape(true)?, &fade, None);
                self.dc.DrawGeometry(&shape(false)?, &self.solid(ink), 1.5, None);
            }
            Ok(())
        };
        let _ = paint();
    }
}
