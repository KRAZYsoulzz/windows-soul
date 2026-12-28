//! One-click WinGet App Updater + Native Windows Startup Tamer (Task Manager StartupApproved parity, zero popups).
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{ERROR_NO_MORE_ITEMS, ERROR_SUCCESS};
use windows::Win32::System::Registry::*;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN32_KEY: &str = r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run";
const APPROVED_RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
const APPROVED_RUN32: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run32";
const APPROVED_FOLDER: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\StartupFolder";
const UWP_STARTUP_KEY: &str = r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\SystemAppData";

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
    UwpTask,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartupScope {
    User,
    Machine,
    MachineWow64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartupItem {
    pub name: String,
    pub command: String,
    pub enabled: bool,
    pub kind: StartupKind,
    pub scope: StartupScope,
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

fn char_display_width(c: char) -> usize {
    let cp = c as u32;
    if matches!(
        cp,
        0x1100..=0x115F
            | 0x2E80..=0x303E
            | 0x3041..=0x33FF
            | 0x3400..=0x4DBF
            | 0x4E00..=0xA4CF
            | 0xAC00..=0xD7A3
            | 0xF900..=0xFAFF
            | 0xFE10..=0xFE19
            | 0xFE30..=0xFE6F
            | 0xFF01..=0xFF60
            | 0xFFE0..=0xFFE6
    ) {
        2
    } else {
        1
    }
}

/// Detect display-width column starts from the WinGet header line (locale-independent).
fn detect_header_columns(header: &str) -> Option<(usize, usize, usize, Option<usize>)> {
    let mut tokens: Vec<(usize, usize)> = Vec::new();
    let mut width = 0usize;
    let mut in_token = false;
    let mut gap = 0usize;
    for c in header.chars() {
        let w = char_display_width(c);
        if c.is_whitespace() {
            in_token = false;
            gap += w;
        } else {
            if !in_token {
                tokens.push((width, gap));
                in_token = true;
                gap = 0;
            }
        }
        width += w;
    }

    let cols: Vec<usize> = if tokens.len() == 4 || tokens.len() == 5 {
        tokens.iter().map(|(pos, _)| *pos).collect()
    } else if tokens.len() > 5 {
        // Multi-word localized column title separated by a single space: prefer >= 2-space gaps.
        let mut wide: Vec<usize> = tokens.iter().enumerate().filter(|&(i, &(_, g))| i == 0 || g >= 2).map(|(_, &(pos, _))| pos).collect();
        if wide.len() == 3 {
            if let Some(&(last_pos, _)) = tokens.last() {
                if wide.last().copied() != Some(last_pos) {
                    wide.push(last_pos);
                }
            }
        }
        wide
    } else {
        return None;
    };

    if cols.len() < 4 {
        return None;
    }
    Some((cols[1], cols[2], cols[3], cols.get(4).copied()))
}

fn char_index_at_width(chars: &[char], target_width: usize) -> usize {
    let mut width = 0usize;
    for (i, &c) in chars.iter().enumerate() {
        if width >= target_width {
            return i;
        }
        width += char_display_width(c);
    }
    chars.len()
}

fn snap_past_overflow(chars: &[char], mut idx: usize) -> usize {
    if idx > 0 && idx < chars.len() && !chars[idx - 1].is_whitespace() && !chars[idx].is_whitespace() {
        while idx < chars.len() && !chars[idx].is_whitespace() {
            idx += 1;
        }
    }
    idx
}

/// Parse the fixed-width table emitted by `winget upgrade` in any locale.
pub fn parse_winget_upgrades(output: &str) -> Vec<AppUpdate> {
    let lines: Vec<&str> = output.lines().map(|l| l.rsplit('\r').next().unwrap_or("")).collect();
    let Some(sep_idx) = lines.iter().position(|l| l.len() >= 20 && l.chars().all(|c| c == '-')) else {
        return vec![];
    };
    if sep_idx == 0 {
        return vec![];
    }
    let header = lines[sep_idx - 1];
    let Some((i_id, i_ver, i_avail, col_src)) = detect_header_columns(header) else {
        return vec![];
    };

    let mut out = Vec::new();
    for line in &lines[sep_idx + 1..] {
        let t = line.trim();
        if t.is_empty() {
            break;
        }
        let chars: Vec<char> = line.chars().collect();
        let b_id = snap_past_overflow(&chars, char_index_at_width(&chars, i_id));
        let b_ver = snap_past_overflow(&chars, char_index_at_width(&chars, i_ver).max(b_id));
        let b_avail = snap_past_overflow(&chars, char_index_at_width(&chars, i_avail).max(b_ver));
        let b_src = col_src.map(|s| snap_past_overflow(&chars, char_index_at_width(&chars, s).max(b_avail))).unwrap_or(chars.len());

        let slice = |a: usize, b: usize| -> String { chars[a.min(chars.len())..b.min(chars.len())].iter().collect::<String>().trim().to_string() };
        let name = slice(0, b_id);
        let id = slice(b_id, b_ver);
        let version = slice(b_ver, b_avail);
        let available = slice(b_avail, b_src);

        // Stop at non-tabular footer/summary lines in any language.
        if name.is_empty() || id.is_empty() || version.is_empty() || available.is_empty() || id.chars().any(char::is_whitespace) {
            break;
        }
        out.push(AppUpdate { name, id, version, available });
    }
    out
}

fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn is_approved_enabled(hive: HKEY, subkey: &str, name: &str) -> bool {
    unsafe {
        let mut h = HKEY::default();
        if RegOpenKeyExW(hive, PCWSTR(w(subkey).as_ptr()), Some(0), KEY_READ, &mut h) != ERROR_SUCCESS {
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

fn enum_run_key(hive: HKEY, run_key: &str, approved_key: &str, scope: StartupScope, items: &mut Vec<StartupItem>) {
    unsafe {
        let mut h = HKEY::default();
        if RegOpenKeyExW(hive, PCWSTR(w(run_key).as_ptr()), Some(0), KEY_READ, &mut h) != ERROR_SUCCESS {
            return;
        }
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
            items.push(StartupItem { enabled: is_approved_enabled(hive, approved_key, &name), name, command: cmd, kind: StartupKind::Registry, scope });
        }
        let _ = RegCloseKey(h);
    }
}

fn enum_startup_folder(dir: PathBuf, hive: HKEY, scope: StartupScope, items: &mut Vec<StartupItem>) {
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.eq_ignore_ascii_case("desktop.ini") {
                continue;
            }
            let cmd = e.path().to_string_lossy().into_owned();
            items.push(StartupItem { enabled: is_approved_enabled(hive, APPROVED_FOLDER, &name), name, command: cmd, kind: StartupKind::Folder, scope });
        }
    }
}

fn enum_uwp_startup_tasks(items: &mut Vec<StartupItem>) {
    unsafe {
        let mut root = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(w(UWP_STARTUP_KEY).as_ptr()), Some(0), KEY_READ, &mut root) != ERROR_SUCCESS {
            return;
        }
        let mut pkg_idx = 0u32;
        loop {
            let mut pkg_buf = [0u16; 256];
            let mut pkg_len = pkg_buf.len() as u32;
            let res = RegEnumKeyExW(root, pkg_idx, Some(windows::core::PWSTR(pkg_buf.as_mut_ptr())), &mut pkg_len, None, None, None, None);
            if res == ERROR_NO_MORE_ITEMS {
                break;
            }
            pkg_idx += 1;
            if res != ERROR_SUCCESS || pkg_len == 0 {
                continue;
            }
            let pkg = String::from_utf16_lossy(&pkg_buf[..pkg_len as usize]);
            let mut pkg_key = HKEY::default();
            if RegOpenKeyExW(root, PCWSTR(w(&pkg).as_ptr()), Some(0), KEY_READ, &mut pkg_key) != ERROR_SUCCESS {
                continue;
            }
            let mut task_idx = 0u32;
            loop {
                let mut task_buf = [0u16; 256];
                let mut task_len = task_buf.len() as u32;
                let tres = RegEnumKeyExW(pkg_key, task_idx, Some(windows::core::PWSTR(task_buf.as_mut_ptr())), &mut task_len, None, None, None, None);
                if tres == ERROR_NO_MORE_ITEMS {
                    break;
                }
                task_idx += 1;
                if tres != ERROR_SUCCESS || task_len == 0 {
                    continue;
                }
                let task = String::from_utf16_lossy(&task_buf[..task_len as usize]);
                let mut task_key = HKEY::default();
                if RegOpenKeyExW(pkg_key, PCWSTR(w(&task).as_ptr()), Some(0), KEY_READ, &mut task_key) != ERROR_SUCCESS {
                    continue;
                }
                let mut state_buf = [0u8; 4];
                let mut state_len = state_buf.len() as u32;
                let mut kind = REG_VALUE_TYPE::default();
                let qres = RegQueryValueExW(task_key, PCWSTR(w("State").as_ptr()), None, Some(&mut kind), Some(state_buf.as_mut_ptr()), Some(&mut state_len));
                let _ = RegCloseKey(task_key);
                if qres == ERROR_SUCCESS && kind == REG_DWORD && state_len == 4 {
                    let state = u32::from_le_bytes(state_buf);
                    if state <= 4 {
                        // StartupTask State: 0 = Disabled, 1 = DisabledByUser, 2 = Enabled, 3 = DisabledByPolicy, 4 = EnabledByPolicy.
                        let enabled = matches!(state, 2 | 4);
                        let name = pkg.split('_').next().filter(|s| !s.is_empty()).unwrap_or(&pkg).to_string();
                        items.push(StartupItem { name, command: format!(r"{pkg}\{task}"), enabled, kind: StartupKind::UwpTask, scope: StartupScope::User });
                    }
                }
            }
            let _ = RegCloseKey(pkg_key);
        }
        let _ = RegCloseKey(root);
    }
}

/// List startup programs across HKCU/HKLM/WOW6432Node `Run`, User & Common Startup folders, and UWP `StartupTask` entries.
pub fn list_startup() -> Vec<StartupItem> {
    let mut items = Vec::new();
    enum_run_key(HKEY_CURRENT_USER, RUN_KEY, APPROVED_RUN, StartupScope::User, &mut items);
    enum_run_key(HKEY_LOCAL_MACHINE, RUN_KEY, APPROVED_RUN, StartupScope::Machine, &mut items);
    enum_run_key(HKEY_LOCAL_MACHINE, RUN32_KEY, APPROVED_RUN32, StartupScope::MachineWow64, &mut items);

    if let Some(appdata) = std::env::var_os("APPDATA") {
        enum_startup_folder(PathBuf::from(appdata).join(r"Microsoft\Windows\Start Menu\Programs\Startup"), HKEY_CURRENT_USER, StartupScope::User, &mut items);
    }
    if let Some(program_data) = std::env::var_os("ProgramData") {
        enum_startup_folder(PathBuf::from(program_data).join(r"Microsoft\Windows\Start Menu\Programs\Startup"), HKEY_LOCAL_MACHINE, StartupScope::Machine, &mut items);
    }

    enum_uwp_startup_tasks(&mut items);

    items.sort_by(|a, b| b.enabled.cmp(&a.enabled).then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase())));
    items
}

/// Enable or disable a startup entry using Windows' official `StartupApproved` / UWP `StartupTask` registry flags.
/// Returns `false` cleanly if the current user lacks permission (e.g., standard user toggling an `HKLM` entry).
pub fn set_startup_enabled(item: &StartupItem, enable: bool) -> bool {
    if item.kind == StartupKind::UwpTask {
        let subkey = format!(r"{UWP_STARTUP_KEY}\{}", item.command);
        let state = if enable { 2u32 } else { 1u32 }.to_le_bytes();
        unsafe {
            let mut h = HKEY::default();
            if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(w(&subkey).as_ptr()), Some(0), KEY_WRITE, &mut h) != ERROR_SUCCESS {
                return false;
            }
            let ok = RegSetValueExW(h, PCWSTR(w("State").as_ptr()), Some(0), REG_DWORD, Some(&state)) == ERROR_SUCCESS;
            let _ = RegCloseKey(h);
            return ok;
        }
    }

    let (hive, subkey) = match (item.kind, item.scope) {
        (StartupKind::Registry, StartupScope::User) => (HKEY_CURRENT_USER, APPROVED_RUN),
        (StartupKind::Registry, StartupScope::Machine) => (HKEY_LOCAL_MACHINE, APPROVED_RUN),
        (StartupKind::Registry, StartupScope::MachineWow64) => (HKEY_LOCAL_MACHINE, APPROVED_RUN32),
        (StartupKind::Folder, StartupScope::User) => (HKEY_CURRENT_USER, APPROVED_FOLDER),
        (StartupKind::Folder, StartupScope::Machine | StartupScope::MachineWow64) => (HKEY_LOCAL_MACHINE, APPROVED_FOLDER),
        (StartupKind::UwpTask, _) => unreachable!(),
    };
    let mut blob = [0u8; 12];
    blob[0] = if enable { 0x02 } else { 0x03 };
    unsafe {
        let mut h = HKEY::default();
        if RegCreateKeyExW(hive, PCWSTR(w(subkey).as_ptr()), Some(0), None, REG_OPTION_NON_VOLATILE, KEY_WRITE, None, &mut h, None) != ERROR_SUCCESS {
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
        assert_eq!(got[1].id, "Microsoft.VisualStudioCode");
        assert_eq!(got[1].version, "1.95.0");
        assert_eq!(got[1].available, "1.96.2");
    }

    #[test]
    fn parses_german_winget_table() {
        let sample = concat!(
            "\r\n",
            "Name                  ID                       Version  Verfügbar Quelle\r\n",
            "------------------------------------------------------------------------\r\n",
            "Git                   Git.Git                  2.46.0   2.47.1    winget\r\n",
            "7-Zip                 7zip.7zip                24.07    24.08     winget\r\n",
            "2 Aktualisierungen verfügbar.\r\n",
            "\r\n",
            "Für die folgenden Pakete ist ein Upgrade verfügbar:\r\n",
        );
        let got = parse_winget_upgrades(sample);
        assert_eq!(got.len(), 2);
        assert_eq!(got[0], AppUpdate { name: "Git".into(), id: "Git.Git".into(), version: "2.46.0".into(), available: "2.47.1".into() });
        assert_eq!(got[1], AppUpdate { name: "7-Zip".into(), id: "7zip.7zip".into(), version: "24.07".into(), available: "24.08".into() });
    }

    #[test]
    fn parses_japanese_winget_table() {
        let sample = concat!(
            "\r\n",
            "名前                  ID                       バージョン 利用可能 ソース\r\n",
            "-------------------------------------------------------------------------\r\n",
            "Discord               Discord.Discord          1.0.9163   1.0.9175 winget\r\n",
            "1 件のアップグレードが利用可能です。\r\n",
        );
        let got = parse_winget_upgrades(sample);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0], AppUpdate { name: "Discord".into(), id: "Discord.Discord".into(), version: "1.0.9163".into(), available: "1.0.9175".into() });
    }

    #[test]
    fn lists_startup_items_safely() {
        let _ = list_startup();
    }
}
