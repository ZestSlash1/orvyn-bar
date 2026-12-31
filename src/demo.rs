//! The bar with made-up data over a wallpaper of its own, for pictures and for trying the look:
//! `cargo run --release --features demo -- --demo x,y,width,height,scale [seconds]`.
//!
//! It reads nothing from the PC, takes no focus and reserves no space. `WM_DEMO` drives it from a script.
use crate::app::Start;
use crate::state::*;
use crate::window::Display;
use serde_json::json;
use std::sync::{Arc, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};
use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const RUNNING: [bool; 6] = [true, true, false, true, true, false];
const APPS: [(&str, &str); 6] = [
    ("code.exe", "VS Code"),
    ("msedge.exe", "Edge"),
    ("claude.exe", "Claude"),
    ("windowsterminal.exe", "Terminal"),
    ("explorer.exe", "File Explorer"),
    ("spotify.exe", "Spotify"),
];

type Colour = [f32; 3];

fn hex(v: u32) -> Colour {
    [(v >> 16 & 255) as f32, (v >> 8 & 255) as f32, (v & 255) as f32]
}

fn mix(a: Colour, b: Colour, t: f32) -> Colour {
    let t = t.clamp(0.0, 1.0);
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t)
}

/// Layered hills under an evening sky, or a morning one.
fn wallpaper(w: i32, h: i32, bright: bool) -> Vec<u8> {
    let (sky, hills): ([u32; 3], [(u32, u32); 5]) = if bright {
        (
            [0xDCEBFF, 0xF7E6EE, 0xFFF1DC],
            [(0xF3C9D6, 0xF7DDE0), (0xDDB3DA, 0xEBCBE0), (0xB4A0E0, 0xCBB6E6), (0x8596E0, 0xA3A8E6), (0x5A84D6, 0x7F9BE2)],
        )
    } else {
        (
            [0x0B1238, 0x40207A, 0xC0468E],
            [(0xE0608F, 0x9A3A92), (0x9C3FA8, 0x5A2A90), (0x5B35B8, 0x2F2280), (0x2C46C8, 0x1A2468), (0x1470C0, 0x0C1A4C)],
        )
    };
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    let mut seed = 0x2545_F491u32;
    for y in 0..h {
        for x in 0..w {
            let (u, v) = (x as f32 / w as f32, y as f32 / h as f32);
            let mut c = if v < 0.42 { mix(hex(sky[0]), hex(sky[1]), v / 0.42) } else { mix(hex(sky[1]), hex(sky[2]), (v - 0.42) / 0.36) };
            let glow = 1.0 - ((u - 0.7).hypot((v - 0.5) * 0.7) / 0.5).min(1.0);
            c = mix(c, hex(if bright { 0xFFFFFF } else { 0xFF9AB0 }), glow * glow * 0.55);
            for (i, (top, low)) in hills.into_iter().enumerate() {
                let n = i as f32;
                let edge = 0.36 + n * 0.125 + 0.085 * (u * (3.1 + n * 0.7) + n * 2.1).sin() + 0.032 * (u * (7.7 - n) + n * 1.3).cos();
                let under = (v - edge) * h as f32;
                if under > -1.0 {
                    let deep = ((v - edge) / 0.30).clamp(0.0, 1.0);
                    let lit = mix(hex(top), hex(low), deep.sqrt());
                    c = mix(c, lit, (under + 1.0) / 2.0);
                }
            }
            // A little noise, so the long gradients do not band.
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            let n = (seed & 255) as f32 / 255.0 - 0.5;
            out.extend([c[2] + n, c[1] + n, c[0] + n, 255.0].map(|v| v.clamp(0.0, 255.0) as u8));
        }
    }
    out
}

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

/// A record sleeve: two soft circles on a dusk gradient.
fn sleeve() -> Arc<Picture> {
    const SIDE: u32 = 144;
    let mut pixels = Vec::new();
    for y in 0..SIDE {
        for x in 0..SIDE {
            let (u, v) = (x as f32 / SIDE as f32, y as f32 / SIDE as f32);
            let mut c = mix(hex(0x1B1464), hex(0xE8508C), v);
            let disc = |cx: f32, cy: f32, r: f32| ((r - (u - cx).hypot(v - cy)) * 70.0).clamp(0.0, 1.0);
            c = mix(c, hex(0xFFC48A), disc(0.62, 0.42, 0.24));
            c = mix(c, hex(0x2A1E78), disc(0.36, 0.86, 0.36) * 0.9);
            pixels.extend([c[2] as u8, c[1] as u8, c[0] as u8, 255]);
        }
    }
    Arc::new(Picture { side: SIDE, pixels })
}

pub fn start(args: &[String]) -> Option<Start> {
    let at = args.iter().position(|a| a == "--demo")?;
    let n: Vec<f32> = args.get(at + 1).map(|v| v.split(',').filter_map(|n| n.parse().ok()).collect()).unwrap_or_default();
    let [x, y, w, h, k] = n[..] else { return None };
    let screen = RECT { left: x as i32, top: y as i32, right: (x + w) as i32, bottom: (y + h) as i32 };
    let has = |name: &str| args.iter().any(|a| a == name);
    crate::config::replace(json!({
        "material": args.iter().find_map(|a| a.strip_prefix("--material=")).unwrap_or("frosted"), "light": "full",
        "apps": APPS.map(|(exe, name)| json!({ "name": name, "exe": exe, "launch": "" })),
        "servers": [{ "name": "Home server", "host": "home", "port": 443, "url": "https://example.com" }],
        "services": [{ "name": "Local model", "port": 8080, "start": "x", "stop": "x" }]
    }));
    show_backdrop(screen, has("--bright")).ok()?;
    scene(0);
    let seconds = args.get(at + 2).and_then(|s| s.parse().ok()).unwrap_or(60);
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(seconds));
        std::process::exit(0);
    });
    Some(Start { demo: Some(Display { screen, k, monitor: 0 }) })
}

/// Always the same moment, so pictures taken on different days match.
pub fn set_clock(t: &mut SYSTEMTIME) {
    (t.wYear, t.wMonth, t.wDay, t.wDayOfWeek, t.wHour, t.wMinute) = (2027, 1, 12, 2, 9, 41);
}

/// The ones digit picks what is going on, the tens digit which app is in front. From 100 on it is a laptop, from 200
/// on one that is charging.
pub fn scene(n: isize) {
    static ART: OnceLock<Arc<Picture>> = OnceLock::new();
    let (event, app) = (n % 10, APPS[(n % 100 / 10) as usize % APPS.len()]);
    let mut s = read();
    s.app = (app.0.into(), app.1.into());
    let agent = |title: &str, working, age| Agent { title: title.into(), working, age };
    s.agents = vec![
        agent("Refactor the parser", event == 0, 0),
        agent("Write release notes", event == 0, 0),
        agent("Fix the flaky login test", false, 7),
        agent("Plan the 2.0 migration", false, 18),
    ];
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
    s.media = (event < 3).then(|| Media {
        title: "Low Tide".into(),
        artist: "Marlow Vane".into(),
        playing: event < 2,
        art: Some(ART.get_or_init(sleeve).clone()),
        position: 74.0,
        duration: 212.0,
        at: now,
    });
    s.servers = vec![
        Server { name: "Home server".into(), url: "https://example.com".into(), ms: Some(18), up: Some(true) },
        Server { name: "Website".into(), url: String::new(), ms: (event != 2).then_some(42), up: Some(event != 2) },
    ];
    let box_ = |id: u32, name: &str, health| Container { id: format!("{id:064}"), name: name.into(), health };
    s.docker = Docker {
        installed: true,
        on: true,
        containers: vec![
            box_(1, "queue", Health::Starting),
            box_(2, "api", Health::Ok),
            box_(3, "cache", Health::Ok),
            box_(4, "database", Health::Ok),
            box_(5, "gateway", Health::Ok),
            box_(6, "metrics", Health::Ok),
            box_(7, "search", Health::Ok),
            box_(8, "storage", Health::Ok),
            box_(9, "worker", Health::Ok),
            box_(10, "old-importer", Health::Off),
            box_(11, "sandbox", Health::Off),
        ],
    };
    let peer = |name: &str, online| Peer { name: name.into(), online };
    s.tailnet = Tailnet {
        installed: true,
        on: true,
        ip: "100.64.0.7".into(),
        peers: vec![peer("laptop", true), peer("nas", true), peer("phone", false)],
    };
    s.services = vec![true];
    let gib = 1u64 << 30;
    s.system = System {
        cpu: 23,
        ram: gib * 192 / 10,
        ram_total: 32 * gib,
        gpu: Some(Gpu { name: "GeForce RTX 4070".into(), load: 41, temperature: 56, used: gib * 63 / 10, total: 12 * gib }),
        uptime: 6720,
    };
    s.network =
        Network { on: true, name: "Ethernet".into(), mbps: 1000, ip: "192.168.1.20".into(), down: 12.4 * 1048576.0, up: 860.0 * 1024.0 };
    s.sound = Sound { level: 64, muted: false, device: "Headphones".into() };
    s.battery = (n >= 100).then_some(Battery { percent: 72, charging: n >= 200, minutes_left: Some(190) });
    s.past = Past::default();
    for i in 0..HISTORY {
        let t = i as f32;
        let wave = |a: f32, b: f32| 0.5 + 0.5 * ((t * a).sin() * 0.6 + (t * b + 1.0).sin() * 0.4);
        remember(&mut s.past.gpu, 22.0 + 46.0 * wave(0.21, 0.47));
        remember(&mut s.past.cpu, 10.0 + 24.0 * wave(0.33, 0.71));
        remember(&mut s.past.down, 1048576.0 * (3.0 + 11.0 * wave(0.18, 0.53)));
        remember(&mut s.past.up, 1048576.0 * (0.5 + 1.6 * wave(0.29, 0.61)));
    }
}
