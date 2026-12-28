//! Notification-area icons. Programs send them to whatever window is called `Shell_TrayWnd`;
//! this one stands in front of Explorer's, keeps a copy, and passes every message on.
use crate::image::{self, Pixels};
use crate::util::{hwnd, id, text};
use crate::Post;
use std::cell::RefCell;
use std::sync::atomic::{AtomicIsize, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Icon {
    pub hwnd: isize,
    pub uid: u32,
    pub guid: u128,
    pub tip: String,
    pub image: Option<std::sync::Arc<Pixels>>,
    pub hidden: bool,
    pub show_tip: bool,
    pub info_flags: u32,
    pub timeout: u32,
    pub exe: String,
    callback: u32,
    pub version: u32,
}

impl Icon {
    /// Volume, network, battery and notifications, which Windows itself puts there.
    pub fn of_windows(&self) -> bool {
        (0x7820_AE73..=0x7820_AE76).contains(&(self.guid as u32))
    }
    /// Persistent key for pinning and hiding: GUID when present, else owner executable and `uid`.
    pub fn stable_id(&self) -> String {
        if self.guid != 0 {
            format!("guid:{:032x}", self.guid)
        } else if !self.exe.is_empty() {
            format!("exe:{}:{}", self.exe.to_ascii_lowercase(), self.uid)
        } else {
            format!("hwnd:{}:{}", self.hwnd, self.uid)
        }
    }
    /// Whether two icon snapshots refer to the same tray icon instance.
    pub fn same_identity(&self, other: &Icon) -> bool {
        if self.guid != 0 && other.guid != 0 {
            self.guid == other.guid
        } else {
            self.hwnd == other.hwnd && self.uid == other.uid
        }
    }
}

/// Physical screen coordinates of a rendered tray icon or fallback anchor.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ScreenRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IconRect {
    pub hwnd: isize,
    pub uid: u32,
    pub guid: u128,
    pub rect: ScreenRect,
}

#[derive(Default, Debug)]
struct TrayRects {
    icons: Vec<IconRect>,
    fallback: Option<ScreenRect>,
}

static RECTS: OnceLock<Mutex<TrayRects>> = OnceLock::new();

fn rects_store() -> &'static Mutex<TrayRects> {
    RECTS.get_or_init(|| Mutex::new(TrayRects::default()))
}

/// Replace the recorded physical screen rectangles for all currently rendered tray icons
/// and the fallback Status island rectangle.
pub fn set_rects(icons: Vec<IconRect>, fallback: Option<ScreenRect>) {
    if let Ok(mut guard) = rects_store().lock() {
        guard.icons = icons;
        guard.fallback = fallback;
    }
}

/// Update or insert the physical screen rectangle for a single tray icon (e.g. on hover or click).
pub fn update_icon_rect(icon: &Icon, rect: ScreenRect) {
    if let Ok(mut guard) = rects_store().lock() {
        let entry = IconRect { hwnd: icon.hwnd, uid: icon.uid, guid: icon.guid, rect };
        if let Some(slot) = guard.icons.iter_mut().find(|e| if icon.guid != 0 && e.guid != 0 { e.guid == icon.guid } else { e.hwnd == icon.hwnd && e.uid == icon.uid }) {
            *slot = entry;
        } else {
            guard.icons.push(entry);
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Icons(Vec<Icon>),
    /// An old-style balloon: icon owner, title, text, flags, and timeout.
    Balloon {
        hwnd: isize,
        title: String,
        body: String,
        info_flags: u32,
        timeout: u32,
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
    timeout: u32,
    title: String,
    info_flags: u32,
    guid: u128,
}
fn parse(b: &[u8]) -> Option<Request> {
    let u = |at: usize| b.get(at..at + 4).map(|x| u32::from_le_bytes(x.try_into().unwrap()));
    let s = |at: usize, n: usize| b.get(at..at + n * 2).map(|x| text(&x.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect::<Vec<_>>())).unwrap_or_default();
    if u(0)? != 0x3475_3423 {
        return None;
    }
    const N: usize = 8;
    let version_or_timeout = u(N + 800).unwrap_or(0);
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
        version: version_or_timeout,
        timeout: version_or_timeout,
        title: s(N + 804, 64),
        info_flags: u(N + 932).unwrap_or(0),
        guid: b.get(N + 936..N + 952).map_or(0, |x| u128::from_le_bytes(x.try_into().unwrap())),
    })
}

const GET_RECT_TOPLEFT: u32 = 1;
const GET_RECT_BOTTOMRIGHT: u32 = 2;

#[derive(Debug, PartialEq, Eq)]
struct GetRectRequest {
    what: u32,
    hwnd: isize,
    uid: u32,
    guid: u128,
}

fn parse_get_rect(b: &[u8]) -> Option<GetRectRequest> {
    let u = |at: usize| b.get(at..at + 4).map(|x| u32::from_le_bytes(x.try_into().unwrap()));
    let g = |at: usize| b.get(at..at + 16).map(|x| u128::from_le_bytes(x.try_into().unwrap()));
    if u(0) == Some(0x3475_3423) && b.len() >= 36 {
        let what = u(4)?;
        if what != GET_RECT_TOPLEFT && what != GET_RECT_BOTTOMRIGHT {
            return None;
        }
        return Some(GetRectRequest { what, hwnd: u(12)? as i32 as isize, uid: u(16)?, guid: g(20)? });
    }
    if b.len() >= 32 {
        let what = u(0)?;
        if what == GET_RECT_TOPLEFT || what == GET_RECT_BOTTOMRIGHT {
            return Some(GetRectRequest { what, hwnd: u(8)? as i32 as isize, uid: u(12)?, guid: g(16)? });
        }
    }
    None
}

fn pack_point(x: i32, y: i32) -> LRESULT {
    let lo = (x as i16 as u16) as usize;
    let hi = (y as i16 as u16) as usize;
    LRESULT(((hi << 16) | lo) as isize)
}

fn resolve_get_rect(rects: &TrayRects, req: &GetRectRequest) -> Option<LRESULT> {
    let matched = rects.icons.iter().find(|e| if req.guid != 0 { e.guid == req.guid } else { e.hwnd == req.hwnd && e.uid == req.uid }).map(|e| e.rect).or(rects.fallback)?;
    match req.what {
        GET_RECT_TOPLEFT => Some(pack_point(matched.left, matched.top)),
        GET_RECT_BOTTOMRIGHT => Some(pack_point(matched.right, matched.bottom)),
        _ => None,
    }
}

const ADD: u32 = 0;
const MODIFY: u32 = 1;
const DELETE: u32 = 2;
const SETFOCUS: u32 = 3;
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
        SETFOCUS => at.map(|_| false),
        SETVERSION => at.map(|i| {
            let changed = list[i].version != r.version;
            list[i].version = r.version;
            changed
        }),
        ADD | MODIFY => {
            if r.what == MODIFY && at.is_none() {
                return None;
            }
            let i = at.unwrap_or_else(|| {
                list.push(Icon {
                    hwnd: r.hwnd,
                    uid: r.uid,
                    guid: if by_guid { r.guid } else { 0 },
                    tip: String::new(),
                    image: None,
                    hidden: false,
                    show_tip: false,
                    info_flags: 0,
                    timeout: 0,
                    exe: String::new(),
                    callback: 0,
                    version: 0,
                });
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
            if r.what == ADD || (r.flags & (NIF_TIP.0 | NIF_SHOWTIP.0) != 0) {
                o.show_tip = r.flags & NIF_SHOWTIP.0 != 0;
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
            if r.flags & NIF_INFO.0 != 0 {
                o.info_flags = r.info_flags;
                o.timeout = r.timeout;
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

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match m {
            WM_COPYDATA => {
                let c = &*(l.0 as *const COPYDATASTRUCT);
                if c.dwData == 3 && !c.lpData.is_null() {
                    let bytes = std::slice::from_raw_parts(c.lpData as *const u8, c.cbData as usize);
                    if let Some(req) = parse_get_rect(bytes) {
                        if let Some(res) = rects_store().lock().ok().and_then(|r| resolve_get_rect(&r, &req)) {
                            return res;
                        }
                    }
                    return forward(m, w, l);
                }
                if c.dwData != 1 || c.lpData.is_null() {
                    return forward(m, w, l);
                }
                let bytes = std::slice::from_raw_parts(c.lpData as *const u8, c.cbData as usize);
                let Some(r) = parse(bytes) else { return forward(m, w, l) };
                let through = forward(m, w, l);
                let mut ok = through;
                let mut events = vec![];
                HOST.with_borrow_mut(|host| {
                    let Some(host) = host else { return };
                    match apply(&mut host.icons, &r, |i| image::from_hicon(HICON(i as _))) {
                        Some(changed) => {
                            ok = LRESULT(1);
                            for icon in &mut host.icons {
                                if icon.hwnd != 0 && icon.exe.is_empty() {
                                    if let Some(path) = crate::util::process_path(owner_pid(icon)) {
                                        icon.exe = path;
                                    }
                                }
                            }
                            if changed {
                                events.push((host.post.clone(), Event::Icons(host.icons.clone())));
                            }
                        }
                        None => ok = LRESULT(0),
                    }
                    if r.what <= MODIFY && r.flags & NIF_INFO.0 != 0 && !r.info.is_empty() {
                        events.push((host.post.clone(), Event::Balloon { hwnd: r.hwnd, title: r.title.clone(), body: r.info.clone(), info_flags: r.info_flags, timeout: r.timeout }));
                    }
                });
                for (p, e) in events {
                    p(e);
                }
                ok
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
            // Everything else that programs ask of the taskbar goes to the real one.
            _ if m >= WM_USER => forward(m, w, l),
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
        let _ = ChangeWindowMessageFilterEx(h, WM_COPYDATA, MSGFLT_ALLOW, None);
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

fn notify_params(i: &Icon, msg: u32, x: i32, y: i32) -> (usize, isize) {
    if i.version >= 4 {
        let lo = (x as i16 as u16) as usize;
        let hi = (y as i16 as u16) as usize;
        ((hi << 16) | lo, ((i.uid << 16) | msg) as isize)
    } else {
        (i.uid as usize, msg as isize)
    }
}

fn click_messages(version: u32, c: Click) -> &'static [u32] {
    match c {
        Click::Left if version >= 3 => &[WM_MOUSEMOVE, WM_LBUTTONDOWN, WM_LBUTTONUP, NIN_SELECT],
        Click::Left => &[WM_MOUSEMOVE, WM_LBUTTONDOWN, WM_LBUTTONUP],
        Click::Double if version >= 3 => &[WM_MOUSEMOVE, WM_LBUTTONDBLCLK, WM_LBUTTONUP, NIN_SELECT],
        Click::Double => &[WM_MOUSEMOVE, WM_LBUTTONDBLCLK, WM_LBUTTONUP],
        Click::Right if version >= 3 => &[WM_MOUSEMOVE, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_CONTEXTMENU],
        Click::Right => &[WM_MOUSEMOVE, WM_RBUTTONDOWN, WM_RBUTTONUP],
        Click::Middle => &[WM_MOUSEMOVE, WM_MBUTTONDOWN, WM_MBUTTONUP],
    }
}

fn hover_message(version: u32, open: bool) -> Option<u32> {
    (version >= 4).then_some(if open { NIN_POPUPOPEN } else { NIN_POPUPCLOSE })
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
        for &msg in click_messages(i.version, c) {
            let (w, l) = notify_params(i, msg, x, y);
            let _ = SendNotifyMessageW(hwnd(i.hwnd), i.callback, WPARAM(w), LPARAM(l));
        }
    }
}

/// Notify a v4+ tray icon that the pointer entered (`open = true`) or left (`open = false`) it.
pub fn hover(i: &Icon, open: bool, x: i32, y: i32) -> bool {
    let Some(msg) = hover_message(i.version, open) else {
        return false;
    };
    unsafe {
        if i.callback == 0 || !IsWindow(Some(hwnd(i.hwnd))).as_bool() {
            return false;
        }
        let (w, l) = notify_params(i, msg, x, y);
        let _ = SendNotifyMessageW(hwnd(i.hwnd), i.callback, WPARAM(w), LPARAM(l));
        true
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
    }
    #[test]
    fn nim_setfocus_and_balloon_flags_and_showtip() {
        let mut b = wire(ADD, 9, NIF_TIP.0 | NIF_SHOWTIP.0 | NIF_INFO.0, "VPN");
        b[8 + 800..8 + 804].copy_from_slice(&5000u32.to_le_bytes());
        b[8 + 932..8 + 936].copy_from_slice(&NIIF_WARNING.0.to_le_bytes());
        let r = parse(&b).unwrap();
        assert_eq!(r.timeout, 5000);
        assert_eq!(r.info_flags, NIIF_WARNING.0);

        let mut l = vec![];
        assert_eq!(apply(&mut l, &parse(&wire(SETFOCUS, 9, 0, "")).unwrap(), |_| None), None);
        assert_eq!(apply(&mut l, &r, |_| None), Some(true));
        assert!(l[0].show_tip);
        assert_eq!(l[0].info_flags, NIIF_WARNING.0);
        assert_eq!(l[0].timeout, 5000);
        assert_eq!(apply(&mut l, &parse(&wire(SETFOCUS, 9, 0, "")).unwrap(), |_| None), Some(false));

        // Modifying tip without NIF_SHOWTIP clears show_tip.
        let m = parse(&wire(MODIFY, 9, NIF_TIP.0, "VPN")).unwrap();
        assert_eq!(apply(&mut l, &m, |_| None), Some(true));
        assert!(!l[0].show_tip);
    }
    #[test]
    fn get_rect_wire_parsing_and_resolution() {
        // 32-byte standard Shell_NotifyIconGetRect wire payload.
        let mut b32 = vec![0u8; 32];
        b32[0..4].copy_from_slice(&GET_RECT_TOPLEFT.to_le_bytes());
        b32[4..8].copy_from_slice(&28u32.to_le_bytes());
        b32[8..12].copy_from_slice(&0x1234u32.to_le_bytes());
        b32[12..16].copy_from_slice(&42u32.to_le_bytes());
        let req = parse_get_rect(&b32).unwrap();
        assert_eq!(req, GetRectRequest { what: GET_RECT_TOPLEFT, hwnd: 0x1234, uid: 42, guid: 0 });

        // 36-byte magic-prefixed payload with GUID.
        let guid: u128 = 0xAABB_CCDD_1122_3344_5566_7788_9900_EEFF;
        let mut b36 = vec![0u8; 36];
        b36[0..4].copy_from_slice(&0x3475_3423u32.to_le_bytes());
        b36[4..8].copy_from_slice(&GET_RECT_BOTTOMRIGHT.to_le_bytes());
        b36[8..12].copy_from_slice(&28u32.to_le_bytes());
        b36[20..36].copy_from_slice(&guid.to_le_bytes());
        let req_guid = parse_get_rect(&b36).unwrap();
        assert_eq!(req_guid, GetRectRequest { what: GET_RECT_BOTTOMRIGHT, hwnd: 0, uid: 0, guid });

        // Invalid payloads are rejected.
        assert_eq!(parse_get_rect(&[0u8; 16]), None);
        assert_eq!(parse_get_rect(&[9u8; 32]), None);

        // Resolution matches icon rect, handles negative multi-monitor coords, and falls back to Status island.
        let rects = TrayRects {
            icons: vec![IconRect { hwnd: 0x1234, uid: 42, guid: 0, rect: ScreenRect { left: -200, top: 1040, right: -172, bottom: 1072 } }],
            fallback: Some(ScreenRect { left: 1600, top: 1030, right: 1900, bottom: 1070 }),
        };
        let tl = resolve_get_rect(&rects, &req).unwrap().0 as usize;
        assert_eq!((tl & 0xFFFF) as u16 as i16, -200);
        assert_eq!(((tl >> 16) & 0xFFFF) as u16 as i16, 1040);

        // Unknown GUID falls back to Status island bottom-right.
        let br = resolve_get_rect(&rects, &req_guid).unwrap().0 as usize;
        assert_eq!((br & 0xFFFF) as u16 as i16, 1900);
        assert_eq!(((br >> 16) & 0xFFFF) as u16 as i16, 1070);
    }
    #[test]
    fn double_click_nin_select_and_v4_hover_popups() {
        assert_eq!(click_messages(3, Click::Double), &[WM_MOUSEMOVE, WM_LBUTTONDBLCLK, WM_LBUTTONUP, NIN_SELECT]);
        assert_eq!(click_messages(4, Click::Double), &[WM_MOUSEMOVE, WM_LBUTTONDBLCLK, WM_LBUTTONUP, NIN_SELECT]);
        assert_eq!(click_messages(0, Click::Double), &[WM_MOUSEMOVE, WM_LBUTTONDBLCLK, WM_LBUTTONUP]);

        assert_eq!(hover_message(3, true), None);
        assert_eq!(hover_message(3, false), None);
        assert_eq!(hover_message(4, true), Some(NIN_POPUPOPEN));
        assert_eq!(hover_message(4, false), Some(NIN_POPUPCLOSE));

        let icon = Icon {
            hwnd: 10,
            uid: 7,
            guid: 0,
            tip: String::new(),
            image: None,
            hidden: false,
            show_tip: false,
            info_flags: 0,
            timeout: 0,
            exe: r"C:\Apps\Vpn.exe".into(),
            callback: 0x8001,
            version: 4,
        };
        let (w, l) = notify_params(&icon, NIN_POPUPOPEN, -50, 900);
        assert_eq!((w & 0xFFFF) as u16 as i16, -50);
        assert_eq!(((w >> 16) & 0xFFFF) as u16 as i16, 900);
        assert_eq!(l, ((7u32 << 16) | NIN_POPUPOPEN) as isize);
        assert_eq!(icon.stable_id(), r"exe:c:\apps\vpn.exe:7");
    }
}
