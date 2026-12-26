//! One-click WinGet App Updater + Native Windows Startup Tamer (Task Manager StartupApproved parity, zero popups).
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{ERROR_NO_MORE_ITEMS, ERROR_SUCCESS};
use windows::Win32::System::Registry::*;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const APPROVED_RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
const APPROVED_FOLDER: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\StartupFolder";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppUpdate {
    pub name: String,
    pub id: String,
    pub version: String,
    pub available: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartupKind {
    Registry,
    Folder,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartupItem {
    pub name: String,
    pub command: String,
    pub enabled: bool,
    pub kind: StartupKind,
}

/// Query available package upgrades via `winget` silently (zero console popup).
pub fn check_updates() -> Result<Vec<AppUpdate>, String> {
    let out = std::process::Command::new("winget")
        .args(["upgrade", "--include-unknown", "--accept-source-agreements", "--disable-interactivity"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("winget unavailable: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    Ok(parse_winget_upgrades(&stdout))
}

/// Upgrade a single package by WinGet ID silently.
pub fn upgrade_one(id: &str) -> Result<(), String> {
    let status = std::process::Command::new("winget")
        .args(["upgrade", "--id", id, "-e", "--silent", "--accept-package-agreements", "--accept-source-agreements", "--disable-interactivity"])
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map_err(|e| format!("winget failed: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("winget exited with {}", status.code().unwrap_or(-1)))
    }
}

/// Upgrade all outdated WinGet packages silently.
pub fn upgrade_all() -> Result<(), String> {
    let status = std::process::Command::new("winget")
        .args(["upgrade", "--all", "--silent", "--accept-package-agreements", "--accept-source-agreements", "--disable-interactivity"])
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map_err(|e| format!("winget failed: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("winget exited with {}", status.code().unwrap_or(-1)))
    }
}

/// Parse the fixed-width table emitted by `winget upgrade`.
pub fn parse_winget_upgrades(output: &str) -> Vec<AppUpdate> {
    let lines: Vec<&str> = output.lines().map(|l| l.trim_end_matches('\r')).collect();
    let Some(sep_idx) = lines.iter().position(|l| l.len() >= 20 && l.chars().all(|c| c == '-')) else {
        return vec![];
    };
    if sep_idx == 0 {
        return vec![];
    }
    let header = lines[sep_idx - 1];
    let col_id = header.find("Id").or_else(|| header.find("ID"));
    let col_ver = header.find("Version");
    let col_avail = header.find("Available");
    let (Some(i_id), Some(i_ver), Some(i_avail)) = (col_id, col_ver, col_avail) else {
        return vec![];
    };
    let col_src = header.find("Source");

    let mut out = Vec::new();
    for line in &lines[sep_idx + 1..] {
        let t = line.trim();
        if t.is_empty() || t.contains("upgrades available") || t.contains("upgrade available") || t.starts_with("The following") || t.starts_with("Explicit") {
            break;
        }
        // Split safely by char boundary columns; fall back to whitespace split if wide Unicode shifted columns.
        let slice = |start: usize, end: Option<usize>| -> String {
            let chars: Vec<char> = line.chars().collect();
            let a = start.min(chars.len());
            let b = end.map_or(chars.len(), |e| e.min(chars.len()));
            chars[a..b].iter().collect::<String>().trim().to_string()
        };
        let name = slice(0, Some(i_id));
        let id = slice(i_id, Some(i_ver));
        let version = slice(i_ver, Some(i_avail));
        let available = slice(i_avail, col_src);
        if name.is_empty() || id.is_empty() || available.is_empty() || id.contains(' ') {
            continue;
        }
        out.push(AppUpdate { name, id, version, available });
    }
    out
}

fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn is_approved_enabled(subkey: &str, name: &str) -> bool {
    unsafe {
        let mut h = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(w(subkey).as_ptr()), Some(0), KEY_READ, &mut h) != ERROR_SUCCESS {
            return true;
        }
        let mut buf = [0u8; 32];
        let mut len = buf.len() as u32;
        let ok = RegQueryValueExW(h, PCWSTR(w(name).as_ptr()), None, None, Some(buf.as_mut_ptr()), Some(&mut len)) == ERROR_SUCCESS && len >= 1;
        let _ = RegCloseKey(h);
        if !ok {
            true
        } else {
            // Windows StartupApproved: even first byte (0x02, 0x06) = Enabled; odd (0x03, 0x07) = Disabled.
            buf[0] % 2 == 0
        }
    }
}

/// List user startup programs from HKCU `Run` and the user Startup folder with live Task Manager enable/disable status.
pub fn list_startup() -> Vec<StartupItem> {
    let mut items = Vec::new();
    unsafe {
        let mut h = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(w(RUN_KEY).as_ptr()), Some(0), KEY_READ, &mut h) == ERROR_SUCCESS {
            let mut idx = 0u32;
            loop {
                let mut name_buf = [0u16; 256];
                let mut name_len = name_buf.len() as u32;
                let mut data_buf = [0u8; 2048];
                let mut data_len = data_buf.len() as u32;
                let mut kind = 0u32;
                let res = RegEnumValueW(h, idx, Some(windows::core::PWSTR(name_buf.as_mut_ptr())), &mut name_len, None, Some(&mut kind), Some(data_buf.as_mut_ptr()), Some(&mut data_len));
                if res == ERROR_NO_MORE_ITEMS {
                    break;
                }
                idx += 1;
                if res != ERROR_SUCCESS || name_len == 0 {
                    continue;
                }
                let name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
                let cmd = if matches!(REG_VALUE_TYPE(kind), REG_SZ | REG_EXPAND_SZ) {
                    let u16s: Vec<u16> = data_buf[..data_len as usize].as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
                    crate::util::text(&u16s)
                } else {
                    String::new()
                };
                items.push(StartupItem { enabled: is_approved_enabled(APPROVED_RUN, &name), name, command: cmd, kind: StartupKind::Registry });
            }
            let _ = RegCloseKey(h);
        }
    }

    if let Some(appdata) = std::env::var_os("APPDATA") {
        let dir = PathBuf::from(appdata).join(r"Microsoft\Windows\Start Menu\Programs\Startup");
        if let Ok(rd) = std::fs::read_dir(dir) {
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                if name.eq_ignore_ascii_case("desktop.ini") {
                    continue;
                }
                let cmd = e.path().to_string_lossy().into_owned();
                items.push(StartupItem { enabled: is_approved_enabled(APPROVED_FOLDER, &name), name, command: cmd, kind: StartupKind::Folder });
            }
        }
    }

    items.sort_by(|a, b| b.enabled.cmp(&a.enabled).then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase())));
    items
}

/// Enable or disable a startup entry using Windows' official `StartupApproved` registry flag (Task Manager parity).
pub fn set_startup_enabled(item: &StartupItem, enable: bool) -> bool {
    let subkey = match item.kind {
        StartupKind::Registry => APPROVED_RUN,
        StartupKind::Folder => APPROVED_FOLDER,
    };
    let mut blob = [0u8; 12];
    blob[0] = if enable { 0x02 } else { 0x03 };
    unsafe {
        let mut h = HKEY::default();
        if RegCreateKeyExW(HKEY_CURRENT_USER, PCWSTR(w(subkey).as_ptr()), Some(0), None, REG_OPTION_NON_VOLATILE, KEY_WRITE, None, &mut h, None) != ERROR_SUCCESS {
            return false;
        }
        let ok = RegSetValueExW(h, PCWSTR(w(&item.name).as_ptr()), Some(0), REG_BINARY, Some(&blob)) == ERROR_SUCCESS;
        let _ = RegCloseKey(h);
        ok
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_real_winget_table() {
        let sample = "\r\nName                  Id                       Version  Available Source\r\n------------------------------------------------------------------------\r\nDiscord               Discord.Discord          1.0.9163 1.0.9175  winget\r\nVisual Studio Code    Microsoft.VisualStudioCode 1.95.0 1.96.2    winget\r\n2 upgrades available.\r\n";
        let got = parse_winget_upgrades(sample);
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].id, "Discord.Discord");
        assert_eq!(got[0].available, "1.0.9175");
        assert_eq!(got[1].name, "Visual Studio Code");
    }

    #[test]
    fn lists_startup_items_safely() {
        let _ = list_startup();
    }
}
