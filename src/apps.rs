//! Windows on screen: who is in front, what is full screen, and acting on them.
use std::{collections::HashMap, ffi::c_void, mem::size_of, sync::Mutex};
use windows::core::{w, BOOL, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::Graphics::Gdi::{MonitorFromWindow, MONITOR_DEFAULTTONULL};
use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use windows::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::*;

pub fn h(raw: isize) -> HWND {
    HWND(raw as *mut c_void)
}

/// Text from a fixed, zero-ended buffer.
pub fn wide(text: &[u16]) -> String {
    String::from_utf16_lossy(&text[..text.iter().position(|&c| c == 0).unwrap_or(text.len())])
}

pub fn pid_of(hwnd: HWND) -> u32 {
    let mut pid = 0;
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
    }
    pid
}

pub fn class_of(hwnd: HWND) -> String {
    let mut buf = [0u16; 128];
    let n = unsafe { GetClassNameW(hwnd, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

pub fn title_of(hwnd: HWND) -> String {
    let mut buf = [0u16; 400];
    let n = unsafe { GetWindowTextW(hwnd, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

fn path_of_pid(pid: u32) -> Option<String> {
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 600];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len).is_ok();
        let _ = CloseHandle(process);
        ok.then(|| String::from_utf16_lossy(&buf[..len as usize]))
    }
}

pub fn exe_of(hwnd: HWND) -> (String, String) {
    let path = path_of_pid(pid_of(hwnd)).unwrap_or_default();
    let exe = path.rsplit('\\').next().unwrap_or("").to_lowercase();
    (exe, path)
}

fn file_description(path: &str) -> Option<String> {
    unsafe {
        let file = HSTRING::from(path);
        let size = GetFileVersionInfoSizeW(&file, None);
        if size == 0 {
            return None;
        }
        let mut block = vec![0u8; size as usize];
        GetFileVersionInfoW(&file, None, size, block.as_mut_ptr() as *mut c_void).ok()?;
        let (mut ptr, mut len) = (std::ptr::null_mut::<c_void>(), 0u32);
        if !VerQueryValueW(block.as_ptr() as *const c_void, w!("\\VarFileInfo\\Translation"), &mut ptr, &mut len).as_bool() || len < 4 {
            return None;
        }
        let lang = *(ptr as *const [u16; 2]);
        let key = HSTRING::from(format!("\\StringFileInfo\\{:04x}{:04x}\\FileDescription", lang[0], lang[1]));
        if !VerQueryValueW(block.as_ptr() as *const c_void, &key, &mut ptr, &mut len).as_bool() || len < 2 {
            return None;
        }
        let text = String::from_utf16_lossy(std::slice::from_raw_parts(ptr as *const u16, len as usize - 1));
        let text = text.trim_matches(['\0', ' ']).to_string();
        (!text.is_empty()).then_some(text)
    }
}

/// The name a person would use, as in the bold name beside the Apple mark.
pub fn name_of(hwnd: HWND, exe: &str, path: &str) -> String {
    match exe {
        "explorer.exe" => if is_desktop(hwnd) { "Desktop" } else { "File Explorer" }.into(),
        "applicationframehost.exe" => title_of(hwnd),
        "" => "Windows".into(),
        _ => describe(exe, path),
    }
}

/// A program's own name for itself, unless it is too long or known to be odd.
pub fn describe(exe: &str, path: &str) -> String {
    static NAMES: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);
    let known = [
        ("claude.exe", "Claude"),
        ("windowsterminal.exe", "Terminal"),
        ("zapfast.exe", "ZapFast"),
        ("code.exe", "VS Code"),
        ("devenv.exe", "Visual Studio"),
    ];
    if let Some((_, name)) = known.iter().find(|(e, _)| *e == exe) {
        return name.to_string();
    }
    let mut guard = NAMES.lock().unwrap_or_else(|e| e.into_inner());
    guard
        .get_or_insert_with(HashMap::new)
        .entry(path.to_string())
        .or_insert_with(|| {
            file_description(path).filter(|d| d.chars().count() <= 28).unwrap_or_else(|| {
                let mut c = exe.trim_end_matches(".exe").chars();
                c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
            })
        })
        .clone()
}

/// Whether a window's program is the one an entry in the settings means.
pub fn is_app(entry: &str, exe: &str, path: &str) -> bool {
    if entry.is_empty() {
        return false;
    }
    entry == exe || entry.ends_with('_') && path.to_lowercase().contains(&format!("\\windowsapps\\{entry}"))
}

pub fn is_desktop(hwnd: HWND) -> bool {
    matches!(class_of(hwnd).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd")
}

/// Windows that flash in front without being what the person is working in.
pub fn is_transient(hwnd: HWND) -> bool {
    matches!(
        class_of(hwnd).as_str(),
        "ForegroundStaging"
            | "XamlExplorerHostIslandWindow"
            | "MultitaskingViewFrame"
            | "TaskSwitcherWnd"
            | "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "#32768"
    )
}

fn cloaked(hwnd: HWND) -> bool {
    let mut value = 0u32;
    unsafe {
        let _ = DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, &mut value as *mut _ as *mut c_void, 4);
    }
    value != 0
}

fn is_real(hwnd: HWND) -> bool {
    unsafe {
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        IsWindowVisible(hwnd).as_bool()
            && ex & (WS_EX_TOOLWINDOW.0 | WS_EX_TRANSPARENT.0 | WS_EX_NOACTIVATE.0) == 0
            && GetWindowTextLengthW(hwnd) > 0
            && !cloaked(hwnd)
            && !is_desktop(hwnd)
    }
}

/// Every ordinary window, front to back.
pub fn windows() -> Vec<isize> {
    unsafe extern "system" fn each(hwnd: HWND, out: LPARAM) -> BOOL {
        if is_real(hwnd) {
            (*(out.0 as *mut Vec<isize>)).push(hwnd.0 as isize);
        }
        true.into()
    }
    let mut out: Vec<isize> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut out as *mut _ as isize));
    }
    out
}

#[derive(Clone, Copy, PartialEq, Default)]
pub struct Cover {
    pub full: bool,
    pub maximised: bool,
}

/// What the front window of a display does to it: fills it completely, or up to the bar.
pub fn cover(windows: &[isize], screen: RECT, monitor: isize) -> Cover {
    for &raw in windows {
        let hwnd = h(raw);
        unsafe {
            if IsIconic(hwnd).as_bool() || MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL).0 as isize != monitor {
                continue;
            }
            let mut r = RECT::default();
            let _ = GetWindowRect(hwnd, &mut r);
            let captioned = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32 & WS_CAPTION.0 == WS_CAPTION.0;
            let covers = r.left <= screen.left && r.top <= screen.top && r.right >= screen.right && r.bottom >= screen.bottom;
            let zoomed = IsZoomed(hwnd).as_bool();
            return Cover { full: covers && !(zoomed && captioned), maximised: zoomed };
        }
    }
    Cover::default()
}

/// Windows only lets a process that just handled input bring a window forward. An empty mouse event makes this one
/// the most recent.
pub fn bring_forward(hwnd: HWND) {
    unsafe {
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        SendInput(&[INPUT { r#type: INPUT_MOUSE, ..Default::default() }], size_of::<INPUT>() as i32);
        let _ = SetForegroundWindow(hwnd);
    }
}

pub fn shell_open(target: &str, args: &str, dir: &str) {
    shell_run(target, args, dir, SW_SHOWNORMAL);
}

/// Starts a program or script that works in the background: its window stays down and takes nothing from the person.
pub fn run_aside(target: &str, dir: &str) {
    shell_run(target, "", dir, SW_SHOWMINNOACTIVE);
}

fn shell_run(target: &str, args: &str, dir: &str, how: SHOW_WINDOW_CMD) {
    let (target, args, dir) = (HSTRING::from(target), HSTRING::from(args), HSTRING::from(dir));
    unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            &target,
            if args.is_empty() { PCWSTR::null() } else { PCWSTR(args.as_ptr()) },
            if dir.is_empty() { PCWSTR::null() } else { PCWSTR(dir.as_ptr()) },
            how,
        );
    }
}

/// Goes to the app. Pressed again while it is in front, it goes to that app's next window.
pub fn open_or_focus(entry: &str, launch: &str, args: &str) {
    let front = unsafe { GetForegroundWindow() }.0 as isize;
    let mine: Vec<isize> = windows()
        .into_iter()
        .filter(|&w| {
            let (exe, path) = exe_of(h(w));
            is_app(entry, &exe, &path)
        })
        .collect();
    match mine.iter().rev().find(|&&w| w != front).filter(|_| mine.contains(&front)).or(mine.first()) {
        Some(&w) => bring_forward(h(w)),
        None => shell_open(launch, args, ""),
    }
}

pub fn close_window(raw: isize) {
    unsafe {
        let _ = PostMessageW(Some(h(raw)), WM_CLOSE, WPARAM(0), LPARAM(0));
    }
}

pub fn quit_app(raw: isize) {
    let (exe, _) = exe_of(h(raw));
    if exe.is_empty() || exe == "explorer.exe" {
        return close_window(raw);
    }
    for w in windows() {
        if exe_of(h(w)).0 == exe {
            close_window(w);
        }
    }
}

pub fn minimise(raw: isize) {
    unsafe {
        let _ = ShowWindow(h(raw), SW_MINIMIZE);
    }
}

pub fn zoom(raw: isize) {
    unsafe {
        let _ = ShowWindow(h(raw), if IsZoomed(h(raw)).as_bool() { SW_RESTORE } else { SW_MAXIMIZE });
    }
}

fn vk(name: &str) -> Option<VIRTUAL_KEY> {
    Some(match name {
        "ctrl" => VK_CONTROL,
        "shift" => VK_SHIFT,
        "alt" => VK_MENU,
        "win" => VK_LWIN,
        "left" => VK_LEFT,
        "right" => VK_RIGHT,
        "up" => VK_UP,
        "down" => VK_DOWN,
        "home" => VK_HOME,
        "end" => VK_END,
        "del" => VK_DELETE,
        "esc" => VK_ESCAPE,
        "tab" => VK_TAB,
        "plus" => VK_OEM_PLUS,
        "minus" => VK_OEM_MINUS,
        "dot" => VK_OEM_PERIOD,
        "comma" => VK_OEM_COMMA,
        "slash" => VK_OEM_2,
        "space" => VK_SPACE,
        "enter" => VK_RETURN,
        "tick" => VK_OEM_3,
        f if f.len() > 1 && f.starts_with('f') => VIRTUAL_KEY(VK_F1.0 + f[1..].parse::<u16>().ok().filter(|n| (1..=24).contains(n))? - 1),
        c if c.len() == 1 => VIRTUAL_KEY(c.to_uppercase().bytes().next()? as u16),
        _ => return None,
    })
}

/// What a key is called in a shortcut. Keys that a shortcut cannot have are nothing.
fn key_name(key: VIRTUAL_KEY) -> Option<String> {
    let named = [
        "left", "right", "up", "down", "home", "end", "del", "esc", "tab", "plus", "minus", "dot", "comma", "slash", "space", "enter",
        "tick",
    ];
    match key.0 as u8 {
        c @ (b'A'..=b'Z' | b'0'..=b'9') if key.0 < 256 => Some((c as char).to_ascii_lowercase().to_string()),
        _ => named.map(String::from).into_iter().chain((1..=24).map(|n| format!("f{n}"))).find(|n| vk(n) == Some(key)),
    }
}

/// A shortcut as the settings write it, from the key that was pressed and the ones held down with it.
pub fn combo(key: VIRTUAL_KEY, held: [bool; 4]) -> Option<String> {
    let mut all: Vec<String> = ["ctrl", "shift", "alt", "win"].iter().zip(held).filter(|(_, on)| *on).map(|(n, _)| n.to_string()).collect();
    all.push(key_name(key)?);
    Some(all.join("+"))
}

/// The programs with a window, by executable name and display name, front to back.
pub fn programs() -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for w in windows() {
        let (exe, path) = exe_of(h(w));
        if !exe.is_empty() && exe != "applicationframehost.exe" && !out.iter().any(|(o, _)| *o == exe) {
            let name = name_of(h(w), &exe, &path);
            out.push((exe, name));
        }
    }
    out
}

pub fn parse_combo(combo: &str) -> Option<Vec<VIRTUAL_KEY>> {
    combo.split('+').map(vk).collect()
}

/// Presses a shortcut such as `ctrl+shift+t` in the window that has the keyboard.
pub fn press(combo: &str) {
    let Some(keys) = parse_combo(combo) else { return };
    let key = |k: VIRTUAL_KEY, up: bool| {
        let extended = matches!(k, VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN | VK_HOME | VK_END | VK_DELETE | VK_LWIN);
        let mut flags = KEYBD_EVENT_FLAGS(0);
        if up {
            flags |= KEYEVENTF_KEYUP;
        }
        if extended {
            flags |= KEYEVENTF_EXTENDEDKEY;
        }
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: k, wScan: 0, dwFlags: flags, time: 0, dwExtraInfo: 0 } },
        }
    };
    let inputs: Vec<INPUT> = keys.iter().map(|&k| key(k, false)).chain(keys.iter().rev().map(|&k| key(k, true))).collect();
    unsafe {
        SendInput(&inputs, size_of::<INPUT>() as i32);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn combos() {
        assert_eq!(parse_combo("ctrl+shift+t"), Some(vec![VK_CONTROL, VK_SHIFT, VIRTUAL_KEY(b'T' as u16)]));
        assert_eq!(parse_combo("f11"), Some(vec![VK_F11]));
        assert_eq!(parse_combo("ctrl+nonsense"), None);
        assert_eq!(parse_combo("f0"), None);
        assert_eq!(parse_combo("f25"), None);
    }

    /// What is written down has to be what is pressed later.
    #[test]
    fn pressed_keys_become_shortcuts() {
        for key in 1..=255 {
            if let Some(text) = combo(VIRTUAL_KEY(key), [true, false, true, false]) {
                assert_eq!(parse_combo(&text), Some(vec![VK_CONTROL, VK_MENU, VIRTUAL_KEY(key)]), "{text}");
            }
        }
        assert_eq!(combo(VIRTUAL_KEY(b'N' as u16), [true, true, false, false]).as_deref(), Some("ctrl+shift+n"));
        assert_eq!(combo(VK_CONTROL, [true, false, false, false]), None);
    }

    #[test]
    fn store_apps_match_by_folder() {
        let path = r"C:\Program Files\WindowsApps\Claude_1.2.3.0_x64__abc\app\claude.exe";
        assert!(is_app("claude_", "claude.exe", path));
        assert!(is_app("claude.exe", "claude.exe", path));
        assert!(!is_app("claude_", "claude.exe", r"C:\Tools\claude.exe"));
        assert!(!is_app("", "", ""));
    }
}
