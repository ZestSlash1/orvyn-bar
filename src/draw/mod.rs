//! Drawing. Direct2D and DirectWrite paint small pictures once; Windows' own compositor moves, blurs and lights them.
//!
//! The pictures are painted by WARP, Windows' software renderer. A hardware device would load the graphics driver
//! into this process (about 50 MB) to paint a few hundred pixels a second. The compositor still uses the graphics card.
pub mod effect;
pub mod glass;
pub mod icon;
pub mod ignite;
pub mod ink;
pub mod letters;
pub mod light;
pub mod pen;
pub mod rim;
pub mod shapes;
// Only the Mac draws with it, but this way it is tried against every glyph on Windows too.
#[cfg(test)]
#[path = "../mac/draw/svg.rs"]
mod svg;
pub mod text;

/// The names that `bar`, `sheet` and `panels` need from the system. The macOS version has the same ones.
pub mod api {
    pub use windows::core::{h, Result};
    pub use windows::Win32::Foundation::{HWND, RECT, SYSTEMTIME};
    pub use windows::UI::Composition::Desktop::DesktopWindowTarget;
    pub use windows::UI::Composition::{ContainerVisual, SpriteVisual};
}

pub use ink::{Ink, Rect};
pub use pen::Pen;
pub use text::{Style, Text};

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::time::{Duration, Instant};
use windows::core::{h, Interface, Result, HSTRING};
use windows::Foundation::{IReference, PropertyValue, Size, TimeSpan};
use windows::Graphics::DirectX::{DirectXAlphaMode, DirectXPixelFormat};
use windows::Win32::Foundation::{HMODULE, HWND, POINT, SIZE};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_WARP;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_HOSTBACKDROPBRUSH};
use windows::Win32::Graphics::Dxgi::IDXGIDevice3;
use windows::Win32::System::WinRT::Composition::{ICompositionDrawingSurfaceInterop, ICompositorDesktopInterop, ICompositorInterop};
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::*;
use windows_numerics::{Matrix3x2, Vector2, Vector3};

pub struct Gfx {
    pub c: Compositor,
    /// `t`, in seconds. Everything that turns reads it. The window loop moves it 30 times a second, and only while
    /// something is lit, because an endless animation would run at the display's own rate instead.
    pub clock: CompositionPropertySet,
    device: CompositionGraphicsDevice,
    dxgi: IDXGIDevice3,
    d2d: ID2D1Device,
    /// Something was painted since the last `rest`.
    painted: Cell<bool>,
    write: IDWriteFactory6,
    fonts: IDWriteFontCollection2,
    formats: RefCell<HashMap<Style, IDWriteTextFormat>>,
    masks: RefCell<HashMap<String, CompositionSurfaceBrush>>,
    /// Visuals fading out, with the moment they may be removed.
    leaving: RefCell<Vec<(Instant, ContainerVisual, Visual)>>,
    /// The person asked Windows for less motion.
    pub still: Cell<bool>,
}

/// How a change settles.
#[derive(Clone, Copy, PartialEq)]
pub enum Ease {
    Out,
    In,
    /// Passes the target slightly and comes back.
    Spring,
    /// The opening of the light: slow, fast, slow.
    Sweep,
}

/// A picture that can be painted again, and the visual that shows it.
pub struct Layer {
    pub visual: SpriteVisual,
    surface: CompositionDrawingSurface,
    size: Cell<(i32, i32)>,
}

impl Layer {
    /// A brush over this picture that shows it from `x` device pixels on.
    pub fn window(&self, g: &Gfx, x: f32) -> Result<CompositionSurfaceBrush> {
        let b = g.c.CreateSurfaceBrushWithSurface(&self.surface)?;
        b.SetStretch(CompositionStretch::None)?;
        b.SetHorizontalAlignmentRatio(0.0)?;
        b.SetVerticalAlignmentRatio(0.0)?;
        b.SetOffset(v2(-x, 0.0))?;
        b.SetSnapToPixels(true)?;
        Ok(b)
    }
}

pub fn px(v: f32, k: f32) -> f32 {
    (v * k).round()
}

pub fn v2(x: f32, y: f32) -> Vector2 {
    Vector2 { X: x, Y: y }
}

pub fn v3(x: f32, y: f32) -> Vector3 {
    Vector3 { X: x, Y: y, Z: 0.0 }
}

/// The same factor in both directions.
pub fn scale(by: f32) -> Vector3 {
    Vector3 { X: by, Y: by, Z: 1.0 }
}

fn span(ms: u32) -> TimeSpan {
    TimeSpan { Duration: ms.max(1) as i64 * 10_000 }
}

impl Gfx {
    /// The thread needs a dispatcher queue before this is called.
    pub fn new() -> Result<Gfx> {
        let mut d3d = None;
        let flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_SINGLETHREADED;
        unsafe {
            D3D11CreateDevice(None, D3D_DRIVER_TYPE_WARP, HMODULE::default(), flags, None, D3D11_SDK_VERSION, Some(&mut d3d), None, None)?;
            let dxgi: IDXGIDevice3 = d3d.unwrap().cast()?;
            let d2d = D2D1CreateDevice(&dxgi, None)?;
            let c = Compositor::new()?;
            let device = c.cast::<ICompositorInterop>()?.CreateGraphicsDevice(&d2d)?;
            let (write, fonts) = text::load_fonts()?;
            let clock = c.CreatePropertySet()?;
            clock.InsertScalar(h!("t"), 0.0)?;
            Ok(Gfx {
                c,
                clock,
                device,
                dxgi,
                d2d,
                painted: Cell::new(false),
                write,
                fonts,
                formats: Default::default(),
                masks: Default::default(),
                leaving: Default::default(),
                still: Cell::new(false),
            })
        }
    }

    /// Connects a window to a tree of visuals.
    pub fn attach(&self, hwnd: HWND) -> Result<(DesktopWindowTarget, ContainerVisual)> {
        unsafe {
            let on: windows::core::BOOL = true.into();
            let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_HOSTBACKDROPBRUSH, &on as *const _ as *const _, 4);
            let target = self.c.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(hwnd, true)?;
            let root = self.c.CreateContainerVisual()?;
            target.SetRoot(&root)?;
            Ok((target, root))
        }
    }

    pub fn group(&self) -> Result<ContainerVisual> {
        self.c.CreateContainerVisual()
    }

    pub fn sprite(&self, brush: &impl Interface) -> Result<SpriteVisual> {
        let v = self.c.CreateSpriteVisual()?;
        v.SetBrush(&brush.cast::<CompositionBrush>()?)?;
        Ok(v)
    }

    pub fn colour(&self, ink: Ink) -> Result<CompositionColorBrush> {
        self.c.CreateColorBrushWithColor(ink.color())
    }

    pub fn gradient(&self, from: Vector2, to: Vector2, stops: &[(f32, Ink)]) -> Result<CompositionLinearGradientBrush> {
        let b = self.c.CreateLinearGradientBrush()?;
        b.SetStartPoint(from)?;
        b.SetEndPoint(to)?;
        for (at, ink) in stops {
            b.ColorStops()?.Append(&self.c.CreateColorGradientStopWithOffsetAndColor(*at, ink.color())?)?;
        }
        Ok(b)
    }

    fn surface(&self, w: i32, h: i32) -> Result<CompositionDrawingSurface> {
        let size = Size { Width: w as f32, Height: h as f32 };
        self.device.CreateDrawingSurface(size, DirectXPixelFormat::B8G8R8A8UIntNormalized, DirectXAlphaMode::Premultiplied)
    }

    fn paint(&self, surface: &CompositionDrawingSurface, w: i32, h: i32, k: f32, f: impl FnOnce(&Pen)) -> Result<()> {
        self.painted.set(true);
        unsafe {
            let shared: ICompositionDrawingSurfaceInterop = surface.cast()?;
            let mut at = POINT::default();
            let dc: ID2D1DeviceContext = shared.BeginDraw(None, &mut at)?;
            // The surface may be a corner of a larger one, so nothing may be painted outside it.
            dc.SetTransform(&Matrix3x2::translation(at.x as f32, at.y as f32));
            dc.PushAxisAlignedClip(&D2D_RECT_F { left: 0.0, top: 0.0, right: w as f32, bottom: h as f32 }, D2D1_ANTIALIAS_MODE_ALIASED);
            dc.Clear(Some(&D2D1_COLOR_F::default()));
            dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let base = Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: at.x as f32, M32: at.y as f32 };
            dc.SetTransform(&base);
            f(&Pen { dc: dc.clone(), base, k });
            dc.PopAxisAlignedClip();
            shared.EndDraw()
        }
    }

    /// Gives back what the renderer keeps for the next picture: about a third of this program's memory, for pictures
    /// that come once a second at most.
    pub fn rest(&self) {
        if self.painted.take() {
            unsafe {
                self.d2d.ClearResources(0);
                self.dxgi.Trim();
            }
        }
    }

    pub fn layer(&self) -> Result<Layer> {
        let surface = self.surface(1, 1)?;
        let brush = self.c.CreateSurfaceBrushWithSurface(&surface)?;
        brush.SetStretch(CompositionStretch::None)?;
        brush.SetHorizontalAlignmentRatio(0.0)?;
        brush.SetVerticalAlignmentRatio(0.0)?;
        Ok(Layer { visual: self.sprite(&brush)?, surface, size: Cell::new((1, 1)) })
    }

    /// Paints a layer. Sizes are in logical pixels; `k` is the display's scale.
    pub fn draw(&self, layer: &Layer, w: f32, h: f32, k: f32, f: impl FnOnce(&Pen)) -> Result<()> {
        let size = ((w * k).ceil().max(1.0) as i32, (h * k).ceil().max(1.0) as i32);
        if layer.size.replace(size) != size {
            unsafe { layer.surface.cast::<ICompositionDrawingSurfaceInterop>()?.Resize(SIZE { cx: size.0, cy: size.1 })? };
            layer.visual.SetSize(v2(size.0 as f32, size.1 as f32))?;
        }
        self.paint(&layer.surface, size.0, size.1, k, f)
    }

    /// A small picture computed pixel by pixel, premultiplied BGRA from 0 to 1. Kept, because many visuals share it.
    pub fn picture(&self, key: &str, w: i32, h: i32, f: impl Fn(f32, f32) -> [f32; 4]) -> Result<CompositionSurfaceBrush> {
        if let Some(b) = self.masks.borrow().get(key) {
            return Ok(b.clone());
        }
        let mut pixels = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            for x in 0..w {
                pixels.extend(f(x as f32 + 0.5, y as f32 + 0.5).map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8));
            }
        }
        let surface = self.surface(w, h)?;
        self.paint(&surface, w, h, 1.0, |p| p.pixels(&pixels, w as u32, h as u32, Rect::new(0.0, 0.0, w as f32, h as f32), 0.0))?;
        let b = self.c.CreateSurfaceBrushWithSurface(&surface)?;
        b.SetStretch(CompositionStretch::Fill)?;
        self.masks.borrow_mut().insert(key.into(), b.clone());
        Ok(b)
    }

    /// Another brush over the same picture, so it can be placed differently.
    pub fn again(&self, picture: &CompositionSurfaceBrush) -> Result<CompositionSurfaceBrush> {
        self.c.CreateSurfaceBrushWithSurface(&picture.Surface()?)
    }

    /// Stretches the middle of a picture and keeps its corners.
    pub fn nine(&self, picture: &CompositionSurfaceBrush, corner: f32) -> Result<CompositionNineGridBrush> {
        let b = self.c.CreateNineGridBrush()?;
        b.SetSource(picture)?;
        b.SetInsets(corner)?;
        Ok(b)
    }

    // ---------- Movement ----------
    // What, which property, from, to, how long, how late and how: seven plain facts, clearer in a row than in a struct.
    fn easing(&self, e: Ease) -> Result<CubicBezierEasingFunction> {
        let (a, b) = match e {
            Ease::Out => (v2(0.16, 1.0), v2(0.3, 1.0)),
            Ease::In => (v2(0.4, 0.0), v2(1.0, 1.0)),
            Ease::Spring => (v2(0.34, 1.45), v2(0.64, 1.0)),
            Ease::Sweep => (v2(0.35, 0.0), v2(0.15, 1.0)),
        };
        self.c.CreateCubicBezierEasingFunction(a, b)
    }

    fn begin(&self, what: &impl Interface, property: &HSTRING, a: &KeyFrameAnimation, ms: u32, delay: u32) -> Result<()> {
        a.SetDuration(span(if self.still.get() { 1 } else { ms }))?;
        if delay > 0 && !self.still.get() {
            a.SetDelayTime(span(delay))?;
            a.SetDelayBehavior(AnimationDelayBehavior::SetInitialValueBeforeDelay)?;
        }
        what.cast::<CompositionObject>()?.StartAnimation(property, a)
    }

    /// Moves a number to `to`, from wherever it is now or from `from`.
    #[allow(clippy::too_many_arguments)]
    pub fn scalar(
        &self,
        what: &impl Interface,
        property: &HSTRING,
        from: Option<f32>,
        to: f32,
        ms: u32,
        delay: u32,
        e: Ease,
    ) -> Result<()> {
        let a = self.c.CreateScalarKeyFrameAnimation()?;
        if let Some(from) = from {
            a.InsertKeyFrame(0.0, from)?;
        }
        a.InsertKeyFrameWithEasingFunction(1.0, to, &self.easing(e)?)?;
        self.begin(what, property, &a.cast()?, ms, delay)
    }

    pub fn vector2(&self, what: &impl Interface, property: &HSTRING, from: Option<Vector2>, to: Vector2, ms: u32, e: Ease) -> Result<()> {
        let a = self.c.CreateVector2KeyFrameAnimation()?;
        if let Some(from) = from {
            a.InsertKeyFrame(0.0, from)?;
        }
        a.InsertKeyFrameWithEasingFunction(1.0, to, &self.easing(e)?)?;
        self.begin(what, property, &a.cast()?, ms, 0)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn vector3(
        &self,
        what: &impl Interface,
        property: &HSTRING,
        from: Option<Vector3>,
        to: Vector3,
        ms: u32,
        delay: u32,
        e: Ease,
    ) -> Result<()> {
        let a = self.c.CreateVector3KeyFrameAnimation()?;
        if let Some(from) = from {
            a.InsertKeyFrame(0.0, from)?;
        }
        a.InsertKeyFrameWithEasingFunction(1.0, to, &self.easing(e)?)?;
        self.begin(what, property, &a.cast()?, ms, delay)
    }

    /// Takes a number through several values. Each is a share of the time and what it is then.
    pub fn keys(&self, what: &impl Interface, property: &HSTRING, all: &[(f32, f32)], ms: u32, delay: u32) -> Result<()> {
        let a = self.c.CreateScalarKeyFrameAnimation()?;
        for (at, value) in all {
            a.InsertKeyFrame(*at, *value)?;
        }
        self.begin(what, property, &a.cast()?, ms, delay)
    }

    pub fn fade(&self, what: &impl Interface, to: f32, ms: u32) -> Result<()> {
        self.scalar(what, h!("Opacity"), None, to, ms, 0, Ease::Out)
    }

    /// Fades a visual out and removes it once it is gone.
    pub fn retire(&self, parent: &ContainerVisual, what: &impl Interface, ms: u32) -> Result<()> {
        self.fade(what, 0.0, ms)?;
        self.remove_after(parent, what, ms + 60)
    }

    pub fn remove_after(&self, parent: &ContainerVisual, what: &impl Interface, ms: u32) -> Result<()> {
        self.leaving.borrow_mut().push((Instant::now() + Duration::from_millis(ms as u64), parent.clone(), what.cast()?));
        Ok(())
    }

    /// Removes what has finished leaving. Returns whether anything is still on its way out.
    pub fn tidy(&self) -> bool {
        let now = Instant::now();
        let mut list = self.leaving.borrow_mut();
        list.retain(|(when, parent, what)| {
            if *when <= now {
                let _ = parent.Children().and_then(|c| c.Remove(what));
            }
            *when > now
        });
        !list.is_empty()
    }

    /// Follows a target that keeps moving sideways. A spring keeps the speed it had, so it never stops dead.
    pub fn follow(&self, what: &impl Interface, x: f32) -> Result<()> {
        if self.still.get() {
            return self.scalar(what, h!("Offset.X"), None, x, 1, 0, Ease::Out);
        }
        let a = self.c.CreateSpringScalarAnimation()?;
        a.SetDampingRatio(0.86)?;
        a.SetPeriod(span(46))?;
        a.SetFinalValue(&PropertyValue::CreateSingle(x)?.cast::<IReference<f32>>()?)?;
        what.cast::<CompositionObject>()?.StartAnimation(h!("Offset.X"), &a)
    }

    /// Ties a property to a formula over other objects.
    pub fn bind(
        &self,
        what: &impl Interface,
        property: &HSTRING,
        formula: &str,
        over: &[(&HSTRING, &dyn Fn() -> Result<CompositionObject>)],
    ) -> Result<()> {
        let e = self.c.CreateExpressionAnimationWithExpression(&HSTRING::from(formula))?;
        for (name, object) in over {
            e.SetReferenceParameter(name, &object()?)?;
        }
        what.cast::<CompositionObject>()?.StartAnimation(property, &e)
    }

    /// Ties a property to the clock. The formula reads the seconds as `c.t`.
    pub fn tick(&self, what: &impl Interface, property: &HSTRING, formula: &str) -> Result<()> {
        self.bind(what, property, formula, &[(h!("c"), &|| self.clock.cast())])
    }

    /// Turns with the clock, by so many radians a second.
    pub fn turn(&self, what: &impl Interface, speed: f32) -> Result<()> {
        self.tick(what, h!("RotationAngle"), &format!("c.t * {speed:.4}"))
    }

    /// Rises and falls with the clock, like a bar that follows music.
    pub fn sway(&self, what: &impl Interface, speed: f32) -> Result<()> {
        self.tick(what, h!("Scale.Y"), &format!("0.6 + 0.24 * Sin(c.t * {speed:.1}) + 0.14 * Sin(c.t * 11.3 + {speed:.1})"))
    }

    /// Cuts off whatever reaches beyond the visual's own size.
    pub fn clip(&self, what: &impl Interface) -> Result<()> {
        what.cast::<Visual>()?.SetClip(&self.c.CreateInsetClip()?)
    }

    /// A rounded highlight of one colour, whose size, corners and colour can all change.
    pub fn plate_of(&self, ink: Ink) -> Result<Plate> {
        let ink = self.colour(ink)?;
        let (visual, frame, shape) = (self.sprite(&ink)?, self.frame(10.0, 10.0)?, self.c.CreateRoundedRectangleGeometry()?);
        self.fill(&visual, &frame, 0.0)?;
        self.bind(&shape, h!("Size"), "f.size", &[(h!("f"), &|| frame.set.cast())])?;
        visual.SetClip(&self.c.CreateGeometricClipWithGeometry(&shape)?)?;
        Ok(Plate { visual, frame, ink, shape })
    }

    /// A size that several visuals share, so a card, its light and its clip always agree while it changes.
    pub fn frame(&self, w: f32, h: f32) -> Result<Frame> {
        let set = self.c.CreatePropertySet()?;
        set.InsertVector2(h!("size"), v2(w, h))?;
        set.InsertScalar(h!("disc"), w.hypot(h))?;
        Ok(Frame { set, size: Cell::new((w, h)) })
    }

    /// Rounds the corners of `what` to a frame that may be changing size.
    pub fn round(&self, what: &impl Interface, frame: &Frame, radius: f32) -> Result<()> {
        let shape = self.c.CreateRoundedRectangleGeometry()?;
        shape.SetCornerRadius(v2(radius, radius))?;
        self.bind(&shape, h!("Size"), "f.size", &[(h!("f"), &|| frame.set.cast())])?;
        what.cast::<Visual>()?.SetClip(&self.c.CreateGeometricClipWithGeometry(&shape)?)
    }

    /// Makes `what` as large as the frame, plus `more` on every side.
    pub fn fill(&self, what: &impl Interface, frame: &Frame, more: f32) -> Result<()> {
        what.cast::<Visual>()?.SetOffset(v3(-more, -more))?;
        self.bind(what, h!("Size"), &format!("f.size + Vector2({0:.1}, {0:.1})", more * 2.0), &[(h!("f"), &|| frame.set.cast())])
    }
}

pub struct Plate {
    pub visual: SpriteVisual,
    pub frame: Frame,
    ink: CompositionColorBrush,
    shape: CompositionRoundedRectangleGeometry,
}

impl Plate {
    pub fn colour(&self, ink: Ink) -> Result<()> {
        self.ink.SetColor(ink.color())
    }

    pub fn round(&self, radius: f32) -> Result<()> {
        self.shape.SetCornerRadius(v2(radius, radius))
    }
}

pub struct Frame {
    pub set: CompositionPropertySet,
    pub size: Cell<(f32, f32)>,
}

impl Frame {
    pub fn resize(&self, g: &Gfx, w: f32, h: f32, ms: u32, e: Ease) -> Result<()> {
        let (ow, oh) = self.size.replace((w, h));
        if (ow, oh) == (w, h) {
            return Ok(());
        }
        // The turning light has to reach the corners of whichever is larger.
        self.set.InsertScalar(h!("disc"), w.hypot(h).max(if ms == 0 { 0.0 } else { ow.hypot(oh) }))?;
        if ms == 0 {
            self.set.StopAnimation(h!("size"))?;
            return self.set.InsertVector2(h!("size"), v2(w, h));
        }
        g.vector2(&self.set, h!("size"), None, v2(w, h), ms, e)
    }
}

pub fn put_on_top(parent: &ContainerVisual, child: &impl Interface) -> Result<()> {
    parent.Children()?.InsertAtTop(&child.cast::<Visual>()?)
}

pub fn take_off(parent: &ContainerVisual, child: &impl Interface) -> Result<()> {
    parent.Children()?.Remove(&child.cast::<Visual>()?)
}

/// The compositor needs a dispatcher queue on its thread. Keep the returned value for as long as it is used.
pub fn dispatcher() -> Result<windows::System::DispatcherQueueController> {
    use windows::Win32::System::WinRT::*;
    unsafe {
        CreateDispatcherQueueController(DispatcherQueueOptions {
            dwSize: size_of::<DispatcherQueueOptions>() as u32,
            threadType: DQTYPE_THREAD_CURRENT,
            apartmentType: DQTAT_COM_STA,
        })
    }
}
