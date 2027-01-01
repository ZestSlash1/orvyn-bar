//! Drawing on a Mac. Core Graphics and Core Text paint small pictures once; Core Animation moves, blurs and lights
//! them. That happens in the window server, on the graphics card, so this program sleeps while things move.
pub mod api;
pub mod glass;
#[path = "../../draw/icon.rs"]
pub mod icon;
pub mod ignite;
#[path = "../../draw/ink.rs"]
pub mod ink;
#[path = "../../draw/letters.rs"]
pub mod letters;
#[path = "../../draw/light.rs"]
pub mod light;
pub mod pen;
pub mod rim;
#[path = "../../draw/shapes.rs"]
pub mod shapes;
pub mod svg;
pub mod text;

pub use ink::{Ink, Rect};
pub use pen::Pen;
pub use text::Style;

use api::*;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObjectProtocol};
use objc2::{sel, AnyThread};
use objc2_app_kit::{NSColor, NSImage};
use objc2_core_foundation::{CFRetained, CGFloat, CGPoint, CGRect, CGSize};
use objc2_core_graphics::*;
use objc2_core_text::CTFont;
use objc2_foundation::{NSArray, NSNumber, NSString, NSValue};
use objc2_quartz_core::*;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::c_void;
use std::rc::Weak;
use std::time::{Duration, Instant};

pub type Pixels = Vec<u8>;

/// Something to do once an animation is over.
enum Later {
    Remove(Visual),
    Unmask(Visual),
}

pub struct Gfx {
    fonts: text::Fonts,
    made: RefCell<HashMap<Style, CFRetained<CTFont>>>,
    masks: RefCell<HashMap<String, CFRetained<CGImage>>>,
    later: RefCell<Vec<(Instant, Later)>>,
    /// The person asked for less motion.
    pub still: Cell<bool>,
    /// The Mac saves power, so the light stands still.
    pub saving: Cell<bool>,
    /// The wallpaper behind each bar, and which bar is being painted.
    walls: RefCell<HashMap<usize, glass::Wall>>,
    pub desk: Cell<usize>,
    /// The system's glass under the open panel.
    pub glass: RefCell<Option<glass::Glass>>,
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

impl Ease {
    pub fn curve(self) -> Retained<CAMediaTimingFunction> {
        let (a, b, c, d) = match self {
            Ease::Out => (0.16, 1.0, 0.3, 1.0),
            Ease::In => (0.4, 0.0, 1.0, 1.0),
            Ease::Spring => (0.34, 1.45, 0.64, 1.0),
            Ease::Sweep => (0.35, 0.0, 0.15, 1.0),
        };
        CAMediaTimingFunction::functionWithControlPoints(a, b, c, d)
    }
}

/// A picture that can be painted again, and the visual that shows it.
pub struct Layer {
    pub visual: SpriteVisual,
    size: Cell<(usize, usize)>,
    picture: RefCell<Option<CFRetained<CGImage>>>,
}

impl Layer {
    /// A visual that shows this picture from `x` device pixels on, `wide` of them.
    pub fn window(&self, x: f32, wide: f32) -> Visual {
        let v = Visual::new();
        let (w, h) = self.size.get();
        v.set_size(wide as f64, h as f64);
        if let Some(p) = &*self.picture.borrow() {
            v.show(p);
        }
        let of = w.max(1) as f64;
        v.layer().setContentsRect(CGRect::new(CGPoint::new(x as f64 / of, 0.0), CGSize::new(wide as f64 / of, 1.0)));
        v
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

fn colour_space() -> CFRetained<CGColorSpace> {
    CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB })).expect("every Mac knows sRGB")
}

/// Blue, green, red, alpha, premultiplied: what the graphics card wants, so nothing is converted on the way.
const BGRA: u32 = CGImageAlphaInfo::PremultipliedFirst.0 | CGImageByteOrderInfo::Order32Little.0;

unsafe extern "C-unwind" fn give_back(info: *mut c_void, _: std::ptr::NonNull<c_void>, _: usize) {
    drop(unsafe { Box::from_raw(info as *mut Pixels) });
}

/// Turns pixels into a picture without copying them.
pub fn image_of(pixels: Pixels, w: usize, h: usize) -> CFRetained<CGImage> {
    assert!(pixels.len() == w * h * 4 && w > 0 && h > 0);
    unsafe {
        let len = pixels.len();
        let kept = Box::new(pixels);
        let data = kept.as_ptr() as *const c_void;
        let from = CGDataProvider::with_data(Box::into_raw(kept) as *mut c_void, data, len, Some(give_back));
        CGImage::new(
            w,
            h,
            8,
            32,
            w * 4,
            Some(&colour_space()),
            CGBitmapInfo(BGRA),
            from.as_deref(),
            std::ptr::null(),
            true,
            CGColorRenderingIntent::RenderingIntentDefault,
        )
        .expect("a picture")
    }
}

/// Paints `w` by `h` pixels. The painter's first unit is at the top left.
pub fn paint_pixels(w: usize, h: usize, k: f32, f: impl FnOnce(&Pen)) -> Pixels {
    let mut pixels = vec![0u8; w * h * 4];
    let c = unsafe { CGBitmapContextCreate(pixels.as_mut_ptr() as *mut c_void, w, h, 8, w * 4, Some(&colour_space()), BGRA) };
    if let Some(c) = c {
        CGContext::translate_ctm(Some(&c), 0.0, h as CGFloat);
        CGContext::scale_ctm(Some(&c), k as CGFloat, -k as CGFloat);
        // Smoothing adds weight and expects an opaque background. These pictures have none.
        CGContext::set_should_smooth_fonts(Some(&c), false);
        f(&Pen { c, k, at: (0.0, 0.0) });
    }
    pixels
}

impl Gfx {
    pub fn new() -> Gfx {
        Gfx {
            fonts: text::Fonts::load(),
            made: Default::default(),
            masks: Default::default(),
            later: Default::default(),
            still: Cell::new(false),
            saving: Cell::new(false),
            walls: Default::default(),
            desk: Cell::new(0),
            glass: RefCell::new(None),
        }
    }

    /// Connects a window to a tree of visuals.
    pub fn attach(&self, hwnd: HWND) -> Result<(DesktopWindowTarget, ContainerVisual)> {
        let (root, view) = crate::window::stage(hwnd);
        if let Some(view) = view {
            *self.glass.borrow_mut() = Some(glass::Glass::new(&view, &root, 1.0));
        }
        Ok((DesktopWindowTarget { _root: root.clone() }, root))
    }

    pub fn group(&self) -> Result<ContainerVisual> {
        Ok(Visual::new())
    }

    pub fn sprite(&self, brush: &Brush) -> Result<SpriteVisual> {
        let v = Visual::new();
        match brush {
            Brush::Colour(ink) => v.layer().setBackgroundColor(Some(&ink.cg())),
            Brush::Picture(p) => v.show(p),
            Brush::Nine(p, corner, by) => {
                v.show(p);
                let n = CGImage::width(Some(p)) as f64;
                let (from, one) = (*corner as f64 / n, 1.0 / n);
                v.layer().setContentsCenter(CGRect::new(CGPoint::new(from, from), CGSize::new(one, one)));
                v.layer().setContentsScale(1.0 / *by as f64);
            }
            Brush::Tiled(p) => {
                let size = CGSize::new(CGImage::width(Some(p)) as f64, CGImage::height(Some(p)) as f64);
                let tile = NSImage::initWithCGImage_size(NSImage::alloc(), p, size);
                v.layer().setBackgroundColor(Some(&NSColor::colorWithPatternImage(&tile).CGColor()));
            }
        }
        Ok(v)
    }

    pub fn colour(&self, ink: Ink) -> Result<Brush> {
        Ok(Brush::Colour(ink))
    }

    /// A gradient straight across or straight down, as a picture one pixel thick.
    pub fn gradient(&self, from: Vector2, to: Vector2, stops: &[(f32, Ink)]) -> Result<Brush> {
        let across = (to.X - from.X).abs() > (to.Y - from.Y).abs();
        let (w, h) = if across { (256, 1) } else { (1, 256) };
        let key = format!("gradient {across} {stops:?}");
        self.picture(&key, w, h, |x, y| {
            let at = if across { x } else { y } / 256.0;
            let i = stops.windows(2).position(|p| at <= p[1].0).unwrap_or(stops.len() - 2);
            let (a, b) = (stops[i], stops[i + 1]);
            let f = ((at - a.0) / (b.0 - a.0)).clamp(0.0, 1.0);
            let mix = |a: f32, b: f32| a + (b - a) * f;
            Ink { r: mix(a.1.r, b.1.r), g: mix(a.1.g, b.1.g), b: mix(a.1.b, b.1.b), a: mix(a.1.a, b.1.a) }.bgra()
        })
    }

    pub fn layer(&self) -> Result<Layer> {
        Ok(Layer { visual: Visual::new(), size: Cell::new((1, 1)), picture: RefCell::new(None) })
    }

    /// Paints a layer. Sizes are in logical pixels; `k` is the display's scale.
    pub fn draw(&self, layer: &Layer, w: f32, h: f32, k: f32, f: impl FnOnce(&Pen)) -> Result<()> {
        let size = ((w * k).ceil().max(1.0) as usize, (h * k).ceil().max(1.0) as usize);
        let picture = image_of(paint_pixels(size.0, size.1, k, f), size.0, size.1);
        if layer.size.replace(size) != size {
            layer.visual.set_size(size.0 as f64, size.1 as f64);
        }
        layer.visual.show(&picture);
        *layer.picture.borrow_mut() = Some(picture);
        Ok(())
    }

    /// A small picture computed pixel by pixel, premultiplied BGRA from 0 to 1. Kept, because many visuals share it.
    pub fn picture(&self, key: &str, w: i32, h: i32, f: impl Fn(f32, f32) -> [f32; 4]) -> Result<Brush> {
        if let Some(p) = self.masks.borrow().get(key) {
            return Ok(Brush::Picture(p.clone()));
        }
        let mut pixels = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            for x in 0..w {
                pixels.extend(f(x as f32 + 0.5, y as f32 + 0.5).map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8));
            }
        }
        let p = picture(w as usize, h as usize, pixels);
        self.masks.borrow_mut().insert(key.into(), p.clone());
        Ok(Brush::Picture(p))
    }

    /// Stretches the middle of a picture and keeps its corners, shown `by` times as large.
    pub fn nine(&self, picture: Brush, corner: f32, by: f32) -> Brush {
        match picture {
            Brush::Picture(p) => Brush::Nine(p, corner, by),
            other => other,
        }
    }

    // ---------- Movement ----------
    // What, which property, from, to, how long, how late and how: seven plain facts, clearer in a row than in a struct.
    fn run(&self, layer: &CALayer, a: &CAPropertyAnimation, path: &NSString, ms: u32, delay: u32) {
        a.setDuration(ms as f64 / 1000.0);
        if delay > 0 {
            a.setBeginTime(layer.convertTime_fromLayer(CACurrentMediaTime(), None) + delay as f64 / 1000.0);
            a.setFillMode(unsafe { kCAFillModeBackwards });
        }
        layer.addAnimation_forKey(a, Some(path));
    }

    /// Changes a layer from what it shows now, or from `from`, to what it has already been set to.
    #[allow(clippy::too_many_arguments)]
    fn change(&self, layer: &CALayer, path: &NSString, from: Option<&AnyObject>, to: &AnyObject, ms: u32, delay: u32, e: Ease) {
        layer.removeAnimationForKey(path);
        if self.still.get() || ms <= 1 {
            return;
        }
        let a = CABasicAnimation::animationWithKeyPath(Some(path));
        unsafe {
            a.setFromValue(from);
            a.setToValue(Some(to));
        }
        a.setTimingFunction(Some(&e.curve()));
        self.run(layer, &a, path, ms, delay);
    }

    /// What is on screen now, which is not where a layer is going while it moves.
    fn shown(layer: &CALayer) -> Retained<CALayer> {
        unsafe { layer.presentationLayer() }.unwrap_or_else(|| unsafe { layer.modelLayer() })
    }

    /// Moves a number to `to`, from wherever it is now or from `from`.
    #[allow(clippy::too_many_arguments)]
    pub fn scalar(&self, what: &Visual, property: &Property, from: Option<f32>, to: f32, ms: u32, delay: u32, e: Ease) -> Result<()> {
        let (layer, path) = (what.layer(), property.path());
        let now = Self::shown(layer);
        let own = |v: f32| match property {
            Property::Angle => v.to_radians() as f64,
            Property::OffsetX => what.place(v3(v, 0.0)).x,
            _ => v as f64,
        };
        let from_given = from;
        let from = match from {
            Some(v) => NSNumber::new_f64(own(v)),
            None => match property {
                Property::Opacity => NSNumber::new_f64(now.opacity() as f64),
                Property::OffsetX => NSNumber::new_f64(now.position().x),
                Property::ScaleY => NSNumber::new_f64(now.transform().m22),
                _ => NSNumber::new_f64(own(to)),
            },
        };
        match property {
            Property::Opacity => {
                // Most refreshes ask for what is already so.
                if from_given.is_none() && layer.opacity() == to && now.opacity() == to {
                    return Ok(());
                }
                layer.setOpacity(to);
            }
            Property::Angle => what.set_angle(own(to)),
            Property::OffsetX => what.model(v3(to, what.offset().y as f32)),
            Property::ScaleY => what.set_scale(1.0, to as f64),
            Property::Offset | Property::Scale => return Ok(()),
        }
        self.change(layer, path, Some(&from), &NSNumber::new_f64(own(to)), ms, delay, e);
        if let (Property::Opacity, Some(glass)) = (property, &*self.glass.borrow()) {
            glass.faded(self, what, from_given, to, ms, e);
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn vector3(
        &self,
        what: &Visual,
        property: &Property,
        from: Option<Vector3>,
        to: Vector3,
        ms: u32,
        delay: u32,
        e: Ease,
    ) -> Result<()> {
        let (layer, path) = (what.layer(), property.path());
        let now = Self::shown(layer);
        if *property == Property::Scale {
            let from = from.map_or(now.transform().m11, |v| v.X as f64);
            what.set_scale(to.X as f64, to.Y as f64);
            self.change(layer, path, Some(&NSNumber::new_f64(from)), &NSNumber::new_f64(to.X as f64), ms, delay, e);
            if let Some(glass) = &*self.glass.borrow() {
                glass.scaled_to(self, what, from, to.X as f64, ms, e);
            }
        } else {
            let from = from.map_or(now.position(), |v| what.place(v));
            what.StopAnimation(h!("Offset"))?;
            what.model(to);
            let point = |p: CGPoint| unsafe { NSValue::valueWithPoint(p) };
            self.change(layer, path, Some(&point(from)), &point(what.place(to)), ms, delay, e);
            if let Some(glass) = &*self.glass.borrow() {
                glass.moved(self, what, ms, e);
            }
        }
        Ok(())
    }

    /// Takes a number through several values. Each is a share of the time and what it is then.
    pub fn keys(&self, what: &Visual, property: &Property, all: &[(f32, f32)], ms: u32, delay: u32) -> Result<()> {
        let last = all.last().map_or(0.0, |p| p.1);
        match property {
            Property::Opacity => what.layer().setOpacity(last),
            _ => what.set_scale(1.0, last as f64),
        }
        what.layer().removeAnimationForKey(property.path());
        if !self.still.get() {
            let a = track(property.path(), all.iter().copied());
            self.run(what.layer(), &a, property.path(), ms, delay);
        }
        Ok(())
    }

    pub fn fade(&self, what: &Visual, to: f32, ms: u32) -> Result<()> {
        self.scalar(what, h!("Opacity"), None, to, ms, 0, Ease::Out)
    }

    /// Fades a visual out and removes it once it is gone.
    pub fn retire(&self, parent: &ContainerVisual, what: &Visual, ms: u32) -> Result<()> {
        self.fade(what, 0.0, ms)?;
        self.remove_after(parent, what, ms + 60)
    }

    pub fn remove_after(&self, _: &ContainerVisual, what: &Visual, ms: u32) -> Result<()> {
        self.after(ms, Later::Remove(what.clone()));
        Ok(())
    }

    fn after(&self, ms: u32, what: Later) {
        self.later.borrow_mut().push((Instant::now() + Duration::from_millis(ms as u64), what));
    }

    /// Does what was left for later. Returns in how many milliseconds the next of it is due.
    pub fn tidy(&self) -> Option<u32> {
        let now = Instant::now();
        let mut list = self.later.borrow_mut();
        list.retain(|(when, what)| {
            if *when <= now {
                match what {
                    Later::Remove(v) => v.layer().removeFromSuperlayer(),
                    Later::Unmask(v) => unsafe { v.layer().setMask(None) },
                }
            }
            *when > now
        });
        list.iter().map(|(when, _)| (*when - now).as_millis() as u32 + 1).min()
    }

    /// Lets the light in from the left: `v` is seen only behind a front that crosses it.
    fn sweep(&self, v: &Visual, front: Visual, by: f32, ms: u32) {
        if self.still.get() {
            return;
        }
        unsafe { v.layer().setMask(Some(front.layer())) };
        let to = front.offset();
        let _ =
            self.vector3(&front, h!("Offset"), Some(v3(to.x as f32 - by, to.y as f32)), v3(to.x as f32, to.y as f32), ms, 0, Ease::Sweep);
        self.after(ms + 40, Later::Unmask(v.clone()));
    }

    /// Follows a target that keeps moving sideways. Each step starts fast from where the last one was, so it never
    /// stops dead.
    pub fn follow(&self, what: &Visual, x: f32) -> Result<()> {
        self.scalar(what, h!("Offset.X"), None, x, 240, 0, Ease::Out)
    }

    /// Repeats an animation without end. The window server runs it, 30 times a second where it can be asked to: at the
    /// speed this turns, more would only cost power.
    fn endless(&self, layer: &CALayer, a: &CAPropertyAnimation, path: &NSString, seconds: f64) {
        a.setRepeatCount(f32::INFINITY);
        if a.respondsToSelector(sel!(setPreferredFrameRateRange:)) {
            a.setPreferredFrameRateRange(CAFrameRateRange { minimum: 15.0, maximum: 30.0, preferred: 30.0 });
        }
        self.run(layer, a, path, (seconds * 1000.0) as u32, 0);
    }

    /// Turns, by so many radians a second.
    pub fn turn(&self, what: &Visual, speed: f32) -> Result<()> {
        if !self.still.get() && !self.saving.get() {
            let path = Property::Angle.path();
            let a = CABasicAnimation::animationWithKeyPath(Some(path));
            unsafe {
                a.setFromValue(Some(&NSNumber::new_f64(0.0)));
                a.setToValue(Some(&NSNumber::new_f64(std::f64::consts::TAU)));
            }
            self.endless(what.layer(), &a, path, std::f64::consts::TAU / speed as f64);
        }
        Ok(())
    }

    /// Rises and falls, like a bar that follows music.
    pub fn sway(&self, what: &Visual, speed: f32) -> Result<()> {
        const SECONDS: f32 = 6.0;
        what.set_scale(1.0, 0.6);
        if !self.still.get() && !self.saving.get() {
            // Both waves fit the time a whole number of times, so the end meets the start.
            let whole = |speed: f32| (speed * SECONDS / std::f32::consts::TAU).round() * std::f32::consts::TAU;
            let (slow, fast) = (whole(speed), whole(11.3));
            let wave = |i: i32| {
                let at = i as f32 / 120.0;
                (at, 0.6 + 0.24 * (at * slow).sin() + 0.14 * (at * fast + speed).sin())
            };
            let path = Property::ScaleY.path();
            self.endless(what.layer(), &track(path, (0..=120).map(wave)), path, SECONDS as f64);
        }
        Ok(())
    }

    /// Cuts off whatever reaches beyond the visual's own size.
    pub fn clip(&self, what: &Visual) -> Result<()> {
        what.layer().setMasksToBounds(true);
        Ok(())
    }

    /// A rounded highlight of one colour, whose size, corners and colour can all change.
    pub fn plate_of(&self, ink: Ink) -> Result<Plate> {
        let (visual, frame) = (self.sprite(&Brush::Colour(ink))?, self.frame(10.0, 10.0)?);
        self.fill(&visual, &frame, 0.0)?;
        Ok(Plate { visual, frame })
    }

    /// A size that several visuals share, so a card, its light and its clip always agree while it changes.
    pub fn frame(&self, w: f32, h: f32) -> Result<Frame> {
        Ok(Frame { size: Cell::new((w, h)), who: Default::default() })
    }

    /// Rounds the corners of `what`, which fills `frame`.
    pub fn round(&self, what: &Visual, _: &Frame, radius: f32) -> Result<()> {
        what.layer().setCornerRadius(radius as f64);
        what.layer().setMasksToBounds(true);
        Ok(())
    }

    /// Makes `what` as large as the frame, plus `more` on every side.
    pub fn fill(&self, what: &Visual, frame: &Frame, more: f32) -> Result<()> {
        what.model(v3(-more, -more));
        frame.add(what, Part::Fill(more));
        Ok(())
    }
}

/// An animation through many values, straight from each to the next.
fn track(path: &NSString, all: impl Iterator<Item = (f32, f32)>) -> Retained<CAKeyframeAnimation> {
    let (at, values): (Vec<_>, Vec<_>) = all.map(|(at, v)| (NSNumber::new_f64(at as f64), NSNumber::new_f64(v as f64))).unzip();
    let a = CAKeyframeAnimation::animationWithKeyPath(Some(path));
    let values = NSArray::from_retained_slice(&values);
    unsafe { a.setValues(Some(values.cast_unchecked())) };
    a.setKeyTimes(Some(&NSArray::from_retained_slice(&at)));
    a
}

pub struct Plate {
    pub visual: SpriteVisual,
    pub frame: Frame,
}

impl Plate {
    pub fn colour(&self, ink: Ink) -> Result<()> {
        self.visual.layer().setBackgroundColor(Some(&ink.cg()));
        Ok(())
    }

    pub fn round(&self, radius: f32) -> Result<()> {
        self.visual.layer().setCornerRadius(radius as f64);
        Ok(())
    }
}

/// How a visual keeps to a frame.
#[derive(Clone, Copy)]
enum Part {
    /// As large as it, and so much more on every side.
    Fill(f32),
    /// A square in the middle that reaches the corners however it is turned. The share and the extra say how large.
    Disc(f32, f32),
    /// The same square, lying in one that is as large instead of in the frame.
    Within(f32, f32),
    /// The system's glass, which is as large as the card.
    Glass,
}

pub struct Frame {
    pub size: Cell<(f32, f32)>,
    who: RefCell<Vec<(Weak<Node>, Part)>>,
}

impl Frame {
    fn add(&self, what: &Visual, part: Part) {
        self.who.borrow_mut().push((what.weak(), part));
        let (w, h) = self.size.get();
        fit(what, part, w, h);
    }

    pub fn resize(&self, g: &Gfx, w: f32, h: f32, ms: u32, e: Ease) -> Result<()> {
        if self.size.replace((w, h)) == (w, h) {
            return Ok(());
        }
        self.who.borrow_mut().retain(|(node, _)| node.strong_count() > 0);
        for (node, part) in self.who.borrow().iter() {
            let Some(v) = node.upgrade().map(Visual) else { continue };
            if let Part::Glass = part {
                g.glass_resized(w, h, ms, e);
                continue;
            }
            let layer = v.layer();
            let now = Gfx::shown(layer);
            let (was, at) = (now.bounds().size, now.position());
            fit(&v, *part, w, h);
            let size = |s: CGSize| unsafe { NSValue::valueWithSize(s) };
            g.change(layer, objc2_foundation::ns_string!("bounds.size"), Some(&size(was)), &size(layer.bounds().size), ms, 0, e);
            if let Part::Disc(..) | Part::Within(..) = part {
                let point = |p: CGPoint| unsafe { NSValue::valueWithPoint(p) };
                g.change(layer, Property::Offset.path(), Some(&point(at)), &point(layer.position()), ms, 0, e);
            }
        }
        Ok(())
    }
}

fn fit(what: &Visual, part: Part, w: f32, h: f32) {
    match part {
        Part::Fill(more) => what.set_size((w + more * 2.0) as f64, (h + more * 2.0) as f64),
        Part::Disc(share, extra) | Part::Within(share, extra) => {
            let side = (w.hypot(h) * share + extra) as f64;
            let middle = if let Part::Disc(..) = part { (w as f64 / 2.0, h as f64 / 2.0) } else { (side / 2.0, side / 2.0) };
            what.layer().setBounds(CGRect::new(CGPoint::ZERO, CGSize::new(side, side)));
            what.layer().setPosition(CGPoint::new(middle.0, middle.1));
        }
        Part::Glass => {}
    }
}

pub fn put_on_top(parent: &ContainerVisual, child: &Visual) -> Result<()> {
    parent.layer().addSublayer(child.layer());
    Ok(())
}

pub fn take_off(_: &ContainerVisual, child: &Visual) -> Result<()> {
    child.layer().removeFromSuperlayer();
    Ok(())
}

impl Ink {
    pub fn cg(self) -> CFRetained<CGColor> {
        CGColor::new_srgb(self.r as f64, self.g as f64, self.b as f64, self.a as f64)
    }
}

/// Does `f` with nothing moving on its own: Core Animation would otherwise animate every change by itself.
pub fn all_at_once<T>(f: impl FnOnce() -> T) -> T {
    CATransaction::begin();
    CATransaction::setDisableActions(true);
    let out = f();
    CATransaction::commit();
    out
}
