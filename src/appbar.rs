//! Reserves the strip at the top of a display, the way the taskbar does, so maximised windows start below the bar.
use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::UI::Shell::{SHAppBarMessage, ABE_TOP, ABM_NEW, ABM_QUERYPOS, ABM_REMOVE, ABM_SETPOS, APPBARDATA};

fn data(hwnd: HWND) -> APPBARDATA {
    APPBARDATA {
        cbSize: size_of::<APPBARDATA>() as u32,
        hWnd: hwnd,
        uCallbackMessage: 0x8000 + 77,
        uEdge: ABE_TOP,
        rc: RECT::default(),
        lParam: LPARAM(0),
    }
}

pub fn reserve(hwnd: HWND, screen: RECT, height: i32) {
    unsafe {
        let mut d = data(hwnd);
        SHAppBarMessage(ABM_NEW, &mut d);
        d.rc = RECT { bottom: screen.top + height, ..screen };
        SHAppBarMessage(ABM_QUERYPOS, &mut d);
        d.rc.bottom = d.rc.top + height;
        SHAppBarMessage(ABM_SETPOS, &mut d);
    }
}

pub fn release(hwnd: HWND) {
    unsafe {
        SHAppBarMessage(ABM_REMOVE, &mut data(hwnd));
    }
}

/// Explorer forgets every reservation when it restarts; this notices.
pub fn is_reserved(hwnd: HWND, height: i32) -> bool {
    unsafe {
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        !GetMonitorInfoW(monitor, &mut info).as_bool() || info.rcWork.top >= info.rcMonitor.top + height
    }
}
