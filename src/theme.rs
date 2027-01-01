//! Colours, and how they answer to the material and to what is behind the bar.
use crate::config::{Config, Light, Material};
use crate::draw::Ink;

pub const OK: Ink = Ink::hex(0x4ADE80);
pub const WAIT: Ink = Ink::hex(0xFBBF24);
pub const BAD: Ink = Ink::hex(0xFB7185);
pub const ICE: Ink = Ink::hex(0x8CE4FF);
pub const BLUE: Ink = Ink::hex(0x7DBBFF);
pub const VIOLET: Ink = Ink::hex(0xC58CFF);
pub const PINK: Ink = Ink::hex(0xDB80FF);

/// The meters' gradient, dark to light.
pub const METER: [(f32, Ink); 4] =
    [(0.0, Ink::hex(0x3148E0)), (0.45, Ink::hex(0x2F6BFF)), (0.88, Ink::hex(0xBFE0FF)), (1.0, Ink::hex(0xFFFFFF))];

/// The bar gets dark text when the wallpaper behind it is brighter than this. White text on it would fall below the
/// 3:1 contrast that text needs, even with its halo.
const BRIGHT: f32 = 0.42;

/// How bright a colour is, from 0 to 1, with each part from 0 to 255.
pub fn luminance(b: f32, g: f32, r: f32) -> f32 {
    let line = |v: f32| (v / 255.0).powf(2.2);
    0.2126 * line(r) + 0.7152 * line(g) + 0.0722 * line(b)
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Theme {
    pub material: Material,
    pub light: Light,
    /// Dark text, for the Clear bar over a bright wallpaper.
    pub dark_text: bool,
}

impl Theme {
    pub fn new(c: &Config, glass: bool, behind: Option<f32>) -> Theme {
        // Without transparency effects Windows blurs nothing, and glass would be a hole.
        let material = if glass { c.material } else { Material::Obsidian };
        Theme { material, light: c.light, dark_text: material == Material::Clear && behind.is_some_and(|b| b > BRIGHT) }
    }

    pub fn ink(&self) -> Ink {
        if self.dark_text {
            Ink::hex(0x0B0C10)
        } else {
            Ink::hex(0xF6F8FB)
        }
    }

    /// The soft edge that keeps bar text readable with nothing behind it.
    pub fn halo(&self) -> Ink {
        match (self.material, self.dark_text) {
            (Material::Clear, false) => Ink::BLACK.a(0.9),
            (Material::Clear, true) => Ink::WHITE.a(0.8),
            _ => Ink::CLEAR,
        }
    }

    /// A tint of the text colour, for highlights.
    pub fn wash(&self, a: f32) -> Ink {
        self.ink().a(if self.dark_text { a * 0.8 } else { a })
    }

    /// Secondary text on a panel. Glass needs more of it than solid black does.
    pub fn soft(&self) -> Ink {
        Ink::hex(0xF6F8FB).a(if self.material == Material::Obsidian { 0.74 } else { 0.84 })
    }

    pub fn dim(&self) -> Ink {
        Ink::hex(0xF6F8FB).a(if self.material == Material::Obsidian { 0.58 } else { 0.81 })
    }
}

pub const TEXT: Ink = Ink::hex(0xF6F8FB);

#[cfg(test)]
mod tests {
    use super::*;

    fn theme(material: &str, glass: bool, behind: f32) -> Theme {
        Theme::new(&Config::from_json(&serde_json::json!({ "material": material })), glass, Some(behind))
    }

    #[test]
    fn dark_text_only_where_it_helps() {
        assert!(theme("clear", true, 0.9).dark_text);
        assert!(!theme("clear", true, 0.2).dark_text);
        assert!(!theme("frosted", true, 0.9).dark_text);
    }

    #[test]
    fn no_glass_without_transparency_effects() {
        assert_eq!(theme("clear", false, 0.9), theme("obsidian", true, 0.9));
    }
}
