//! Which apps belong on the bar. Windows itself counts how long each app has been in front ("UserAssist", in the
//! registry); on the first start the bar reads that count once and picks the apps used most. It stays on this PC.
use crate::config::AppEntry;
use windows::core::{w, GUID, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{ERROR_SUCCESS, PROPERTYKEY};
use windows::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Shell::{
    BHID_EnumItems, FOLDERID_AppsFolder, IEnumShellItems, IShellItem, IShellItem2, SHCreateItemFromParsingName, SHGetKnownFolderItem,
    KF_FLAG_DEFAULT, SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING,
};

#[derive(Debug, Clone, PartialEq)]
pub struct Usage {
    /// A path, a path starting with a known-folder id, or a Store app id.
    pub id: String,
    pub launches: u32,
    /// Minutes the app has been in front.
    pub minutes: f64,
    pub days_since_used: f64,
}

/// How strongly an app deserves a place on the bar. Higher goes first; zero or less is left out.
pub fn rank(u: &Usage) -> f64 {
    u.minutes
}

fn rot13(text: &str) -> String {
    let turn = |c: char, a: u8| ((c as u8 - a + 13) % 26 + a) as char;
    text.chars()
        .map(|c| match c {
            'a'..='z' => turn(c, b'a'),
            'A'..='Z' => turn(c, b'A'),
            _ => c,
        })
        .collect()
}

/// One record: launches at 4, milliseconds in front at 12, last use as a FILETIME at 60.
fn parse(name: &str, data: &[u8], now: u64) -> Option<Usage> {
    let u32_at = |i: usize| Some(u32::from_le_bytes(data.get(i..i + 4)?.try_into().ok()?));
    let last = u64::from_le_bytes(data.get(60..68)?.try_into().ok()?);
    Some(Usage {
        id: rot13(name),
        launches: u32_at(4)?,
        minutes: u32_at(12)? as f64 / 60_000.0,
        days_since_used: now.saturating_sub(last) as f64 / 864e9,
    })
}

fn records() -> Vec<Usage> {
    // Windows keeps a second list, of shortcuts. This one, of programs, already counts what those started.
    const PROGRAMS: PCWSTR =
        w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\UserAssist\\{CEBFF5CD-ACE2-4F4F-9178-9926F41749EA}\\Count");
    let now = unsafe { windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime() };
    let now = (now.dwHighDateTime as u64) << 32 | now.dwLowDateTime as u64;
    let mut out = Vec::new();
    unsafe {
        let mut key = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, PROGRAMS, None, KEY_READ, &mut key) != ERROR_SUCCESS {
            return out;
        }
        for i in 0.. {
            let (mut name, mut data) = ([0u16; 1024], [0u8; 128]);
            let (mut name_len, mut data_len) = (name.len() as u32, data.len() as u32);
            let r = RegEnumValueW(
                key,
                i,
                Some(PWSTR(name.as_mut_ptr())),
                &mut name_len,
                None,
                None,
                Some(data.as_mut_ptr()),
                Some(&mut data_len),
            );
            if r == windows::Win32::Foundation::ERROR_MORE_DATA {
                continue;
            }
            if r != ERROR_SUCCESS {
                break;
            }
            out.extend(parse(&String::from_utf16_lossy(&name[..name_len as usize]), &data[..data_len as usize], now));
        }
        let _ = RegCloseKey(key);
    }
    out
}

/// What the Start menu knows about an app id: its name, and its program's file name. Nothing if it is not listed there,
/// which also weeds out leftovers such as web pages once opened as an app.
fn listed(id: &str) -> Option<(String, String)> {
    const TARGET: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0xb9b4b3fc_2b51_4a42_b5d8_324146afcf25), pid: 2 };
    let owned = |text: PWSTR| unsafe {
        let s = text.to_string().unwrap_or_default();
        CoTaskMemFree(Some(text.as_ptr() as *const _));
        s
    };
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let item: IShellItem2 = SHCreateItemFromParsingName(&HSTRING::from(format!("shell:AppsFolder\\{id}")), None).ok()?;
        let name = owned(item.GetDisplayName(SIGDN_NORMALDISPLAY).ok()?);
        let target = item.GetString(&TARGET).map(owned).unwrap_or_default();
        Some((name, target.rsplit('\\').next().unwrap_or("").to_lowercase()))
    }
}

/// Turns a record's id into something that can be started and recognised. `strict` leaves out what belongs to Windows
/// itself, which a person uses a lot without wanting it on the bar.
fn resolve(id: &str, strict: bool) -> Option<AppEntry> {
    let folders = [
        ("{6D809377-6AF0-444B-8957-A3773F02200E}", "%ProgramFiles%"),
        ("{7C5A40EF-A0FB-4BFC-874A-C0F2E0B9FA8E}", "%ProgramFiles(x86)%"),
        ("{F38BF404-1D43-42F2-9305-67DE0B28FC23}", "%SystemRoot%"),
        ("{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}", "%SystemRoot%\\System32"),
        ("{D65231B0-B2F1-4857-A4CE-A8E7C6EA7D27}", "%SystemRoot%\\SysWOW64"),
    ];
    let boring = [
        "explorer.exe",
        "searchhost",
        "shellexperience",
        "startmenu",
        "lockapp",
        "setup",
        "install",
        "unins",
        "update",
        "msiexec",
        "rundll32",
        "orvyn",
        "systemsettings",
        "immersivecontrolpanel",
        "applicationframehost",
        "pickerhost",
        "taskmgr",
        "cmd.exe",
        "conhost",
        "microsoft.windows.",
        "windows.",
        "screenclipping",
        "snippingtool",
    ];
    let lower = id.to_lowercase();
    let never = ["unins", "setup", "orvyn"];
    let dull = |text: &str| if strict { boring.iter().any(|b| text.contains(b)) } else { never.iter().any(|b| text.contains(b)) };
    if dull(&lower) || strict && (lower.contains("\\temp\\") || lower.contains("\\downloads\\")) {
        return None;
    }
    if let (Some((package, _)), false) = (id.split_once('!'), id.contains('\\')) {
        // A Store app. Its windows run from a folder that starts with the package's name.
        let family = package.split('_').next()?;
        let name = family.rsplit('.').next()?.to_string();
        return Some(AppEntry {
            name: listed(id).map_or(name, |l| l.0),
            exe: format!("{}_", family.to_lowercase()),
            launch: format!("shell:AppsFolder\\{id}"),
            ..Default::default()
        });
    }
    if !id.contains('\\') {
        // A desktop app that named itself, as Edge and many others do.
        let (name, exe) = listed(id).filter(|(_, exe)| exe.ends_with(".exe") && !dull(exe))?;
        return Some(AppEntry { name, exe, launch: format!("shell:AppsFolder\\{id}"), ..Default::default() });
    }
    let mut path = id.to_string();
    for (guid, folder) in folders {
        if let Some(rest) = id.strip_prefix(guid) {
            path = format!("{folder}{rest}");
        }
    }
    let real = std::path::PathBuf::from(crate::config::expand(&path));
    if !lower.ends_with(".exe") || !real.is_file() {
        return None;
    }
    let exe = real.file_name()?.to_string_lossy().to_lowercase();
    let name = crate::apps::describe(&exe, &real.to_string_lossy());
    Some(AppEntry { name, exe, launch: path, ..Default::default() })
}

pub fn favourites(count: usize) -> Vec<AppEntry> {
    let mut all: Vec<(f64, Usage)> = records().into_iter().map(|u| (rank(&u), u)).filter(|(r, _)| *r > 0.0).collect();
    all.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut out: Vec<AppEntry> = Vec::new();
    for app in all.iter().filter_map(|(_, u)| resolve(&u.id, true)) {
        if out.len() == count {
            break;
        }
        if !out.iter().any(|o| o.exe == app.exe || o.name == app.name) {
            out.push(app);
        }
    }
    out
}

/// Every app in the Start menu, by its id there and its name.
fn start_menu() -> Vec<(String, String)> {
    let mut out = Vec::new();
    let _ = (|| -> windows::core::Result<()> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let folder: IShellItem = SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)?;
            let all: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems)?;
            let text = |item: &IShellItem, which| -> windows::core::Result<String> {
                let text: PWSTR = item.GetDisplayName(which)?;
                let s = text.to_string().unwrap_or_default();
                CoTaskMemFree(Some(text.as_ptr() as *const _));
                Ok(s)
            };
            loop {
                let mut next = [None];
                if all.Next(&mut next, None).is_err() {
                    break;
                }
                let [Some(item)] = next else { break };
                if let (Ok(id), Ok(name)) = (text(&item, SIGDN_PARENTRELATIVEPARSING), text(&item, SIGDN_NORMALDISPLAY)) {
                    out.push((id, name));
                }
            }
        }
        Ok(())
    })();
    out
}

/// The apps on this PC: the ones used most, then all others by name.
pub fn installed() -> Vec<AppEntry> {
    let mut out = favourites(8);
    let mut all: Vec<AppEntry> = start_menu()
        .into_iter()
        .filter_map(|(id, name)| Some(AppEntry { name, ..resolve(&id, false)? }))
        .filter(|a| !a.name.to_lowercase().starts_with("uninstall"))
        .collect();
    all.sort_by_key(|a| a.name.to_lowercase());
    for a in all {
        if !out.iter().any(|o| o.launch == a.launch || o.name == a.name) {
            out.push(a);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_record() {
        let mut data = [0u8; 72];
        data[4..8].copy_from_slice(&7u32.to_le_bytes());
        data[12..16].copy_from_slice(&120_000u32.to_le_bytes());
        data[60..68].copy_from_slice(&1_000u64.to_le_bytes());
        let u = parse("Pynhqr_nop!Pynhqr", &data, 864_000_001_000).unwrap();
        assert_eq!(u, Usage { id: "Claude_abc!Claude".into(), launches: 7, minutes: 2.0, days_since_used: 1.0 });
        assert!(parse("x", &data[..40], 0).is_none());
    }

    /// Edge comes with Windows and names itself, so it stands for every app that does.
    #[test]
    fn apps_that_name_themselves_are_found() {
        let Some(edge) = resolve("MSEdge", true) else { return eprintln!("no Edge here") };
        assert_eq!((edge.exe.as_str(), edge.launch.as_str()), ("msedge.exe", "shell:AppsFolder\\MSEdge"));
        assert!(edge.name.contains("Edge"));
        assert!(resolve("Nobody.Has.This.App", true).is_none());
    }

    /// Prints what this PC's first start would pick: `cargo test picks -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn picks() {
        for a in favourites(8) {
            println!("{:24} {:30} {}", a.name, a.exe, a.launch);
        }
    }

    /// What the settings window offers here, and how long that takes: `cargo test offers -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn offers() {
        let started = std::time::Instant::now();
        let all = installed();
        println!("{} apps in {:?}", all.len(), started.elapsed());
        for a in all {
            println!("{:34} {:34} {}", a.name, a.exe, a.launch);
        }
    }

    #[test]
    fn store_apps_are_recognised_by_package() {
        let a = resolve("Contoso.Notes_8wekyb3d8bbwe!App", true).unwrap();
        assert_eq!((a.name.as_str(), a.exe.as_str()), ("Notes", "contoso.notes_"));
        assert_eq!(a.launch, "shell:AppsFolder\\Contoso.Notes_8wekyb3d8bbwe!App");
        assert!(resolve("C:\\Users\\x\\Downloads\\thing-setup.exe", true).is_none());
    }
}
