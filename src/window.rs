//! Windows and displays. The window procedure only writes down what happened; the loop in `app` acts on it
//! afterwards, so no handler ever runs inside another.
use std::cell::RefCell;
use std::sync::atomic::{AtomicIsize, Ordering::SeqCst};
use std::sync::OnceLock;
use windows::core::{w, BOOL, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::*;

/// Every window of the bar has this class. A title alone could also be a folder window that shows "Orvyn Bar".
pub const CLASS: PCWSTR = w!("OrvynBar");

/// Posted to the main window when a worker changed something; `state::take_changes` says what.
pub const WM_CHANGED: u32 = WM_APP + 1;
/// Another window came to the front.
pub const WM_FRONT: u32 = WM_APP + 2;
/// The wallpaper behind a bar was measured: which bar, and the brightness as bits.
pub const WM_BEHIND: u32 = WM_APP + 3;
pub const WM_DEMO: u32 = WM_APP + 9;

static MAIN: AtomicIsize = AtomicIsize::new(0);

pub fn set_main(hwnd: HWND) {
    MAIN.store(hwnd.0 as isize, SeqCst);
}

/// Lets the window thread know that the state changed. Called from any thread.
pub fn wake() {
    let main = HWND(MAIN.load(SeqCst) as *mut _);
    if !main.is_invalid() {
        unsafe {
            let _ = PostMessageW(Some(main), WM_CHANGED, WPARAM(0), LPARAM(0));
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Display {
    pub screen: RECT,
    pub k: f32,
    pub monitor: isize,
}

/// Every display, the main one first.
pub fn displays() -> Vec<Display> {
    unsafe extern "system" fn each(monitor: HMONITOR, _: HDC, _: *mut RECT, out: LPARAM) -> BOOL {
        let out = &mut *(out.0 as *mut Vec<(bool, Display)>);
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if GetMonitorInfoW(monitor, &mut info).as_bool() {
            let (mut x, mut y) = (96, 96);
            let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut x, &mut y);
            out.push((info.dwFlags & 1 == 0, Display { screen: info.rcMonitor, k: x as f32 / 96.0, monitor: monitor.0 as isize }));
        }
        true.into()
    }
    let mut out: Vec<(bool, Display)> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(each), LPARAM(&mut out as *mut _ as isize));
    }
    out.sort_by_key(|(second, d)| (*second, d.screen.left));
    out.into_iter().map(|(_, d)| d).collect()
}

#[derive(Clone, Copy, Debug)]
pub struct Message {
    pub hwnd: HWND,
    pub what: u32,
    pub w: WPARAM,
    pub l: LPARAM,
}

impl Message {
    /// The pointer's place in the window, in device pixels.
    pub fn at(&self) -> (i32, i32) {
        ((self.l.0 & 0xffff) as i16 as i32, (self.l.0 >> 16 & 0xffff) as i16 as i32)
    }
    pub fn wheel(&self) -> f32 {
        (self.w.0 >> 16 & 0xffff) as i16 as f32 / 120.0
    }
}

thread_local! {
    static INBOX: RefCell<Vec<Message>> = const { RefCell::new(Vec::new()) };
}

pub fn take_messages() -> Vec<Message> {
    let mut all = INBOX.with(|i| std::mem::take(&mut *i.borrow_mut()));
    // Only the last of several pointer moves matters.
    let mut i = 1;
    while i < all.len() {
        if all[i].what == WM_MOUSEMOVE && all[i - 1].what == WM_MOUSEMOVE && all[i].hwnd == all[i - 1].hwnd {
            all.remove(i - 1);
        } else {
            i += 1;
        }
    }
    all
}

/// Explorer sends this when it starts again.
pub fn taskbar_created() -> u32 {
    static ID: OnceLock<u32> = OnceLock::new();
    *ID.get_or_init(|| unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) })
}

unsafe extern "system" fn procedure(hwnd: HWND, what: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let keep = || INBOX.with(|i| i.borrow_mut().push(Message { hwnd, what, w, l }));
    match what {
        WM_ERASEBKGND => return LRESULT(1),
        WM_MOUSEACTIVATE if GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_NOACTIVATE.0 != 0 => {
            return LRESULT(MA_NOACTIVATE as isize)
        }
        WM_CLOSE | WM_KEYDOWN | WM_TIMER => {
            keep();
            return LRESULT(0);
        }
        WM_MOUSEMOVE | WM_MOUSELEAVE | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONDOWN | WM_MOUSEWHEEL | WM_ACTIVATE | WM_DISPLAYCHANGE
        | WM_DPICHANGED | WM_SETTINGCHANGE => keep(),
        WM_POWERBROADCAST if w.0 as u32 == PBT_POWERSETTINGCHANGE => {
            // The data is only readable now, so what matters of it travels in the message.
            let set = &*(l.0 as *const windows::Win32::System::Power::POWERBROADCAST_SETTING);
            INBOX.with(|i| i.borrow_mut().push(Message { hwnd, what, w: WPARAM(set.Data[0] as usize), l: LPARAM(0) }));
        }
        _ if (WM_APP..WM_APP + 16).contains(&what) || what == taskbar_created() => keep(),
        _ => {}
    }
    DefWindowProcW(hwnd, what, w, l)
}

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    /// Never shown. Receives timers, broadcasts and news from the workers.
    Main,
    /// Takes the pointer over the strip without ever becoming the active window.
    Strip,
    /// Shows the bar and its light. Clicks pass through.
    View,
    /// Shows the open panel and takes the keyboard.
    Sheet,
}

pub fn create(kind: Kind, title: &str, r: RECT) -> windows::core::Result<HWND> {
    static ONCE: OnceLock<()> = OnceLock::new();
    unsafe {
        let module = GetModuleHandleW(None)?;
        ONCE.get_or_init(|| {
            let class = WNDCLASSW {
                lpfnWndProc: Some(procedure),
                hInstance: module.into(),
                lpszClassName: CLASS,
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                ..Default::default()
            };
            RegisterClassW(&class);
        });
        let ex = match kind {
            Kind::Main => WINDOW_EX_STYLE(0),
            Kind::Strip => WS_EX_NOACTIVATE,
            Kind::View => WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TRANSPARENT,
            Kind::Sheet => WINDOW_EX_STYLE(0),
        } | WS_EX_TOOLWINDOW;
        let ex = if kind == Kind::Main { ex } else { ex | WS_EX_TOPMOST | WS_EX_NOREDIRECTIONBITMAP };
        let hwnd = CreateWindowExW(
            ex,
            CLASS,
            &HSTRING::from(title),
            WS_POPUP,
            r.left,
            r.top,
            r.right - r.left,
            r.bottom - r.top,
            None,
            None,
            Some(module.into()),
            None,
        )?;
        if kind == Kind::View {
            SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA)?;
        }
        Ok(hwnd)
    }
}

pub fn place(hwnd: HWND, r: RECT) {
    unsafe {
        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOACTIVATE | SWP_SHOWWINDOW);
    }
}

pub fn watch_front() {
    unsafe extern "system" fn changed(_: HWINEVENTHOOK, _: u32, hwnd: HWND, _: i32, _: i32, _: u32, _: u32) {
        INBOX.with(|i| i.borrow_mut().push(Message { hwnd, what: WM_FRONT, w: WPARAM(0), l: LPARAM(0) }));
    }
    unsafe {
        SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, Some(changed), 0, 0, WINEVENT_OUTOFCONTEXT);
        SetWinEventHook(EVENT_SYSTEM_MINIMIZEEND, EVENT_SYSTEM_MINIMIZEEND, None, Some(changed), 0, 0, WINEVENT_OUTOFCONTEXT);
    }
}

/// Wakes the loop: for messages, and on the beat of the light while something is lit.
pub struct Waiter {
    timer: HANDLE,
}

impl Waiter {
    pub fn new() -> windows::core::Result<Waiter> {
        unsafe { Ok(Waiter { timer: CreateWaitableTimerExW(None, None, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS.0)? }) }
    }

    /// Handles what Windows has for this thread, then sleeps. Returns true on a beat.
    pub fn wait(&self, beat: Option<u32>, at_most: u32) -> bool {
        unsafe {
            if let Some(ms) = beat {
                let _ = SetWaitableTimer(self.timer, &-(ms as i64 * 10_000), 0, None, None, false);
            }
            let timers = [self.timer];
            let r = MsgWaitForMultipleObjectsEx(beat.map(|_| &timers[..]), at_most, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            r == WAIT_OBJECT_0 && beat.is_some()
        }
    }

    pub fn dispatch() {
        unsafe {
            let mut m = MSG::default();
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        }
    }
}
