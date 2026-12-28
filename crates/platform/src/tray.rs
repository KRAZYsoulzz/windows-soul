//! Notification-area icons. Programs send them to whatever window is called `Shell_TrayWnd`;
//! this one stands in front of Explorer's, keeps a copy, and passes every message on.
use crate::image::{self, Pixels};
use crate::util::{hwnd, id, text};
use crate::wins::ProgressState;
use crate::Post;
use std::cell::RefCell;
use std::sync::atomic::{AtomicIsize, Ordering::Relaxed};
use std::sync::Arc;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Debug, PartialEq)]
pub struct Icon {
    pub hwnd: isize,
    pub uid: u32,
    guid: u128,
    pub tip: String,
    pub image: Option<std::sync::Arc<Pixels>>,
    pub hidden: bool,
    callback: u32,
    version: u32,
}

impl Icon {
    /// Volume, network, battery and notifications, which Windows itself puts there.
    pub fn of_windows(&self) -> bool {
        (0x7820_AE73..=0x7820_AE76).contains(&(self.guid as u32))
    }
}

/// A parsed `THUMBBUTTON` patch from `ITaskbarList3::ThumbBarAddButtons` / `ThumbBarUpdateButtons`.
#[derive(Clone, Debug, PartialEq)]
pub struct ThumbButtonPatch {
    pub mask: u32,
    pub id: u32,
    pub bitmap_index: Option<u32>,
    pub icon: Option<Arc<Pixels>>,
    pub tooltip: Option<String>,
    pub flags: Option<u32>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Icons(Vec<Icon>),
    /// An old-style balloon: icon owner, title, text.
    Balloon {
        hwnd: isize,
        title: String,
        body: String,
    },
    /// `ITaskbarList3::SetProgressValue` (`value` in `0.0..=1.0`, or `indeterminate` if `0xFFFF`).
    ProgressValue {
        hwnd: isize,
        value: f32,
        indeterminate: bool,
    },
    /// `ITaskbarList3::SetProgressState`.
    ProgressState {
        hwnd: isize,
        state: ProgressState,
    },
    /// `ITaskbarList3::SetOverlayIcon` (`icon: None` clears the badge).
    OverlayIcon {
        hwnd: isize,
        icon: Option<Arc<Pixels>>,
        desc: String,
    },
    /// `ITaskbarList3::ThumbBarAddButtons` (`update: false`) or `ThumbBarUpdateButtons` (`update: true`).
    ThumbButtons {
        hwnd: isize,
        update: bool,
        buttons: Vec<ThumbButtonPatch>,
    },
    /// `ITaskbarList3::ThumbBarSetImageList`.
    ThumbImageList {
        hwnd: isize,
        images: Vec<Option<Arc<Pixels>>>,
    },
}

/// One request to add, change or remove an icon, as it travels between processes.
#[derive(Debug, PartialEq)]
struct Request {
    what: u32,
    hwnd: isize,
    uid: u32,
    flags: u32,
    callback: u32,
    hicon: isize,
    tip: String,
    state: u32,
    mask: u32,
    info: String,
    version: u32,
    title: String,
    guid: u128,
}
fn parse(b: &[u8]) -> Option<Request> {
    let u = |at: usize| b.get(at..at + 4).map(|x| u32::from_le_bytes(x.try_into().unwrap()));
    let s = |at: usize, n: usize| b.get(at..at + n * 2).map(|x| text(&x.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect::<Vec<_>>())).unwrap_or_default();
    if u(0)? != 0x3475_3423 {
        return None;
    }
    const N: usize = 8;
    Some(Request {
        what: u(4)?,
        // Handles travel as 32 bits and are sign-extended.
        hwnd: u(N + 4)? as i32 as isize,
        uid: u(N + 8)?,
        flags: u(N + 12)?,
        callback: u(N + 16)?,
        hicon: u(N + 20)? as i32 as isize,
        tip: s(N + 24, 128),
        state: u(N + 280).unwrap_or(0),
        mask: u(N + 284).unwrap_or(0),
        info: s(N + 288, 256),
        version: u(N + 800).unwrap_or(0),
        title: s(N + 804, 64),
        guid: b.get(N + 936..N + 952).map_or(0, |x| u128::from_le_bytes(x.try_into().unwrap())),
    })
}

const ADD: u32 = 0;
const MODIFY: u32 = 1;
const DELETE: u32 = 2;
const SETVERSION: u32 = 4;

/// Apply a request. Returns whether the list changed, or `None` if there was no such icon.
fn apply(list: &mut Vec<Icon>, r: &Request, image: impl Fn(isize) -> Option<Pixels>) -> Option<bool> {
    let by_guid = r.flags & NIF_GUID.0 != 0 && r.guid != 0;
    let at = list.iter().position(|i| if by_guid { i.guid == r.guid } else { i.hwnd == r.hwnd && i.uid == r.uid });
    match r.what {
        DELETE => at.map(|i| {
            list.remove(i);
            true
        }),
        SETVERSION => at.map(|i| {
            list[i].version = r.version;
            false
        }),
        ADD | MODIFY => {
            if r.what == MODIFY && at.is_none() {
                return None;
            }
            let i = at.unwrap_or_else(|| {
                list.push(Icon { hwnd: r.hwnd, uid: r.uid, guid: if by_guid { r.guid } else { 0 }, tip: String::new(), image: None, hidden: false, callback: 0, version: 0 });
                list.len() - 1
            });
            let before = list[i].clone();
            let o = &mut list[i];
            // A program that names its icon by GUID may leave its window out of later requests.
            // Keep the one we know, or the icon is taken for dead and removed.
            if r.hwnd != 0 {
                (o.hwnd, o.uid) = (r.hwnd, r.uid);
            }
            if r.flags & NIF_MESSAGE.0 != 0 {
                o.callback = r.callback;
            }
            if r.flags & NIF_TIP.0 != 0 {
                o.tip = r.tip.clone();
            }
            if r.flags & NIF_ICON.0 != 0 {
                if let Some(p) = image(r.hicon) {
                    if o.image.as_deref() != Some(&p) {
                        o.image = Some(p.into());
                    }
                }
            }
            if r.flags & NIF_STATE.0 != 0 && r.mask & NIS_HIDDEN.0 != 0 {
                o.hidden = r.state & NIS_HIDDEN.0 != 0;
            }
            Some(before != list[i] || at.is_none())
        }
        _ => Some(false),
    }
}

struct Host {
    icons: Vec<Icon>,
    post: Post<Event>,
}
thread_local!(static HOST: RefCell<Option<Host>> = const { RefCell::new(None) });
static WINDOW: AtomicIsize = AtomicIsize::new(0);

fn explorer() -> Option<HWND> {
    crate::taskbar::explorer_bars().into_iter().next()
}
fn forward(m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let Some(h) = explorer() else { return LRESULT(0) };
    let mut out = 0usize;
    unsafe {
        SendMessageTimeoutW(h, m, w, l, SMTO_ABORTIFHUNG | SMTO_NOTIMEOUTIFNOTHUNG, 1500, Some(&mut out));
    }
    LRESULT(out as isize)
}

const RAISE: usize = 1;

// Undocumented Shell_TrayWnd ITaskbarList3 message codes (forwarded unchanged to Explorer).
const TB_SETPROGRESSVALUE: u32 = WM_USER + 64;
const TB_SETPROGRESSSTATE: u32 = WM_USER + 65;
const TB_SETOVERLAYICON: u32 = WM_USER + 67;
const TB_THUMBBARSETIMAGELIST: u32 = WM_USER + 70;

const COPYDATA_THUMBBAR_ADD: usize = 4;
const COPYDATA_THUMBBAR_UPDATE: usize = 5;
const COPYDATA_OVERLAY_ICON: usize = 6;

fn decode_progress_state(flags: usize) -> ProgressState {
    match flags as u32 {
        0 => ProgressState::None,
        1 => ProgressState::Indeterminate,
        2 => ProgressState::Normal,
        4 => ProgressState::Error,
        8 => ProgressState::Paused,
        _ => ProgressState::None,
    }
}

fn decode_progress_value(raw: isize) -> (f32, bool) {
    let v = (raw as usize) & 0xFFFF;
    if v == 0xFFFF {
        (0.0, true)
    } else {
        ((v as f32 / 65534.0).clamp(0.0, 1.0), false)
    }
}

fn parse_overlay_copydata(b: &[u8], image: impl Fn(isize) -> Option<Pixels>) -> Option<(isize, Option<Arc<Pixels>>, String)> {
    // Defensive layout: [hwnd: u32/u64, hicon: u32/u64, optional UTF-16 description]
    if b.len() < 8 {
        return None;
    }
    let u32_at = |at: usize| b.get(at..at + 4).map(|x| u32::from_le_bytes(x.try_into().unwrap()));
    let (h, hicon, desc_off) = if b.len() >= 16 && u32_at(4) == Some(0) {
        // 64-bit aligned header: hwnd (8) + hicon (8)
        let h = u64::from_le_bytes(b[0..8].try_into().ok()?) as isize;
        let hi = u64::from_le_bytes(b[8..16].try_into().ok()?) as isize;
        (h, hi, 16usize)
    } else {
        let h = u32_at(0)? as i32 as isize;
        let hi = u32_at(4)? as i32 as isize;
        (h, hi, 8usize)
    };
    if h == 0 {
        return None;
    }
    let desc = b.get(desc_off..).map(|s| text(&s.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect::<Vec<_>>())).unwrap_or_default();
    let icon = if hicon == 0 { None } else { image(hicon).map(Arc::new) };
    Some((h, icon, desc))
}

fn parse_thumb_buttons_copydata(b: &[u8], image: impl Fn(isize) -> Option<Pixels>) -> Option<(isize, Vec<ThumbButtonPatch>)> {
    // Defensive layout: header [hwnd (4 or 8), count (4)] followed by `count` THUMBBUTTON entries.
    // On x64, THUMBBUTTON is 544 bytes (mask:4, id:4, bitmap:4, pad:4, hicon:8, tip:520, flags:4, pad:4)
    // or 540 bytes packed. On x86/32-bit wire layout: 536 bytes (mask:4, id:4, bitmap:4, hicon:4, tip:520, flags:4).
    if b.len() < 12 {
        return None;
    }
    let u32_at = |at: usize| b.get(at..at + 4).map(|x| u32::from_le_bytes(x.try_into().unwrap()));
    // Detect header size (8 bytes: hwnd32 + count32, or 16 bytes: hwnd64 + count32 + pad)
    let (h, count, base, stride, hicon_off, hicon_wide, tip_off, flags_off) = {
        let h32 = u32_at(0)? as i32 as isize;
        let c32 = u32_at(4)? as usize;
        let h64 = b.get(0..8).map(|x| u64::from_le_bytes(x.try_into().unwrap()) as isize).unwrap_or(0);
        let c64 = u32_at(8).unwrap_or(0) as usize;
        if (1..=7).contains(&c64) && b.len() >= 16 + c64 * 544 {
            (h64, c64, 16usize, 544usize, 16usize, true, 24usize, 544usize - 8)
        } else if (1..=7).contains(&c64) && b.len() >= 12 + c64 * 544 {
            (h64, c64, 12usize, 544usize, 16usize, true, 24usize, 544usize - 8)
        } else if (1..=7).contains(&c32) && b.len() >= 8 + c32 * 540 {
            (h32, c32, 8usize, 540usize, 12usize, false, 16usize, 536usize)
        } else if (1..=7).contains(&c32) && b.len() >= 8 + c32 * 536 {
            (h32, c32, 8usize, 536usize, 12usize, false, 16usize, 532usize)
        } else {
            return None;
        }
    };
    if h == 0 {
        return None;
    }
    let mut buttons = Vec::with_capacity(count);
    for idx in 0..count {
        let off = base + idx * stride;
        let Some(entry) = b.get(off..off + stride) else { break };
        let rd32 = |at: usize| entry.get(at..at + 4).map(|x| u32::from_le_bytes(x.try_into().unwrap())).unwrap_or(0);
        let mask = rd32(0);
        let btn_id = rd32(4);
        let bitmap_idx = rd32(8);
        let hicon = if hicon_wide { entry.get(hicon_off..hicon_off + 8).map(|x| u64::from_le_bytes(x.try_into().unwrap()) as isize).unwrap_or(0) } else { rd32(hicon_off) as i32 as isize };
        let tip = entry.get(tip_off..tip_off + 520).map(|s| text(&s.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect::<Vec<_>>())).unwrap_or_default();
        let flags = rd32(flags_off);
        buttons.push(ThumbButtonPatch {
            mask,
            id: btn_id,
            bitmap_index: (mask & THB_BITMAP.0 as u32 != 0).then_some(bitmap_idx),
            icon: if mask & THB_ICON.0 as u32 != 0 && hicon != 0 { image(hicon).map(Arc::new) } else { None },
            tooltip: (mask & THB_TOOLTIP.0 as u32 != 0).then_some(tip),
            flags: (mask & THB_FLAGS.0 as u32 != 0).then_some(flags),
        });
    }
    Some((h, buttons))
}

fn post_event(e: Event) {
    let post = HOST.with_borrow(|host| host.as_ref().map(|h| h.post.clone()));
    if let Some(p) = post {
        p(e);
    }
}

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match m {
            WM_COPYDATA => {
                let c = &*(l.0 as *const COPYDATASTRUCT);
                let through = forward(m, w, l);
                if c.lpData.is_null() {
                    return through;
                }
                let bytes = std::slice::from_raw_parts(c.lpData as *const u8, c.cbData as usize);
                match c.dwData {
                    1 => {
                        let Some(r) = parse(bytes) else { return through };
                        let mut ok = through;
                        let mut events = vec![];
                        HOST.with_borrow_mut(|host| {
                            let Some(host) = host else { return };
                            match apply(&mut host.icons, &r, |i| image::from_hicon(HICON(i as _))) {
                                Some(changed) => {
                                    ok = LRESULT(1);
                                    if changed {
                                        events.push((host.post.clone(), Event::Icons(host.icons.clone())));
                                    }
                                }
                                None => ok = LRESULT(0),
                            }
                            if r.what <= MODIFY && r.flags & NIF_INFO.0 != 0 && !r.info.is_empty() {
                                events.push((host.post.clone(), Event::Balloon { hwnd: r.hwnd, title: r.title.clone(), body: r.info.clone() }));
                            }
                        });
                        for (p, e) in events {
                            p(e);
                        }
                        ok
                    }
                    COPYDATA_THUMBBAR_ADD | COPYDATA_THUMBBAR_UPDATE => {
                        if let Some((target, buttons)) = parse_thumb_buttons_copydata(bytes, |i| image::from_hicon(HICON(i as _))) {
                            post_event(Event::ThumbButtons { hwnd: target, update: c.dwData == COPYDATA_THUMBBAR_UPDATE, buttons });
                        }
                        through
                    }
                    COPYDATA_OVERLAY_ICON => {
                        if let Some((target, icon, desc)) = parse_overlay_copydata(bytes, |i| image::from_hicon(HICON(i as _))) {
                            post_event(Event::OverlayIcon { hwnd: target, icon, desc });
                        }
                        through
                    }
                    _ => through,
                }
            }
            WM_TIMER => {
                // Explorer raises its own window now and then; whoever is in front gets the icons.
                if FindWindowW(w!("Shell_TrayWnd"), None).is_ok_and(|f| f != h) {
                    let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                }
                let dead = HOST.with_borrow_mut(|host| {
                    let host = host.as_mut()?;
                    let n = host.icons.len();
                    host.icons.retain(|i| IsWindow(Some(hwnd(i.hwnd))).as_bool());
                    (n != host.icons.len()).then(|| (host.post.clone(), host.icons.clone()))
                });
                if let Some((p, i)) = dead {
                    p(Event::Icons(i));
                }
                LRESULT(0)
            }
            WM_CLOSE => {
                let _ = DestroyWindow(h);
                LRESULT(0)
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                LRESULT(0)
            }
            // Everything else that programs ask of the taskbar goes to the real one unchanged.
            _ if m >= WM_USER => {
                let through = forward(m, w, l);
                let target = w.0 as isize;
                if target != 0 {
                    match m {
                        TB_SETPROGRESSVALUE => {
                            let (value, indeterminate) = decode_progress_value(l.0);
                            post_event(Event::ProgressValue { hwnd: target, value, indeterminate });
                        }
                        TB_SETPROGRESSSTATE => {
                            post_event(Event::ProgressState { hwnd: target, state: decode_progress_state(l.0 as usize) });
                        }
                        TB_SETOVERLAYICON => {
                            let icon = if l.0 == 0 { None } else { image::from_hicon(HICON(l.0 as _)).map(Arc::new) };
                            post_event(Event::OverlayIcon { hwnd: target, icon, desc: String::new() });
                        }
                        TB_THUMBBARSETIMAGELIST => {
                            let images = image::from_himagelist(l.0).into_iter().map(|p| p.map(Arc::new)).collect();
                            post_event(Event::ThumbImageList { hwnd: target, images });
                        }
                        _ => {}
                    }
                }
                through
            }
            _ => DefWindowProcW(h, m, w, l),
        }
    }
}

/// Start collecting icons. Programs are asked to send theirs again.
pub fn start(post: Post<Event>) {
    if WINDOW.load(Relaxed) != 0 {
        return;
    }
    crate::util::thread("tray", move || unsafe {
        let Ok(hi) = GetModuleHandleW(None) else { return };
        let wc = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: hi.into(), lpszClassName: w!("Shell_TrayWnd"), ..Default::default() };
        RegisterClassW(&wc);
        HOST.set(Some(Host { icons: vec![], post }));
        let Ok(h) = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, w!("Shell_TrayWnd"), None, WS_POPUP, 0, 0, 0, 0, None, None, Some(hi.into()), None) else { return };
        // Programs look for the notification area inside.
        let _ = CreateWindowExW(Default::default(), w!("Static"), None, WS_CHILD, 0, 0, 0, 0, Some(h), None, Some(hi.into()), None);
        // Programs running as administrator are allowed to talk to us, and so are the ones below.
        for msg in [WM_COPYDATA, TB_SETPROGRESSVALUE, TB_SETPROGRESSSTATE, TB_SETOVERLAYICON, TB_THUMBBARSETIMAGELIST] {
            let _ = ChangeWindowMessageFilterEx(h, msg, MSGFLT_ALLOW, None);
        }
        let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        WINDOW.store(id(h), Relaxed);
        SetTimer(Some(h), RAISE, 2000, None);
        let _ = SendNotifyMessageW(HWND_BROADCAST, RegisterWindowMessageW(w!("TaskbarCreated")), WPARAM(0), LPARAM(0));
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            DispatchMessageW(&m);
        }
        WINDOW.store(0, Relaxed);
        let _ = UnregisterClassW(w!("Shell_TrayWnd"), Some(hi.into()));
    });
}
pub fn stop() {
    let h = WINDOW.load(Relaxed);
    if h != 0 {
        unsafe {
            let _ = PostMessageW(Some(hwnd(h)), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
        for _ in 0..100 {
            if WINDOW.load(Relaxed) == 0 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Click {
    Left,
    /// The second click; the first was already sent.
    Double,
    Right,
    Middle,
}

/// Tell the icon's owner it was clicked at a point on screen.
pub fn click(i: &Icon, c: Click, x: i32, y: i32) {
    unsafe {
        if i.callback == 0 || !IsWindow(Some(hwnd(i.hwnd))).as_bool() {
            return;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd(i.hwnd), Some(&mut pid));
        let _ = AllowSetForegroundWindow(pid);
        let modern = i.version >= 4;
        let send = |msg: u32| {
            let (w, l) = if modern { (((y as u16 as usize) << 16) | x as u16 as usize, ((i.uid << 16) | msg) as isize) } else { (i.uid as usize, msg as isize) };
            let _ = SendNotifyMessageW(hwnd(i.hwnd), i.callback, WPARAM(w), LPARAM(l));
        };
        send(WM_MOUSEMOVE);
        match c {
            Click::Left => {
                send(WM_LBUTTONDOWN);
                send(WM_LBUTTONUP);
                if i.version >= 3 {
                    send(NIN_SELECT);
                }
            }
            Click::Double => {
                send(WM_LBUTTONDBLCLK);
                send(WM_LBUTTONUP);
            }
            Click::Right => {
                send(WM_RBUTTONDOWN);
                send(WM_RBUTTONUP);
                if i.version >= 3 {
                    send(WM_CONTEXTMENU);
                }
            }
            Click::Middle => {
                send(WM_MBUTTONDOWN);
                send(WM_MBUTTONUP);
            }
        }
    }
}
pub fn owner_pid(i: &Icon) -> u32 {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(hwnd(i.hwnd), Some(&mut pid)) };
    pid
}
pub fn double_click_time() -> std::time::Duration {
    std::time::Duration::from_millis(unsafe { GetDoubleClickTime() } as u64)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn wire(what: u32, uid: u32, flags: u32, tip: &str) -> Vec<u8> {
        let mut b = vec![0u8; 8 + 956];
        let mut put = |at: usize, v: u32| b[at..at + 4].copy_from_slice(&v.to_le_bytes());
        put(0, 0x3475_3423);
        put(4, what);
        put(8 + 4, 0xFFFF_FF00);
        put(8 + 8, uid);
        put(8 + 12, flags);
        put(8 + 16, 1234);
        for (i, u) in tip.encode_utf16().enumerate() {
            b[8 + 24 + i * 2..][..2].copy_from_slice(&u.to_le_bytes());
        }
        b
    }
    #[test]
    fn life_of_an_icon() {
        let mut l = vec![];
        let go = |l: &mut Vec<Icon>, b: Vec<u8>| apply(l, &parse(&b).unwrap(), |_| None);
        assert_eq!(go(&mut l, wire(MODIFY, 7, 5, "x")), None, "changing an unknown icon fails");
        assert_eq!(go(&mut l, wire(ADD, 7, 5, "Zażółć")), Some(true));
        assert_eq!((l[0].tip.as_str(), l[0].hwnd, l[0].callback), ("Zażółć", -256, 1234));
        assert_eq!(go(&mut l, wire(MODIFY, 7, 4, "Zażółć")), Some(false), "same tip, nothing to redraw");
        assert_eq!(go(&mut l, wire(DELETE, 7, 0, "")), Some(true));
        assert!(l.is_empty());
    }
    /// As Proton VPN does it: the window comes with the icon and is left out afterwards.
    #[test]
    fn an_icon_named_by_guid_keeps_its_window() {
        let named = |what: u32, window: u32, state: u32| {
            let mut b = wire(what, 0, NIF_GUID.0 | NIF_STATE.0, "");
            let mut put = |at: usize, v: u32| b[8 + at..][..4].copy_from_slice(&v.to_le_bytes());
            put(4, window);
            put(280, state);
            put(284, NIS_HIDDEN.0);
            put(936, 0x5048_7227);
            b
        };
        let mut l = vec![];
        let go = |l: &mut Vec<Icon>, b: Vec<u8>| apply(l, &parse(&b).unwrap(), |_| None);
        assert_eq!(go(&mut l, named(ADD, 67296, NIS_HIDDEN.0)), Some(true));
        assert_eq!(go(&mut l, named(MODIFY, 0, 0)), Some(true), "it comes out of hiding");
        assert_eq!((l.len(), l[0].hwnd, l[0].hidden), (1, 67296, false));
    }
    #[test]
    fn rubbish_is_refused() {
        assert_eq!(parse(&[]), None);
        assert_eq!(parse(&[1; 40]), None);
        assert!(parse(&wire(ADD, 1, 0, "a")[..40]).is_some_and(|r| r.tip.is_empty()));
        assert_eq!(parse_overlay_copydata(&[], |_| None), None);
        assert_eq!(parse_thumb_buttons_copydata(&[0; 24], |_| None), None);
    }
    #[test]
    fn decodes_progress_and_overlay_and_thumbbar() {
        assert_eq!(decode_progress_state(0), ProgressState::None);
        assert_eq!(decode_progress_state(1), ProgressState::Indeterminate);
        assert_eq!(decode_progress_state(2), ProgressState::Normal);
        assert_eq!(decode_progress_state(4), ProgressState::Error);
        assert_eq!(decode_progress_state(8), ProgressState::Paused);
        assert_eq!(decode_progress_value(0xFFFF), (0.0, true));
        let (v, ind) = decode_progress_value(32767);
        assert!(!ind && (v - 0.5).abs() < 0.01);

        let mut ov = Vec::new();
        ov.extend_from_slice(&42u64.to_le_bytes());
        ov.extend_from_slice(&0u64.to_le_bytes());
        for u in "3 unread".encode_utf16() {
            ov.extend_from_slice(&u.to_le_bytes());
        }
        let (h, icon, desc) = parse_overlay_copydata(&ov, |_| None).unwrap();
        assert_eq!((h, icon, desc.as_str()), (42, None, "3 unread"));

        // 1 THUMBBUTTON (x64 544-byte stride, 16-byte header)
        let mut tb = vec![0u8; 16 + 544];
        tb[0..8].copy_from_slice(&99u64.to_le_bytes());
        tb[8..12].copy_from_slice(&1u32.to_le_bytes());
        let mask = (THB_BITMAP.0 | THB_TOOLTIP.0 | THB_FLAGS.0) as u32;
        tb[16..20].copy_from_slice(&mask.to_le_bytes());
        tb[20..24].copy_from_slice(&7u32.to_le_bytes());
        tb[24..28].copy_from_slice(&2u32.to_le_bytes());
        for (i, u) in "Play".encode_utf16().enumerate() {
            tb[16 + 24 + i * 2..][..2].copy_from_slice(&u.to_le_bytes());
        }
        let (th, btns) = parse_thumb_buttons_copydata(&tb, |_| None).unwrap();
        assert_eq!(th, 99);
        assert_eq!(btns.len(), 1);
        assert_eq!(btns[0].id, 7);
        assert_eq!(btns[0].bitmap_index, Some(2));
        assert_eq!(btns[0].tooltip.as_deref(), Some("Play"));
    }
}
