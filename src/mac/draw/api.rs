//! The names that `bar`, `sheet` and `panels` need from the system, as the Windows version has them: a tree of visuals
//! with offsets, sizes and a centre to turn around. Here each one is a Core Animation layer, measured in device pixels.
#![allow(non_snake_case, clippy::upper_case_acronyms)]
use super::{image_of, Pixels};
use objc2::rc::Retained;
use objc2_core_foundation::{CFRetained, CGPoint, CGRect, CGSize};
use objc2_core_graphics::CGImage;
use objc2_foundation::{ns_string, NSString};
use objc2_quartz_core::{CALayer, CATransform3D};
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

/// Nothing here can fail, but the shared code is written for a system where everything can.
pub type Result<T> = std::result::Result<T, std::convert::Infallible>;

/// A window, by its number in `window`.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub struct HWND(pub usize);

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct RECT {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// A moment on the person's own clock.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct SYSTEMTIME {
    pub wYear: u16,
    pub wMonth: u16,
    pub wDayOfWeek: u16,
    pub wDay: u16,
    pub wHour: u16,
    pub wMinute: u16,
    pub wSecond: u16,
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Vector2 {
    pub X: f32,
    pub Y: f32,
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Vector3 {
    pub X: f32,
    pub Y: f32,
    pub Z: f32,
}

/// What can change over time.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Property {
    Offset,
    OffsetX,
    Opacity,
    Scale,
    ScaleY,
    Angle,
}

impl Property {
    pub const fn named(name: &str) -> Property {
        match name.as_bytes() {
            b"Offset" => Property::Offset,
            b"Offset.X" => Property::OffsetX,
            b"Opacity" => Property::Opacity,
            b"Scale" => Property::Scale,
            b"Scale.Y" => Property::ScaleY,
            b"RotationAngleInDegrees" => Property::Angle,
            _ => panic!("no such property"),
        }
    }

    pub fn path(self) -> &'static NSString {
        match self {
            Property::Offset => ns_string!("position"),
            Property::OffsetX => ns_string!("position.x"),
            Property::Opacity => ns_string!("opacity"),
            Property::Scale => ns_string!("transform.scale"),
            Property::ScaleY => ns_string!("transform.scale.y"),
            Property::Angle => ns_string!("transform.rotation.z"),
        }
    }
}

/// The name of a property, checked while compiling.
macro_rules! h {
    ($name:literal) => {{
        const P: $crate::draw::api::Property = $crate::draw::api::Property::named($name);
        &P
    }};
}
pub(crate) use h;

pub struct Node {
    pub layer: Retained<CALayer>,
    offset: Cell<CGPoint>,
    centre: Cell<CGPoint>,
    scale: Cell<(f64, f64)>,
    /// In radians.
    angle: Cell<f64>,
    /// A visual lives as long as it is in the tree, whether or not anyone else keeps it.
    children: RefCell<Vec<Visual>>,
    parent: RefCell<Weak<Node>>,
}

#[derive(Clone)]
pub struct Visual(pub Rc<Node>);
pub type ContainerVisual = Visual;
pub type SpriteVisual = Visual;

/// Keeps a window's tree in place.
pub struct DesktopWindowTarget {
    pub _root: Visual,
}

impl Visual {
    pub fn over(layer: Retained<CALayer>) -> Visual {
        layer.setAnchorPoint(CGPoint::ZERO);
        let node = Node {
            layer,
            offset: Cell::new(CGPoint::ZERO),
            centre: Cell::new(CGPoint::ZERO),
            scale: Cell::new((1.0, 1.0)),
            angle: Cell::new(0.0),
            children: Default::default(),
            parent: Default::default(),
        };
        Visual(Rc::new(node))
    }

    pub fn new() -> Visual {
        let v = Visual::over(CALayer::layer());
        // Groups have no size of their own, but a layer needs one to be turned around a point.
        v.set_size(1.0, 1.0);
        v
    }

    pub fn weak(&self) -> Weak<Node> {
        Rc::downgrade(&self.0)
    }

    pub fn layer(&self) -> &CALayer {
        &self.0.layer
    }

    /// Puts a visual on top of everything in this one.
    pub fn add(&self, child: &Visual) {
        child.leave();
        self.layer().addSublayer(child.layer());
        *child.0.parent.borrow_mut() = self.weak();
        self.0.children.borrow_mut().push(child.clone());
    }

    /// Takes this visual out of the tree.
    pub fn leave(&self) {
        self.layer().removeFromSuperlayer();
        let parent = self.0.parent.take().upgrade();
        if let Some(parent) = parent {
            parent.children.borrow_mut().retain(|v| !Rc::ptr_eq(&v.0, &self.0));
        }
    }

    pub fn set_size(&self, w: f64, h: f64) {
        self.layer().setBounds(CGRect::new(CGPoint::ZERO, CGSize::new(w, h)));
        self.settle();
    }

    /// Puts the point that the layer turns around at its centre, without moving the layer.
    fn settle(&self) {
        let (size, c, o) = (self.layer().bounds().size, self.0.centre.get(), self.0.offset.get());
        let share = |v: f64, of: f64| if of > 0.0 { v / of } else { 0.0 };
        let anchor = CGPoint::new(share(c.x, size.width), share(c.y, size.height));
        self.layer().setAnchorPoint(anchor);
        self.layer().setPosition(CGPoint::new(o.x + anchor.x * size.width, o.y + anchor.y * size.height));
    }

    /// Where the layer's own point goes for an offset.
    pub fn place(&self, offset: Vector3) -> CGPoint {
        let c = self.0.centre.get();
        CGPoint::new(offset.X as f64 + c.x, offset.Y as f64 + c.y)
    }

    fn turn_and_scale(&self) {
        let (x, y) = self.0.scale.get();
        let t = CATransform3D::new_scale(x, y, 1.0).concat(CATransform3D::new_rotation(self.0.angle.get(), 0.0, 0.0, 1.0));
        self.layer().setTransform(t);
    }

    pub fn set_scale(&self, x: f64, y: f64) {
        self.0.scale.set((x, y));
        self.turn_and_scale();
    }

    pub fn set_angle(&self, radians: f64) {
        self.0.angle.set(radians);
        self.turn_and_scale();
    }

    pub fn model(&self, offset: Vector3) {
        self.0.offset.set(CGPoint::new(offset.X as f64, offset.Y as f64));
        self.settle();
    }

    pub fn offset(&self) -> CGPoint {
        self.0.offset.get()
    }

    pub fn centre(&self) -> CGPoint {
        self.0.centre.get()
    }

    pub fn show(&self, picture: &CGImage) {
        unsafe { self.layer().setContents(Some(picture.as_ref())) };
    }

    // ---------- As Windows names them ----------
    pub fn SetOffset(&self, to: Vector3) -> Result<()> {
        self.StopAnimation(h!("Offset"))?;
        self.model(to);
        Ok(())
    }

    pub fn SetSize(&self, to: Vector2) -> Result<()> {
        self.set_size(to.X as f64, to.Y as f64);
        Ok(())
    }

    pub fn SetCenterPoint(&self, at: Vector3) -> Result<()> {
        self.0.centre.set(CGPoint::new(at.X as f64, at.Y as f64));
        self.settle();
        Ok(())
    }

    pub fn SetOpacity(&self, to: f32) -> Result<()> {
        self.StopAnimation(h!("Opacity"))?;
        self.layer().setOpacity(to);
        Ok(())
    }

    pub fn Opacity(&self) -> Result<f32> {
        Ok(self.layer().opacity())
    }

    pub fn StopAnimation(&self, property: &Property) -> Result<()> {
        self.layer().removeAnimationForKey(property.path());
        if matches!(property, Property::Offset | Property::OffsetX) {
            self.layer().removeAnimationForKey(h!("Offset").path());
            self.layer().removeAnimationForKey(h!("Offset.X").path());
        }
        Ok(())
    }
}

/// What a sprite is made of.
#[derive(Clone)]
pub enum Brush {
    Colour(super::Ink),
    Picture(CFRetained<CGImage>),
    /// The corners keep their size, in pixels of the picture, and are shown this many times larger.
    Nine(CFRetained<CGImage>, f32, f32),
    Tiled(CFRetained<CGImage>),
}

pub fn picture(w: usize, h: usize, pixels: Pixels) -> CFRetained<CGImage> {
    image_of(pixels, w, h)
}
