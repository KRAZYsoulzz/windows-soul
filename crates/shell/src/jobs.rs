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
    /// The threads of T3 Code, if they could be read.
    Agents(Option<Vec<Agent>>),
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
    Repos(Vec<os::dev::RepoStatus>),
    ConfigReloaded,
    PeekLoaded(Option<os::peek::PeekData>),
    ShelfZipped(Result<(String, usize), String>),
    Tweaks(Vec<os::tweaks::TweakState>, Vec<(String, String, bool)>),
    Beam(os::beam::BeamEvent),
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
}

/// Where T3 Code keeps the state of its providers, one file for each.
fn t3_files() -> Option<Vec<PathBuf>> {
    let dir = std::fs::read_dir(os::agents::root()?.join("caches")).ok()?;
    let mut v: Vec<_> = dir.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "json")).collect();
    v.sort();
    Some(v)
}
/// Read saved Hearth Supabase sync configuration (if configured in Settings or `hearth-sync.json`).
#[derive(Clone, Debug, Default)]
pub struct HearthSync {
    pub url: String,
    pub key: String,
    pub household_id: String,
    pub app_url: String,
}

pub fn load_hearth_sync() -> HearthSync {
    let Ok(raw) = std::fs::read_to_string(data_dir().join("hearth-sync.json")) else { return HearthSync::default() };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw) else { return HearthSync::default() };
    let get = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or_default().to_string();
    HearthSync { url: get("url"), key: get("key"), household_id: get("household_id"), app_url: get("app_url") }
}
pub fn save_hearth_sync(cfg: &HearthSync) -> std::io::Result<()> {
    let val = serde_json::json!({
        "url": cfg.url,
        "key": cfg.key,
        "household_id": cfg.household_id,
        "app_url": cfg.app_url,
    });
    let json = serde_json::to_string_pretty(&val).map_err(std::io::Error::other)?;
    soul_core::store::write_atomic(&data_dir().join("hearth-sync.json"), json.as_bytes())
}

pub fn hearth(link: &Link) {
    let link = link.clone();
    thread("hearth", move || {
        let dir = data_dir();
        let cache = dir.join("hearth.json");
        let sync = load_hearth_sync();
        let url = sync.url.trim_end_matches('/');
        if !url.is_empty() && !sync.key.is_empty() && !sync.household_id.is_empty() {
            if let Some(live) = fetch_hearth_supabase(url, &sync.key, &sync.household_id, &sync.app_url) {
                if let Ok(json) = serde_json::to_string_pretty(&live) {
                    let _ = soul_core::store::write_atomic(&cache, json.as_bytes());
                }
                link.send(Msg::Hearth(Some(live)));
                return;
            }
        }
        let h = std::fs::read_to_string(&cache).ok().and_then(|t| feeds::hearth(&t));
        link.send(Msg::Hearth(h));
    });
}

fn fetch_hearth_supabase(url: &str, key: &str, hid: &str, app_url: &str) -> Option<feeds::Hearth> {
    let auth = format!("Bearer {key}");
    let hdrs = [("apikey", key), ("Authorization", auth.as_str()), ("Accept", "application/json")];
    let today = Date::of(os::util::local_now());
    let today_iso = format!("{:04}-{:02}-{:02}", today.y, today.m, today.d);
    // Hearth stores `days_of_week` in JS convention (0 = Sunday .. 6 = Saturday).
    let js_dow = ((today.weekday() + 1) % 7) as i64;
    let get = |path: &str| -> Option<serde_json::Value> {
        let body = os::web::request("GET", &format!("{url}/rest/v1/{path}"), &hdrs, None).ok()?;
        serde_json::from_str(&body).ok()
    };
    let household = get(&format!("households?id=eq.{hid}&select=name")).and_then(|v| v.as_array()?.first()?.get("name")?.as_str().map(String::from)).unwrap_or_else(|| "Hearth".into());
    let meal = get(&format!("meals?household_id=eq.{hid}&meal_date=eq.{today_iso}&select=title,notes&limit=1")).and_then(|v| v.as_array()?.first().cloned());
    let dinner = meal.as_ref().and_then(|m| m.get("title")?.as_str()).unwrap_or_default().to_string();
    let dinner_notes = meal.as_ref().and_then(|m| m.get("notes")?.as_str()).unwrap_or_default().to_string();
    let chores: Vec<feeds::HearthChore> = get(&format!("chore_instances?household_id=eq.{hid}&scheduled_date=eq.{today_iso}&select=id,status,chores(name),people(name)"))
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
    let events: Vec<feeds::HearthEvent> = get(&format!("events?household_id=eq.{hid}&select=title,start_time,event_date,days_of_week"))
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default()
        .into_iter()
        .filter_map(|e| {
            let title = e.get("title")?.as_str()?.to_string();
            if title.to_ascii_uppercase().contains("UBC") {
                return None;
            }
            let on_date = e.get("event_date").and_then(|x| x.as_str()) == Some(today_iso.as_str());
            let on_dow = e.get("days_of_week").and_then(|x| x.as_array()).is_some_and(|a| a.iter().any(|d| d.as_i64() == Some(js_dow)));
            if !on_date && !on_dow {
                return None;
            }
            let time = e.get("start_time").and_then(|x| x.as_str()).map(|s| s.get(..5).unwrap_or(s).to_string()).unwrap_or_default();
            Some(feeds::HearthEvent { title, time })
        })
        .collect();
    let groceries_left = get(&format!("grocery_items?household_id=eq.{hid}&done=eq.false&select=id")).and_then(|v| v.as_array().map(|a| a.len() as u32)).unwrap_or(0);
    let messages: Vec<feeds::HearthMsg> = get(&format!("messages?household_id=eq.{hid}&select=id,author_label,body,people(name)&order=created_at.desc&limit=5"))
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
    Some(feeds::Hearth { household, url: app_url.to_string(), dinner, dinner_notes, chores, events, groceries_left, messages })
}

pub fn hearth_patch_chore(link: &Link, idx: usize, id: String, done: bool) {
    let link = link.clone();
    thread("hearth-patch", move || {
        let sync = load_hearth_sync();
        let url = sync.url.trim_end_matches('/');
        if url.is_empty() || sync.key.is_empty() {
            return;
        }
        let auth = format!("Bearer {}", sync.key);
        let hdrs = [("apikey", sync.key.as_str()), ("Authorization", auth.as_str()), ("Content-Type", "application/json")];
        let body = format!(r#"{{"status":"{}"}}"#, if done { "done" } else { "todo" });
        if os::web::request("PATCH", &format!("{url}/rest/v1/chore_instances?id=eq.{id}"), &hdrs, Some(body.as_bytes())).is_err() {
            link.send(Msg::HearthChoreRollback(idx, !done));
        }
    });
}

pub fn hearth_add_grocery(link: &Link, item: String) {
    let link = link.clone();
    thread("hearth-grocery", move || {
        let sync = load_hearth_sync();
        let url = sync.url.trim_end_matches('/');
        if url.is_empty() || sync.key.is_empty() || sync.household_id.is_empty() {
            return;
        }
        let auth = format!("Bearer {}", sync.key);
        let hdrs = [("apikey", sync.key.as_str()), ("Authorization", auth.as_str()), ("Content-Type", "application/json")];
        let payload = serde_json::json!({ "household_id": sync.household_id, "name": item, "done": false }).to_string();
        if os::web::request("POST", &format!("{url}/rest/v1/grocery_items"), &hdrs, Some(payload.as_bytes())).is_ok() {
            hearth(&link);
        }
    });
}

pub fn hearth_send_msg(link: &Link, author: String, body: String) {
    let link = link.clone();
    thread("hearth-msg", move || {
        let sync = load_hearth_sync();
        let url = sync.url.trim_end_matches('/');
        if url.is_empty() || sync.key.is_empty() || sync.household_id.is_empty() {
            return;
        }
        let auth = format!("Bearer {}", sync.key);
        let hdrs = [("apikey", sync.key.as_str()), ("Authorization", auth.as_str()), ("Content-Type", "application/json")];
        let payload = serde_json::json!({ "household_id": sync.household_id, "author_label": author, "body": body }).to_string();
        if os::web::request("POST", &format!("{url}/rest/v1/messages"), &hdrs, Some(payload.as_bytes())).is_ok() {
            hearth(&link);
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
            let Ok(json) = os::web::get(api) else { continue };
            for team in list {
                if let Some(g) = feeds::game_from_espn(&json, code, &team, &today_iso, default_url) {
                    out.push(g);
                }
            }
        }
        out.sort_by_key(|g| (!g.live, !g.today, g.final_game));
        link.send(Msg::Games(out));
    });
}

/// Scans Antigravity's local brain directories for real conversation titles, active work, and waiting states.
fn antigravity_agents() -> Vec<Agent> {
    use std::io::{Read, Seek, SeekFrom};
    let Some(home) = std::env::var_os("USERPROFILE") else { return vec![] };
    let brain = PathBuf::from(home).join(r".gemini\antigravity\brain");
    let Ok(entries) = std::fs::read_dir(&brain) else { return vec![] };
    let now = std::time::SystemTime::now();
    let mut out = vec![];
    for e in entries.flatten() {
        let path = e.path();
        if !path.is_dir() {
            continue;
        }
        let log = path.join(r".system_generated\logs\transcript.jsonl");
        let Ok(meta) = std::fs::metadata(&log) else { continue };
        let Ok(mut mod_time) = meta.modified() else { continue };
        // Also check active background task logs so long commands/builds stay marked as Working.
        if let Ok(tasks) = std::fs::read_dir(path.join(r".system_generated\tasks")) {
            for t in tasks.flatten() {
                if let Ok(tm) = t.metadata().and_then(|m| m.modified()) {
                    if tm > mod_time {
                        mod_time = tm;
                    }
                }
            }
        }
        let Ok(age) = now.duration_since(mod_time) else { continue };
        let secs = age.as_secs();
        if secs > 900 {
            continue;
        }
        let conv = e.file_name().to_string_lossy().into_owned();
        let id = format!("agy:{conv}");
        let title = antigravity_title(&path, &log).unwrap_or_else(|| "Antigravity".into());
        // Read tail of transcript (at most 12 KB) to distinguish waiting/question vs active work vs done.
        let mut tail = String::new();
        if let Ok(mut f) = std::fs::File::open(&log) {
            let len = meta.len();
            let _ = f.seek(SeekFrom::Start(len.saturating_sub(12 * 1024)));
            let mut buf = vec![];
            if f.read_to_end(&mut buf).is_ok() {
                tail = String::from_utf8_lossy(&buf).into_owned();
            }
        }
        let last_line = tail.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("");
        let waiting_q = last_line.contains("ask_question") || last_line.contains("\"RequestFeedback\":true");
        let phase = if waiting_q && secs < 600 {
            soul_core::agents::Phase::Question
        } else if secs <= 35 {
            soul_core::agents::Phase::Working
        } else {
            soul_core::agents::Phase::Done
        };
        let run = format!("{}", meta.len() / 256);
        out.push(Agent { id, title, project: "Antigravity".into(), run, phase });
    }
    out.sort_by_key(|a| (!a.phase.waits(), a.phase != soul_core::agents::Phase::Working));
    out
}

fn antigravity_title(dir: &std::path::Path, log: &std::path::Path) -> Option<String> {
    // 1. Prefer `# Heading` from plan.md or task.md if present.
    for name in ["plan.md", "task.md", "implementation_plan.md"] {
        if let Ok(s) = std::fs::read_to_string(dir.join(name)) {
            if let Some(h) = s.lines().find_map(|l| l.trim().strip_prefix("# ").map(str::trim)).filter(|h| !h.is_empty()) {
                return Some(h.chars().take(48).collect());
            }
        }
    }
    // 2. Otherwise inspect the opening lines of transcript.jsonl for the user's request text.
    let mut f = std::fs::File::open(log).ok()?;
    let mut buf = [0u8; 4096];
    let n = std::io::Read::read(&mut f, &mut buf).ok()?;
    let head = String::from_utf8_lossy(&buf[..n]);
    for line in head.lines().take(6) {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else { continue };
        let text = v.get("text").or_else(|| v.get("content")).or_else(|| v.pointer("/message/content")).and_then(|x| x.as_str());
        if let Some(t) = text {
            let clean = t.trim().trim_start_matches("<USER_REQUEST>").trim();
            let first = clean.lines().find(|l| !l.trim().is_empty())?.trim();
            if first.len() >= 3 {
                return Some(first.chars().take(46).collect());
            }
        }
    }
    None
}

pub fn agents(link: &Link, watch_antigravity: bool) {
    let link = link.clone();
    thread("agents", move || {
        let mut all = os::agents::root().and_then(|r| os::agents::read(&r)).map(|r| soul_core::agents::agents(&r)).unwrap_or_default();
        if watch_antigravity {
            all.extend(antigravity_agents());
        }
        link.send(Msg::Agents((!all.is_empty()).then_some(all)));
    });
}
/// Reads the limits the tools left on this computer, and whatever else the settings name.
pub fn limits(link: &Link, cfg: &soul_core::config::Ai) {
    let (link, cfg) = (link.clone(), cfg.clone());
    thread("limits", move || {
        let f = claude_file();
        let mut all: Vec<Plan> = std::fs::read_to_string(&f).ok().and_then(|t| usage::claude(&t, age(&f)?)).into_iter().collect();
        if cfg.codex {
            all.extend(codex());
        }
        if cfg.gemini {
            let gf = data_dir().join("gemini-limits.json");
            if let Ok(t) = std::fs::read_to_string(&gf) {
                for mut p in usage::own(&t, "gemini", age(&gf).unwrap_or(0)) {
                    if p.maker.eq_ignore_ascii_case("gemini") || p.name.to_ascii_lowercase().contains("gemini") {
                        p.id = "gemini".into();
                        p.maker = "Gemini".into();
                    }
                    all.push(p);
                }
            }
        }
        let files = t3_files();
        let mut t3: Vec<Plan> = files.iter().flatten().filter_map(|f| usage::t3(&std::fs::read_to_string(f).ok()?)).collect();
        // It reads all accounts together, so one that stayed behind was removed there.
        let newest = t3.iter().map(|p| p.seen).max().unwrap_or(0);
        t3.retain(|p| p.seen > newest - 86400);
        let mut found = Found { t3: files.map(|_| t3.len()), own: vec![] };
        if cfg.t3 {
            all.extend(t3);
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
/// A page, asked for at most every five minutes.
fn fetched(url: &str) -> String {
    static KEPT: Mutex<Vec<(String, Instant, String)>> = Mutex::new(vec![]);
    let mut kept = KEPT.lock().unwrap();
    if let Some(k) = kept.iter().find(|k| k.0 == url && k.1.elapsed().as_secs() < 290) {
        return k.2.clone();
    }
    let text = os::web::get(url).unwrap_or_default();
    kept.retain(|k| k.0 != url);
    kept.push((url.into(), Instant::now(), text.clone()));
    text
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

pub fn repos(link: &Link, paths: Vec<String>) {
    let link = link.clone();
    thread("git-repos", move || {
        let out: Vec<_> = paths.iter().filter_map(|p| os::dev::repo_status(p)).collect();
        link.send(Msg::Repos(out));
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
