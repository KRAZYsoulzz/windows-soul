//! Notifications that other apps show, plus bidirectional Windows Focus Assist sync.
#![allow(non_snake_case)] // for `INotificationActivationCallback`, whose names are not ours
use crate::sqlite::Db;
use crate::Post;
use soul_core::config::FocusProfile;
use soul_core::toast::{self, face, lines, valid_protocol_uri, Action, Activation, Face, Input};
use std::collections::HashSet;
use std::ffi::{c_void, CStr};
use std::path::Path;
use std::ptr::null;
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::time::Duration;
use windows::core::*;
use windows::Win32::System::Com::{CLSIDFromString, CoCreateInstance, CLSCTX_ALL};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::Registry::{HKEY_CLASSES_ROOT, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::UI::Notifications::Management::*;
use windows::UI::Notifications::*;

/// Windows Focus Assist level exposed by `WNF_SHEL_QUIETHOURS_ACTIVE_PROFILE_CHANGED`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FocusLevel {
    Off,
    PriorityOnly,
    AlarmsOnly,
}

impl FocusLevel {
    pub fn from_u32(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::Off),
            1 => Some(Self::PriorityOnly),
            2 => Some(Self::AlarmsOnly),
            _ => None,
        }
    }
    pub fn as_u32(self) -> u32 {
        match self {
            Self::Off => 0,
            Self::PriorityOnly => 1,
            Self::AlarmsOnly => 2,
        }
    }
}

impl From<FocusProfile> for FocusLevel {
    fn from(p: FocusProfile) -> Self {
        match p {
            FocusProfile::PriorityOnly => Self::PriorityOnly,
            FocusProfile::AlarmsOnly => Self::AlarmsOnly,
        }
    }
}

/// Live Windows Focus Assist synchronization status.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FocusSync {
    #[default]
    Unknown,
    Synced(FocusLevel),
    Unavailable,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub id: u32,
    pub app: String,
    pub aumid: String,
    pub title: String,
    pub body: String,
    /// Seconds since 1970, UTC.
    pub at: i64,
    pub face: Option<Face>,
    pub actions: Vec<Action>,
    pub inputs: Vec<Input>,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// Windows does not let us read them.
    Denied,
    /// Everything there is, and which of it is new.
    All(Vec<Note>, Vec<u32>),
    /// Live Windows Focus Assist state (from WNF).
    FocusAssist { status: FocusSync, external: bool },
    /// COM activation was unavailable or denied (e.g. packaged UWP app); UI should focus the sender app.
    FallbackFocus { aumid: String, app: String },
}
#[derive(Clone, Debug)]
pub enum Cmd {
    Look,
    Remove(u32),
    Clear,
    SetFocusAssist(FocusLevel),
    Invoke { id: u32, aumid: String, app: String, arguments: String, activation: Activation, inputs: Vec<(String, String)> },
}

/// `WNF_SHEL_QUIETHOURS_ACTIVE_PROFILE_CHANGED` state name.
const WNF_QUIET_HOURS: [u32; 2] = [0xA3BF1C75, 0x0D83063E];

type NtQueryWnfStateDataFn = unsafe extern "system" fn(*const [u32; 2], *const c_void, *const c_void, *mut u32, *mut c_void, *mut u32) -> i32;
type NtUpdateWnfStateDataFn = unsafe extern "system" fn(*const [u32; 2], *const c_void, u32, *const c_void, *const c_void, u32, u32) -> i32;

struct WnfFocusAssist {
    query_fn: NtQueryWnfStateDataFn,
    update_fn: NtUpdateWnfStateDataFn,
}

impl WnfFocusAssist {
    fn open() -> Option<Self> {
        unsafe {
            let ntdll = GetModuleHandleW(w!("ntdll.dll")).ok()?;
            let q = GetProcAddress(ntdll, s!("NtQueryWnfStateData"))?;
            let u = GetProcAddress(ntdll, s!("NtUpdateWnfStateData"))?;
            Some(Self {
                query_fn: std::mem::transmute::<unsafe extern "system" fn() -> isize, NtQueryWnfStateDataFn>(q),
                update_fn: std::mem::transmute::<unsafe extern "system" fn() -> isize, NtUpdateWnfStateDataFn>(u),
            })
        }
    }
    fn query(&self) -> Option<(FocusLevel, u32)> {
        let (mut stamp, mut profile, mut size) = (0u32, 0u32, 4u32);
        let status = unsafe { (self.query_fn)(&WNF_QUIET_HOURS, null(), null(), &mut stamp, &mut profile as *mut u32 as *mut c_void, &mut size) };
        if status != 0 {
            return None;
        }
        if size == 0 {
            return Some((FocusLevel::Off, stamp));
        }
        if size >= 4 {
            return FocusLevel::from_u32(profile).map(|l| (l, stamp));
        }
        None
    }
    fn set(&self, level: FocusLevel) -> bool {
        let val = level.as_u32();
        let status = unsafe { (self.update_fn)(&WNF_QUIET_HOURS, &val as *const u32 as *const c_void, 4, null(), null(), 0, 0) };
        status == 0
    }
}

#[repr(C)]
struct NotificationUserInputData {
    key: PCWSTR,
    value: PCWSTR,
}

#[interface("53E31837-6600-4A81-9395-75CFFE746F94")]
unsafe trait INotificationActivationCallback: IUnknown {
    fn Activate(&self, app_user_model_id: PCWSTR, invoked_args: PCWSTR, data: *const NotificationUserInputData, count: u32) -> HRESULT;
}

fn resolve_activator_clsid(aumid: &str) -> Option<GUID> {
    let aumid = aumid.trim();
    if aumid.is_empty() {
        return None;
    }
    let classes_path = format!(r"SOFTWARE\Classes\AppUserModelId\{aumid}");
    let hkcr_path = format!(r"AppUserModelId\{aumid}");
    let raw = crate::util::reg_text(HKEY_CURRENT_USER, &classes_path, "CustomActivator")
        .or_else(|| crate::util::reg_text(HKEY_LOCAL_MACHINE, &classes_path, "CustomActivator"))
        .or_else(|| crate::util::reg_text(HKEY_CLASSES_ROOT, &hkcr_path, "CustomActivator"))?;
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    unsafe { CLSIDFromString(&HSTRING::from(raw)).ok() }
}

fn activate_com(aumid: &str, arguments: &str, inputs: &[(String, String)]) -> bool {
    let Some(clsid) = resolve_activator_clsid(aumid) else { return false };
    let Ok(cb) = (unsafe { CoCreateInstance::<_, INotificationActivationCallback>(&clsid, None, CLSCTX_ALL) }) else { return false };
    let aumid_h = HSTRING::from(aumid);
    let args_h = HSTRING::from(arguments);
    let owned: Vec<(HSTRING, HSTRING)> = inputs.iter().map(|(k, v)| (HSTRING::from(k), HSTRING::from(v))).collect();
    let data: Vec<NotificationUserInputData> = owned.iter().map(|(k, v)| NotificationUserInputData { key: PCWSTR(k.as_ptr()), value: PCWSTR(v.as_ptr()) }).collect();
    let ptr = if data.is_empty() { null() } else { data.as_ptr() };
    unsafe { cb.Activate(PCWSTR(aumid_h.as_ptr()), PCWSTR(args_h.as_ptr()), ptr, data.len() as u32) }.is_ok()
}

fn invoke_action(post: &Post<Event>, aumid: String, app: String, arguments: String, activation: Activation, inputs: Vec<(String, String)>) {
    match activation {
        Activation::System => {}
        Activation::Protocol => {
            if let Some(uri) = valid_protocol_uri(&arguments) {
                unsafe {
                    let _ = ShellExecuteW(None, w!("open"), &HSTRING::from(uri), None, None, SW_SHOWNORMAL);
                }
            }
        }
        Activation::Foreground | Activation::Background => {
            if !activate_com(&aumid, &arguments, &inputs) && !aumid.is_empty() {
                post(Event::FallbackFocus { aumid, app });
            }
        }
    }
}

fn note_from_row(id: u32, xml: &str, sender: &str, at: &str, known: &[Note]) -> Note {
    let mut lines = lines(xml);
    let title = if lines.is_empty() { String::new() } else { lines.remove(0) };
    let parsed = toast::actions(xml);
    Note {
        id,
        app: known.iter().find(|n| n.aumid == sender).map_or_else(|| crate::apps::sender_name(sender), |n| n.app.clone()),
        aumid: sender.to_string(),
        title,
        body: lines.join("\n"),
        at: at.parse::<i64>().unwrap_or(0) / 10_000_000 - 11_644_473_600,
        face: face(xml),
        actions: parsed.buttons,
        inputs: parsed.inputs,
    }
}

fn wpn_db() -> Option<Db> {
    let dir = std::env::var_os("LOCALAPPDATA")?;
    Db::open(&Path::new(&dir).join(r"Microsoft\Windows\Notifications\wpndatabase.db"))
}

/// Read them from the list that Windows itself keeps. The official way to the words of a notification brings
/// some builds of Windows 11 down, along with whoever asked, as soon as there are three of them. It also leaves
/// out the pictures. `None` when the list cannot be read or looks different than expected. `known` are those
/// from the last time.
fn read(ids: &[u32], known: &[Note]) -> Option<Vec<Note>> {
    const ONE: &CStr = c"SELECT n.Payload, h.PrimaryId, n.ArrivalTime FROM Notification n JOIN NotificationHandler h ON h.RecordId = n.HandlerId WHERE n.Id = ?1 ORDER BY n.ArrivalTime DESC LIMIT 1";
    let db = wpn_db()?;
    let mut out = vec![];
    for id in ids {
        let Some([xml, sender, at]) = db.rows(ONE, *id as i64)?.pop().and_then(|r| <[String; 3]>::try_from(r).ok()) else { continue };
        out.push(note_from_row(*id, &xml, &sender, &at, known));
    }
    Some(out)
}

/// Read active toast notifications directly from `wpndatabase.db` (fallback when `UserNotificationListener`
/// is unavailable or denied, e.g. unpackaged `.exe` builds).
fn read_toasts_from(db: &Db, known: &[Note]) -> Option<Vec<Note>> {
    const ALL_TOASTS: &CStr = c"SELECT n.Id, n.Payload, h.PrimaryId, n.ArrivalTime FROM Notification n JOIN NotificationHandler h ON h.RecordId = n.HandlerId WHERE LOWER(n.Type) = 'toast' ORDER BY n.ArrivalTime DESC LIMIT 100";
    let mut out = vec![];
    for row in db.rows(ALL_TOASTS, 0)? {
        let Ok([id, xml, sender, at]) = <[String; 4]>::try_from(row) else { continue };
        let Ok(id) = id.parse::<u32>() else { continue };
        out.push(note_from_row(id, &xml, &sender, &at, known));
    }
    Some(out)
}

fn read_toasts(known: &[Note]) -> Option<Vec<Note>> {
    let db = wpn_db()?;
    read_toasts_from(&db, known)
}
/// The official way, in case the other one stops working.
fn ask(n: &UserNotification) -> Result<Note> {
    // Windows does not say who sent it when the program was not installed as a package.
    let info = n.AppInfo().ok();
    let mut lines = vec![];
    for b in n.Notification()?.Visual()?.Bindings()? {
        for t in b.GetTextElements()? {
            let t = t.Text()?.to_string();
            if !t.trim().is_empty() {
                lines.push(t.trim().to_string());
            }
        }
    }
    let title = if lines.is_empty() { String::new() } else { lines.remove(0) };
    Ok(Note {
        id: n.Id()?,
        app: info.as_ref().and_then(|i| i.DisplayInfo().ok()?.DisplayName().ok()).map(|s| s.to_string()).unwrap_or_default(),
        aumid: info.and_then(|i| i.AppUserModelId().ok()).map(|s| s.to_string()).unwrap_or_default(),
        title,
        body: lines.join("\n"),
        at: n.CreationTime()?.UniversalTime / 10_000_000 - 11_644_473_600,
        face: None,
        actions: vec![],
        inputs: vec![],
    })
}

pub fn start(post: Post<Event>) -> Sender<Cmd> {
    let (tx, rx) = channel();
    crate::util::thread("notifications", move || {
        let wnf = WnfFocusAssist::open();
        let mut last_focus: Option<(FocusLevel, u32)> = match wnf.as_ref().and_then(WnfFocusAssist::query) {
            Some((level, stamp)) => {
                post(Event::FocusAssist { status: FocusSync::Synced(level), external: false });
                Some((level, stamp))
            }
            None => {
                post(Event::FocusAssist { status: FocusSync::Unavailable, external: false });
                None
            }
        };

        let allowed = |s: Result<UserNotificationListenerAccessStatus>| s.is_ok_and(|s| s == UserNotificationListenerAccessStatus::Allowed);
        let listener = match UserNotificationListener::Current() {
            Ok(l) => {
                if !allowed(l.GetAccessStatus()) && !allowed(l.RequestAccessAsync().and_then(|a| a.join())) {
                    post(Event::Denied);
                }
                Some(l)
            }
            Err(_) => {
                post(Event::Denied);
                None
            }
        };
        let mut last: Vec<Note> = vec![];
        // What there was at the last look, words or not.
        let (mut looked, mut late): (Vec<u32>, u32) = (vec![], 0);
        let mut seen: Option<HashSet<u32>> = None;
        loop {
            // The change event only works for packaged apps, so look every now and then.
            // One look costs well under a millisecond when nothing changed.
            match rx.recv_timeout(Duration::from_millis(1500)) {
                Ok(Cmd::Remove(id)) => {
                    if let Some(l) = &listener {
                        let _ = l.RemoveNotification(id);
                    }
                }
                Ok(Cmd::Clear) => {
                    if let Some(l) = &listener {
                        let _ = l.ClearNotifications();
                    }
                }
                Ok(Cmd::SetFocusAssist(level)) => {
                    if let Some(w) = &wnf {
                        if w.set(level) {
                            let stamp = w.query().map_or(0, |(_, s)| s);
                            last_focus = Some((level, stamp));
                            post(Event::FocusAssist { status: FocusSync::Synced(level), external: false });
                        } else {
                            last_focus = None;
                            post(Event::FocusAssist { status: FocusSync::Unavailable, external: false });
                        }
                    } else {
                        post(Event::FocusAssist { status: FocusSync::Unavailable, external: false });
                    }
                }
                Ok(Cmd::Invoke { id, aumid, app, arguments, activation, inputs }) => {
                    invoke_action(&post, aumid, app, arguments, activation, inputs);
                    if id != 0 {
                        if let Some(l) = &listener {
                            let _ = l.RemoveNotification(id);
                        }
                    }
                }
                Ok(Cmd::Look) | Err(RecvTimeoutError::Timeout) => {}
                Err(_) => break,
            }
            if let Some(w) = &wnf {
                match w.query() {
                    Some((level, stamp)) if last_focus != Some((level, stamp)) => {
                        last_focus = Some((level, stamp));
                        post(Event::FocusAssist { status: FocusSync::Synced(level), external: true });
                    }
                    None if last_focus.is_some() => {
                        last_focus = None;
                        post(Event::FocusAssist { status: FocusSync::Unavailable, external: true });
                    }
                    _ => {}
                }
            }
            let mut now = match listener.as_ref().filter(|l| allowed(l.GetAccessStatus())) {
                Some(l) => {
                    let Ok(list) = l.GetNotificationsAsync(NotificationKinds::Toast).and_then(|a| a.join()) else { continue };
                    let ids: Vec<u32> = (&list).into_iter().filter_map(|n| n.Id().ok()).collect();
                    if seen.is_some() && ids.len() == looked.len() && ids.iter().all(|i| looked.contains(i)) {
                        continue;
                    }
                    let notes = match read(&ids, &last) {
                        Some(v) => v,
                        None if late < 5 => {
                            late += 1;
                            continue;
                        }
                        None => list.into_iter().filter_map(|n| ask(&n).ok()).collect(),
                    };
                    // One that is not written down yet is there the next time. If it never is, that is that.
                    late = if notes.len() < ids.len() && late < 5 { late + 1 } else { 0 };
                    looked = if late == 0 { ids } else { vec![] };
                    notes
                }
                None => {
                    // Fallback: read toast rows directly from wpndatabase.db when UserNotificationListener
                    // is denied or unavailable.
                    let Some(notes) = read_toasts(&last) else { continue };
                    late = 0;
                    looked = vec![];
                    notes
                }
            };
            now.retain(|n| !n.title.is_empty() || !n.body.is_empty());
            now.sort_by_key(|n| std::cmp::Reverse(n.at));
            let first = seen.is_none();
            let ids: HashSet<u32> = now.iter().map(|n| n.id).collect();
            // What was there before we started is not news.
            let new = seen.as_ref().map_or(vec![], |s| ids.difference(s).copied().collect());
            seen = Some(ids);
            if first || now != last {
                last = now.clone();
                post(Event::All(now, new));
            }
        }
    });
    tx
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_toasts_from_filters_and_parses_toasts() {
        let db = Db::open_rw_memory().unwrap();
        let exec = |sql: &CStr| assert!(db.rows(sql, 0).is_some(), "failed sql: {:?}", sql);
        exec(c"CREATE TABLE NotificationHandler (RecordId INTEGER PRIMARY KEY, PrimaryId TEXT)");
        exec(c"CREATE TABLE Notification (Id INTEGER, HandlerId INTEGER, Type TEXT, Payload BLOB, ArrivalTime INT64)");
        exec(c"INSERT INTO NotificationHandler VALUES (1, 'com.squirrel.Discord.Discord')");
        exec(
            c"INSERT INTO Notification VALUES (10, 1, 'badge', '<badge value=\"3\"/>', 133000000000000000)",
        );
        exec(
            c"INSERT INTO Notification VALUES (11, 1, 'toast', '<toast><visual><binding template=\"ToastGeneric\"><text>Dak</text><text>Putt night at 7?</text></binding></visual></toast>', 133000000010000000)",
        );
        exec(
            c"INSERT INTO Notification VALUES (12, 1, 'Toast', '<toast><visual><binding template=\"ToastGeneric\"><text>Jerm</text><text>On my way</text></binding></visual></toast>', 133000000020000000)",
        );

        let notes = read_toasts_from(&db, &[]).unwrap();
        assert_eq!(notes.len(), 2);
        assert_eq!(notes[0].id, 12);
        assert_eq!(notes[0].aumid, "com.squirrel.Discord.Discord");
        assert_eq!(notes[0].title, "Jerm");
        assert_eq!(notes[0].body, "On my way");
        assert_eq!(notes[1].id, 11);
        assert_eq!(notes[1].title, "Dak");
    }
}
