//! Decoding pictures with the codecs Windows already has, straight to the small size that is shown.
use crate::state::Picture;
use windows::core::{Interface, Result, HSTRING};
use windows::Win32::Foundation::{GENERIC_READ, RECT};
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL, CLSCTX_INPROC_SERVER};
use windows::Win32::UI::Shell::{DesktopWallpaper, IDesktopWallpaper, DWPOS_CENTER, DWPOS_FILL, DWPOS_SPAN, DWPOS_TILE};

fn factory() -> Result<IWICImagingFactory> {
    unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }
}

/// Cuts `area` out of `frame`, scales it to `w` by `h` and returns premultiplied BGRA.
fn read(f: &IWICImagingFactory, frame: &IWICBitmapFrameDecode, area: WICRect, w: u32, h: u32) -> Result<Vec<u8>> {
    unsafe {
        let cut = f.CreateBitmapClipper()?;
        cut.Initialize(frame, &area)?;
        let scaled = f.CreateBitmapScaler()?;
        scaled.Initialize(&cut, w, h, WICBitmapInterpolationModeFant)?;
        let bgra = f.CreateFormatConverter()?;
        bgra.Initialize(&scaled, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        let mut pixels = vec![0u8; (w * h * 4) as usize];
        bgra.CopyPixels(std::ptr::null(), w * 4, &mut pixels)?;
        Ok(pixels)
    }
}

/// The middle square of a picture.
pub fn square(bytes: &[u8], side: u32) -> Option<Picture> {
    let decode = || -> Result<Picture> {
        unsafe {
            let f = factory()?;
            let stream = f.CreateStream()?;
            stream.InitializeFromMemory(bytes)?;
            let frame = f.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?.GetFrame(0)?;
            let (mut w, mut h) = (0, 0);
            frame.GetSize(&mut w, &mut h)?;
            let edge = w.min(h) as i32;
            let area = WICRect { X: (w as i32 - edge) / 2, Y: (h as i32 - edge) / 2, Width: edge, Height: edge };
            Ok(Picture { side, pixels: read(&f, &frame, area, side, side)? })
        }
    };
    decode().ok()
}

fn luminance(b: f32, g: f32, r: f32) -> f32 {
    let line = |v: f32| (v / 255.0).powf(2.2);
    0.2126 * line(r) + 0.7152 * line(g) + 0.0722 * line(b)
}

/// The part of a `pw` by `ph` picture that lands on the top `strip` pixels of a `sw` by `sh` display.
fn top_strip(pw: f32, ph: f32, sw: f32, sh: f32, strip: f32, fill: bool) -> WICRect {
    let (x, y, w, h) = if fill {
        let k = (sw / pw).max(sh / ph);
        ((pw - sw / k) / 2.0, (ph - sh / k) / 2.0, sw / k, strip / k)
    } else {
        (0.0, 0.0, pw, ph * strip / sh)
    };
    WICRect { X: x.max(0.0) as i32, Y: y.max(0.0) as i32, Width: w.min(pw).max(1.0) as i32, Height: h.clamp(1.0, ph) as i32 }
}

/// How bright the wallpaper is behind the bar, from 0 to 1. The Clear material picks dark or light text by it.
pub fn wallpaper_brightness(screen: RECT, strip: i32) -> Option<f32> {
    let read = || -> Result<f32> {
        unsafe {
            let desk: IDesktopWallpaper = CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL)?;
            let mut path = String::new();
            for i in 0..desk.GetMonitorDevicePathCount()? {
                let id = desk.GetMonitorDevicePathAt(i)?;
                let here = desk.GetMonitorRECT(windows::core::PCWSTR(id.0)).is_ok_and(|r| r.left == screen.left && r.top == screen.top);
                if here {
                    let p = desk.GetWallpaper(windows::core::PCWSTR(id.0))?;
                    path = p.to_string().unwrap_or_default();
                    CoTaskMemFree(Some(p.0 as *const _));
                }
                CoTaskMemFree(Some(id.0 as *const _));
            }
            let mode = desk.GetPosition()?;
            if path.is_empty() || mode == DWPOS_CENTER || mode == DWPOS_TILE {
                let c = desk.GetBackgroundColor()?.0;
                return Ok(luminance((c >> 16 & 255) as f32, (c >> 8 & 255) as f32, (c & 255) as f32));
            }
            file_brightness(&path, screen, strip, mode == DWPOS_FILL || mode == DWPOS_SPAN)
        }
    };
    read().ok()
}

pub fn file_brightness(path: &str, screen: RECT, strip: i32, fill: bool) -> Result<f32> {
    unsafe {
        let f = factory()?;
        let frame = f.CreateDecoderFromFilename(&HSTRING::from(path), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)?.GetFrame(0)?;
        let (mut w, mut h) = (0, 0);
        frame.cast::<IWICBitmapSource>()?.GetSize(&mut w, &mut h)?;
        let area =
            top_strip(w as f32, h as f32, (screen.right - screen.left) as f32, (screen.bottom - screen.top) as f32, strip as f32, fill);
        let pixels = read(&f, &frame, area, 64, 2)?;
        let all = pixels.chunks_exact(4).map(|p| luminance(p[0] as f32, p[1] as f32, p[2] as f32));
        Ok(all.sum::<f32>() / 128.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

    /// A 24-bit BMP of one colour.
    fn bmp(w: i32, h: i32, bgr: [u8; 3]) -> Vec<u8> {
        let row = (w * 3 + 3) / 4 * 4;
        let mut b = b"BM".to_vec();
        for v in [54 + row * h, 0, 54, 40, w, h, 1 | 24 << 16, 0, row * h, 0, 0, 0, 0] {
            b.extend(v.to_le_bytes());
        }
        for _ in 0..h {
            let mut line: Vec<u8> = bgr.iter().copied().cycle().take(w as usize * 3).collect();
            line.resize(row as usize, 0);
            b.extend(line);
        }
        b
    }

    #[test]
    fn decodes_and_measures() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let p = square(&bmp(40, 20, [10, 20, 200]), 8).unwrap();
        assert_eq!((p.side, p.pixels.len(), &p.pixels[..4]), (8, 256, &[10u8, 20, 200, 255][..]));
        assert!(square(b"not a picture", 8).is_none());

        let file = std::env::temp_dir().join("orvyn-bar-test.bmp");
        std::fs::write(&file, bmp(64, 36, [255, 255, 255])).unwrap();
        let screen = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };
        assert!(file_brightness(&file.to_string_lossy(), screen, 32, true).unwrap() > 0.99);
        let _ = std::fs::remove_file(file);
    }

    #[test]
    fn strip_follows_the_crop() {
        // A square picture filling a 16:9 display loses its top.
        let r = top_strip(1000.0, 1000.0, 1920.0, 1080.0, 32.0, true);
        assert_eq!((r.X, r.Y, r.Width), (0, 218, 1000));
        let r = top_strip(1000.0, 1000.0, 1000.0, 1000.0, 50.0, false);
        assert_eq!((r.Y, r.Height), (0, 50));
    }
}
