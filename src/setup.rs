//! Installing for the current person: no administrator, no service, nothing outside their own folders.
use std::path::{Path, PathBuf};
use windows::core::{w, Interface, Result, HSTRING, PCWSTR};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, IPersistFile, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};

pub const NAME: PCWSTR = w!("Orvyn Bar");
const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
/// Where Task Manager and Settings record that a person switched a startup app off.
const APPROVED: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run");
const UNINSTALL: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Orvyn Bar");

/// Where the program is once it is installed.
fn place() -> PathBuf {
    folder().join("Orvyn Bar.exe")
}

/// The version that is installed.
pub fn installed() -> Option<String> {
    place().is_file().then(|| read_text(UNINSTALL, w!("DisplayVersion"))).flatten()
}

/// Whether this copy should offer to install itself: it was just downloaded, and nobody has settled on running it from
/// where it is, with its settings beside it or by letting it start with Windows.
pub fn is_new_here() -> bool {
    let Ok(here) = std::env::current_exe() else { return false };
    let beside = here.parent().is_some_and(|p| p.join("config.json").is_file());
    let starts = read_text(RUN, NAME).is_some_and(|run| run.to_lowercase().contains(&here.display().to_string().to_lowercase()));
    !is_place(&here) && !beside && !starts
}

fn is_place(exe: &Path) -> bool {
    exe.as_os_str().eq_ignore_ascii_case(place().as_os_str())
}

fn folder() -> PathBuf {
    PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_default()).join("Programs\\Orvyn Bar")
}

fn shortcut() -> PathBuf {
    PathBuf::from(std::env::var("APPDATA").unwrap_or_default()).join("Microsoft\\Windows\\Start Menu\\Programs\\Orvyn Bar.lnk")
}

fn set_text(key: PCWSTR, name: PCWSTR, value: &str) -> Result<()> {
    let value = HSTRING::from(value);
    unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, key, name, REG_SZ.0, Some(value.as_ptr() as *const _), (value.len() as u32 + 1) * 2).ok() }
}

pub fn read_text(key: PCWSTR, name: PCWSTR) -> Option<String> {
    let (mut text, mut bytes) = ([0u16; 512], 1024u32);
    let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, key, name, RRF_RT_REG_SZ, None, Some(text.as_mut_ptr() as *mut _), Some(&mut bytes)) };
    r.is_ok().then(|| crate::apps::wide(&text))
}

pub fn opens_at_login() -> bool {
    let (mut data, mut bytes) = ([0u8; 12], 12u32);
    let switched_off = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, APPROVED, NAME, RRF_RT_REG_BINARY, None, Some(data.as_mut_ptr() as *mut _), Some(&mut bytes))
    }
    .is_ok()
        && data[0] & 1 == 1;
    read_text(RUN, NAME).is_some() && !switched_off
}

pub fn open_at_login(on: bool, exe: &Path) {
    unsafe {
        let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, APPROVED, NAME);
        if on {
            // A copy that runs from somewhere else would otherwise ask each time whether to install it.
            let run = if is_place(exe) { "" } else { " --run" };
            let _ = set_text(RUN, NAME, &format!("\"{}\"{run}", exe.display()));
        } else {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, NAME);
        }
    }
}

fn make_shortcut(exe: &Path) -> Result<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(&HSTRING::from(exe))?;
        link.SetDescription(w!("A menu bar for Windows"))?;
        link.cast::<IPersistFile>()?.Save(&HSTRING::from(shortcut().as_path()), true)
    }
}

/// Puts the program into its place in one go, so that there is never half a file there.
fn copy(here: &Path, exe: &Path) -> std::io::Result<()> {
    let new = exe.with_extension("new");
    // Written anew rather than copied: a copy would keep the mark of a download, and Windows would ask about it at every
    // start.
    std::fs::write(&new, std::fs::read(here)?)?;
    // The old one may take a moment to let go of its file after it was asked to quit.
    let mut tries = 0;
    while let Err(e) = std::fs::rename(&new, exe) {
        tries += 1;
        if tries > 30 {
            let _ = std::fs::remove_file(&new);
            return Err(e);
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    Ok(())
}

/// Ends the bar that runs, copies the program into place and lists it under Installed apps, and lets it start with
/// Windows if that is wanted. Returns the new path.
pub fn install(login: bool) -> std::io::Result<PathBuf> {
    crate::start::quit_running();
    let (here, exe) = (std::env::current_exe()?, place());
    std::fs::create_dir_all(folder())?;
    if !is_place(&here) {
        copy(&here, &exe)?;
    }
    open_at_login(login, &exe);
    let _ = make_shortcut(&exe);
    let quoted = format!("\"{}\"", exe.display());
    for (name, value) in [
        (w!("DisplayName"), "Orvyn Bar".to_string()),
        (w!("DisplayVersion"), env!("CARGO_PKG_VERSION").to_string()),
        (w!("Publisher"), "Orvyn Contributors".to_string()),
        (w!("DisplayIcon"), quoted.clone()),
        (w!("InstallLocation"), folder().display().to_string()),
        (w!("UninstallString"), format!("{quoted} --uninstall")),
        (w!("URLInfoAbout"), env!("CARGO_PKG_REPOSITORY").to_string()),
    ] {
        set_text(UNINSTALL, name, &value).map_err(std::io::Error::other)?;
    }
    Ok(exe)
}

/// Removes everything `install` added. The settings stay, in case the person comes back.
pub fn uninstall() {
    open_at_login(false, Path::new(""));
    let _ = std::fs::remove_file(shortcut());
    unsafe {
        let _ = RegDeleteTreeW(HKEY_CURRENT_USER, UNINSTALL);
    }
    // A running program cannot delete itself, so a small command waits for it to end.
    use std::os::windows::process::CommandExt;
    let _ = std::process::Command::new("cmd.exe")
        .raw_arg(format!("/c ping -n 3 127.0.0.1 >nul & del /q \"{0}\\Orvyn Bar.exe\" & rmdir \"{0}\"", folder().display()))
        .current_dir(std::env::temp_dir())
        .creation_flags(0x0800_0000)
        .spawn();
}
