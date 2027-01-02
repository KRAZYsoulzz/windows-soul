//! Work done away from the interface: files, network, pictures. Each job sends its result back.
use soul_core::agents::Agent;
use soul_core::color::Color;
use soul_core::date::{self, Date};
use soul_core::feeds::{self, Town, Weather};
use soul_core::i18n::tr;
use soul_core::ics::{self, Event};
use soul_core::removal::Remove;
use soul_core::stash::{is_shot, Picture, StashKind};
use soul_core::usage::{self, Plan};
use soul_platform as os;
use soul_platform::image::Pixels;
use soul_platform::util::{data_dir, hwnd, thread, to_local};
use soul_platform::Post;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

/// Everything that arrives from other threads.
pub enum Msg {
    Key(os::keys::Key),
    Track(Option<os::media::Track>),
    Levels([f32; os::audio::BANDS]),
    Sound(os::audio::Sound),
    Net(os::net::Net),
    BluetoothToggled(os::net::BluetoothToggleOutcome),
    Screens(Vec<os::power::Screen>),
    InUse(os::privacy::InUse),
    Notes(os::notify::Event),
    Tray(os::tray::Event),
    Windows(os::wins::Change),
    Stats(os::stats::Stats, Option<Vec<os::stats::Process>>),
    Copied(Copied),
    /// The pointer moves with something dragged out of the stash.
    Dragged,
    /// It has been let go; `true` when somebody took it.
    Taken(bool),
    Icon(String, Option<Pixels>),
    /// The id and the name of an app that is gone, or what went wrong.
    Uninstalled(String, String, Result<(), String>),
    Apps(Vec<os::apps::App>),
    /// Installed apps changed on this computer.
    AppsChanged,
    /// What is pinned to the Windows taskbar.
    Pins(Vec<soul_core::tasks::Shortcut>),
    Name(String, String),
    Recent(Vec<(String, String)>),
    Files(String, Vec<os::files::Hit>),
    Weather(Option<Weather>),
    Towns(Vec<Town>),
    Events(Vec<Event>),
    Hearth(Option<feeds::Hearth>),
    /// Live Hearth passcode sign-in result (`Ok(household_name)` or `Err(reason)`).
    HearthConnected(Result<String, String>),
    /// Live Hearth sync status message (empty when healthy, or last error).
    HearthStatus(String),
    /// Rollback a failed optimistic chore toggle if offline/error.
    HearthChoreRollback(usize, bool),
    Games(Vec<feeds::SportsGame>),
    Github(Vec<(Date, u8, u32)>),
    Limits(Vec<Plan>, Found),
    Release(crate::update::Answer),
    /// How much of the new version is here, 0–1.
    Fetched(f32),
    /// It is in place, or what went wrong.
    Updated(Result<(), String>),
    /// Normalized agent sessions and per-provider health statuses from the AgentProvider registry.
    Agents(Option<Vec<Agent>>, Vec<soul_core::agents::ProviderStatus>),
    /// A small picture of the desktop, its colour, and blurred ones for glass, by screen.
    Wallpaper(Pixels, Option<Color>, Vec<(isize, Pixels)>),
    Wallpapers(Vec<String>),
    ChosenIcon(String, String),
    /// Colour under the pointer while picking; `true` when it was clicked.
    Picked(Option<(Color, i32, i32, bool)>),
    /// Per-monitor display modes, HDR capability, and native Night Light state.
    Displays(Vec<os::display::DisplayInfo>, Option<bool>),
    /// Recycle Bin contents and mounted removable USB drives.
    Storage(os::storage::RecycleBin, Vec<os::storage::RemovableDrive>),
    /// Active Windows Virtual Desktops snapshot.
    Desktops(os::desktops::DesktopState),
    Ejected(char, bool),
    BinEmptied(bool),
    OcrDone(Result<String, String>),
    Ping(Option<u32>),
    DnsFlushed(bool),
    DevPorts(Vec<os::dev::DevPort>),
    ConfigReloaded,
    PeekLoaded(Option<os::peek::PeekData>),
    PeekPdfPage {
        path: String,
        rendered: Option<(u32, u32, os::image::Pixels)>,
    },
    ShelfZipped(Result<(String, usize), String>),
    Tweaks(Vec<os::tweaks::TweakState>, Vec<(String, String, bool)>),
    Beam(os::beam::BeamEvent),
    SportLogo(String, Vec<u8>),
    LeagueGames(String, Vec<feeds::SportsGame>),
    GameDrive(String, String),
    AppUpdates(Result<Vec<os::apps_mgr::AppUpdate>, String>),
    AppUpgraded(Option<String>, Result<(), String>),
    StartupItems(Vec<os::apps_mgr::StartupItem>),
}

/// A way back to the interface's thread, which it wakes up.
#[derive(Clone)]
pub struct Link {
    tx: Sender<Msg>,
    host: isize,
    woken: Arc<AtomicBool>,
}
impl Link {
    pub fn new(host: isize) -> (Link, Receiver<Msg>) {
        let (tx, rx) = channel();
        (Link { tx, host, woken: Default::default() }, rx)
    }
    pub fn send(&self, m: Msg) {
        let _ = self.tx.send(m);
        // One wake-up is enough for any number of messages.
        if !self.woken.swap(true, SeqCst) {
            unsafe {
                let _ = PostMessageW(Some(hwnd(self.host)), crate::win::WAKE, WPARAM(0), LPARAM(0));
            }
        }
    }
    /// Call before reading the messages.
    pub fn awake(&self) {
        self.woken.store(false, SeqCst);
    }
    pub fn post<T: 'static>(&self, wrap: fn(T) -> Msg) -> Post<T> {
        let me = Mutex::new(self.clone());
        Arc::new(move |v| me.lock().unwrap().send(wrap(v)))
    }
}

/// Loads pictures. Windows takes some 35 ms for one icon of a store app, hence several threads.
pub struct Loader(Sender<String>);
impl Loader {
    pub fn new(link: &Link) -> Loader {
        let (tx, rx) = channel::<String>();
        let rx = Arc::new(Mutex::new(rx));
        for _ in 0..4 {
            let (rx, link) = (rx.clone(), link.clone());
            thread("pictures", move || loop {
                let Ok(key) = rx.lock().unwrap().recv() else { return };
                let p = crate::icons::load(&key);
                link.send(Msg::Icon(key, p));
            });
        }
        Loader(tx)
    }
    pub fn load(&self, key: String) {
        let _ = self.0.send(key);
    }
}

pub struct Copied {
    pub kind: StashKind,
    pub picture: Option<Picture>,
    /// A small version of a screenshot, to show at once.
    pub small: Option<Pixels>,
}

/// Reads what was copied, when told that something was. Programs may take their time to hand it over,
/// and a big picture takes a while to save.
pub fn clips(link: &Link) -> Sender<()> {
    let (tx, rx) = channel::<()>();
    let link = link.clone();
    thread("clipboard", move || {
        let mut sequence = 0;
        while rx.recv().is_ok() {
            // Of several in a row only the last is still there.
            while rx.try_recv().is_ok() {}
            // What we copied ourselves is already where it belongs.
            if os::clipboard::owner() == link.host {
                continue;
            }
            // Asked first: the program may be gone once its picture has been read.
            let from = os::clipboard::owner_program().unwrap_or_default();
            let plain = |kind| Some(Copied { kind, picture: None, small: None });
            let c = os::clipboard::read_changed(0, &mut sequence).and_then(|c| match c {
                os::clipboard::Clip::Text(t) => plain(StashKind::Text(t)),
                os::clipboard::Clip::Files(f) => plain(StashKind::Files(f)),
                os::clipboard::Clip::Image(p) => keep_picture(&p, None, &from),
                os::clipboard::Clip::Png(b) => keep_picture(&os::image::decode(&b, 0).ok()?, Some(&b), &from),
            });
            if let Some(c) = c {
                link.send(Msg::Copied(c));
            }
        }
    });
    tx
}
/// The longer side of a picture that is looked at closely.
pub const BIG: u32 = 720;
/// Save a picture that was copied. It gets a name that says something wherever it is dragged to, in a
/// folder of its own.
fn keep_picture(p: &Pixels, png: Option<&[u8]>, from: &str) -> Option<Copied> {
    let shot = is_shot(from, os::keys::since_snip());
    let dir = data_dir().join("stash");
    // The same picture gets the same name, so copying it twice keeps it once.
    let sum = p.bgra.as_chunks::<8>().0.iter().fold(p.w as u64 * 31 + p.h as u64, |h, c| (h.rotate_left(5) ^ u64::from_le_bytes(*c)).wrapping_mul(0x517c_c1b7_2722_0a95));
    let own = dir.join(format!("{sum:016x}"));
    // Versions before 0.4 had no folders.
    let old = own.with_extension("png");
    let there = || std::fs::read_dir(&own).ok()?.flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|e| e == "png"));
    let path = match Some(old).filter(|o| o.exists()).or_else(there) {
        Some(p) => p,
        None => {
            std::fs::create_dir_all(&own).ok()?;
            let what = if shot { tr("Screenshot") } else { tr("Picture") };
            let path = own.join(format!("{what} {}.png", date::stamp(os::util::local_now())));
            match png {
                Some(b) => soul_core::store::write_atomic(&path, b).ok()?,
                None => os::image::save_png(&path, p).ok()?,
            }
            path
        }
    };
    let k = (BIG as f32 / p.w.max(p.h) as f32).min(1.0);
    Some(Copied {
        picture: Some(Picture { w: p.w, h: p.h, bytes: path.metadata().map_or(0, |m| m.len()), shot }),
        small: shot.then(|| p.shrink((p.w as f32 * k) as u32, (p.h as f32 * k) as u32)),
        kind: StashKind::Image(path.to_string_lossy().into_owned()),
    })
}

/// Measures the computer when asked: `Some(true)` also lists what takes the most memory, `Some(false)` processor.
pub fn stats(link: &Link) -> Sender<Option<bool>> {
    let (tx, rx) = channel::<Option<bool>>();
    let link = link.clone();
    thread("stats", move || {
        let mut s = os::stats::Sampler::default();
        while let Ok(mut top) = rx.recv() {
            while let Ok(t) = rx.try_recv() {
                top = t;
            }
            let now = s.sample();
            link.send(Msg::Stats(now, top.map(|m| s.top(6, m))));
        }
    });
    tx
}

static APPS: AtomicU64 = AtomicU64::new(0);
pub fn apps(link: &Link) {
    let link = link.clone();
    let turn = APPS.fetch_add(1, SeqCst) + 1;
    thread("apps", move || {
        // Quick to read, so the bar does not wait for the list of apps to have its pins.
        link.send(Msg::Pins(os::apps::taskbar_pins()));
        let mut v = os::apps::installed();
        for g in os::apps::steam() {
            // Steam puts shortcuts of its own into the Start menu.
            if !v.iter().any(|a| a.name == g.name) {
                v.push(g);
            }
        }
        v.sort_by_key(|a| a.name.chars().flat_map(|c| soul_core::search::fold(c).to_lowercase()).collect::<String>());
        // A newer scan has started in the meantime.
        if APPS.load(SeqCst) == turn {
            link.send(Msg::Apps(v));
        }
    });
}
/// Remove an app, and tell when it is gone. An uninstaller asks questions and starts others to do the
/// work, so what counts is the list of Windows. After ten minutes nobody waits any more.
pub fn uninstall(link: &Link, a: os::apps::App) {
    let link = link.clone();
    thread("uninstall", move || {
        let there = || match &a.remove {
            Remove::Entry(e) => os::apps::listed(e),
            Remove::Steam(_) => os::apps::steam().iter().any(|g| g.id == a.id),
            _ => false,
        };
        let done = match os::apps::uninstall(&a.remove) {
            Ok(false) => return,
            Ok(true) => {
                let mut turns = 0;
                while there() {
                    turns += 1;
                    if turns > 300 {
                        return;
                    }
                    std::thread::sleep(Duration::from_secs(2));
                }
                Ok(())
            }
            Err(e) => Err(e),
        };
        link.send(Msg::Uninstalled(a.id, a.name, done));
    });
}
pub fn describe(link: &Link, exe: String) {
    let link = link.clone();
    thread("name", move || {
        let name = os::wins::describe(&exe);
        link.send(Msg::Name(exe, name));
    });
}
pub fn recent(link: &Link) {
    let link = link.clone();
    thread("recent", move || link.send(Msg::Recent(os::apps::recent(6))));
}
pub fn wallpapers(link: &Link) {
    let link = link.clone();
    thread("wallpapers", move || link.send(Msg::Wallpapers(os::wallpaper::choices(60))));
}

static QUERY: AtomicU64 = AtomicU64::new(0);
pub fn files(link: &Link, query: String) {
    let link = link.clone();
    let turn = QUERY.fetch_add(1, SeqCst) + 1;
    thread("files", move || {
        let hits = os::files::search(&query, 8).unwrap_or_default();
        // Something else was typed in the meantime.
        if QUERY.load(SeqCst) == turn {
            link.send(Msg::Files(query, hits));
        }
    });
}

pub fn weather(link: &Link, t: &Town) {
    let url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={:.3}&longitude={:.3}&current=temperature_2m,apparent_temperature,relative_humidity_2m,wind_speed_10m,weather_code,is_day&hourly=temperature_2m,weather_code,precipitation_probability&daily=weather_code,temperature_2m_max,temperature_2m_min&timezone=auto&forecast_days=7",
        t.lat, t.lon
    );
    let link = link.clone();
    thread("weather", move || link.send(Msg::Weather(os::web::get(&url).ok().and_then(|j| feeds::weather(&j)))));
}
pub fn towns(link: &Link, name: &str) {
    let lang = if soul_core::i18n::polish() { "pl" } else { "en" };
    let url = format!("https://geocoding-api.open-meteo.com/v1/search?count=6&language={lang}&name={}", soul_core::search::encode(name));
    let link = link.clone();
    thread("towns", move || link.send(Msg::Towns(os::web::get(&url).map(|j| feeds::towns(&j)).unwrap_or_default())));
}
/// Calendars from last year to next year; a calendar that cannot be fetched keeps its last copy.
pub fn calendars(link: &Link, urls: Vec<String>) {
    let link = link.clone();
    thread("calendars", move || {
        let today = Date::of(os::util::local_now());
        let dir = data_dir().join("calendars");
        let _ = std::fs::create_dir_all(&dir);
        let mut all = vec![];
        for u in &urls {
            let copy = dir.join(format!("{:016x}.ics", hash(u)));
            let text = match os::web::get(u) {
                Ok(t) if t.contains("BEGIN:VCALENDAR") => {
                    let _ = soul_core::store::write_atomic(&copy, t.as_bytes());
                    t
                }
                _ => std::fs::read_to_string(&copy).unwrap_or_default(),
            };
            all.extend(ics::events(&text, today.add(-60), today.add(370), &to_local));
        }
        all.sort_by_key(|e| e.start);
        link.send(Msg::Events(all));
    });
}
fn hash(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3))
}
pub fn github(link: &Link, user: &str) {
    if user.is_empty() || !user.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return;
    }
    let url = format!("https://github.com/users/{user}/contributions");
    let link = link.clone();
    thread("github", move || {
        if let Ok(t) = os::web::get(&url) {
            link.send(Msg::Github(feeds::contributions(&t)));
        }
    });
}

/// Where the status line command leaves what Claude Code told it.
pub fn claude_file() -> PathBuf {
    data_dir().join("claude.json")
}
fn age(p: &std::path::Path) -> Option<i64> {
    Some(p.metadata().ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as i64)
}
/// What the search for limits came upon.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    /// Accounts T3 Code knows; `None` when it is not on this PC.
    pub t3: Option<usize>,
    /// Accounts in each source of one's own.
    pub own: Vec<usize>,
    /// Live health status of every registered UsageProvider.
    pub providers: Vec<soul_core::agents::ProviderStatus>,
}

/// Where T3 Code keeps the state of its providers, one file for each.
fn t3_files() -> Option<Vec<PathBuf>> {
    let dir = std::fs::read_dir(os::agents::root()?.join("caches")).ok()?;
    let mut v: Vec<_> = dir.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "json")).collect();
    v.sort();
    Some(v)
}
/// Default public Hearth Supabase endpoint + publishable key (same public client config as the Hearth app).
pub const DEFAULT_HEARTH_URL: &str = "https://esptevwgjgfvwdxwesgs.supabase.co";
pub const DEFAULT_HEARTH_KEY: &str = "sb_publishable_j7d7CLZxW9KOezSpcoIbKg_kczS6szT";
pub const DEFAULT_HEARTH_APP_URL: &str = "https://hilltophearth.netlify.app";

/// Read saved Hearth Supabase sync configuration (stored locally in `hearth-sync.json`, refresh token DPAPI-encrypted).
#[derive(Clone, Debug, Default)]
pub struct HearthSync {
    pub url: String,
    pub key: String,
    pub household_id: String,
    pub app_url: String,
    /// Decrypted Supabase refresh token (persisted encrypted via Windows DPAPI, never stored in plaintext).
    pub refresh_token: String,
    /// Optional Hearth Display Token (read + mark chore done + post to Pip).
    pub display_token: String,
    /// Cached `people.id` for posting family messages under Hearth's `enforce_message` trigger.
    pub person_id: String,
}

impl HearthSync {
    pub fn effective_url(&self) -> &str {
        if self.url.trim().is_empty() {
            DEFAULT_HEARTH_URL
        } else {
            self.url.trim().trim_end_matches('/')
        }
    }
    pub fn effective_key(&self) -> &str {
        if self.key.trim().is_empty() {
            DEFAULT_HEARTH_KEY
        } else {
            self.key.trim()
        }
    }
    pub fn effective_app_url(&self) -> &str {
        if self.app_url.trim().is_empty() {
            DEFAULT_HEARTH_APP_URL
        } else {
            self.app_url.trim()
        }
    }
    pub fn is_connected(&self) -> bool {
        (!self.refresh_token.is_empty() && !self.household_id.is_empty()) || !self.display_token.is_empty() || (!self.url.is_empty() && !self.key.is_empty() && !self.household_id.is_empty())
    }
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut s, "{b:02x}");
    }
    s
}

fn hex_decode(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok()).collect()
}

fn protect_str(plain: &str) -> String {
    if plain.is_empty() {
        return String::new();
    }
    os::vault::protect_bytes(plain.as_bytes()).map(|b| hex_encode(&b)).unwrap_or_default()
}

fn unprotect_str(enc: &str) -> String {
    if enc.is_empty() {
        return String::new();
    }
    hex_decode(enc).and_then(|b| os::vault::unprotect_bytes(&b)).and_then(|p| String::from_utf8(p).ok()).unwrap_or_default()
}

/// Process-wide cache for the live Hearth JWT + mutex serializing refresh token rotation.
static HEARTH_AUTH: std::sync::OnceLock<std::sync::Mutex<(String, std::time::Instant)>> = std::sync::OnceLock::new();

fn hearth_auth_lock() -> &'static std::sync::Mutex<(String, std::time::Instant)> {
    HEARTH_AUTH.get_or_init(|| std::sync::Mutex::new((String::new(), std::time::Instant::now())))
}

pub fn load_hearth_sync() -> HearthSync {
    let Ok(raw) = std::fs::read_to_string(data_dir().join("hearth-sync.json")) else { return HearthSync::default() };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw) else { return HearthSync::default() };
    let get = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or_default().to_string();
    HearthSync {
        url: get("url"),
        key: get("key"),
        household_id: get("household_id"),
        app_url: get("app_url"),
        refresh_token: unprotect_str(&get("refresh_token_dpapi")),
        display_token: unprotect_str(&get("display_token_dpapi")),
        person_id: get("person_id"),
    }
}

pub fn save_hearth_sync(cfg: &HearthSync) -> std::io::Result<()> {
    let val = serde_json::json!({
        "url": cfg.url,
        "key": cfg.key,
        "household_id": cfg.household_id,
        "app_url": cfg.app_url,
        "refresh_token_dpapi": protect_str(&cfg.refresh_token),
        "display_token_dpapi": protect_str(&cfg.display_token),
        "person_id": cfg.person_id,
    });
    let json = serde_json::to_string_pretty(&val).map_err(std::io::Error::other)?;
    soul_core::store::write_atomic(&data_dir().join("hearth-sync.json"), json.as_bytes())
}

/// Connect to Hearth live using the household passcode (anonymous sign-in + `join_household` RPC,
/// identical to the Hearth web/mobile app).
pub fn hearth_connect_passcode(link: &Link, url: String, key: String, app_url: String, passcode: String, preferred_name: String) {
    let link = link.clone();
    thread("hearth-connect", move || {
        let code = passcode.trim().to_string();
        if code.len() < 8 {
            link.send(Msg::HearthConnected(Err("Passcode must be at least 8 characters".into())));
            return;
        }
        let base_url = if url.trim().is_empty() { DEFAULT_HEARTH_URL.to_string() } else { url.trim().trim_end_matches('/').to_string() };
        let api_key = if key.trim().is_empty() { DEFAULT_HEARTH_KEY.to_string() } else { key.trim().to_string() };
        let web_url = if app_url.trim().is_empty() { DEFAULT_HEARTH_APP_URL.to_string() } else { app_url.trim().to_string() };

        // 1. Anonymous Supabase sign-in.
        let hdrs = [("apikey", api_key.as_str()), ("Content-Type", "application/json")];
        let auth_raw = match os::web::request("POST", &format!("{base_url}/auth/v1/signup"), &hdrs, Some(b"{}")) {
            Ok(b) => b,
            Err(e) => {
                link.send(Msg::HearthConnected(Err(format!("Sign-in failed: {}", e.message()))));
                return;
            }
        };
        let auth_val: serde_json::Value = match serde_json::from_str(&auth_raw) {
            Ok(v) => v,
            Err(_) => {
                link.send(Msg::HearthConnected(Err("Invalid response from Hearth auth".into())));
                return;
            }
        };
        let access_token = auth_val.get("access_token").and_then(|x| x.as_str()).unwrap_or_default().to_string();
        let refresh_token = auth_val.get("refresh_token").and_then(|x| x.as_str()).unwrap_or_default().to_string();
        let expires_in = auth_val.get("expires_in").and_then(|x| x.as_u64()).unwrap_or(3000);
        if access_token.is_empty() || refresh_token.is_empty() {
            link.send(Msg::HearthConnected(Err("Supabase did not return session credentials".into())));
            return;
        }

        // 2. Join the household with the passcode via Hearth's `join_household` RPC.
        let bearer = format!("Bearer {access_token}");
        let jhdrs = [("apikey", api_key.as_str()), ("Authorization", bearer.as_str()), ("Content-Type", "application/json")];
        let payload = serde_json::json!({ "p_passcode": code }).to_string();
        let join_raw = match os::web::request("POST", &format!("{base_url}/rest/v1/rpc/join_household"), &jhdrs, Some(payload.as_bytes())) {
            Ok(b) => b,
            Err(e) => {
                link.send(Msg::HearthConnected(Err(format!("Passcode rejected: {}", e.message()))));
                return;
            }
        };
        let joined = serde_json::from_str::<serde_json::Value>(&join_raw).ok().and_then(|v| v.as_array()?.first().cloned());
        let Some(hh) = joined else {
            link.send(Msg::HearthConnected(Err("Incorrect passcode — no matching Hearth found".into())));
            return;
        };
        let hid = hh.get("id").and_then(|x| x.as_str()).unwrap_or_default().to_string();
        let hname = hh.get("name").and_then(|x| x.as_str()).unwrap_or("Hearth").to_string();
        if hid.is_empty() {
            link.send(Msg::HearthConnected(Err("Incorrect passcode — no matching Hearth found".into())));
            return;
        }

        // Cache JWT and persist DPAPI-encrypted refresh token locally.
        if let Ok(mut g) = hearth_auth_lock().lock() {
            *g = (access_token, std::time::Instant::now() + std::time::Duration::from_secs(expires_in.saturating_sub(60)));
        }
        let sync = HearthSync { url: base_url, key: api_key, household_id: hid, app_url: web_url, refresh_token, display_token: String::new(), person_id: String::new() };
        if let Err(e) = save_hearth_sync(&sync) {
            link.send(Msg::HearthConnected(Err(format!("Failed to save credentials: {e}"))));
            return;
        }
        link.send(Msg::HearthConnected(Ok(hname)));
        hearth(&link, preferred_name);
    });
}

/// Obtain a live `Authorization: Bearer ...` token, auto-refreshing and persisting rotated Supabase refresh tokens.
fn hearth_bearer(sync: &mut HearthSync) -> Result<String, String> {
    if sync.refresh_token.is_empty() {
        // Fallback: legacy service-role JWT or direct key.
        return Ok(sync.effective_key().to_string());
    }
    let mut guard = hearth_auth_lock().lock().map_err(|_| "Auth lock poisoned".to_string())?;
    let now = std::time::Instant::now();
    if !guard.0.is_empty() && guard.1 > now {
        return Ok(guard.0.clone());
    }
    // Reload latest refresh token from disk in case another thread rotated it just before us.
    let latest = load_hearth_sync();
    if !latest.refresh_token.is_empty() {
        sync.refresh_token = latest.refresh_token;
    }
    let url = sync.effective_url().to_string();
    let api_key = sync.effective_key().to_string();
    let hdrs = [("apikey", api_key.as_str()), ("Content-Type", "application/json")];
    let body = serde_json::json!({ "refresh_token": sync.refresh_token }).to_string();
    let resp = os::web::request("POST", &format!("{url}/auth/v1/token?grant_type=refresh_token"), &hdrs, Some(body.as_bytes()))
        .map_err(|e| format!("Session expired — re-enter Hearth passcode ({})", e.message()))?;
    let v: serde_json::Value = serde_json::from_str(&resp).map_err(|_| "Bad auth refresh response".to_string())?;
    let access = v.get("access_token").and_then(|x| x.as_str()).unwrap_or_default().to_string();
    let new_refresh = v.get("refresh_token").and_then(|x| x.as_str()).unwrap_or_default().to_string();
    let expires_in = v.get("expires_in").and_then(|x| x.as_u64()).unwrap_or(3000);
    if access.is_empty() {
        return Err("Session refresh returned no token".into());
    }
    if !new_refresh.is_empty() && new_refresh != sync.refresh_token {
        sync.refresh_token = new_refresh;
        let _ = save_hearth_sync(sync);
    }
    *guard = (access.clone(), now + std::time::Duration::from_secs(expires_in.saturating_sub(60)));
    Ok(access)
}

pub fn hearth(link: &Link, preferred_name: String) {
    let link = link.clone();
    thread("hearth", move || {
        let dir = data_dir();
        let cache = dir.join("hearth.json");
        let mut sync = load_hearth_sync();
        if sync.is_connected() {
            match fetch_hearth_live(&mut sync, &preferred_name) {
                Ok(live) => {
                    if let Ok(json) = serde_json::to_string_pretty(&live) {
                        let _ = soul_core::store::write_atomic(&cache, json.as_bytes());
                    }
                    link.send(Msg::HearthStatus(String::new()));
                    link.send(Msg::Hearth(Some(live)));
                    return;
                }
                Err(err) => {
                    link.send(Msg::HearthStatus(err));
                }
            }
        }
        let h = std::fs::read_to_string(&cache).ok().and_then(|t| feeds::hearth(&t));
        link.send(Msg::Hearth(h));
    });
}

fn fetch_hearth_live(sync: &mut HearthSync, preferred_name: &str) -> Result<feeds::Hearth, String> {
    let url = sync.effective_url().to_string();
    let api_key = sync.effective_key().to_string();
    let app_url = sync.effective_app_url().to_string();
    if !sync.display_token.is_empty() {
        return fetch_hearth_display(&url, &api_key, &sync.display_token, &app_url);
    }
    let hid = sync.household_id.trim().to_string();
    if hid.is_empty() {
        return Err("No household connected yet".into());
    }
    let bearer = hearth_bearer(sync)?;
    let auth = format!("Bearer {bearer}");
    let hdrs = [("apikey", api_key.as_str()), ("Authorization", auth.as_str()), ("Accept", "application/json")];
    let json_hdrs = [("apikey", api_key.as_str()), ("Authorization", auth.as_str()), ("Content-Type", "application/json")];
    let today = Date::of(os::util::local_now());
    let today_iso = format!("{:04}-{:02}-{:02}", today.y, today.m, today.d);
    // Hearth stores `days_of_week` in JS convention (0 = Sunday .. 6 = Saturday).
    let js_dow = ((today.weekday() + 1) % 7) as i64;

    // Best-effort: make sure today's recurring chore instances exist even if nobody opened the app yet today.
    let ensure_body = serde_json::json!({ "p_household": hid, "p_date": today_iso }).to_string();
    let _ = os::web::request("POST", &format!("{url}/rest/v1/rpc/ensure_daily_chore_instances"), &json_hdrs, Some(ensure_body.as_bytes()));

    let get = |path: &str| -> Result<serde_json::Value, String> {
        let body = os::web::request("GET", &format!("{url}/rest/v1/{path}"), &hdrs, None).map_err(|e| e.message())?;
        serde_json::from_str(&body).map_err(|_| "Invalid JSON from Hearth".to_string())
    };

    let hh_arr = get(&format!("households?id=eq.{hid}&select=name"))?;
    let household =
        hh_arr.as_array().and_then(|a| a.first()).and_then(|x| x.get("name")).and_then(|x| x.as_str()).ok_or_else(|| "Access denied — enter your Hearth passcode to connect".to_string())?.to_string();

    // Cache the user's `person_id` from `people` so Family board posts satisfy Hearth's `enforce_message` trigger.
    if sync.person_id.is_empty() {
        if let Ok(pv) = get(&format!("people?household_id=eq.{hid}&select=id,name&order=sort_order")) {
            if let Some(arr) = pv.as_array() {
                let want = preferred_name.trim().to_ascii_lowercase();
                let picked = arr.iter().find(|p| !want.is_empty() && p.get("name").and_then(|x| x.as_str()).is_some_and(|n| n.to_ascii_lowercase().contains(&want))).or_else(|| arr.first());
                if let Some(pid) = picked.and_then(|p| p.get("id")).and_then(|x| x.as_str()) {
                    sync.person_id = pid.to_string();
                    let _ = save_hearth_sync(sync);
                }
            }
        }
    }

    let meal = get(&format!("meals?household_id=eq.{hid}&meal_date=eq.{today_iso}&select=title,notes&limit=1")).ok().and_then(|v| v.as_array()?.first().cloned());
    let dinner = meal.as_ref().and_then(|m| m.get("title")?.as_str()).unwrap_or_default().to_string();
    let dinner_notes = meal.as_ref().and_then(|m| m.get("notes")?.as_str()).unwrap_or_default().to_string();

    let chores: Vec<feeds::HearthChore> = get(&format!("chore_instances?household_id=eq.{hid}&scheduled_date=eq.{today_iso}&status=neq.skipped&select=id,status,chores(name),people(name)"))
        .ok()
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default()
        .into_iter()
        .filter_map(|r| {
            let id = r.get("id")?.as_str()?.to_string();
            let name = r.pointer("/chores/name")?.as_str()?.to_string();
            let assignee = r.pointer("/people/name").and_then(|x| x.as_str()).unwrap_or_default().to_string();
            let done = r.get("status").and_then(|x| x.as_str()) == Some("done");
            Some(feeds::HearthChore { id, name, assignee, done })
        })
        .collect();

    let events: Vec<feeds::HearthEvent> = get(&format!("events?household_id=eq.{hid}&select=title,start_time,event_date,end_date,days_of_week,exception_dates"))
        .ok()
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default()
        .into_iter()
        .filter_map(|e| {
            let title = e.get("title")?.as_str()?.to_string();
            if title.to_ascii_uppercase().contains("UBC") {
                return None;
            }
            if e.get("exception_dates").and_then(|x| x.as_array()).is_some_and(|a| a.iter().any(|d| d.as_str() == Some(today_iso.as_str()))) {
                return None;
            }
            let on_date = e.get("event_date").and_then(|x| x.as_str()) == Some(today_iso.as_str());
            let end_ok = e.get("end_date").and_then(|x| x.as_str()).is_none_or(|ed| ed >= today_iso.as_str());
            let on_dow = end_ok && e.get("days_of_week").and_then(|x| x.as_array()).is_some_and(|a| a.iter().any(|d| d.as_i64() == Some(js_dow)));
            if !on_date && !on_dow {
                return None;
            }
            let time = e.get("start_time").and_then(|x| x.as_str()).map(|s| s.get(..5).unwrap_or(s).to_string()).unwrap_or_default();
            Some(feeds::HearthEvent { title, time })
        })
        .collect();

    let groceries_left = get(&format!("grocery_items?household_id=eq.{hid}&done=eq.false&select=id")).ok().and_then(|v| v.as_array().map(|a| a.len() as u32)).unwrap_or(0);

    let messages: Vec<feeds::HearthMsg> = get(&format!("messages?household_id=eq.{hid}&select=id,author_label,body,people(name)&order=created_at.desc&limit=5"))
        .ok()
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default()
        .into_iter()
        .filter_map(|m| {
            let id = m.get("id").and_then(|x| x.as_str()).unwrap_or_default().to_string();
            let label = m.get("author_label").and_then(|x| x.as_str()).unwrap_or_default();
            let author = if !label.is_empty() { label.to_string() } else { m.pointer("/people/name").and_then(|x| x.as_str()).unwrap_or("Hearth").to_string() };
            let body = m.get("body")?.as_str()?.lines().next().unwrap_or_default().to_string();
            Some(feeds::HearthMsg { id, author, body })
        })
        .collect();

    Ok(feeds::Hearth { household, url: app_url, dinner, dinner_notes, chores, events, groceries_left, messages })
}

fn fetch_hearth_display(url: &str, api_key: &str, token: &str, app_url: &str) -> Result<feeds::Hearth, String> {
    let hdrs = [("apikey", api_key), ("Authorization", &format!("Bearer {api_key}")), ("Content-Type", "application/json")];
    let payload = serde_json::json!({ "p_token": token }).to_string();
    let raw = os::web::request("POST", &format!("{url}/rest/v1/rpc/get_display_data"), &hdrs, Some(payload.as_bytes())).map_err(|e| e.message())?;
    let v: serde_json::Value = serde_json::from_str(&raw).map_err(|_| "Invalid display response".to_string())?;
    if v.is_null() {
        return Err("Display token was revoked or invalid".into());
    }
    let today_iso = v.get("today").and_then(|x| x.as_str()).unwrap_or_default();
    let household = v.pointer("/household/name").and_then(|x| x.as_str()).unwrap_or("Hearth").to_string();
    let people: std::collections::HashMap<String, String> =
        v.get("people").and_then(|x| x.as_array()).into_iter().flatten().filter_map(|p| Some((p.get("id")?.as_str()?.to_string(), p.get("name")?.as_str()?.to_string()))).collect();
    let meal = v.get("meals").and_then(|x| x.as_array()).and_then(|a| a.iter().find(|m| m.get("meal_date").and_then(|d| d.as_str()) == Some(today_iso)));
    let dinner = meal.and_then(|m| m.get("title")?.as_str()).unwrap_or_default().to_string();
    let chores = v
        .get("chores")
        .and_then(|x| x.as_array())
        .into_iter()
        .flatten()
        .filter_map(|c| {
            let status = c.get("status").and_then(|x| x.as_str()).unwrap_or("todo");
            if status == "skipped" {
                return None;
            }
            let assignee = c.get("assignee_id").and_then(|x| x.as_str()).and_then(|id| people.get(id)).cloned().unwrap_or_default();
            Some(feeds::HearthChore { id: c.get("id")?.as_str()?.to_string(), name: c.get("name")?.as_str()?.to_string(), assignee, done: status == "done" })
        })
        .collect();
    let today = Date::of(os::util::local_now());
    let js_dow = ((today.weekday() + 1) % 7) as i64;
    let events = v
        .get("events")
        .and_then(|x| x.as_array())
        .into_iter()
        .flatten()
        .filter_map(|e| {
            let title = e.get("title")?.as_str()?.to_string();
            if title.to_ascii_uppercase().contains("UBC") {
                return None;
            }
            let on_date = e.get("event_date").and_then(|x| x.as_str()) == Some(today_iso);
            let on_dow = e.get("days_of_week").and_then(|x| x.as_array()).is_some_and(|a| a.iter().any(|d| d.as_i64() == Some(js_dow)));
            if !on_date && !on_dow {
                return None;
            }
            let time = e.get("start_time").and_then(|x| x.as_str()).map(|s| s.get(..5).unwrap_or(s).to_string()).unwrap_or_default();
            Some(feeds::HearthEvent { title, time })
        })
        .collect();
    let msgs_raw = os::web::request("POST", &format!("{url}/rest/v1/rpc/display_recent_pip_messages"), &hdrs, Some(payload.as_bytes())).ok();
    let messages = msgs_raw
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default()
        .into_iter()
        .rev()
        .take(5)
        .filter_map(|m| {
            Some(feeds::HearthMsg {
                id: m.get("id").and_then(|x| x.as_str()).unwrap_or_default().to_string(),
                author: m.get("author_label").and_then(|x| x.as_str()).unwrap_or("Hearth").to_string(),
                body: m.get("body")?.as_str()?.lines().next().unwrap_or_default().to_string(),
            })
        })
        .collect();
    Ok(feeds::Hearth { household, url: app_url.to_string(), dinner, dinner_notes: String::new(), chores, events, groceries_left: 0, messages })
}

pub fn hearth_patch_chore(link: &Link, idx: usize, id: String, done: bool) {
    let link = link.clone();
    thread("hearth-patch", move || {
        let mut sync = load_hearth_sync();
        if !sync.is_connected() || id.is_empty() {
            link.send(Msg::HearthChoreRollback(idx, !done));
            return;
        }
        let url = sync.effective_url().to_string();
        let api_key = sync.effective_key().to_string();
        if !sync.display_token.is_empty() {
            if !done {
                link.send(Msg::HearthChoreRollback(idx, !done));
                return;
            }
            let auth = format!("Bearer {api_key}");
            let hdrs = [("apikey", api_key.as_str()), ("Authorization", auth.as_str()), ("Content-Type", "application/json")];
            let body = serde_json::json!({ "p_token": sync.display_token, "p_chore_instance_id": id }).to_string();
            if os::web::request("POST", &format!("{url}/rest/v1/rpc/display_mark_chore_done"), &hdrs, Some(body.as_bytes())).is_err() {
                link.send(Msg::HearthChoreRollback(idx, !done));
            }
            return;
        }
        let Ok(bearer) = hearth_bearer(&mut sync) else {
            link.send(Msg::HearthChoreRollback(idx, !done));
            return;
        };
        let auth = format!("Bearer {bearer}");
        let hdrs = [("apikey", api_key.as_str()), ("Authorization", auth.as_str()), ("Content-Type", "application/json")];
        let body = format!(r#"{{"status":"{}"}}"#, if done { "done" } else { "todo" });
        if os::web::request("PATCH", &format!("{url}/rest/v1/chore_instances?id=eq.{id}"), &hdrs, Some(body.as_bytes())).is_err() {
            link.send(Msg::HearthChoreRollback(idx, !done));
        }
    });
}

pub fn hearth_add_grocery(link: &Link, item: String, preferred_name: String) {
    let link = link.clone();
    thread("hearth-grocery", move || {
        let mut sync = load_hearth_sync();
        if !sync.is_connected() || sync.household_id.is_empty() {
            return;
        }
        let Ok(bearer) = hearth_bearer(&mut sync) else { return };
        let url = sync.effective_url().to_string();
        let api_key = sync.effective_key().to_string();
        let auth = format!("Bearer {bearer}");
        let hdrs = [("apikey", api_key.as_str()), ("Authorization", auth.as_str()), ("Content-Type", "application/json")];
        let payload = serde_json::json!({ "p_household": sync.household_id, "p_name": item }).to_string();
        if os::web::request("POST", &format!("{url}/rest/v1/rpc/add_grocery"), &hdrs, Some(payload.as_bytes())).is_ok() {
            hearth(&link, preferred_name);
        }
    });
}

pub fn hearth_send_msg(link: &Link, author: String, body: String, preferred_name: String) {
    let link = link.clone();
    thread("hearth-msg", move || {
        let mut sync = load_hearth_sync();
        if !sync.is_connected() {
            return;
        }
        let url = sync.effective_url().to_string();
        let api_key = sync.effective_key().to_string();
        if !sync.display_token.is_empty() {
            let auth = format!("Bearer {api_key}");
            let hdrs = [("apikey", api_key.as_str()), ("Authorization", auth.as_str()), ("Content-Type", "application/json")];
            let payload = serde_json::json!({ "p_token": sync.display_token, "p_body": body }).to_string();
            if os::web::request("POST", &format!("{url}/rest/v1/rpc/display_post_message"), &hdrs, Some(payload.as_bytes())).is_ok() {
                hearth(&link, preferred_name);
            }
            return;
        }
        let Ok(bearer) = hearth_bearer(&mut sync) else { return };
        let auth = format!("Bearer {bearer}");
        let hdrs = [("apikey", api_key.as_str()), ("Authorization", auth.as_str()), ("Content-Type", "application/json")];
        // Ensure we have a valid `person_id` for Hearth's `enforce_message` trigger.
        if sync.person_id.is_empty() && !sync.household_id.is_empty() {
            if let Ok(raw) = os::web::request("GET", &format!("{url}/rest/v1/people?household_id=eq.{}&select=id,name&order=sort_order", sync.household_id), &hdrs, None) {
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw) {
                    if let Some(arr) = v.as_array() {
                        let want = author.to_ascii_lowercase();
                        let picked = arr.iter().find(|p| p.get("name").and_then(|x| x.as_str()).is_some_and(|n| n.to_ascii_lowercase().contains(&want))).or_else(|| arr.first());
                        if let Some(pid) = picked.and_then(|p| p.get("id")).and_then(|x| x.as_str()) {
                            sync.person_id = pid.to_string();
                            let _ = save_hearth_sync(&sync);
                        }
                    }
                }
            }
        }
        let payload = serde_json::json!({
            "household_id": sync.household_id,
            "author_kind": "person",
            "person_id": if sync.person_id.is_empty() { serde_json::Value::Null } else { serde_json::Value::String(sync.person_id.clone()) },
            "author_label": author,
            "body": body,
            "addressee": "all",
        })
        .to_string();
        if os::web::request("POST", &format!("{url}/rest/v1/messages"), &hdrs, Some(payload.as_bytes())).is_ok() {
            hearth(&link, preferred_name);
        }
    });
}

pub fn sports_games(link: &Link, spec: String) {
    let link = link.clone();
    thread("sports", move || {
        let teams = feeds::parse_sports_teams(&spec);
        if teams.is_empty() {
            return link.send(Msg::Games(vec![]));
        }
        let today = Date::of(os::util::local_now());
        let today_iso = format!("{:04}-{:02}-{:02}", today.y, today.m, today.d);
        let mut by_league: std::collections::BTreeMap<String, Vec<String>> = Default::default();
        for (l, t) in teams {
            by_league.entry(l).or_default().push(t);
        }
        let mut out = vec![];
        for (league, list) in by_league {
            let Some((code, api, default_url)) = feeds::espn_scoreboard_url(&league) else { continue };
            let json = os::web::get(api).unwrap_or_default();
            for team in list {
                let found = feeds::game_from_espn(&json, code, &team, &today_iso, default_url).or_else(|| {
                    let team_url = feeds::espn_team_url(&league, &team)?;
                    let team_json = fetched_for(&team_url, 600);
                    feeds::team_next_game_from_espn(&team_json, code, &team, &today_iso, default_url)
                });
                if let Some(mut g) = found {
                    if g.league == "NFL" && !g.event_id.is_empty() && (g.live || g.final_game) {
                        let sum_url = format!("https://site.api.espn.com/apis/site/v2/sports/football/nfl/summary?event={}", g.event_id);
                        if let Ok(sum_json) = os::web::get(&sum_url) {
                            feeds::attach_nfl_drive(&mut g, &sum_json);
                        }
                    }
                    out.push(g);
                }
            }
        }
        out.sort_by_key(|g| (!g.live, !g.today, g.final_game));
        link.send(Msg::Games(out));
    });
}

/// Fetch every live/today/recent game across an entire league (`nfl`, `nba`, `mlb`, `nhl`).
pub fn sports_league(link: &Link, league: String) {
    let link = link.clone();
    thread("sports-league", move || {
        let Some((code, api, default_url)) = feeds::espn_scoreboard_url(&league) else {
            return link.send(Msg::LeagueGames(league, vec![]));
        };
        let Ok(json) = os::web::get(api) else {
            return link.send(Msg::LeagueGames(league, vec![]));
        };
        let today = Date::of(os::util::local_now());
        let today_iso = format!("{:04}-{:02}-{:02}", today.y, today.m, today.d);
        let list = feeds::league_games_from_espn(&json, code, &today_iso, default_url);
        link.send(Msg::LeagueGames(league, list));
    });
}

/// Fetch ESPN Gamecast drive summary on-demand when the user expands an NFL game pill.
pub fn sports_drive(link: &Link, event_id: String) {
    let link = link.clone();
    thread("sports-drive", move || {
        let url = format!("https://site.api.espn.com/apis/site/v2/sports/football/nfl/summary?event={event_id}");
        if let Ok(json) = os::web::get(&url) {
            link.send(Msg::GameDrive(event_id, json));
        }
    });
}

/// Poll all registered local `AgentProvider`s with per-provider error isolation.
pub fn agents(link: &Link, cfg: &soul_core::config::Alerts) {
    let (link, cfg) = (link.clone(), cfg.clone());
    thread("agents", move || {
        use soul_core::agents::{Phase, ProviderHealth, ProviderStatus};
        let mut all: Vec<Agent> = vec![];
        let mut statuses: Vec<ProviderStatus> = vec![];
        for provider in os::agents::default_providers() {
            if !cfg.agent_provider_enabled(provider.id()) {
                statuses.push(ProviderStatus { id: provider.id(), name: provider.name(), description: provider.description(), health: ProviderHealth::Disabled });
                continue;
            }
            let poll = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| provider.poll()));
            match poll {
                Ok(res) => {
                    all.extend(res.data);
                    statuses.push(ProviderStatus { id: provider.id(), name: provider.name(), description: provider.description(), health: res.health });
                }
                Err(_) => {
                    statuses.push(ProviderStatus { id: provider.id(), name: provider.name(), description: provider.description(), health: ProviderHealth::Error("Provider failed".into()) });
                }
            }
        }
        all.sort_by_key(|a| (!a.phase.waits(), a.phase != Phase::Working));
        link.send(Msg::Agents((!all.is_empty()).then_some(all), statuses));
    });
}

fn usage_health(plans: &[Plan]) -> soul_core::agents::ProviderHealth {
    if plans.is_empty() {
        soul_core::agents::ProviderHealth::Idle
    } else {
        soul_core::agents::ProviderHealth::Active(plans.len())
    }
}

struct T3UsageProvider;
impl usage::UsageProvider for T3UsageProvider {
    fn id(&self) -> &'static str {
        "t3"
    }
    fn name(&self) -> &'static str {
        "T3 Code"
    }
    fn description(&self) -> &'static str {
        "Reads local T3 Code provider caches (read-only)"
    }
    fn poll(&self) -> soul_core::agents::ProviderPoll<Vec<Plan>> {
        let Some(files) = t3_files() else {
            return soul_core::agents::ProviderPoll { data: vec![], health: soul_core::agents::ProviderHealth::NotInstalled };
        };
        let mut plans: Vec<Plan> = files.iter().filter_map(|f| usage::t3(&std::fs::read_to_string(f).ok()?)).collect();
        let newest = plans.iter().map(|p| p.seen).max().unwrap_or(0);
        plans.retain(|p| p.seen > newest - 86400);
        let health = usage_health(&plans);
        soul_core::agents::ProviderPoll { data: plans, health }
    }
}

struct ClaudeUsageProvider;
impl usage::UsageProvider for ClaudeUsageProvider {
    fn id(&self) -> &'static str {
        "claude"
    }
    fn name(&self) -> &'static str {
        "Claude Code"
    }
    fn description(&self) -> &'static str {
        "Reads Claude Code status-line cache or local ~/.claude transcripts"
    }
    fn poll(&self) -> soul_core::agents::ProviderPoll<Vec<Plan>> {
        use std::io::{Read, Seek, SeekFrom};
        let f = claude_file();
        if let Some(plan) = std::fs::read_to_string(&f).ok().and_then(|t| usage::claude(&t, age(&f)?)) {
            return soul_core::agents::ProviderPoll { data: vec![plan], health: soul_core::agents::ProviderHealth::Active(1) };
        }
        let base = std::env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from).or_else(|| std::env::var_os("USERPROFILE").map(|h| PathBuf::from(h).join(".claude")));
        let Some(projects_dir) = base.map(|b| b.join("projects")).filter(|d| d.is_dir()) else {
            return soul_core::agents::ProviderPoll { data: vec![], health: soul_core::agents::ProviderHealth::NotInstalled };
        };
        let mut files: Vec<(i64, PathBuf)> = vec![];
        for d in std::fs::read_dir(&projects_dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()) {
            for p in std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "jsonl")) {
                if let Some(at) = age(&p) {
                    files.push((at, p));
                }
            }
        }
        files.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
        let found = files.iter().take(5).find_map(|(at, path)| {
            let mut file = std::fs::File::open(path).ok()?;
            let len = file.metadata().ok()?.len();
            file.seek(SeekFrom::Start(len.saturating_sub(256 << 10))).ok()?;
            let mut b = vec![];
            file.read_to_end(&mut b).ok()?;
            usage::claude_jsonl(&String::from_utf8_lossy(&b), *at)
        });
        let plans: Vec<Plan> = found.into_iter().collect();
        let health = usage_health(&plans);
        soul_core::agents::ProviderPoll { data: plans, health }
    }
}

struct CodexUsageProvider;
impl usage::UsageProvider for CodexUsageProvider {
    fn id(&self) -> &'static str {
        "codex"
    }
    fn name(&self) -> &'static str {
        "Codex"
    }
    fn description(&self) -> &'static str {
        "Reads rate limits from local ~/.codex/sessions JSONL logs"
    }
    fn poll(&self) -> soul_core::agents::ProviderPoll<Vec<Plan>> {
        let Some(root) = std::env::var_os("USERPROFILE").map(|h| PathBuf::from(h).join(r".codex\sessions")).filter(|d| d.is_dir()) else {
            return soul_core::agents::ProviderPoll { data: vec![], health: soul_core::agents::ProviderHealth::NotInstalled };
        };
        let _ = root;
        let plans: Vec<Plan> = codex().into_iter().collect();
        let health = usage_health(&plans);
        soul_core::agents::ProviderPoll { data: plans, health }
    }
}

struct GeminiUsageProvider;
impl usage::UsageProvider for GeminiUsageProvider {
    fn id(&self) -> &'static str {
        "gemini"
    }
    fn name(&self) -> &'static str {
        "Gemini CLI"
    }
    fn description(&self) -> &'static str {
        "Reads local ~/.gemini CLI telemetry with gemini-limits.json fallback"
    }
    fn poll(&self) -> soul_core::agents::ProviderPoll<Vec<Plan>> {
        let mut plans = vec![];
        let mut installed = false;
        if let Some(home) = std::env::var_os("USERPROFILE").map(PathBuf::from) {
            let gdir = home.join(".gemini");
            if gdir.is_dir() {
                installed = true;
                for name in ["quota.json", "telemetry.json", "usage.json", "stats.json"] {
                    let p = gdir.join(name);
                    if let Ok(raw) = std::fs::read_to_string(&p) {
                        if let Some(plan) = usage::gemini_cli(&raw, age(&p).unwrap_or(0)) {
                            plans.push(plan);
                            break;
                        }
                    }
                }
            }
        }
        // Fallback to manual `gemini-limits.json` in Soul's data directory.
        let gf = data_dir().join("gemini-limits.json");
        if let Ok(raw) = std::fs::read_to_string(&gf) {
            installed = true;
            if let Some(plan) = usage::gemini_cli(&raw, age(&gf).unwrap_or(0)) {
                plans.push(plan);
            }
        }
        let health = if !installed { soul_core::agents::ProviderHealth::NotInstalled } else { usage_health(&plans) };
        soul_core::agents::ProviderPoll { data: plans, health }
    }
}

struct CursorUsageProvider;
impl usage::UsageProvider for CursorUsageProvider {
    fn id(&self) -> &'static str {
        "cursor"
    }
    fn name(&self) -> &'static str {
        "Cursor"
    }
    fn description(&self) -> &'static str {
        "Reads Cursor local usage telemetry from state.vscdb (read-only)"
    }
    fn poll(&self) -> soul_core::agents::ProviderPoll<Vec<Plan>> {
        let mut installed = false;
        let mut plans = vec![];
        if let Some((entries, seen)) = os::agents::read_vscdb_usage_entries("Cursor") {
            installed = true;
            for raw in entries {
                if let Some(p) = usage::cursor_usage(&raw, seen) {
                    plans.push(p);
                    break;
                }
            }
        }
        if plans.is_empty() {
            if let Some(home) = std::env::var_os("USERPROFILE").map(PathBuf::from) {
                let p = home.join(r".cursor\usage.json");
                if let Ok(raw) = std::fs::read_to_string(&p) {
                    installed = true;
                    if let Some(plan) = usage::cursor_usage(&raw, age(&p).unwrap_or(0)) {
                        plans.push(plan);
                    }
                }
            }
        }
        let health = if !installed { soul_core::agents::ProviderHealth::NotInstalled } else { usage_health(&plans) };
        soul_core::agents::ProviderPoll { data: plans, health }
    }
}

struct CopilotUsageProvider;
impl usage::UsageProvider for CopilotUsageProvider {
    fn id(&self) -> &'static str {
        "copilot"
    }
    fn name(&self) -> &'static str {
        "GitHub Copilot"
    }
    fn description(&self) -> &'static str {
        "Reads VS Code Copilot local quota snapshots (read-only)"
    }
    fn poll(&self) -> soul_core::agents::ProviderPoll<Vec<Plan>> {
        let mut installed = false;
        let mut plans = vec![];
        if let Some((entries, seen)) = os::agents::read_vscdb_usage_entries("Code") {
            installed = true;
            for raw in entries {
                if let Some(p) = usage::copilot_usage(&raw, seen) {
                    plans.push(p);
                    break;
                }
            }
        }
        if plans.is_empty() {
            for candidate in [
                std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join(r"github-copilot\usage.json")),
                std::env::var_os("USERPROFILE").map(|d| PathBuf::from(d).join(r".config\github-copilot\usage.json")),
            ]
            .into_iter()
            .flatten()
            {
                if let Ok(raw) = std::fs::read_to_string(&candidate) {
                    installed = true;
                    if let Some(plan) = usage::copilot_usage(&raw, age(&candidate).unwrap_or(0)) {
                        plans.push(plan);
                        break;
                    }
                }
            }
        }
        let health = if !installed { soul_core::agents::ProviderHealth::NotInstalled } else { usage_health(&plans) };
        soul_core::agents::ProviderPoll { data: plans, health }
    }
}

struct WindsurfUsageProvider;
impl usage::UsageProvider for WindsurfUsageProvider {
    fn id(&self) -> &'static str {
        "windsurf"
    }
    fn name(&self) -> &'static str {
        "Windsurf"
    }
    fn description(&self) -> &'static str {
        "Reads Windsurf / Codeium local credit telemetry (read-only)"
    }
    fn poll(&self) -> soul_core::agents::ProviderPoll<Vec<Plan>> {
        let mut installed = false;
        let mut plans = vec![];
        if let Some((entries, seen)) = os::agents::read_vscdb_usage_entries("Windsurf") {
            installed = true;
            for raw in entries {
                if let Some(p) = usage::windsurf_usage(&raw, seen) {
                    plans.push(p);
                    break;
                }
            }
        }
        if plans.is_empty() {
            if let Some(home) = std::env::var_os("USERPROFILE").map(PathBuf::from) {
                let dir = home.join(r".codeium\windsurf");
                if dir.is_dir() {
                    installed = true;
                    for name in ["usage.json", "credits.json", "plan.json"] {
                        let p = dir.join(name);
                        if let Ok(raw) = std::fs::read_to_string(&p) {
                            if let Some(plan) = usage::windsurf_usage(&raw, age(&p).unwrap_or(0)) {
                                plans.push(plan);
                                break;
                            }
                        }
                    }
                }
            }
        }
        let health = if !installed { soul_core::agents::ProviderHealth::NotInstalled } else { usage_health(&plans) };
        soul_core::agents::ProviderPoll { data: plans, health }
    }
}

struct OllamaUsageProvider;
impl usage::UsageProvider for OllamaUsageProvider {
    fn id(&self) -> &'static str {
        "ollama"
    }
    fn name(&self) -> &'static str {
        "Ollama"
    }
    fn description(&self) -> &'static str {
        "Reads local Ollama loaded models from http://127.0.0.1:11434/api/ps"
    }
    fn poll(&self) -> soul_core::agents::ProviderPoll<Vec<Plan>> {
        let Ok(raw) = os::web::request("GET", "http://127.0.0.1:11434/api/ps", &[], None) else {
            return soul_core::agents::ProviderPoll { data: vec![], health: soul_core::agents::ProviderHealth::NotInstalled };
        };
        let plans: Vec<Plan> = usage::ollama_ps(&raw, os::util::now()).into_iter().collect();
        let health = usage_health(&plans);
        soul_core::agents::ProviderPoll { data: plans, health }
    }
}

/// Shared registry of all built-in local usage providers.
pub fn default_usage_providers() -> &'static [Box<dyn usage::UsageProvider>] {
    static REGISTRY: std::sync::OnceLock<Vec<Box<dyn usage::UsageProvider>>> = std::sync::OnceLock::new();
    REGISTRY.get_or_init(|| {
        vec![
            Box::new(T3UsageProvider),
            Box::new(ClaudeUsageProvider),
            Box::new(CodexUsageProvider),
            Box::new(GeminiUsageProvider),
            Box::new(CursorUsageProvider),
            Box::new(CopilotUsageProvider),
            Box::new(WindsurfUsageProvider),
            Box::new(OllamaUsageProvider),
        ]
    })
}

/// Static catalog of registered usage providers (used before the first poll finishes).
pub fn usage_provider_catalog() -> Vec<soul_core::agents::ProviderStatus> {
    default_usage_providers().iter().map(|p| soul_core::agents::ProviderStatus { id: p.id(), name: p.name(), description: p.description(), health: soul_core::agents::ProviderHealth::Idle }).collect()
}

/// Reads the limits from all registered `UsageProvider`s and custom `cfg.sources` with per-provider error isolation.
pub fn limits(link: &Link, cfg: &soul_core::config::Ai) {
    let (link, cfg) = (link.clone(), cfg.clone());
    thread("limits", move || {
        use soul_core::agents::{ProviderHealth, ProviderStatus};
        let mut all: Vec<Plan> = vec![];
        let mut found = Found::default();
        for provider in default_usage_providers() {
            if !cfg.provider_enabled(provider.id()) {
                found.providers.push(ProviderStatus { id: provider.id(), name: provider.name(), description: provider.description(), health: ProviderHealth::Disabled });
                continue;
            }
            let poll = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| provider.poll()));
            match poll {
                Ok(res) => {
                    if provider.id() == "t3" {
                        found.t3 = match &res.health {
                            ProviderHealth::NotInstalled => None,
                            _ => Some(res.data.len()),
                        };
                    }
                    all.extend(res.data);
                    found.providers.push(ProviderStatus { id: provider.id(), name: provider.name(), description: provider.description(), health: res.health });
                }
                Err(_) => {
                    found.providers.push(ProviderStatus { id: provider.id(), name: provider.name(), description: provider.description(), health: ProviderHealth::Error("Provider failed".into()) });
                }
            }
        }
        for s in &cfg.sources {
            let own = match s.starts_with("https://") {
                true => usage::own(&fetched(s), s, os::util::now()),
                false => std::fs::read_to_string(s).map(|t| usage::own(&t, s, age(s.as_ref()).unwrap_or(0))).unwrap_or_default(),
            };
            found.own.push(own.len());
            all.extend(own);
        }
        all = usage::merge(all);
        // Gemini, Claude, and Codex first, accounts of one service together.
        let maker: Vec<String> = all.iter().map(|p| p.maker.clone()).collect();
        all.sort_by_key(|p| match p.id.as_str() {
            "gemini" => 0,
            "claude" => 1,
            "codex" => 2,
            _ => 3 + maker.iter().position(|m| *m == p.maker).unwrap_or(0),
        });
        link.send(Msg::Limits(all, found));
    });
}
/// A page, asked for at most every `ttl_secs` seconds.
fn fetched_for(url: &str, ttl_secs: u64) -> String {
    static KEPT: Mutex<Vec<(String, Instant, String)>> = Mutex::new(vec![]);
    let mut kept = KEPT.lock().unwrap();
    if let Some(k) = kept.iter().find(|k| k.0 == url && k.1.elapsed().as_secs() < ttl_secs) {
        return k.2.clone();
    }
    let text = os::web::get(url).unwrap_or_default();
    if !text.is_empty() {
        kept.retain(|k| k.0 != url);
        kept.push((url.into(), Instant::now(), text.clone()));
    }
    text
}
/// A page, asked for at most every five minutes.
fn fetched(url: &str) -> String {
    fetched_for(url, 290)
}
fn codex() -> Option<Plan> {
    use std::io::{Read, Seek, SeekFrom};
    let root = PathBuf::from(std::env::var_os("USERPROFILE")?).join(r".codex\sessions");
    // Year, month, day: the newest folders are the last ones by name.
    let newest = |p: &PathBuf| {
        let mut v: Vec<PathBuf> = std::fs::read_dir(p).into_iter().flatten().flatten().map(|e| e.path()).collect();
        v.sort();
        v.reverse();
        v
    };
    let days = newest(&root).into_iter().take(2).flat_map(|y| newest(&y).into_iter().take(2)).flat_map(|m| newest(&m).into_iter().take(4));
    let mut files: Vec<_> = days.take(6).flat_map(|d| newest(&d)).filter_map(|f| Some((age(&f)?, f))).collect();
    files.sort_by_key(|f| std::cmp::Reverse(f.0));
    files.iter().take(5).find_map(|(at, f)| {
        // The limits are repeated all the time, so the end of the file is enough.
        let mut f = std::fs::File::open(f).ok()?;
        let len = f.metadata().ok()?.len();
        f.seek(SeekFrom::Start(len.saturating_sub(512 << 10))).ok()?;
        let mut b = vec![];
        f.read_to_end(&mut b).ok()?;
        usage::codex(&String::from_utf8_lossy(&b), *at)
    })
}

/// `screens`: the ones that need a blurred picture, as id, x, y, width, height.
pub fn wallpaper(link: &Link, main: (i32, i32), screens: Vec<(isize, i32, i32, i32, i32)>) {
    let link = link.clone();
    thread("wallpaper", move || {
        let small = os::wallpaper::pixels(&os::wallpaper::current(main.0, main.1), 320, 180);
        let accent = soul_core::color::accent(&small.rgba());
        let blurred = screens
            .into_iter()
            .map(|(id, x, y, w, h)| {
                let mut p = os::wallpaper::pixels(&os::wallpaper::current(x + w / 2, y + h / 2), (w / 8).max(1) as u32, (h / 8).max(1) as u32);
                p.blur(9);
                (id, p)
            })
            .collect();
        link.send(Msg::Wallpaper(small, accent, blurred));
    });
}

/// Let the user choose a picture for an app.
pub fn choose_icon(link: &Link, id: String) {
    let link = link.clone();
    thread("icon", move || {
        if let Some(p) = crate::pick::file() {
            link.send(Msg::ChosenIcon(id, p));
        }
    });
}

pub fn displays(link: &Link) {
    let link = link.clone();
    thread("displays", move || {
        link.send(Msg::Displays(os::display::list_displays(), os::display::night_light_enabled()));
    });
}

pub fn storage(link: &Link) {
    let link = link.clone();
    thread("storage", move || {
        link.send(Msg::Storage(os::storage::recycle_bin(), os::storage::removable_drives()));
    });
}

pub fn desktops(link: &Link) {
    let link = link.clone();
    thread("desktops", move || {
        link.send(Msg::Desktops(os::desktops::state()));
    });
}

pub fn eject_drive(link: &Link, letter: char) {
    let link = link.clone();
    thread("eject", move || {
        let ok = os::storage::eject_drive(letter);
        link.send(Msg::Ejected(letter, ok));
        if ok {
            link.send(Msg::Storage(os::storage::recycle_bin(), os::storage::removable_drives()));
        }
    });
}

pub fn empty_bin(link: &Link, hwnd: isize) {
    let link = link.clone();
    thread("recycle", move || {
        let ok = os::storage::empty_recycle_bin(hwnd);
        link.send(Msg::BinEmptied(ok));
        link.send(Msg::Storage(os::storage::recycle_bin(), os::storage::removable_drives()));
    });
}

pub fn ocr(link: &Link, path: String) {
    let link = link.clone();
    thread("ocr", move || {
        let res = os::ocr::recognize_file(std::path::Path::new(&path));
        link.send(Msg::OcrDone(res));
    });
}

pub fn ping(link: &Link) {
    let link = link.clone();
    thread("ping", move || {
        link.send(Msg::Ping(os::net::ping_ms()));
    });
}

pub fn flush_dns(link: &Link) {
    let link = link.clone();
    thread("flush-dns", move || {
        link.send(Msg::DnsFlushed(os::net::flush_dns()));
    });
}

pub fn dev_ports(link: &Link) {
    let link = link.clone();
    thread("dev-ports", move || {
        link.send(Msg::DevPorts(os::dev::dev_ports()));
    });
}

pub fn peek_path(link: &Link, path: String) {
    let link = link.clone();
    thread("peek", move || {
        link.send(Msg::PeekLoaded(os::peek::inspect(&path)));
    });
}

pub fn peek_explorer(link: &Link) {
    let link = link.clone();
    thread("peek-explorer", move || {
        let data = os::peek::explorer_selection().and_then(|p| os::peek::inspect(&p));
        link.send(Msg::PeekLoaded(data));
    });
}

pub fn peek_pdf_page(link: &Link, path: String, page: u32) {
    let link = link.clone();
    thread("peek-pdf", move || {
        let rendered = os::peek::render_pdf_page(&path, page);
        link.send(Msg::PeekPdfPage { path, rendered });
    });
}

pub fn zip_shelf(link: &Link, paths: Vec<String>) {
    let link = link.clone();
    thread("shelf-zip", move || {
        let base = std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("Downloads");
        let ts = os::util::local_now();
        let d = Date::of(ts);
        let h = ts.rem_euclid(86_400) / 3600;
        let m = (ts.rem_euclid(3600)) / 60;
        let s = ts.rem_euclid(60);
        let dest = base.join(format!("Soul-Shelf-{:04}{:02}{:02}-{:02}{:02}{:02}.zip", d.y, d.m, d.d, h, m, s));
        match soul_core::shelf::zip_paths(&paths, &dest) {
            Ok(count) => link.send(Msg::ShelfZipped(Ok((dest.to_string_lossy().into_owned(), count)))),
            Err(e) => link.send(Msg::ShelfZipped(Err(e.to_string()))),
        }
    });
}

pub fn refresh_tweaks(link: &Link, guarded: std::collections::BTreeMap<String, bool>) {
    let link = link.clone();
    thread("tweaks", move || {
        let all = os::tweaks::read_all();
        let drifted = os::tweaks::check_drift(&guarded);
        link.send(Msg::Tweaks(all, drifted));
    });
}

pub fn check_app_updates(link: &Link) {
    let link = link.clone();
    thread("winget-check", move || {
        link.send(Msg::AppUpdates(os::apps_mgr::check_updates()));
    });
}

pub fn upgrade_app(link: &Link, id: String) {
    let link = link.clone();
    thread("winget-up", move || {
        let res = os::apps_mgr::upgrade_one(&id);
        link.send(Msg::AppUpgraded(Some(id), res));
    });
}

pub fn upgrade_all_apps(link: &Link) {
    let link = link.clone();
    thread("winget-up-all", move || {
        let res = os::apps_mgr::upgrade_all();
        link.send(Msg::AppUpgraded(None, res));
    });
}

pub fn refresh_startup(link: &Link) {
    let link = link.clone();
    thread("startup-list", move || {
        link.send(Msg::StartupItems(os::apps_mgr::list_startup()));
    });
}
