//! Windows 11 "Annoyance Shield": safe, reversible HKCU registry tweaks (zero admin/UAC) + Update Drift Guard.
use std::collections::BTreeMap;
use std::os::windows::process::CommandExt;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{ERROR_SUCCESS, LPARAM, WPARAM};
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Shell::{SHChangeNotify, SHCNE_ASSOCCHANGED, SHCNF_IDLIST};
use windows::Win32::UI::WindowsAndMessaging::{SendMessageTimeoutW, HWND_BROADCAST, SMTO_ABORTIFHUNG, WM_SETTINGCHANGE};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TweakState {
    pub id: &'static str,
    pub name: &'static str,
    pub summary: &'static str,
    pub enabled: bool,
    pub needs_explorer_restart: bool,
}

pub struct TweakSpec {
    pub id: &'static str,
    pub name: &'static str,
    pub summary: &'static str,
    pub needs_explorer_restart: bool,
}

pub const TWEAKS: &[TweakSpec] = &[
    TweakSpec { id: "classic_menu", name: "Classic right-click menu", summary: "Skip 'Show more options' and open the full File Explorer menu immediately", needs_explorer_restart: true },
    TweakSpec { id: "no_bing", name: "Disable Bing in Windows Search", summary: "Stop web suggestions and Bing clutter in native Windows search", needs_explorer_restart: false },
    TweakSpec { id: "no_ads", name: "Block lockscreen & tips ads", summary: "Turn off Windows Spotlight tips, suggested apps and promo popups", needs_explorer_restart: false },
    TweakSpec { id: "show_ext", name: "Always show file extensions", summary: "Display .exe, .png, .pdf extensions on every file in Explorer", needs_explorer_restart: false },
    TweakSpec { id: "show_hidden", name: "Show hidden files", summary: "Reveal dotfiles and hidden folders in File Explorer", needs_explorer_restart: false },
    TweakSpec { id: "no_shake", name: "Disable Aero Shake", summary: "Stop shaking a window from minimizing everything else", needs_explorer_restart: false },
    TweakSpec { id: "no_snap_assist", name: "Disable Snap Assist flyout", summary: "Stop Windows from prompting extra windows after snapping", needs_explorer_restart: false },
    TweakSpec { id: "no_copilot", name: "Hide Copilot & Widgets bloat", summary: "Disable native taskbar Copilot button and news widget feeds", needs_explorer_restart: false },
];

const CLASSIC_CLSID: &str = r"Software\Classes\CLSID\{86ca1aa0-34aa-4e8b-a509-50c905bae2a2}";
const CLASSIC_INPROC: &str = r"Software\Classes\CLSID\{86ca1aa0-34aa-4e8b-a509-50c905bae2a2}\InprocServer32";
const ADV_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";
const SEARCH_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Search";
const EXPLORER_POL: &str = r"Software\Policies\Microsoft\Windows\Explorer";
const CDM_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager";

const AD_FLAGS: &[&str] = &[
    "SubscribedContent-338388Enabled",
    "SubscribedContent-338389Enabled",
    "SubscribedContent-353694Enabled",
    "SubscribedContent-353696Enabled",
    "SoftLandingEnabled",
    "RotatingLockScreenOverlayEnabled",
];

fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn read_dword(subkey: &str, name: &str) -> Option<u32> {
    unsafe {
        let mut h = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(w(subkey).as_ptr()), Some(0), KEY_READ, &mut h) != ERROR_SUCCESS {
            return None;
        }
        let mut val = 0u32;
        let mut len = 4u32;
        let ok = RegQueryValueExW(h, PCWSTR(w(name).as_ptr()), None, None, Some(&mut val as *mut u32 as *mut u8), Some(&mut len)) == ERROR_SUCCESS;
        let _ = RegCloseKey(h);
        ok.then_some(val)
    }
}

fn write_dword(subkey: &str, name: &str, value: u32) -> bool {
    unsafe {
        let mut h = HKEY::default();
        if RegCreateKeyExW(HKEY_CURRENT_USER, PCWSTR(w(subkey).as_ptr()), Some(0), None, REG_OPTION_NON_VOLATILE, KEY_WRITE, None, &mut h, None) != ERROR_SUCCESS {
            return false;
        }
        let bytes = value.to_le_bytes();
        let ok = RegSetValueExW(h, PCWSTR(w(name).as_ptr()), Some(0), REG_DWORD, Some(&bytes)) == ERROR_SUCCESS;
        let _ = RegCloseKey(h);
        ok
    }
}

fn key_exists(subkey: &str) -> bool {
    unsafe {
        let mut h = HKEY::default();
        let ok = RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(w(subkey).as_ptr()), Some(0), KEY_READ, &mut h) == ERROR_SUCCESS;
        if ok {
            let _ = RegCloseKey(h);
        }
        ok
    }
}

fn read_one(id: &str) -> bool {
    match id {
        "classic_menu" => key_exists(CLASSIC_INPROC),
        "no_bing" => read_dword(EXPLORER_POL, "DisableSearchBoxSuggestions") == Some(1) || read_dword(SEARCH_KEY, "BingSearchEnabled") == Some(0),
        "no_ads" => AD_FLAGS.iter().take(2).all(|f| read_dword(CDM_KEY, f) == Some(0)),
        "show_ext" => read_dword(ADV_KEY, "HideFileExt") == Some(0),
        "show_hidden" => read_dword(ADV_KEY, "Hidden") == Some(1),
        "no_shake" => read_dword(ADV_KEY, "DisallowShaking") == Some(1),
        "no_snap_assist" => read_dword(ADV_KEY, "SnapAssist") == Some(0),
        "no_copilot" => read_dword(ADV_KEY, "ShowCopilotButton") == Some(0),
        _ => false,
    }
}

/// Read the live Windows registry state of all Annoyance Shield tweaks.
pub fn read_all() -> Vec<TweakState> {
    TWEAKS.iter().map(|t| TweakState { id: t.id, name: t.name, summary: t.summary, enabled: read_one(t.id), needs_explorer_restart: t.needs_explorer_restart }).collect()
}

/// Apply or revert one safe HKCU Windows tweak.
pub fn apply(id: &str, enable: bool) -> bool {
    let ok = match id {
        "classic_menu" => unsafe {
            if enable {
                let mut h = HKEY::default();
                if RegCreateKeyExW(HKEY_CURRENT_USER, PCWSTR(w(CLASSIC_INPROC).as_ptr()), Some(0), None, REG_OPTION_NON_VOLATILE, KEY_WRITE, None, &mut h, None) != ERROR_SUCCESS {
                    return false;
                }
                let empty = [0u8, 0u8];
                let r = RegSetValueExW(h, PCWSTR::null(), Some(0), REG_SZ, Some(&empty)) == ERROR_SUCCESS;
                let _ = RegCloseKey(h);
                r
            } else {
                let _ = RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(w(CLASSIC_CLSID).as_ptr()));
                !key_exists(CLASSIC_INPROC)
            }
        },
        "no_bing" => {
            let a = write_dword(EXPLORER_POL, "DisableSearchBoxSuggestions", u32::from(enable));
            let b = write_dword(SEARCH_KEY, "BingSearchEnabled", u32::from(!enable));
            a || b
        }
        "no_ads" => {
            let val = u32::from(!enable);
            let mut all_ok = true;
            for f in AD_FLAGS {
                all_ok &= write_dword(CDM_KEY, f, val);
            }
            all_ok
        }
        "show_ext" => write_dword(ADV_KEY, "HideFileExt", u32::from(!enable)),
        "show_hidden" => write_dword(ADV_KEY, "Hidden", if enable { 1 } else { 2 }),
        "no_shake" => write_dword(ADV_KEY, "DisallowShaking", u32::from(enable)),
        "no_snap_assist" => write_dword(ADV_KEY, "SnapAssist", u32::from(!enable)),
        "no_copilot" => {
            let a = write_dword(ADV_KEY, "ShowCopilotButton", u32::from(!enable));
            let _ = write_dword(ADV_KEY, "TaskbarDa", u32::from(!enable));
            a
        }
        _ => false,
    };
    if ok {
        notify_shell_changed();
    }
    ok
}

fn notify_shell_changed() {
    unsafe {
        SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);
        let param = w("TraySettings");
        let mut res = 0usize;
        let _ = SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(0), LPARAM(param.as_ptr() as isize), SMTO_ABORTIFHUNG, 250, Some(&mut res));
    }
}

/// Check guarded tweaks against live Windows registry state; returns any tweaks reverted by Windows Update.
pub fn check_drift(guarded: &BTreeMap<String, bool>) -> Vec<(String, String, bool)> {
    let live = read_all();
    guarded
        .iter()
        .filter_map(|(id, &want)| {
            let cur = live.iter().find(|t| t.id == id.as_str())?;
            (cur.enabled != want).then(|| (cur.id.to_string(), cur.name.to_string(), want))
        })
        .collect()
}

/// Gracefully restart File Explorer (`explorer.exe`) without popping any console window.
pub fn restart_explorer() -> bool {
    let _ = std::process::Command::new("taskkill").args(["/F", "/IM", "explorer.exe"]).creation_flags(CREATE_NO_WINDOW).status();
    std::thread::sleep(std::time::Duration::from_millis(250));
    std::process::Command::new("explorer.exe").creation_flags(CREATE_NO_WINDOW).spawn().is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_all_tweaks_safely() {
        let all = read_all();
        assert_eq!(all.len(), TWEAKS.len());
        assert!(all.iter().any(|t| t.id == "classic_menu"));
        assert!(all.iter().any(|t| t.id == "show_ext"));
    }
}
