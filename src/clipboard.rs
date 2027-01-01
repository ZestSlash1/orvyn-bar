//! Text to and from the clipboard.
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND};
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE};

const TEXT: u32 = 13; // CF_UNICODETEXT

/// Another program may be holding the clipboard for a moment.
fn open(owner: HWND) -> bool {
    (0..8).any(|i| {
        if i > 0 {
            std::thread::sleep(std::time::Duration::from_millis(8));
        }
        unsafe { OpenClipboard(Some(owner)) }.is_ok()
    })
}

pub fn copy(owner: HWND, text: &str) -> bool {
    let letters: Vec<u16> = text.replace("\r\n", "\n").replace('\n', "\r\n").encode_utf16().chain([0]).collect();
    if !open(owner) {
        return false;
    }
    let put = || unsafe {
        EmptyClipboard().ok()?;
        let block = GlobalAlloc(GMEM_MOVEABLE, letters.len() * 2).ok()?;
        let to = GlobalLock(block) as *mut u16;
        if !to.is_null() {
            std::ptr::copy_nonoverlapping(letters.as_ptr(), to, letters.len());
            let _ = GlobalUnlock(block);
            // From here on the block belongs to Windows.
            if SetClipboardData(TEXT, Some(HANDLE(block.0))).is_ok() {
                return Some(());
            }
        }
        let _ = GlobalFree(Some(block));
        None
    };
    let done = put().is_some();
    unsafe {
        let _ = CloseClipboard();
    }
    done
}

pub fn paste(owner: HWND) -> Option<String> {
    if !open(owner) {
        return None;
    }
    let get = || unsafe {
        let block = HGLOBAL(GetClipboardData(TEXT).ok()?.0);
        let from = GlobalLock(block) as *const u16;
        if from.is_null() {
            return None;
        }
        let letters = std::slice::from_raw_parts(from, GlobalSize(block) / 2);
        let text = crate::apps::wide(letters);
        let _ = GlobalUnlock(block);
        Some(text)
    };
    let text = get();
    unsafe {
        let _ = CloseClipboard();
    }
    text
}
