//! The demo's own wallpaper on Windows:
//! `cargo run --release --features demo -- --demo x,y,width,height,scale [seconds]`. `WM_DEMO` drives it from a script.
use super::wallpaper;
use crate::app::Start;
use crate::window::Display;
use std::sync::OnceLock;
use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

struct Backdrop {
    w: i32,
    h: i32,
    pixels: Vec<u8>,
}
static BACKDROP: OnceLock<Backdrop> = OnceLock::new();

unsafe extern "system" fn paint(hwnd: HWND, what: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if what != WM_PAINT {
        return DefWindowProcW(hwnd, what, w, l);
    }
    if let Some(b) = BACKDROP.get() {
        let mut ps = PAINTSTRUCT::default();
        let dc = BeginPaint(hwnd, &mut ps);
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: b.w,
                biHeight: -b.h,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        SetDIBitsToDevice(dc, 0, 0, b.w as u32, b.h as u32, 0, 0, 0, b.h as u32, b.pixels.as_ptr() as *const _, &info, DIB_RGB_COLORS);
        let _ = EndPaint(hwnd, &ps);
    }
    LRESULT(0)
}

fn show_backdrop(r: RECT, bright: bool) -> windows::core::Result<()> {
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    let _ = BACKDROP.set(Backdrop { w, h, pixels: wallpaper(w, h, bright) });
    unsafe {
        let module = GetModuleHandleW(None)?;
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(paint),
            hInstance: module.into(),
            lpszClassName: w!("OrvynBarBackdrop"),
            ..Default::default()
        });
        CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            w!("OrvynBarBackdrop"),
            w!("Orvyn Bar backdrop"),
            WS_POPUP | WS_VISIBLE,
            r.left,
            r.top,
            w,
            h,
            None,
            None,
            Some(module.into()),
            None,
        )?;
    }
    Ok(())
}

pub fn start(args: &[String]) -> Option<Start> {
    let at = args.iter().position(|a| a == "--demo")?;
    let n: Vec<f32> = args.get(at + 1).map(|v| v.split(',').filter_map(|n| n.parse().ok()).collect()).unwrap_or_default();
    let [x, y, w, h, k] = n[..] else { return None };
    let screen = RECT { left: x as i32, top: y as i32, right: (x + w) as i32, bottom: (y + h) as i32 };
    let has = |name: &str| args.iter().any(|a| a == name);
    super::settle(args.iter().find_map(|a| a.strip_prefix("--material=")).unwrap_or("frosted"));
    show_backdrop(screen, has("--bright")).ok()?;
    let seconds = args.get(at + 2).and_then(|s| s.parse().ok()).unwrap_or(60);
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(seconds));
        std::process::exit(0);
    });
    Some(Start { demo: Some(Display { screen, k, monitor: 0 }) })
}
