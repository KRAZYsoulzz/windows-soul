//! Battery, power modes and plans, screen brightness.
use crate::Post;
use std::sync::mpsc::{channel, Sender};
use windows::core::*;
use windows::Win32::Devices::Display::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::HMONITOR;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::System::Power::*;
use windows::Win32::System::IO::DeviceIoControl;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Battery {
    pub percent: u8,
    pub charging: bool,
    pub plugged: bool,
    pub saver: bool,
    pub minutes: Option<u32>,
}
pub fn battery() -> Option<Battery> {
    let mut s = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut s).ok()? };
    // 128: no battery; 255: unknown.
    (s.BatteryFlag & 128 == 0 && s.BatteryFlag != 255 && s.BatteryLifePercent <= 100).then_some(Battery {
        percent: s.BatteryLifePercent,
        charging: s.BatteryFlag & 8 != 0,
        plugged: s.ACLineStatus == 1,
        saver: s.SystemStatusFlag == 1,
        minutes: (s.BatteryLifeTime != u32::MAX).then_some(s.BatteryLifeTime / 60),
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Efficiency,
    Balanced,
    Performance,
}
const EFFICIENCY: GUID = GUID::from_u128(0x961cc777_2547_4f9d_8174_7d86181b8a7a);
const BETTER: GUID = GUID::from_u128(0x3af9b8d9_7c97_431d_ad78_34a8bfea439f);
const BEST: GUID = GUID::from_u128(0xded574b5_45a0_4f42_8737_46345c09c238);

fn powrprof(name: PCSTR) -> Option<unsafe extern "system" fn() -> isize> {
    unsafe { GetProcAddress(LoadLibraryExW(w!("powrprof.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?, name) }
}
/// The slider in Windows' power settings. `None` when the current plan has no modes.
pub fn mode() -> Option<Mode> {
    unsafe {
        let f: unsafe extern "system" fn(*mut GUID) -> u32 = std::mem::transmute(powrprof(s!("PowerGetEffectiveOverlayScheme"))?);
        let mut g = GUID::zeroed();
        (f(&mut g) == 0).then_some(match g {
            EFFICIENCY => Mode::Efficiency,
            BEST | BETTER => Mode::Performance,
            _ => Mode::Balanced,
        })
    }
}
pub fn set_mode(m: Mode) -> bool {
    unsafe {
        let Some(f) = powrprof(s!("PowerSetActiveOverlayScheme")) else { return false };
        // The id is passed by value; on 64-bit Windows that means a pointer to a copy.
        let f: unsafe extern "system" fn(GUID) -> u32 = std::mem::transmute(f);
        f(match m {
            Mode::Efficiency => EFFICIENCY,
            Mode::Balanced => GUID::zeroed(),
            Mode::Performance => BEST,
        }) == 0
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub id: u128,
    pub name: String,
    pub active: bool,
}
pub fn plans() -> Vec<Plan> {
    unsafe {
        let mut p = std::ptr::null_mut();
        let active = if PowerGetActiveScheme(None, &mut p).is_ok() && !p.is_null() {
            let g = *p;
            let _ = LocalFree(Some(HLOCAL(p as _)));
            g
        } else {
            GUID::zeroed()
        };
        let mut out = vec![];
        for i in 0.. {
            let (mut g, mut n) = (GUID::zeroed(), 16u32);
            if PowerEnumerate(None, None, None, ACCESS_SCHEME, i, Some(&mut g as *mut _ as _), &mut n).is_err() {
                break;
            }
            let (mut b, mut n) = ([0u16; 256], 512u32);
            if PowerReadFriendlyName(None, Some(&g), None, None, Some(b.as_mut_ptr() as _), &mut n).is_ok() {
                out.push(Plan { id: g.to_u128(), name: crate::util::text(&b), active: g == active });
            }
        }
        out
    }
}
pub fn set_plan(id: u128) -> bool {
    unsafe { PowerSetActiveScheme(None, Some(&GUID::from_u128(id))).is_ok() }
}

/// Keep the display and system awake ("Caffeine" mode) on the calling thread.
/// Automatically clears if `on` is false or when the process exits.
pub fn keep_awake(on: bool) -> bool {
    let flags = if on { ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED } else { ES_CONTINUOUS };
    unsafe { SetThreadExecutionState(flags) != EXECUTION_STATE(0) }
}

/// One screen whose brightness can be changed, 0–1.
#[derive(Clone, Debug, PartialEq)]
pub struct Screen {
    pub monitor: isize,
    pub level: f32,
}
#[derive(Clone, Copy, Debug)]
pub enum Cmd {
    Refresh,
    Set(isize, f32),
}

const QUERY: u32 = 0x23_0498;
const SET: u32 = 0x23_049C;
/// The laptop's own panel.
fn panel(set: Option<f32>) -> Option<f32> {
    unsafe {
        let h = CreateFileW(w!(r"\\.\LCD"), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, Default::default(), None).ok()?;
        let mut n = 0u32;
        let r = if let Some(v) = set {
            let b = [3u8, (v * 100.0).round() as u8, (v * 100.0).round() as u8];
            DeviceIoControl(h, SET, Some(b.as_ptr() as _), 3, None, 0, Some(&mut n), None).ok().map(|_| v)
        } else {
            let mut b = [0u8; 3];
            DeviceIoControl(h, QUERY, None, 0, Some(b.as_mut_ptr() as _), 3, Some(&mut n), None).ok().filter(|_| n == 3).map(|_| if b[0] == 1 { b[1] } else { b[2] } as f32 / 100.0)
        };
        let _ = CloseHandle(h);
        r
    }
}
/// A monitor on a cable, through DDC/CI. Each call takes tens of milliseconds.
fn external(m: isize, set: Option<f32>) -> Option<f32> {
    unsafe {
        let m = HMONITOR(m as _);
        let mut n = 0;
        GetNumberOfPhysicalMonitorsFromHMONITOR(m, &mut n).ok()?;
        let mut v = vec![PHYSICAL_MONITOR::default(); n as usize];
        GetPhysicalMonitorsFromHMONITOR(m, &mut v).ok()?;
        let mut out = None;
        for p in &v {
            let h = p.hPhysicalMonitor;
            let (mut lo, mut now, mut hi) = (0, 0, 0);
            if GetMonitorBrightness(h, &mut lo, &mut now, &mut hi) != 0 && hi > lo {
                out = Some((now.saturating_sub(lo)) as f32 / (hi - lo) as f32);
                if let Some(x) = set {
                    SetMonitorBrightness(h, lo + ((hi - lo) as f32 * x).round() as u32);
                    out = set;
                }
            }
        }
        let _ = DestroyPhysicalMonitors(&v);
        out
    }
}

fn refresh_screens<FExt>(monitors: &[(isize, bool)], own_panel: Option<f32>, mut read_external: FExt) -> (Vec<Screen>, Option<isize>)
where
    FExt: FnMut(isize) -> Option<f32>,
{
    let single = monitors.len() == 1;
    let mut panel_monitor = None;
    let screens = monitors
        .iter()
        .filter_map(|&(id, primary)| {
            if let Some(level) = read_external(id) {
                Some(Screen { monitor: id, level })
            } else if panel_monitor.is_none() && (primary || single) {
                own_panel.map(|level| {
                    panel_monitor = Some(id);
                    Screen { monitor: id, level }
                })
            } else {
                None
            }
        })
        .collect();
    (screens, panel_monitor)
}

fn apply_brightness<FPanel, FExt>(screens: &mut [Screen], panel_monitor: Option<isize>, monitor: isize, level: f32, mut set_panel: FPanel, mut set_external: FExt) -> bool
where
    FPanel: FnMut(f32) -> Option<f32>,
    FExt: FnMut(isize, f32) -> Option<f32>,
{
    let ok = if panel_monitor == Some(monitor) { set_panel(level).is_some() } else { set_external(monitor, level).is_some() };
    if ok {
        if let Some(s) = screens.iter_mut().find(|s| s.monitor == monitor) {
            s.level = level;
        }
    }
    ok
}

pub fn brightness(post: Post<Vec<Screen>>) -> Sender<Cmd> {
    let (tx, rx) = channel::<Cmd>();
    crate::util::thread("brightness", move || {
        let mut screens: Vec<Screen> = vec![];
        let mut panel_monitor: Option<isize> = None;
        while let Ok(first) = rx.recv() {
            // A dragged slider sends many values; only the last one for each screen matters.
            let (mut look, mut set) = (false, vec![]);
            for c in std::iter::once(first).chain(rx.try_iter()) {
                match c {
                    Cmd::Refresh => look = true,
                    Cmd::Set(m, v) => {
                        set.retain(|s: &(isize, f32)| s.0 != m);
                        set.push((m, v.clamp(0.0, 1.0)));
                    }
                }
            }
            for (m, v) in set {
                apply_brightness(&mut screens, panel_monitor, m, v, |val| panel(Some(val)), |mon, val| external(mon, Some(val)));
            }
            if look {
                let all = crate::util::monitors();
                let own = panel(None);
                let mon_list: Vec<(isize, bool)> = all.iter().map(|m| (m.id, m.primary)).collect();
                let (next_screens, next_panel) = refresh_screens(&mon_list, own, |id| external(id, None));
                screens = next_screens;
                panel_monitor = next_panel;
                post(screens.clone());
            }
        }
    });
    tx
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn external_monitor_error_does_not_fallback_to_panel() {
        // Monitor 1 = laptop primary panel (no DDC/CI), Monitor 2 = external display (DDC/CI).
        let (mut screens, panel_id) = refresh_screens(&[(1, true), (2, false)], Some(0.8), |id| if id == 2 { Some(0.5) } else { None });
        assert_eq!(panel_id, Some(1));
        assert_eq!(screens, vec![Screen { monitor: 1, level: 0.8 }, Screen { monitor: 2, level: 0.5 }]);

        // External DDC/CI write fails: must NOT call panel().
        let mut panel_called = false;
        let ok = apply_brightness(
            &mut screens,
            panel_id,
            2,
            0.3,
            |_| {
                panel_called = true;
                Some(0.3)
            },
            |_, _| None,
        );
        assert!(!ok);
        assert!(!panel_called);
        assert_eq!(screens[0].level, 0.8);
        assert_eq!(screens[1].level, 0.5);

        // Panel write calls panel() and never external().
        let mut ext_called = false;
        let ok = apply_brightness(&mut screens, panel_id, 1, 0.6, Some, |_, _| {
            ext_called = true;
            Some(0.6)
        });
        assert!(ok);
        assert!(!ext_called);
        assert_eq!(screens[0].level, 0.6);
        assert_eq!(screens[1].level, 0.5);
    }

    #[test]
    fn desktop_without_panel_never_calls_panel() {
        let (mut screens, panel_id) = refresh_screens(&[(10, true)], None, |_| Some(0.7));
        assert_eq!(panel_id, None);
        let mut panel_called = false;
        let ok = apply_brightness(
            &mut screens,
            panel_id,
            10,
            0.4,
            |_| {
                panel_called = true;
                Some(0.4)
            },
            |_, _| None,
        );
        assert!(!ok);
        assert!(!panel_called);
        assert_eq!(screens[0].level, 0.7);
    }
}
