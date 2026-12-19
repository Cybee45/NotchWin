use std::fs;
use std::path::PathBuf;
use windows::core::{Interface, PCWSTR};
use windows::Win32::System::Com::{CoCreateInstance, IPersistFile, CLSCTX_INPROC_SERVER};
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};

fn wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Returns `%APPDATA%\Microsoft\Windows\Start Menu\Programs\Startup\NotchWin.lnk`.
/// Uses the standard per-user Startup folder (no Registry writes, no admin rights).
pub fn startup_shortcut_path() -> Option<PathBuf> {
    let appdata = std::env::var_os("APPDATA")?;
    Some(
        PathBuf::from(appdata)
            .join("Microsoft")
            .join("Windows")
            .join("Start Menu")
            .join("Programs")
            .join("Startup")
            .join("NotchWin.lnk"),
    )
}

pub fn is_startup_enabled() -> bool {
    startup_shortcut_path()
        .map(|p| p.exists())
        .unwrap_or(false)
}

pub fn sync_startup_shortcut(enabled: bool) -> bool {
    let Some(lnk_path) = startup_shortcut_path() else {
        return false;
    };

    if !enabled {
        let _ = fs::remove_file(&lnk_path);
        return !lnk_path.exists();
    }

    let Ok(exe_path) = std::env::current_exe() else {
        return false;
    };
    let Some(exe_str) = exe_path.to_str() else {
        return false;
    };
    let Some(lnk_str) = lnk_path.to_str() else {
        return false;
    };
    let work_dir_str = exe_path
        .parent()
        .and_then(|p| p.to_str())
        .unwrap_or("");

    if let Some(parent) = lnk_path.parent() {
        let _ = fs::create_dir_all(parent);
    }

    unsafe {
        let link: IShellLinkW = match CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER) {
            Ok(l) => l,
            Err(_) => return false,
        };
        let exe_w = wide_null(exe_str);
        let dir_w = wide_null(work_dir_str);
        let desc_w = wide_null("NotchWin - Dynamic Notch for Windows 11");
        if link.SetPath(PCWSTR(exe_w.as_ptr())).is_err() {
            return false;
        }
        if !work_dir_str.is_empty() {
            let _ = link.SetWorkingDirectory(PCWSTR(dir_w.as_ptr()));
        }
        let _ = link.SetDescription(PCWSTR(desc_w.as_ptr()));

        let persist: IPersistFile = match link.cast() {
            Ok(p) => p,
            Err(_) => return false,
        };
        let lnk_w = wide_null(lnk_str);
        persist.Save(PCWSTR(lnk_w.as_ptr()), true).is_ok()
    }
}
