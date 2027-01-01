//! Colours and places, the same on every system.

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
    /// Premultiplied BGRA, for `Gfx::picture`.
    pub fn bgra(self) -> [f32; 4] {
        [self.b * self.a, self.g * self.a, self.r * self.a, self.a]
    }
    #[cfg(windows)]
    pub fn css(self) -> String {
        let [r, g, b] = [self.r, self.g, self.b].map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
        format!("#{r:02x}{g:02x}{b:02x}")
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
}
