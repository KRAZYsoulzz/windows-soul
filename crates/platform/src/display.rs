//! Native Windows 11 display control: per-monitor refresh rate, HDR toggle, and Night Light.
use windows::core::{BOOL, PCWSTR, PWSTR};
use windows::Win32::Devices::Display::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::WindowsAndMessaging::MONITORINFOF_PRIMARY;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MonitorInput {
    pub code: u8,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DisplayInfo {
    pub monitor: isize,
    pub device: String,
    pub name: String,
    pub primary: bool,
    pub width: u32,
    pub height: u32,
    pub hz: u32,
    pub rates: Vec<u32>,
    pub hdr_supported: bool,
    pub hdr_enabled: bool,
    pub adapter_low: u32,
    pub adapter_high: i32,
    pub target_id: u32,
    /// Current DDC/CI VCP 0x60 input source code (if supported by the monitor).
    pub current_input: Option<u8>,
    /// Available DDC/CI input sources (e.g. DP 1, HDMI 1, USB-C).
    pub inputs: Vec<MonitorInput>,
}

struct TargetMeta {
    name: String,
    hdr_supported: bool,
    hdr_enabled: bool,
    adapter_low: u32,
    adapter_high: i32,
    target_id: u32,
}

/// Map GDI device names (`\\.\DISPLAY1`) to friendly display names and HDR state via DisplayConfig.
fn query_targets() -> std::collections::HashMap<String, TargetMeta> {
    let mut map = std::collections::HashMap::new();
    unsafe {
        let (mut paths_n, mut modes_n) = (0u32, 0u32);
        if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut paths_n, &mut modes_n) != ERROR_SUCCESS || paths_n == 0 {
            return map;
        }
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); paths_n as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); modes_n as usize];
        if QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &mut paths_n, paths.as_mut_ptr(), &mut modes_n, modes.as_mut_ptr(), None) != ERROR_SUCCESS {
            return map;
        }
        for path in paths.iter().take(paths_n as usize) {
            let mut src = DISPLAYCONFIG_SOURCE_DEVICE_NAME::default();
            src.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME;
            src.header.size = size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32;
            src.header.adapterId = path.sourceInfo.adapterId;
            src.header.id = path.sourceInfo.id;
            if DisplayConfigGetDeviceInfo(&mut src.header) != 0 {
                continue;
            }
            let dev = crate::util::text(&src.viewGdiDeviceName);
            if dev.is_empty() {
                continue;
            }
            let mut tgt = DISPLAYCONFIG_TARGET_DEVICE_NAME::default();
            tgt.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME;
            tgt.header.size = size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32;
            tgt.header.adapterId = path.targetInfo.adapterId;
            tgt.header.id = path.targetInfo.id;
            let friendly = if DisplayConfigGetDeviceInfo(&mut tgt.header) == 0 { crate::util::text(&tgt.monitorFriendlyDeviceName) } else { String::new() };

            let mut color = DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO::default();
            color.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO;
            color.header.size = size_of::<DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO>() as u32;
            color.header.adapterId = path.targetInfo.adapterId;
            color.header.id = path.targetInfo.id;
            let (hdr_supported, hdr_enabled) = if DisplayConfigGetDeviceInfo(&mut color.header) == 0 {
                let bits = color.Anonymous.value;
                ((bits & 1) != 0, (bits & 2) != 0)
            } else {
                (false, false)
            };

            map.insert(
                dev,
                TargetMeta {
                    name: friendly,
                    hdr_supported,
                    hdr_enabled,
                    adapter_low: path.targetInfo.adapterId.LowPart,
                    adapter_high: path.targetInfo.adapterId.HighPart,
                    target_id: path.targetInfo.id,
                },
            );
        }
    }
    map
}

pub fn list_displays() -> Vec<DisplayInfo> {
    let targets = query_targets();
    let mut raw: Vec<(isize, String, bool)> = vec![];
    unsafe extern "system" fn cb(m: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
        unsafe {
            let out = &mut *(data.0 as *mut Vec<(isize, String, bool)>);
            let mut info = MONITORINFOEXW::default();
            info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
            if GetMonitorInfoW(m, &mut info.monitorInfo as *mut _ as *mut _).as_bool() {
                let dev = crate::util::text(&info.szDevice);
                let primary = (info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY) != 0;
                out.push((m.0 as isize, dev, primary));
            }
            TRUE
        }
    }
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(cb), LPARAM(&mut raw as *mut _ as isize));
    }
    let mut out = vec![];
    for (idx, (monitor, device, primary)) in raw.into_iter().enumerate() {
        let wide: Vec<u16> = device.encode_utf16().chain([0]).collect();
        let mut cur = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
        let ok = unsafe { EnumDisplaySettingsExW(PCWSTR(wide.as_ptr()), ENUM_CURRENT_SETTINGS, &mut cur, Default::default()).as_bool() };
        if !ok {
            continue;
        }
        let (width, height, hz) = (cur.dmPelsWidth, cur.dmPelsHeight, cur.dmDisplayFrequency);
        let mut rates = vec![hz];
        let mut i = 0u32;
        loop {
            let mut mode = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
            if !unsafe { EnumDisplaySettingsExW(PCWSTR(wide.as_ptr()), ENUM_DISPLAY_SETTINGS_MODE(i), &mut mode, Default::default()).as_bool() } {
                break;
            }
            i += 1;
            if mode.dmPelsWidth == width && mode.dmPelsHeight == height && mode.dmDisplayFrequency >= 48 && !rates.contains(&mode.dmDisplayFrequency) {
                rates.push(mode.dmDisplayFrequency);
            }
        }
        rates.sort_unstable();
        let meta = targets.get(&device);
        let name = meta.map(|m| m.name.trim()).filter(|s| !s.is_empty()).map(|s| s.to_string()).unwrap_or_else(|| format!("Display {}", idx + 1));
        let (current_input, inputs) = query_ddc_inputs(monitor);
        out.push(DisplayInfo {
            monitor,
            device,
            name,
            primary,
            width,
            height,
            hz,
            rates,
            hdr_supported: meta.is_some_and(|m| m.hdr_supported),
            hdr_enabled: meta.is_some_and(|m| m.hdr_enabled),
            adapter_low: meta.map_or(0, |m| m.adapter_low),
            adapter_high: meta.map_or(0, |m| m.adapter_high),
            target_id: meta.map_or(0, |m| m.target_id),
            current_input,
            inputs,
        });
    }
    out.sort_by_key(|d| (!d.primary, d.device.clone()));
    out
}

pub fn set_refresh_rate(device: &str, hz: u32) -> bool {
    let wide: Vec<u16> = device.encode_utf16().chain([0]).collect();
    unsafe {
        let mut dm = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
        if !EnumDisplaySettingsExW(PCWSTR(wide.as_ptr()), ENUM_CURRENT_SETTINGS, &mut dm, Default::default()).as_bool() {
            return false;
        }
        dm.dmDisplayFrequency = hz;
        dm.dmFields = DM_DISPLAYFREQUENCY;
        ChangeDisplaySettingsExW(PCWSTR(wide.as_ptr()), Some(&dm), None, CDS_UPDATEREGISTRY, None) == DISP_CHANGE_SUCCESSFUL
    }
}

pub fn set_hdr(adapter_low: u32, adapter_high: i32, target_id: u32, enable: bool) -> bool {
    let mut req = DISPLAYCONFIG_SET_ADVANCED_COLOR_STATE::default();
    req.header.r#type = DISPLAYCONFIG_DEVICE_INFO_SET_ADVANCED_COLOR_STATE;
    req.header.size = size_of::<DISPLAYCONFIG_SET_ADVANCED_COLOR_STATE>() as u32;
    req.header.adapterId = LUID { LowPart: adapter_low, HighPart: adapter_high };
    req.header.id = target_id;
    req.Anonymous.value = u32::from(enable);
    unsafe { DisplayConfigSetDeviceInfo(&req.header) == 0 }
}

const NIGHT_LIGHT_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\CloudStore\Store\DefaultAccount\Current\default$windows.data.bluelightreduction.bluelightreductionstate\windows.data.bluelightreduction.bluelightreductionstate";

fn decode_night_light(data: &[u8]) -> Option<bool> {
    if data.len() < 20 {
        return None;
    }
    Some(data.get(18) == Some(&0x15))
}

fn toggle_night_light_blob(data: &[u8], enable: bool) -> Option<Vec<u8>> {
    let currently_on = decode_night_light(data)?;
    if currently_on == enable {
        return Some(data.to_vec());
    }
    let mut out = if enable {
        let mut v = Vec::with_capacity(data.len() + 2);
        v.extend_from_slice(&data[..18]);
        v.push(0x15);
        v.push(data[19]);
        v.extend_from_slice(&[0x43, 0x42, 0x01, 0x10, 0x00]);
        if data.len() > 23 {
            v.extend_from_slice(&data[23..]);
        }
        v
    } else {
        let mut v = Vec::with_capacity(data.len().saturating_sub(2));
        v.extend_from_slice(&data[..18]);
        v.push(0x13);
        v.push(data[19]);
        if data.len() > 25 {
            v.extend_from_slice(&data[20..23]);
            v.extend_from_slice(&data[25..]);
        } else if data.len() > 20 {
            v.extend_from_slice(&data[20..]);
        }
        v
    };
    // Increment the Windows CloudStore timestamp bytes (10..15) so ShellExperienceHost notices the flip.
    for b in out.iter_mut().skip(10).take(5) {
        if *b != 0xff {
            *b = b.wrapping_add(1);
            break;
        }
    }
    Some(out)
}

pub fn night_light_enabled() -> Option<bool> {
    let sub: Vec<u16> = NIGHT_LIGHT_SUBKEY.encode_utf16().chain([0]).collect();
    let val: Vec<u16> = "Data".encode_utf16().chain([0]).collect();
    unsafe {
        let mut h = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(sub.as_ptr()), Some(0), KEY_READ, &mut h) != ERROR_SUCCESS {
            return None;
        }
        let mut n = 0u32;
        let ok = RegQueryValueExW(h, PCWSTR(val.as_ptr()), None, None, None, Some(&mut n)) == ERROR_SUCCESS && (20..=4096).contains(&n);
        let out = if ok {
            let mut buf = vec![0u8; n as usize];
            if RegQueryValueExW(h, PCWSTR(val.as_ptr()), None, None, Some(buf.as_mut_ptr()), Some(&mut n)) == ERROR_SUCCESS {
                decode_night_light(&buf[..n as usize])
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

pub fn set_night_light(enable: bool) -> bool {
    let sub: Vec<u16> = NIGHT_LIGHT_SUBKEY.encode_utf16().chain([0]).collect();
    let val: Vec<u16> = "Data".encode_utf16().chain([0]).collect();
    unsafe {
        let mut h = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(sub.as_ptr()), Some(0), KEY_READ | KEY_WRITE, &mut h) != ERROR_SUCCESS {
            return false;
        }
        let mut n = 0u32;
        let mut ok = false;
        if RegQueryValueExW(h, PCWSTR(val.as_ptr()), None, None, None, Some(&mut n)) == ERROR_SUCCESS && (20..=4096).contains(&n) {
            let mut buf = vec![0u8; n as usize];
            if RegQueryValueExW(h, PCWSTR(val.as_ptr()), None, None, Some(buf.as_mut_ptr()), Some(&mut n)) == ERROR_SUCCESS {
                if let Some(next) = toggle_night_light_blob(&buf[..n as usize], enable) {
                    ok = RegSetValueExW(h, PCWSTR(val.as_ptr()), Some(0), REG_BINARY, Some(&next)) == ERROR_SUCCESS;
                }
            }
        }
        let _ = RegCloseKey(h);
        let _ = PWSTR::null();
        ok
    }
}

/// Standard VESA MCCS VCP `0x60` (Input Source) label.
pub fn input_label(code: u8) -> String {
    match code {
        0x01 => "VGA 1".into(),
        0x02 => "VGA 2".into(),
        0x03 => "DVI 1".into(),
        0x04 => "DVI 2".into(),
        0x0F => "DP 1".into(),
        0x10 => "DP 2".into(),
        0x11 => "HDMI 1".into(),
        0x12 => "HDMI 2".into(),
        0x13 => "HDMI 3".into(),
        0x14 => "HDMI 4".into(),
        0x1B => "USB-C".into(),
        other => format!("In 0x{other:02X}"),
    }
}

/// Parse VCP `60(...)` input list from a monitor's DDC/CI capabilities string.
pub fn parse_vcp60_inputs(caps: &str) -> Vec<MonitorInput> {
    let lower = caps.to_ascii_lowercase();
    let Some(vcp_idx) = lower.find("vcp(") else { return vec![] };
    let rest = &lower[vcp_idx + 4..];
    // Find standalone "60(" token inside vcp(...)
    let bytes = rest.as_bytes();
    let mut i = 0;
    let mut found = None;
    while i + 3 <= bytes.len() {
        if &bytes[i..i + 3] == b"60(" && (i == 0 || matches!(bytes[i - 1], b' ' | b'(' | b')')) {
            if let Some(end) = rest[i + 3..].find(')') {
                found = Some(&rest[i + 3..i + 3 + end]);
                break;
            }
        }
        i += 1;
    }
    let Some(inner) = found else { return vec![] };
    let mut out = Vec::new();
    for tok in inner.split_whitespace() {
        if let Ok(code) = u8::from_str_radix(tok, 16) {
            if !out.iter().any(|m: &MonitorInput| m.code == code) {
                out.push(MonitorInput { code, name: input_label(code) });
            }
        }
    }
    out
}

fn query_ddc_inputs(monitor: isize) -> (Option<u8>, Vec<MonitorInput>) {
    unsafe {
        let m = HMONITOR(monitor as _);
        let mut n = 0u32;
        if GetNumberOfPhysicalMonitorsFromHMONITOR(m, &mut n).is_err() || n == 0 {
            return (None, vec![]);
        }
        let mut v = vec![PHYSICAL_MONITOR::default(); n as usize];
        if GetPhysicalMonitorsFromHMONITOR(m, &mut v).is_err() {
            return (None, vec![]);
        }
        let mut current = None;
        let mut inputs = Vec::new();
        for p in &v {
            let h = p.hPhysicalMonitor;
            let (mut val, mut max) = (0u32, 0u32);
            if GetVCPFeatureAndVCPFeatureReply(h, 0x60, None, &mut val, Some(&mut max)) != 0 {
                current = Some((val & 0xFF) as u8);
            }
            let mut len = 0u32;
            if GetCapabilitiesStringLength(h, &mut len) != 0 && (8..=4096).contains(&len) {
                let mut buf = vec![0u8; len as usize];
                if CapabilitiesRequestAndCapabilitiesReply(h, &mut buf) != 0 {
                    let s = String::from_utf8_lossy(&buf);
                    inputs = parse_vcp60_inputs(&s);
                }
            }
            if current.is_some() || !inputs.is_empty() {
                break;
            }
        }
        let _ = DestroyPhysicalMonitors(&v);
        if inputs.is_empty() {
            if let Some(cur) = current {
                // Monitor answers VCP 0x60 without advertising capabilities string: offer standard DP/HDMI choices.
                for code in [0x0Fu8, 0x10, 0x11, 0x12, 0x1B] {
                    inputs.push(MonitorInput { code, name: input_label(code) });
                }
                if !inputs.iter().any(|i| i.code == cur) {
                    inputs.insert(0, MonitorInput { code: cur, name: input_label(cur) });
                }
            }
        }
        (current, inputs)
    }
}

/// Switch a monitor's active video input (e.g. HDMI 1 / DisplayPort 1) via DDC/CI VCP 0x60.
pub fn set_input(monitor: isize, code: u8) -> bool {
    unsafe {
        let m = HMONITOR(monitor as _);
        let mut n = 0u32;
        if GetNumberOfPhysicalMonitorsFromHMONITOR(m, &mut n).is_err() || n == 0 {
            return false;
        }
        let mut v = vec![PHYSICAL_MONITOR::default(); n as usize];
        if GetPhysicalMonitorsFromHMONITOR(m, &mut v).is_err() {
            return false;
        }
        let mut ok = false;
        for p in &v {
            if SetVCPFeature(p.hPhysicalMonitor, 0x60, code as u32) != 0 {
                ok = true;
                break;
            }
        }
        let _ = DestroyPhysicalMonitors(&v);
        ok
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_vcp60_monitor_inputs() {
        let caps = "(prot(monitor)type(lcd)model(PG27)vcp(02 10 12 60(0F 11 12 1B) 62))";
        let got = parse_vcp60_inputs(caps);
        assert_eq!(got.len(), 4);
        assert_eq!(got[0].name, "DP 1");
        assert_eq!(got[1].name, "HDMI 1");
        assert_eq!(got[3].name, "USB-C");
    }
    #[test]
    fn night_light_blob_round_trips() {
        let mut off = vec![0u8; 41];
        off[10] = 0x20;
        off[18] = 0x13;
        off[19] = 0x01;
        off[20..23].copy_from_slice(&[0x43, 0x42, 0x01]);
        assert_eq!(decode_night_light(&off), Some(false));
        let on = toggle_night_light_blob(&off, true).unwrap();
        assert_eq!(decode_night_light(&on), Some(true));
        assert_eq!(on.len(), off.len() + 2);
        assert_eq!(on[10], 0x21);
        let back = toggle_night_light_blob(&on, false).unwrap();
        assert_eq!(decode_night_light(&back), Some(false));
        assert_eq!(back.len(), off.len());
    }
}
