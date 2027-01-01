//! The piece of wallpaper that a bar covers, made into its glass. It is read once, on a worker, and kept small.
//!
//! macOS keeps what it needed to decode a large picture, 32 MB and more on an Intel Mac, for as long as the program
//! runs. So the bar starts itself a second time to read the wallpaper, and that one ends as soon as it has answered.
use crate::config::Material;
#[cfg(feature = "demo")]
use crate::draw::image_of;
use crate::draw::{paint_pixels, Rect};
use crate::theme::luminance;
use objc2_core_foundation::{CFBoolean, CFDictionary, CFNumber, CFRetained, CFString, CFType, CFURL};
use objc2_core_graphics::CGImage;
use objc2_image_io::*;
use std::path::PathBuf;

/// Where a wallpaper comes from.
#[derive(Clone, PartialEq)]
pub enum Source {
    /// A file, and whether to take its dark picture if it has a light and a dark one.
    File(PathBuf, bool),
    /// The demo's own.
    #[cfg(feature = "demo")]
    Pixels(std::sync::Arc<Vec<u8>>, usize, usize),
}

/// Premultiplied BGRA, to be stretched over the bar.
pub struct Wall {
    pub w: usize,
    pub h: usize,
    pub pixels: Vec<u8>,
    /// How bright the wallpaper is there, from 0 to 1.
    pub brightness: f32,
}

/// Decodes a picture no larger than `most` pixels a side.
fn read(source: &Source, most: i32) -> Option<CFRetained<CGImage>> {
    match source {
        Source::File(path, dark) => unsafe {
            let url = CFURL::from_file_path(path)?;
            let file = CGImageSource::with_url(&url, None)?;
            let index = usize::from(*dark && file.count() == 2);
            let (yes, no, most) = (CFBoolean::new(true), CFBoolean::new(false), CFNumber::new_i32(most));
            let keys: [&CFString; 4] = [
                kCGImageSourceCreateThumbnailFromImageAlways,
                kCGImageSourceCreateThumbnailWithTransform,
                kCGImageSourceShouldCache,
                kCGImageSourceThumbnailMaxPixelSize,
            ];
            let values: [&CFType; 4] = [yes.as_ref(), yes.as_ref(), no.as_ref(), (*most).as_ref()];
            let how = CFDictionary::<CFString, CFType>::from_slices(&keys, &values);
            file.thumbnail_at_index(index, Some((*how).as_ref()))
        },
        #[cfg(feature = "demo")]
        Source::Pixels(p, w, h) => Some(image_of(p.to_vec(), *w, *h)),
    }
}

/// Where a `pw` by `ph` picture goes so that it fills a `w` by `h` display.
fn cover(pw: f32, ph: f32, w: f32, h: f32) -> Rect {
    let k = (w / pw).max(h / ph);
    Rect::new((w - pw * k) / 2.0, (h - ph * k) / 2.0, pw * k, ph * k)
}

/// Blurs along rows or columns, repeating the edges. `next` leads to the neighbour, `line` to the next line.
fn blur(from: &[[f32; 3]], w: usize, h: usize, deviation: f32) -> Vec<[f32; 3]> {
    let reach = (deviation * 2.6).ceil() as isize;
    let mut kernel: Vec<f32> = (-reach..=reach).map(|i| (-(i * i) as f32 / (2.0 * deviation * deviation)).exp()).collect();
    let sum: f32 = kernel.iter().sum();
    kernel.iter_mut().for_each(|v| *v /= sum);
    let mix = |at: &dyn Fn(isize) -> [f32; 3]| {
        let mut out = [0.0; 3];
        for (k, i) in kernel.iter().zip(-reach..) {
            let p = at(i);
            for c in 0..3 {
                out[c] += k * p[c];
            }
        }
        out
    };
    let limit = |v: isize, n: usize| v.clamp(0, n as isize - 1) as usize;
    let spot = |i: usize| (i % w, i / w);
    let rows: Vec<_> = (0..w * h).map(spot).map(|(x, y)| mix(&|i| from[y * w + limit(x as isize + i, w)])).collect();
    (0..w * h).map(spot).map(|(x, y)| mix(&|i| rows[limit(y as isize + i, h) * w + x])).collect()
}

/// Deeper colours, and the brightness bent along a curve that ends at 0.38, so light text stays readable on white.
/// The same recipe as the glass on Windows.
fn tone(p: [f32; 3]) -> [f32; 3] {
    const SATURATION: f32 = 1.8;
    let grey = 0.0722 * p[0] + 0.7152 * p[1] + 0.2126 * p[2];
    p.map(|v| 0.38 * (grey + (v - grey) * SATURATION).clamp(0.0, 1.0).powf(0.60))
}

/// What the second process is started with, before the wallpaper's path and the numbers `wall` needs.
pub const READ: &str = "--read-wallpaper";

impl Wall {
    fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(12 + self.pixels.len());
        out.extend((self.w as u32).to_le_bytes());
        out.extend((self.h as u32).to_le_bytes());
        out.extend(self.brightness.to_le_bytes());
        out.extend(&self.pixels);
        out
    }

    fn from_bytes(mut all: Vec<u8>) -> Option<Wall> {
        let word = |i: usize| all.get(i..i + 4)?.try_into().ok();
        let (w, h) = (u32::from_le_bytes(word(0)?) as usize, u32::from_le_bytes(word(4)?) as usize);
        let brightness = f32::from_le_bytes(word(8)?);
        all.drain(..12);
        let whole = w > 0 && h > 0 && w.checked_mul(h)?.checked_mul(4)? == all.len();
        whole.then_some(Wall { w, h, pixels: all, brightness })
    }
}

/// The second process: reads the wallpaper that `args` name and writes it out.
pub fn answer(args: &[String]) -> Option<()> {
    use std::io::Write;
    let [path, dark, numbers @ ..] = args else { return None };
    let numbers: Vec<f32> = numbers.iter().map_while(|n| n.parse().ok()).collect();
    let [w, h, strip, k, clear] = numbers[..] else { return None };
    let material = if clear == 1.0 { Material::Clear } else { Material::Frosted };
    let wall = make(&Source::File(path.into(), dark == "1"), (w, h), strip, k, material)?;
    std::io::stdout().write_all(&wall.to_bytes()).ok()
}

/// The wallpaper behind the top `strip` pixels of a `screen`, both in device pixels, as this material shows it.
pub fn wall(source: &Source, screen: (f32, f32), strip: f32, k: f32, material: Material) -> Option<Wall> {
    let ask = || {
        #[cfg_attr(not(feature = "demo"), allow(irrefutable_let_patterns))]
        let Source::File(path, dark) = source
        else {
            return None;
        };
        let numbers = [screen.0, screen.1, strip, k, f32::from(u8::from(material == Material::Clear))];
        let mut second = std::process::Command::new(std::env::current_exe().ok()?);
        second.arg(READ).arg(path).arg(if *dark { "1" } else { "0" }).args(numbers.map(|n| n.to_string()));
        Wall::from_bytes(second.output().ok()?.stdout)
    };
    ask().or_else(|| make(source, screen, strip, k, material))
}

fn make(source: &Source, screen: (f32, f32), strip: f32, k: f32, material: Material) -> Option<Wall> {
    let clear = material == Material::Clear;
    // Glass is blurred so much that a small picture holds all there is to see.
    let by = if clear { 1.0 } else { 4.0 * k };
    let (w, h) = (screen.0 / by, screen.1 / by);
    let picture = read(source, (w.max(h) * 1.3) as i32)?;
    let deviation = 34.0 / 4.0;
    let (across, rows) = (w.round() as usize, (strip / by).ceil() as usize);
    let tall = if clear { rows } else { rows + (deviation * 2.6) as usize + 1 };
    let to = cover(CGImage::width(Some(&picture)) as f32, CGImage::height(Some(&picture)) as f32, w, h);
    let mut pixels = paint_pixels(across, tall, 1.0, |p| p.image(&picture, to, 0.0));
    let shown = &pixels[..across * rows * 4];
    let light: f32 = shown.chunks_exact(4).map(|p| luminance(p[0] as f32, p[1] as f32, p[2] as f32)).sum();
    let brightness = light / (across * rows) as f32;
    if clear {
        // The bar hides the Mac's own menu bar, so nothing may show through.
        pixels.chunks_exact_mut(4).for_each(|p| p[3] = 255);
    } else {
        let part = |v: u8| v as f32 / 255.0;
        let plain: Vec<[f32; 3]> = pixels.chunks_exact(4).map(|p| [part(p[0]), part(p[1]), part(p[2])]).collect();
        let glass = blur(&plain, across, tall, deviation);
        let byte = |v: f32| (v * 255.0).round() as u8;
        pixels = glass[..across * rows].iter().map(|p| tone(*p)).flat_map(|[b, g, r]| [byte(b), byte(g), byte(r), 255]).collect();
    }
    Some(Wall { w: across, h: rows, pixels, brightness })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fills_the_display() {
        assert_eq!(cover(100.0, 100.0, 200.0, 100.0), Rect::new(0.0, -50.0, 200.0, 200.0));
        assert_eq!(cover(400.0, 100.0, 200.0, 100.0), Rect::new(-100.0, 0.0, 400.0, 100.0));
    }

    #[test]
    fn blur_keeps_a_flat_colour_and_softens_an_edge() {
        let flat = blur(&[[0.5; 3]; 12 * 9], 12, 9, 2.0);
        assert!(flat.iter().flatten().all(|v| (v - 0.5).abs() < 1e-4));
        let edge: Vec<[f32; 3]> = (0..16 * 4).map(|i| [if i % 16 < 8 { 0.0 } else { 1.0 }; 3]).collect();
        let soft = blur(&edge, 16, 4, 2.0);
        assert!(soft[..16].windows(2).all(|p| p[0][0] <= p[1][0] + 1e-5) && soft[7][0] > 0.2 && soft[8][0] < 0.8);
    }

    #[test]
    fn a_wall_survives_the_way_between_two_processes() {
        let wall = Wall { w: 2, h: 1, pixels: vec![1, 2, 3, 255, 4, 5, 6, 255], brightness: 0.25 };
        let back = Wall::from_bytes(wall.to_bytes()).unwrap();
        assert_eq!((back.w, back.h, back.brightness, back.pixels), (2, 1, 0.25, wall.pixels.clone()));
        let mut cut = wall.to_bytes();
        cut.pop();
        assert!(Wall::from_bytes(cut).is_none() && Wall::from_bytes(vec![]).is_none());
    }

    #[test]
    fn white_stays_dark_enough_for_light_text() {
        assert!(tone([1.0; 3]).iter().all(|v| (*v - 0.38).abs() < 1e-3));
        assert_eq!(tone([0.0; 3]), [0.0; 3]);
    }
}
