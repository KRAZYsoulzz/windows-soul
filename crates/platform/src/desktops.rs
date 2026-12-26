//! Native Windows 11 Virtual Desktops awareness and safe switching.
use windows::core::PCWSTR;
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DesktopState {
    pub count: usize,
    pub current: usize,
    pub names: Vec<String>,
}

fn format_guid(b: &[u8]) -> Option<String> {
    if b.len() != 16 {
        return None;
    }
    let d1 = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
    let d2 = u16::from_le_bytes([b[4], b[5]]);
    let d3 = u16::from_le_bytes([b[6], b[7]]);
    Some(format!(
        "{{{:08X}-{:04X}-{:04X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}}}",
        d1, d2, d3, b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]
    ))
}

fn read_reg_bytes(h: HKEY, name: &str) -> Option<Vec<u8>> {
    let w: Vec<u16> = name.encode_utf16().chain([0]).collect();
    unsafe {
        let mut n = 0u32;
        if RegQueryValueExW(h, PCWSTR(w.as_ptr()), None, None, None, Some(&mut n)) != ERROR_SUCCESS || n == 0 || n > 8192 {
            return None;
        }
        let mut buf = vec![0u8; n as usize];
        if RegQueryValueExW(h, PCWSTR(w.as_ptr()), None, None, Some(buf.as_mut_ptr()), Some(&mut n)) == ERROR_SUCCESS {
            buf.truncate(n as usize);
            Some(buf)
        } else {
            None
        }
    }
}

fn read_desktop_name(root: HKEY, guid: &str) -> Option<String> {
    let sub: Vec<u16> = format!("Desktops\\{guid}").encode_utf16().chain([0]).collect();
    let val: Vec<u16> = "Name".encode_utf16().chain([0]).collect();
    unsafe {
        let mut h = HKEY::default();
        if RegOpenKeyExW(root, PCWSTR(sub.as_ptr()), Some(0), KEY_READ, &mut h) != ERROR_SUCCESS {
            return None;
        }
        let mut n = 0u32;
        let out = if RegQueryValueExW(h, PCWSTR(val.as_ptr()), None, None, None, Some(&mut n)) == ERROR_SUCCESS && (2..=1024).contains(&n) {
            let mut buf = vec![0u16; (n as usize).div_ceil(2)];
            if RegQueryValueExW(h, PCWSTR(val.as_ptr()), None, None, Some(buf.as_mut_ptr() as _), Some(&mut n)) == ERROR_SUCCESS {
                let s = crate::util::text(&buf);
                (!s.is_empty()).then_some(s)
            } else {
                None
            }
        } else {
            None
        };
        let _ = RegCloseKey(h);
        out
    }
}

/// Inspect active Windows 11 virtual desktops cleanly via the Explorer registry state.
pub fn state() -> DesktopState {
    let sub: Vec<u16> = r"Software\Microsoft\Windows\CurrentVersion\Explorer\VirtualDesktops".encode_utf16().chain([0]).collect();
    unsafe {
        let mut h = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(sub.as_ptr()), Some(0), KEY_READ, &mut h) != ERROR_SUCCESS {
            return DesktopState { count: 1, current: 0, names: vec!["Desktop 1".into()] };
        }
        let ids = read_reg_bytes(h, "VirtualDesktopIDs").unwrap_or_default();
        let cur = read_reg_bytes(h, "CurrentVirtualDesktop");
        let count = (ids.len() / 16).max(1);
        let mut current = 0usize;
        let mut names = Vec::with_capacity(count);
        for (i, chunk) in ids.as_chunks::<16>().0.iter().enumerate() {
            if cur.as_deref() == Some(chunk.as_slice()) {
                current = i;
            }
            let name = format_guid(chunk).and_then(|g| read_desktop_name(h, &g)).unwrap_or_else(|| format!("Desktop {}", i + 1));
            names.push(name);
        }
        if names.is_empty() {
            names.push("Desktop 1".into());
        }
        let _ = RegCloseKey(h);
        DesktopState { count, current, names }
    }
}

pub fn prev() {
    crate::keys::send_combo(&[VK_LWIN, VK_CONTROL], VK_LEFT);
}
pub fn next() {
    crate::keys::send_combo(&[VK_LWIN, VK_CONTROL], VK_RIGHT);
}
pub fn create_new() {
    crate::keys::send_combo(&[VK_LWIN, VK_CONTROL], VK_D);
}
pub fn close_current() {
    crate::keys::send_combo(&[VK_LWIN, VK_CONTROL], VK_F4);
}
pub fn switch_to(current: usize, target: usize) {
    if target > current {
        for _ in 0..(target - current).min(12) {
            next();
        }
    } else if current > target {
        for _ in 0..(current - target).min(12) {
            prev();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn formats_desktop_guid() {
        let raw = [0x78, 0x56, 0x34, 0x12, 0xbc, 0x9a, 0xf0, 0xde, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88];
        assert_eq!(format_guid(&raw).as_deref(), Some("{12345678-9ABC-DEF0-1122-334455667788}"));
        assert_eq!(format_guid(&[0; 4]), None);
    }
}
