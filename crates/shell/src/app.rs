//! The program: one thread that waits, hears what happened, changes the state and repaints
//! what the change touched. Between events it sleeps.
use crate::icons::FACE;
use crate::jobs::{self, Link, Loader, Msg};
use crate::overlay::{in_the_middle, Overlay, Panel, Scene, Shown, Side, Slot};
use crate::state::*;
use crate::surface::{Place, Poke, LEAP};
use crate::update::Answer;
use crate::views::topic;
use crate::win::{self, Call, Ev};
use soul_compose::{Bitmap, Gfx};
use soul_core::agents::{Agent, Phase};
use soul_core::color::{Color, Palette};
use soul_core::config::{Agents, Config, Edge, Glass, Hide, Island, Lang, MotionSpeed, MotionStyle, Seat, Theme};
use soul_core::edit::TextBox;
use soul_core::i18n::tr;
use soul_core::release::{Memory, News, Version};
use soul_core::stash::StashKind;
use soul_core::store::{self, KeptTimer};
use soul_core::usage::{self, Turn};
use soul_core::{rect, Rect};
use soul_motion::{Motion, Speed, Style};
use soul_platform as os;
use soul_platform::{audio, keys, media, net, notify, power, taskbar, tray, util, wins};
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::mpsc::{Receiver, Sender};
use std::time::{Duration, Instant};
use windows::core::Result;
use windows::Win32::System::WinRT::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Things that happen at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tick {
    Minute,
    Second,
    Stats,
    /// Something the pill shows has run out.
    Pill,
    Windows,
    /// Is anything covering a screen?
    Look,
    Cover,
    Tip,
    /// The pointer left a preview.
    Unhover,
    /// Nothing has come of what was started.
    Passing,
    /// Put what was chosen where the user was writing.
    Paste,
    /// The picture of a screenshot reaches the pill.
    Land,
    /// What is being dragged hangs straight again.
    Level,
    Reveal,
    /// Is the window on the pointer still wanted there?
    Haul,
    /// Icons of what is being started hop again.
    Hop,
    Switcher,
    Apps,
    Files,
    Towns,
    Rescan,
    Weather,
    Calendars,
    Hearth,
    Game,
    Github,
    Limits,
    Agents,
    /// Is there a new version?
    Update,
    /// What an update has left behind can go.
    Clean,
    Save,
    Restyle,
    Display,
    Trim,
    /// The second click of a double click on a tray icon did not come.
    TrayClick,
    /// Timed Keep-Awake ("Caffeine") session expires.
    Awake,
    /// Periodic latency probe (only while Network panel or Board is open).
    Ping,
    /// Periodic localhost dev-port scan (only when `dev-ports` is visible on the bar or open in a panel).
    DevPorts,
    /// Periodic WinGet app update scan (only when `updates` is pinned or on the board).
    AppUpdates,
    /// Multi-Monitor Window Rescue check after monitors settle post-wake/change.
    Rescue,
    /// Periodic refresh for active custom TOML widgets.
    CustomWidgets,
}

/// After this many failures the taskbar comes back while we keep trying.
const GIVE_BACK: u32 = 3;
/// How long a login code is offered.
const CODE: Duration = Duration::from_secs(45);
/// How often to look for a new version, in milliseconds.
const LOOK: u64 = 6 * 60 * 60_000;
/// How often to scan localhost dev ports while `dev-ports` is active, in milliseconds.
const DEV_PORTS_POLL: u64 = 10_000;
/// How often to check WinGet app updates while `updates` is active, in milliseconds.
const UPDATES_POLL: u64 = 60 * 60_000;

/// What must be written to disk.
#[derive(Default)]
pub struct Unsaved {
    pub config: bool,
    pub todos: bool,
    pub own: bool,
    pub stash: bool,
    pub screen: bool,
    pub frecency: bool,
    pub vault: bool,
    pub shelf: bool,
    pub rescue: bool,
    pub snippets: bool,
}

/// Something is being started. Until its window comes, the keyboard stays where it was, and that may be
/// with us. Windows lets the new window have it only sometimes: not after the next key, and that is
/// already the release of Enter; and not if a program hands the work to a copy that is running, as browsers do.
struct Passing {
    /// Who had the keyboard at the start, and who gets it back if nothing comes.
    holder: isize,
    before: isize,
    /// The windows that were open then.
    known: Vec<isize>,
}

pub struct Services {
    pub audio: Sender<audio::Cmd>,
    pub media: Sender<media::Cmd>,
    pub net: Sender<net::Cmd>,
    pub notes: Sender<notify::Cmd>,
    pub light: Sender<power::Cmd>,
    pub stats: Sender<Option<bool>>,
    pub clips: Sender<()>,
    pub loader: Loader,
}

/// How it was started.
#[derive(Clone, Copy, Default)]
pub struct Run {
    /// Beside the Windows taskbar: no keys taken, nothing hidden.
    pub trial: bool,
    /// Never take the keyboard; for automatic checks.
    pub hands_off: bool,
    /// Only on these screens: the first is bit 0. None of them means whatever the settings say.
    pub screens: u32,
}

pub struct App {
    pub gfx: Rc<Gfx>,
    pub st: State,
    pub motion: Motion,
    pub run: Run,
    pub link: Link,
    rx: Receiver<Msg>,
    host: isize,
    pub to: Services,
    pub screens: Vec<Overlay>,
    pub shown: Shown,
    pub dirty: u32,
    timers: Vec<(Tick, Instant)>,
    pub unsaved: Unsaved,
    lister: wins::Lister,
    walls: HashMap<isize, Rc<Bitmap>>,
    /// How full each limit was at the last look: account, limit, length.
    used_up: HashMap<(String, String, i64), f32>,
    /// When T3 Code last wrote something.
    agents_at: Option<(u64, std::time::SystemTime)>,
    // The pointer and the keyboard.
    pub hover: Option<(isize, Slot, Option<Place>)>,
    /// Where it is, on which input window.
    pub pointer: Option<(isize, f32, f32)>,
    /// Where the last event had it, on the desktop.
    pub last: (i32, i32),
    /// Parts of a wheel step not used yet.
    pub turned: i32,
    pub grab: crate::input::Grab,
    pub focus_tray: bool,
    pub focus: Option<(isize, Slot, Place)>,
    /// What the place with the focus is called.
    pub focus_name: String,
    /// The panel was opened by pointing, so it leaves with the pointer and never takes the keyboard.
    pub soft: bool,
    /// Where the pointer was when `open_soft` triggered (anchor for the diagonal hover corridor).
    pub soft_anchor: Option<(f32, f32)>,
    /// Whose keyboard it was before a panel took it.
    before: isize,
    active: bool,
    passing: Option<Passing>,
    // The world outside.
    /// Screens covered by something that is full screen, and those where a window reaches the bar.
    pub covered: Vec<isize>,
    reached: Vec<isize>,
    /// The screen where the pointer called the bar back.
    pub revealed: Option<isize>,
    pub game: bool,
    visible: bool,
    listening: bool,
    used: (String, i64),
    /// The last notification shown, and when.
    said: (String, Instant),
    /// How many times in a row the screens could not be set up.
    failed: u32,
    pub tray_click: Option<(usize, Instant)>,
    /// Currently hovered v4+ tray icon and last physical screen coordinates, for `NIN_POPUPCLOSE`.
    pub tray_hover: Option<(tray::Icon, i32, i32)>,
    /// Apps being started, how many windows each had before, and how many hops are left.
    starting: Vec<(String, usize, u32)>,
    pub switch_all: Vec<isize>,
    // What was copied; see `clips`.
    pub pasting: Option<crate::clips::Pasting>,
    pub flight: Option<crate::clips::Flight>,
    pub shots: soul_core::stash::ShotOffers,
    /// The last version of a screenshot that is being drawn on.
    pub sketch: Option<u64>,
    /// What is being dragged into another program.
    pub taking: Option<crate::clips::Taking>,
    /// Bring what is selected into view after the next painting.
    pub reveal: bool,
    apps_at: Option<Instant>,
    /// How long to wait before each further look at them, the next one last.
    apps_again: Vec<u64>,
    /// About updates, from one run to the next.
    memory: Memory,
    /// The pins the order of the apps was made for.
    pins_were: Vec<String>,
    /// Timestamp of our own last `config.toml` write so hot-reload ignores self-saves.
    last_config_save: Instant,
    /// Running Soul Beam LAN server handle (None when off).
    beam: Option<os::beam::BeamHandle>,
    /// Last fetch timestamp per custom widget instance key.
    last_custom_fetch: HashMap<String, Instant>,
    /// Running loopback bridge for Messenger Chat Heads (127.0.0.1:47891).
    pub(crate) chat_bridge: Option<os::chat::ChatBridge>,
    /// Prior Windows Focus Assist level saved when a Focus timer starts, restored on stop/finish.
    pub(crate) focus_prior: Option<notify::FocusLevel>,
    quit: bool,
}

pub fn file(name: &str) -> PathBuf {
    util::data_dir().join(name)
}

impl App {
    pub fn new(run: Run) -> Result<App> {
        let _ = std::fs::create_dir_all(util::data_dir());
        let cfg = Config::load(&file("config.toml"));
        let look = util::system_look();
        win::register()?;
        let host = win::host()?;
        let (link, rx) = Link::new(host);
        let gfx = Gfx::new()?;
        gfx.shared.set_family(&cfg.look.font);
        let mut st = State::new(cfg, look);
        st.user = util::user_name();
        st.todos = store::load(&file("todos.json"));
        st.own = store::load(&file("events.json"));
        st.stash = store::load(&file("stash.json"));
        st.screen = store::load(&file("screen.json"));
        st.frecency = store::load(&file("frecency.json"));
        st.vault = store::load(&file("vault.json"));
        st.shelf = store::load(&file("shelf.json"));
        st.shelf.prune_missing();
        st.rescue = store::load(&file("rescue.json"));
        st.snippets = soul_core::snippets::SnippetBook::load(&file("snippets.toml"));
        st.totp_accounts = os::vault::load(&file("vault.bin"));
        let hsync = jobs::load_hearth_sync();
        st.hearth_sync_ready = hsync.is_connected();
        st.battery = power::battery();
        st.claude_ready = crate::install::claude_ready();
        st.autostart = crate::install::autostart();
        let to = Services {
            audio: audio::start(link.post(Msg::Sound)),
            media: media::start(link.post(Msg::Track)),
            net: net::start(link.post(Msg::Net), link.post(Msg::BluetoothToggled)),
            notes: notify::start(link.post(Msg::Notes)),
            light: power::brightness(link.post(Msg::Screens)),
            stats: jobs::stats(&link),
            clips: jobs::clips(&link),
            loader: Loader::new(&link),
        };
        let mut a = App {
            gfx,
            st,
            motion: Motion::default(),
            run,
            link,
            rx,
            host,
            to,
            screens: vec![],
            shown: Shown::default(),
            dirty: topic::ALL,
            timers: vec![],
            unsaved: Unsaved::default(),
            lister: wins::Lister::default(),
            walls: HashMap::new(),
            used_up: HashMap::new(),
            agents_at: None,
            hover: None,
            pointer: None,
            last: (0, 0),
            turned: 0,
            grab: crate::input::Grab::None,
            focus_tray: false,
            focus: None,
            focus_name: String::new(),
            soft: false,
            soft_anchor: None,
            before: 0,
            passing: None,
            active: false,
            covered: vec![],
            reached: vec![],
            revealed: None,
            game: false,
            visible: true,
            listening: false,
            used: (String::new(), util::now()),
            said: (String::new(), Instant::now()),
            failed: 0,
            tray_click: None,
            tray_hover: None,
            starting: vec![],
            switch_all: vec![],
            pasting: None,
            flight: None,
            shots: Default::default(),
            sketch: None,
            taking: None,
            reveal: false,
            apps_at: None,
            apps_again: vec![],
            memory: store::load(&crate::update::memory_file()),
            pins_were: vec![],
            last_config_save: Instant::now(),
            beam: None,
            last_custom_fetch: HashMap::new(),
            chat_bridge: None,
            focus_prior: None,
            quit: false,
        };
        a.tidy();
        a.look();
        a.windows();
        a.build()?;
        a.take_over();
        // Everything else arrives while the bar is already there.
        wins::watch(a.link.post(Msg::Windows));
        os::privacy::watch(a.link.post(Msg::InUse));
        os::apps::watch(a.link.post(|()| Msg::AppsChanged));
        util::watch_file(file("config.toml"), a.link.post(|()| Msg::ConfigReloaded));
        let _ = std::fs::create_dir_all(jobs::widgets_dir());
        util::watch_dir(jobs::widgets_dir(), a.link.post(|()| Msg::WidgetsDirChanged));
        jobs::load_custom_widgets(&a.link);
        os::files::warm_index(a.st.cfg.search.roots.clone());
        jobs::refresh_tweaks(&a.link, a.st.cfg.tweaks.guarded.clone());
        jobs::refresh_startup(&a.link);
        a.refresh_apps();
        a.wallpaper();
        a.power();
        let now = Instant::now();
        for t in [Tick::Minute, Tick::Weather, Tick::Calendars, Tick::Hearth, Tick::Game, Tick::Github, Tick::Limits, Tick::Agents, Tick::DevPorts, Tick::AppUpdates, Tick::Look] {
            a.at(t, now);
        }
        a.arrived();
        if !a.st.cfg.general.welcomed && !run.hands_off {
            a.open(What::Welcome(0), None, None);
        }
        // Start the local loopback bridge for Facebook Messenger Chat Heads (zero config, 127.0.0.1 only).
        a.chat_bridge = os::chat::start(a.link.post(Msg::Chat));
        Ok(a)
    }

    // Time.

    /// Do this at `when`; an earlier appointment is kept.
    pub fn at(&mut self, t: Tick, when: Instant) {
        match self.timers.iter_mut().find(|x| x.0 == t) {
            Some(x) => x.1 = x.1.min(when),
            None => self.timers.push((t, when)),
        }
    }
    pub fn after(&mut self, t: Tick, ms: u64) {
        self.at(t, Instant::now() + Duration::from_millis(ms));
    }
    /// Do this `ms` from now, however often it was asked for before.
    pub fn later(&mut self, t: Tick, ms: u64) {
        self.cancel(t);
        self.after(t, ms);
    }
    pub fn cancel(&mut self, t: Tick) {
        self.timers.retain(|x| x.0 != t);
    }
    pub fn waiting(&self, t: Tick) -> bool {
        self.timers.iter().any(|x| x.0 == t)
    }

    pub fn main_loop(&mut self) {
        while !self.quit {
            let next = self.settle();
            // The compositor sends what was changed from inside `GetMessageW`. Waiting in any
            // other way, however similar, leaves its changes lying around until something else happens.
            unsafe {
                let mut m = MSG::default();
                let due = next.is_some_and(|t| t <= Instant::now());
                if !due {
                    let ms = next.map_or(60_000, |t| t.saturating_duration_since(Instant::now()).as_millis().min(60_000) as u32 + 1);
                    SetTimer(Some(util::hwnd(self.host)), 1, ms, None);
                    if !GetMessageW(&mut m, None, 0, 0).as_bool() {
                        self.quit = true;
                    }
                    // Without this the key that wakes us up types nothing.
                    let _ = TranslateMessage(&m);
                    DispatchMessageW(&m);
                }
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                    if m.message == WM_QUIT {
                        self.quit = true;
                    }
                    let _ = TranslateMessage(&m);
                    DispatchMessageW(&m);
                }
            }
            while let Some(e) = win::next() {
                self.event(e);
            }
            self.link.awake();
            while let Ok(m) = self.rx.try_recv() {
                self.message(m);
            }
            let now = Instant::now();
            let due: Vec<Tick> = self.timers.iter().filter(|t| t.1 <= now).map(|t| t.0).collect();
            for t in due {
                self.cancel(t);
                self.tick(t);
            }
        }
        self.leave();
    }

    /// Repaint what changed and find out when something happens next.
    fn settle(&mut self) -> Option<Instant> {
        if self.dirty != 0 {
            self.aside();
            let dirty = std::mem::take(&mut self.dirty);
            self.refresh(dirty);
        }
        let now = Instant::now();
        let mut next = None::<Instant>;
        for s in &mut self.screens {
            if let Some(t) = s.tick(now) {
                next = Some(next.map_or(t, |n| n.min(t)));
            }
        }
        self.timers.iter().map(|t| t.1).chain(next).min()
    }

    fn refresh(&mut self, dirty: u32) {
        let mut failed = false;
        for s in &mut self.screens {
            failed |= s.refresh(&self.st, self.motion, &self.shown, dirty).is_err();
        }
        // The graphics device can be taken away at any time: a driver update, a crash, sleep.
        if failed && self.gfx.recover() {
            self.restyle();
            for s in &mut self.screens {
                let _ = s.refresh(&self.st, self.motion, &self.shown, topic::ALL);
            }
        }
        let wanted: Vec<String> = self.st.wanted.borrow_mut().drain().collect();
        self.take_off();
        if std::mem::take(&mut self.reveal) {
            if let Some((n, slot)) = self.front() {
                let _ = self.screens[n].with(&self.st, self.motion, &slot, |cx, s| {
                    let what = s.what.clone();
                    s.page.reveal(cx, &what)
                });
            }
        }
        if !wanted.is_empty() {
            self.thin_out();
        }
        for k in wanted {
            // Remember that it is on its way, or it would be asked for with every repaint.
            if self.st.icons.borrow_mut().insert(k.clone(), None).is_none() {
                self.to.loader.load(k);
            }
        }
        self.check_focus();
        self.sync_tray_rects();
        self.demand();
        crate::uia::publish(self);
    }

    /// Convert a logical rect on `screen` into physical desktop coordinates.
    pub fn screen_rect(screen: &Overlay, r: soul_core::Rect) -> tray::ScreenRect {
        tray::ScreenRect {
            left: screen.m.x + (r.x * screen.scale).round() as i32,
            top: screen.m.y + (r.y * screen.scale).round() as i32,
            right: screen.m.x + (r.right() * screen.scale).round() as i32,
            bottom: screen.m.y + (r.bottom() * screen.scale).round() as i32,
        }
    }

    /// Record the physical screen rectangles of all rendered tray icons (both pinned on the bar
    /// and open in Quick Settings) plus the fallback Status island rectangle.
    fn sync_tray_rects(&self) {
        let active_mon = self.here();
        let mut rects: Vec<tray::IconRect> = vec![];
        let mut fallback: Option<tray::ScreenRect> = None;
        let mut upsert = |icon: &tray::Icon, rect: tray::ScreenRect| {
            let entry = tray::IconRect { hwnd: icon.hwnd, uid: icon.uid, guid: icon.guid, rect };
            if let Some(slot) = rects.iter_mut().find(|e| if icon.guid != 0 && e.guid != 0 { e.guid == icon.guid } else { e.hwnd == icon.hwnd && e.uid == icon.uid }) {
                *slot = entry;
            } else {
                rects.push(entry);
            }
        };
        // Process non-active monitors first so the active monitor's coordinates take precedence.
        let mut order: Vec<usize> = (0..self.screens.len()).collect();
        order.sort_by_key(|&i| self.screens[i].m.id == active_mon);
        for i in order {
            let s = &self.screens[i];
            if let Some(r) = s.island(&Island::Status) {
                fallback = Some(Self::screen_rect(s, r));
            }
            for slot in [Slot::Bar(Island::Status), Slot::Pop] {
                let Some(surf) = s.surface(&slot) else { continue };
                if slot == Slot::Pop && surf.what != What::Quick(Quick::Main) {
                    continue;
                }
                for p in surf.page.order() {
                    if let (Some(spot), Some(place)) = (surf.page.spot(p), surf.page.place(p)) {
                        if let Act::Tray(idx) = spot.act {
                            if let Some(icon) = self.st.tray.get(idx) {
                                let logical = place.offset(surf.rect.x, surf.rect.y);
                                upsert(icon, Self::screen_rect(s, logical));
                            }
                        }
                    }
                }
            }
        }
        tray::set_rects(rects, fallback);
    }

    /// Start and stop whatever costs something, depending on what is on show.
    fn demand(&mut self) {
        let bar = self.visible && !self.game && self.screens.iter().any(|s| s.side == Side::Here);
        let widget = match self.shown.panel.as_ref().map(|p| &p.what) {
            Some(What::Widget(i)) => Some(i.clone()),
            _ => None,
        };
        let board = self.shown.panel.as_ref().is_some_and(|p| p.what == What::Board);
        let measured = |i: &Island| matches!(i, Island::Memory | Island::Cpu | Island::Gpu | Island::Disk | Island::Network);
        let stats = board || widget.as_ref().is_some_and(measured) || bar && self.st.cfg.bar.order.iter().any(measured);
        if stats && !self.waiting(Tick::Stats) {
            // Real numbers as soon as possible: the processor's load needs two looks.
            self.after(
                Tick::Stats,
                if self.st.cpu.len() < 2 {
                    250
                } else if widget.is_some() || board {
                    1000
                } else {
                    2000
                },
            );
        } else if !stats {
            self.cancel(Tick::Stats);
        }
        // The second hand: a running timer, a live TOTP/clock view, a transient copy badge, or a song being looked at.
        let home = self.shown.panel.as_ref().is_some_and(|p| matches!(p.what, What::Home | What::Board));
        let playing = self.st.track.as_ref().is_some_and(|t| t.playing);
        let running = self.st.timer.as_ref().filter(|t| t.paused.is_none()).map(|t| t.left());
        let totp_bar = bar && self.st.cfg.bar.order.iter().any(|i| matches!(i, Island::Card(id) if soul_core::widgets::parse_card_id(id).0 == "totp")) && !self.st.totp_accounts.is_empty();
        let totp_live = matches!(self.panel(), Some(What::Totp))
            || matches!(self.panel(), Some(What::Card(id)) if matches!(soul_core::widgets::parse_card_id(id).0, "totp" | "pomodoro" | "clock"))
            || (matches!(self.panel(), Some(What::Board)) && !self.st.totp_accounts.is_empty())
            || totp_bar
            || self.st.totp_copied_id.is_some();
        if let Some(left) = running {
            let ms = left.subsec_millis() as u64 + 2;
            self.after(Tick::Second, if ms > 990 || left.is_zero() { 1 } else { ms });
        } else if (home && playing) || totp_live {
            self.after(Tick::Second, 1000);
        }
        let want_ping = self.shown.panel.as_ref().is_some_and(|p| matches!(p.what, What::Widget(Island::Network) | What::Board));
        if want_ping && !self.waiting(Tick::Ping) {
            self.after(Tick::Ping, if self.st.pings.is_empty() { 150 } else { 2500 });
        } else if !want_ping {
            self.cancel(Tick::Ping);
        }
        let want_dev_ports = dev_ports_polling_active(&self.st.cfg, self.panel(), bar);
        if want_dev_ports && !self.waiting(Tick::DevPorts) {
            self.after(Tick::DevPorts, if self.st.dev_ports.is_empty() { 150 } else { DEV_PORTS_POLL });
        } else if !want_dev_ports {
            self.cancel(Tick::DevPorts);
        }
        // When does what the pill shows run out?
        let now = Instant::now();
        let ends = [self.st.volume_until, self.st.toast.as_ref().filter(|t| !t.sticky).map(|t| t.until), self.st.code.as_ref().map(|c| c.until), self.st.shot.map(|s| s.until)];
        if let Some(t) = ends.into_iter().flatten().filter(|t| *t > now).min() {
            self.cancel(Tick::Pill);
            self.at(Tick::Pill, t);
        }
        let dance = self.visible && !self.game && playing && !self.motion.reduced && self.screens.iter().any(|s| s.has_wave());
        if dance != self.listening {
            self.listening = dance;
            if dance {
                audio::listen(self.link.post(Msg::Levels));
            } else {
                audio::stop_listening();
                for s in &self.screens {
                    s.levels(&[0.0; 5], Duration::from_millis(250));
                }
            }
        }
    }

    fn tick(&mut self, t: Tick) {
        match t {
            Tick::Minute => {
                self.st.now = util::local_now();
                self.dirty |= topic::CLOCK | topic::AGENDA;
                self.power();
                self.screen_time();
                if self.st.cfg.tweaks.auto_rescue && !self.waiting(Tick::Rescue) && !self.st.wins.is_empty() {
                    let _ = self.snapshot_rescue_now();
                }
                if !self.st.cfg.tweaks.guarded.is_empty() && self.st.now.rem_euclid(3600) < 60 {
                    jobs::refresh_tweaks(&self.link, self.st.cfg.tweaks.guarded.clone());
                }
                self.after(Tick::Minute, (60 - self.st.now.rem_euclid(60)) as u64 * 1000 + 20);
            }
            Tick::Second => {
                if self.st.timer.as_ref().is_some_and(|t| t.paused.is_none() && t.left().is_zero()) {
                    self.timer_done();
                }
                let mut extra = 0;
                if self.st.totp_copied_id.as_ref().is_some_and(|(_, until)| *until <= Instant::now()) {
                    self.st.totp_copied_id = None;
                    extra |= topic::VIEW | topic::CLOCK;
                }
                let need_clock = matches!(self.panel(), Some(What::Totp | What::Board))
                    || matches!(self.panel(), Some(What::Card(id)) if matches!(soul_core::widgets::parse_card_id(id).0, "totp" | "pomodoro" | "clock"))
                    || (self.st.cfg.bar.order.iter().any(|i| matches!(i, Island::Card(id) if soul_core::widgets::parse_card_id(id).0 == "totp")) && !self.st.totp_accounts.is_empty());
                self.dirty |= extra | topic::TIMER | if need_clock { topic::CLOCK } else { 0 } | if self.shown.panel.as_ref().is_some_and(|p| p.what == What::Home) { topic::MEDIA } else { 0 };
            }
            Tick::Stats => {
                let top = match self.shown.panel.as_ref().map(|p| &p.what) {
                    Some(What::Widget(Island::Memory | Island::Gpu)) => Some(true),
                    Some(What::Widget(Island::Cpu) | What::Board) => Some(false),
                    _ => None,
                };
                let _ = self.to.stats.send(top);
            }
            Tick::Pill => {
                let now = Instant::now();
                if self.st.toast.as_ref().is_some_and(|t| !t.sticky && t.until <= now) {
                    self.st.toast = None;
                }
                if self.st.code.as_ref().is_some_and(|c| c.until <= now) {
                    self.st.code = None;
                    if self.soft && self.panel() == Some(&What::Code) {
                        self.close(false);
                    }
                }
                self.shot_expires();
                self.dirty |= topic::PILL | topic::NOTES;
            }
            Tick::Paste => self.go_on_pasting(),
            Tick::Land => self.land(),
            Tick::Level => self.level(),
            Tick::Windows => {
                self.windows();
                self.look_around();
            }
            Tick::Passing => {
                if let Some(p) = self.passing.take() {
                    let ours = self.screens.iter().any(|s| s.input == p.holder);
                    if ours && wins::foreground() == p.holder && self.shown.panel.is_none() && wins::exists(p.before) {
                        wins::activate(p.before);
                    }
                }
            }
            Tick::Haul => self.haul(),
            Tick::Look => {
                self.look_around();
                self.after(Tick::Look, 2000);
            }
            Tick::Cover => taskbar::cover(),
            Tick::Tip => self.show_tip(),
            Tick::Unhover => {
                if self.soft && self.shown.menu.is_none() {
                    self.close(false);
                }
            }
            Tick::Reveal => {
                if let Some(s) = self.screens.iter().find(|s| s.side != Side::Here && !self.covered.contains(&s.m.id) && self.at_edge(s)) {
                    self.revealed = Some(s.m.id);
                    self.look_around();
                }
            }
            Tick::Hop => self.hop(),
            Tick::Switcher => self.open_switcher(),
            Tick::Apps => {
                self.apps_at = None;
                self.refresh_apps();
                if let Some(ms) = self.apps_again.pop() {
                    self.after(Tick::Apps, ms);
                }
            }
            Tick::Files => {
                let q = self.st.draft(Field::Search).trim().to_string();
                if self.st.cfg.search.files && q.chars().count() >= 2 {
                    jobs::files(&self.link, q);
                }
            }
            Tick::Towns => {
                let q = self.st.draft(Field::Town).trim().to_string();
                if q.chars().count() >= 2 {
                    jobs::towns(&self.link, &q);
                }
            }
            Tick::Rescan => {
                if matches!(self.panel(), Some(What::Quick(Quick::Wifi | Quick::Bluetooth))) {
                    let _ = self.to.net.send(net::Cmd::Scan);
                    self.after(Tick::Rescan, 10_000);
                }
            }
            Tick::Weather => {
                let mut any = false;
                if let Some(t) = &self.st.cfg.weather.town {
                    jobs::weather(&self.link, t);
                    any = true;
                }
                if self.refresh_instance_weather() {
                    any = true;
                }
                if any {
                    self.after(Tick::Weather, 30 * 60_000);
                }
            }
            Tick::Calendars => {
                let urls = self.st.cfg.feeds.calendars.clone();
                if !urls.is_empty() {
                    jobs::calendars(&self.link, urls);
                    self.after(Tick::Calendars, 30 * 60_000);
                }
            }
            Tick::Hearth => {
                if self.widget_active("hearth") {
                    let pref = if self.st.cfg.general.name.is_empty() { self.st.user.clone() } else { self.st.cfg.general.name.clone() };
                    jobs::hearth(&self.link, pref);
                    self.after(Tick::Hearth, 45_000);
                }
            }
            Tick::Game => {
                let spec = self.st.cfg.feeds.sports_teams.trim().to_string();
                let active = !spec.is_empty() && self.widget_active("sports");
                if active {
                    jobs::sports_games(&self.link, spec);
                    let ms = if self.st.games.iter().any(|g| g.live) {
                        45_000
                    } else if self.st.games.iter().any(|g| g.today) {
                        15 * 60_000
                    } else {
                        6 * 60 * 60_000
                    };
                    self.after(Tick::Game, ms);
                } else if spec.is_empty() {
                    self.st.game = None;
                    self.st.games.clear();
                }
            }
            Tick::Github => {
                if !self.st.cfg.feeds.github.is_empty() {
                    jobs::github(&self.link, &self.st.cfg.feeds.github);
                    self.after(Tick::Github, 60 * 60_000);
                }
            }
            Tick::Limits => {
                jobs::limits(&self.link, &self.st.cfg.ai);
                self.after(Tick::Limits, if self.st.cfg.bar.order.contains(&Island::Ai) { 60_000 } else { 600_000 });
            }
            Tick::Agents if self.watches_agents() => {
                jobs::agents(&self.link, self.st.cfg.alerts.antigravity || self.widget_active("ai-agents"));
                self.after(Tick::Agents, 3000);
            }
            Tick::Agents => {
                (self.agents_at, self.st.agents) = (None, None);
                self.dirty |= topic::APPS | topic::PILL | topic::VIEW;
            }
            Tick::DevPorts => {
                let bar = self.visible && !self.game && self.screens.iter().any(|s| s.side == Side::Here);
                if dev_ports_polling_active(&self.st.cfg, self.panel(), bar) {
                    jobs::dev_ports(&self.link);
                    self.after(Tick::DevPorts, DEV_PORTS_POLL);
                }
            }
            Tick::AppUpdates => {
                if self.widget_active("updates") {
                    if !self.st.updates_busy {
                        self.st.updates_busy = true;
                        self.st.updates_status = tr("Scanning…").into();
                        self.dirty |= topic::VIEW;
                        jobs::check_app_updates(&self.link);
                    }
                    self.after(Tick::AppUpdates, UPDATES_POLL);
                }
            }
            Tick::Update => {
                if self.st.cfg.general.updates && !self.st.update.busy() {
                    crate::update::look(&self.link);
                    self.after(Tick::Update, LOOK);
                }
            }
            Tick::Clean if self.st.update.busy() => {}
            Tick::Clean => crate::update::clean(),
            Tick::Save => self.save(),
            Tick::Restyle => self.restyle(),
            Tick::Display => self.rebuild(),
            Tick::Trim => {
                if self.shown.panel.is_none() {
                    self.thin_out();
                    self.gfx.trim();
                    util::give_back();
                }
            }
            Tick::TrayClick => self.tray_click = None,
            Tick::Awake => {
                if self.st.keep_awake.is_some() {
                    self.st.keep_awake = None;
                    power::keep_awake(false);
                    self.say(tr("Keep awake ended"), "");
                    self.dirty |= topic::POWER | topic::VIEW;
                }
            }
            Tick::Ping => {
                jobs::ping(&self.link);
            }
            Tick::Rescue => {
                if self.st.cfg.tweaks.auto_rescue {
                    let n = self.restore_rescue_now();
                    if n > 0 {
                        self.say(tr("Window Rescue"), &format!("{n} {}", tr("windows restored")));
                    }
                }
            }
            Tick::CustomWidgets => {
                self.refresh_custom_widgets(false);
            }
        }
    }

    // What the system says.

    fn event(&mut self, e: Ev) {
        match e {
            Ev::Active(h, on) => {
                if !self.screens.iter().any(|s| s.input == h) {
                    return;
                }
                self.active = on;
                // Clicking anywhere else closes what is open.
                if !on && !self.soft && self.shown.panel.is_some() && !matches!(self.panel(), Some(What::Switcher | What::Welcome(_))) {
                    self.close(false);
                } else if !on {
                    self.close_menu();
                }
            }
            Ev::Shell(code, h) => self.shell(code, h),
            Ev::Clipboard => {
                if self.st.cfg.feeds.clipboard {
                    let _ = self.to.clips.send(());
                }
            }
            Ev::Settings(what) => {
                // SPI_SETDESKWALLPAPER
                if what == 0x14 {
                    self.wallpaper();
                }
                let look = util::system_look();
                if look != self.st.look {
                    self.st.look = look;
                    self.look();
                    self.restyle();
                    self.wallpaper();
                }
                self.after(Tick::Display, 400);
            }
            Ev::Display => {
                self.after(Tick::Display, 400);
                if self.st.cfg.tweaks.auto_rescue {
                    self.later(Tick::Rescue, 1800);
                }
            }
            Ev::Resumed => {
                self.after(Tick::Display, 800);
                if self.st.cfg.tweaks.auto_rescue {
                    self.later(Tick::Rescue, 2200);
                }
                self.after(Tick::Minute, 0);
                for t in [Tick::Weather, Tick::Calendars, Tick::Github] {
                    self.later(t, 8000);
                }
                let _ = self.to.net.send(net::Cmd::Refresh);
            }
            Ev::Visible(on) => {
                self.screen_time();
                self.visible = on;
                self.dirty |= topic::CLOCK;
            }
            Ev::Power => self.power(),
            Ev::Explorer => {
                // A new taskbar knows nothing about the old one, nor about our strips.
                if !self.run.trial {
                    taskbar::cover_again();
                }
                for s in &mut self.screens {
                    s.forget_strip();
                }
                self.reserve();
                self.after(Tick::Cover, 1500);
            }
            Ev::Ending => {
                self.screen_time();
                self.save();
            }
            Ev::Call(Call::Quit) => self.quit(),
            Ev::Call(Call::Show) => self.open(What::Settings(Page::General), None, None),
            Ev::Drop(h, files, text) => self.dropped(h, files, text),
            Ev::Drag(h, at) => self.dragged(h, at),
            Ev::Ask(h, n, a) => self.asked(h, n, a),
            e => self.input(e),
        }
    }

    fn shell(&mut self, code: u32, h: isize) {
        const ACTIVATED: [u32; 2] = [4, 0x8004];
        const FLASH: u32 = 0x8006;
        if code == FLASH && self.pass_to(h) {
            return;
        }
        if code == FLASH {
            if h != self.st.active && self.st.attention.insert(h) {
                self.dirty |= topic::APPS;
                if let Some(id) = self.st.owner.get(&h).cloned() {
                    self.poke(&id, Poke::Hop(LEAP));
                }
            }
            return;
        }
        if ACTIVATED.contains(&code) {
            self.activated();
            for s in &self.screens {
                s.raise();
            }
        }
        self.after(Tick::Windows, 40);
    }
    /// Something is about to be started: its window is to have the keyboard.
    pub fn expect(&mut self) {
        let known = self.st.wins.iter().filter(|w| !w.minimized).map(|w| w.hwnd).collect();
        let holder = wins::foreground();
        self.passing = Some(Passing { holder, before: self.before, known });
        // Started from the bar, the keyboard is with another program, where somebody may go on typing.
        let ours = self.screens.iter().any(|s| s.input == holder);
        self.later(Tick::Passing, if ours { 15_000 } else { 5000 });
        wins::let_forward();
    }
    /// This is the window that was started, or one that wants to come forward and may not.
    fn pass_to(&mut self, h: isize) -> bool {
        let Some(p) = self.passing.take() else { return false };
        self.cancel(Tick::Passing);
        // Somebody else has the keyboard by now, most likely the right one.
        let still = wins::foreground() == p.holder && h != p.holder;
        if still {
            wins::activate(h);
        }
        still
    }
    /// Let the icon of an app feel something, wherever it can be seen.
    pub fn poke(&mut self, id: &str, p: Poke) {
        for s in self.screens.iter_mut().filter(|s| s.side == Side::Here) {
            let _ = s.with(&self.st, self.motion, &Slot::Bar(Island::Apps), |cx, s| s.page.poke(cx, id, p));
        }
    }
    /// The icon hops until the app has a new window, or it takes too long.
    pub fn starts(&mut self, id: &str) {
        let had = self.open_windows(id);
        self.starting.retain(|s| s.0 != id);
        // An app that is open already may only come to the front.
        self.starting.push((id.into(), had, if had > 0 { 2 } else { 8 }));
        self.later(Tick::Hop, 0);
    }
    fn open_windows(&self, id: &str) -> usize {
        self.st.tasks.iter().find(|t| t.id == id).map_or(0, |t| t.windows.len())
    }
    fn hop(&mut self) {
        let mut list = std::mem::take(&mut self.starting);
        list.retain_mut(|(id, had, left)| {
            let on = *left > 0 && self.open_windows(id) <= *had;
            if on {
                *left -= 1;
                self.poke(id, Poke::Hop(LEAP));
            }
            on
        });
        self.starting = list;
        let time = self.motion.hop();
        if !self.starting.is_empty() && !time.is_zero() {
            self.after(Tick::Hop, time.as_millis() as u64 + 40);
        }
    }
    /// Another window came to the front.
    fn activated(&mut self) {
        let h = wins::root_owner(wins::foreground());
        if self.screens.iter().any(|s| s.input == h) || h == 0 {
            return;
        }
        if self.st.active != h {
            self.screen_time();
            self.st.active = h;
            self.st.attention.remove(&h);
            self.dirty |= topic::APPS;
        }
        self.used.0 = self.st.owner.get(&h).cloned().unwrap_or_default();
    }

    pub fn message(&mut self, m: Msg) {
        let st = &mut self.st;
        match m {
            Msg::Key(k) => self.key(k),
            Msg::Track(t) => {
                let new = t.as_ref().and_then(|t| t.cover.clone());
                match new {
                    Some(p) => {
                        if !st.cover.as_ref().is_some_and(|c| std::sync::Arc::ptr_eq(&c.0, &p)) {
                            let tint = soul_core::color::accent(&p.rgba());
                            st.cover = Some((p.clone(), Bitmap::new(p.w, p.h, p.bgra.clone()), tint));
                        }
                    }
                    None => st.cover = None,
                }
                st.track = t;
                self.dirty |= topic::MEDIA;
            }
            Msg::Levels(v) => {
                st.levels = v;
                for s in self.screens.iter().filter(|s| s.has_wave()) {
                    s.levels(&v, Duration::from_millis(60));
                }
            }
            Msg::Sound(s) => {
                // While a slider is being dragged it knows better.
                let mine = matches!(&self.grab, crate::input::Grab::Slide(Slide::Volume | Slide::MicVolume | Slide::App(_), ..));
                if !mine && st.sound != s {
                    st.sound = s;
                    self.dirty |= topic::SOUND | topic::PRIVACY;
                }
            }
            Msg::Net(n) => {
                if st.net != n {
                    st.net = n;
                    self.dirty |= topic::NET;
                }
            }
            Msg::BluetoothToggled(outcome) => {
                if outcome.started {
                    self.say("Bluetooth", &format!("{}: {}", outcome.name, if outcome.connect { tr("Connecting…") } else { tr("Disconnecting…") }));
                }
            }
            Msg::Screens(v) => {
                if !matches!(&self.grab, crate::input::Grab::Slide(Slide::Brightness(_), ..)) {
                    st.screens = v;
                    self.dirty |= topic::SOUND;
                }
            }
            Msg::InUse(v) => {
                st.in_use = v;
                self.dirty |= topic::PRIVACY;
            }
            Msg::Notes(e) => self.notes(e),
            Msg::Tray(e) => self.tray(e),
            Msg::Windows(wins::Change::List) => self.after(Tick::Windows, 40),
            Msg::Windows(wins::Change::Moved) => self.after(Tick::Look, 60),
            Msg::Windows(wins::Change::Taskbar) => {
                if !self.run.trial {
                    taskbar::cover();
                    self.after(Tick::Cover, 300);
                }
            }
            Msg::Stats(s, top) => {
                st.cpu.push_back(s.cpu);
                st.gpu.push_back(s.gpu);
                st.traffic.push_back((s.down as f32, s.up as f32));
                while st.cpu.len() > 60 {
                    st.cpu.pop_front();
                }
                while st.gpu.len() > 60 {
                    st.gpu.pop_front();
                }
                while st.traffic.len() > 60 {
                    st.traffic.pop_front();
                }
                st.stats = s;
                if let Some(t) = top {
                    st.top = t;
                }
                self.dirty |= topic::STATS;
            }
            Msg::Copied(c) => self.copied(c),
            Msg::Dragged => self.drag_on(),
            Msg::Taken(yes) => self.taken(yes),
            Msg::Icon(k, p) => {
                // Whatever is still in use will be asked for again.
                if st.icons.borrow().len() > 500 {
                    st.icons.borrow_mut().retain(|k, _| k.starts_with("tray:"));
                }
                st.icons.borrow_mut().insert(k, p.map(|p| Bitmap::new(p.w, p.h, p.bgra)));
                self.dirty |= topic::ICONS;
            }
            Msg::Apps(v) => {
                if st.apps == v {
                    return;
                }
                let gone: Vec<String> = st.apps.iter().map(|a| a.id.clone()).filter(|id| !v.iter().any(|a| a.id == *id)).collect();
                if !gone.is_empty() {
                    let mut icons = st.icons.borrow_mut();
                    for id in &gone {
                        icons.remove(id);
                    }
                    self.dirty |= topic::ICONS;
                }
                st.apps = v;
                self.mend_pins();
                self.windows();
                self.refresh_search();
                self.dirty |= topic::APPS | topic::SEARCH;
            }
            Msg::AppsChanged => {
                self.apps_changed(1200);
            }
            Msg::Uninstalled(_, name, Err(e)) => self.say(&format!("{}: {name}", tr("That did not work")), &e),
            Msg::Uninstalled(id, name, Ok(())) => {
                st.apps.retain(|a| a.id != id);
                st.icons.borrow_mut().remove(&id);
                let start = st.cfg.bar.start_pins.clone().filter(|v| v.contains(&id));
                let bar = Some(st.pins().to_vec()).filter(|v| v.contains(&id));
                if start.is_some() || bar.is_some() {
                    let without = |v: Vec<String>| v.into_iter().filter(|p| *p != id).collect::<Vec<_>>();
                    let (start, bar) = (start.map(without), bar.map(without));
                    self.set(|c| {
                        c.bar.start_pins = start.or(c.bar.start_pins.take());
                        c.bar.pins = bar.or(c.bar.pins.take());
                    });
                }
                self.windows();
                self.refresh_search();
                self.dirty |= topic::APPS | topic::SEARCH | topic::ICONS;
                // Its shortcut may go a moment later, so rescan once it has settled.
                self.apps_changed(2000);
                self.say(&tr("{} is uninstalled").replace("{}", &name), "");
            }
            Msg::Pins(v) => {
                st.taskbar_pins = v.iter().map(|p| p.id.clone()).collect();
                st.shortcuts = v;
                self.mend_pins();
                self.windows();
            }
            Msg::Name(exe, name) => {
                st.names.insert(exe, name);
                self.dirty |= topic::APPS | topic::STATS;
            }
            Msg::Recent(v) => {
                st.recent = v;
                self.dirty |= topic::SEARCH;
            }
            Msg::Files(q, v) => {
                if st.draft(Field::Search).trim() == q {
                    st.results.retain(|h| !matches!(h.icon, IconRef::File(_)));
                    st.results.extend(v.iter().map(crate::search::file_hit));
                    crate::search::sort(&mut st.results);
                    self.dirty |= topic::SEARCH;
                }
            }
            Msg::Weather(w) => match w {
                Some(w) => {
                    st.weather = Some(w);
                    self.dirty |= topic::WEATHER;
                }
                // Perhaps there is no network yet.
                None => self.later(Tick::Weather, 60_000),
            },
            Msg::Towns(v) => {
                st.towns = v;
                self.dirty |= topic::VIEW;
            }
            Msg::Events(v) => {
                st.events = v;
                self.dirty |= topic::AGENDA;
            }
            Msg::Hearth(h) => {
                if let Some(ref nh) = h {
                    if let Some(m) = nh.messages.first() {
                        let sig = if !m.id.is_empty() { m.id.clone() } else { format!("{}:{}", m.author, m.body) };
                        let had_prev = st.last_hearth_msg.is_some();
                        if st.last_hearth_msg.as_deref() != Some(sig.as_str()) {
                            st.last_hearth_msg = Some(sig);
                            if had_prev {
                                let title = format!("Hearth · {}", m.author);
                                let body = m.body.clone();
                                self.say(&title, &body);
                            }
                        }
                    }
                }
                if self.st.hearth != h {
                    self.st.hearth = h;
                    self.dirty |= topic::AGENDA | topic::VIEW;
                }
            }
            Msg::HearthConnected(res) => match res {
                Ok(name) => {
                    self.st.hearth_sync_ready = true;
                    self.st.hearth_status.clear();
                    let hs = jobs::load_hearth_sync();
                    self.st.drafts.insert(Field::HearthHousehold, TextBox::new(&hs.household_id));
                    self.say(&name, tr("Connected — syncing live"));
                    self.dirty |= topic::AGENDA | topic::VIEW;
                }
                Err(err) => {
                    self.st.hearth_status = err.clone();
                    self.say("Hearth", &err);
                    self.dirty |= topic::VIEW;
                }
            },
            Msg::HearthStatus(status) => {
                if self.st.hearth_status != status {
                    self.st.hearth_status = status;
                    self.dirty |= topic::VIEW;
                }
            }
            Msg::HearthChoreRollback(idx, prev) => {
                if let Some(h) = &mut self.st.hearth {
                    if let Some(ch) = h.chores.get_mut(idx) {
                        ch.done = prev;
                    }
                }
                self.say("Hearth", tr("Could not reach Hearth — change reverted"));
                self.dirty |= topic::AGENDA | topic::VIEW;
            }
            Msg::Games(list) => {
                let to_fetch: Vec<(String, String)> = list
                    .iter()
                    .flat_map(|g| [(format!("sport:{}:{}", g.league, g.away), g.away_logo.clone()), (format!("sport:{}:{}", g.league, g.home), g.home_logo.clone())])
                    .filter(|(k, u)| !u.is_empty() && !st.icons.borrow().contains_key(k))
                    .collect();
                let first = list.first().cloned();
                if st.games != list || st.game != first {
                    st.games = list;
                    st.game = first;
                    self.dirty |= topic::WEATHER | topic::VIEW;
                }
                for (key, url) in to_fetch {
                    if self.st.chat_avatars_loading.insert(url.clone()) {
                        let link = self.link.clone();
                        std::thread::Builder::new()
                            .name("sport-logo".into())
                            .spawn(move || {
                                if let Ok(bytes) = os::web::fetch(&url, 256 * 1024, |_| {}) {
                                    link.send(Msg::SportLogo(key, bytes));
                                }
                            })
                            .ok();
                    }
                }
            }
            Msg::SportLogo(key, bytes) => {
                if let Ok(bmp) = os::image::decode(&bytes, 96) {
                    self.st.icons.borrow_mut().insert(key, Some(Bitmap::new(bmp.w, bmp.h, bmp.bgra)));
                    self.dirty |= topic::ICONS | topic::VIEW;
                }
            }
            Msg::LeagueGames(league, list) => {
                if self.st.sports_league == league {
                    let to_fetch: Vec<(String, String)> = list
                        .iter()
                        .flat_map(|g| [(format!("sport:{}:{}", g.league, g.away), g.away_logo.clone()), (format!("sport:{}:{}", g.league, g.home), g.home_logo.clone())])
                        .filter(|(k, u)| !u.is_empty() && !self.st.icons.borrow().contains_key(k))
                        .collect();
                    self.st.league_games = list;
                    self.dirty |= topic::WEATHER | topic::VIEW;
                    for (key, url) in to_fetch {
                        if self.st.chat_avatars_loading.insert(url.clone()) {
                            let link = self.link.clone();
                            std::thread::Builder::new()
                                .name("sport-logo".into())
                                .spawn(move || {
                                    if let Ok(bytes) = os::web::fetch(&url, 256 * 1024, |_| {}) {
                                        link.send(Msg::SportLogo(key, bytes));
                                    }
                                })
                                .ok();
                        }
                    }
                }
            }
            Msg::GameDrive(event_id, sum_json) => {
                for g in self.st.games.iter_mut().chain(self.st.league_games.iter_mut()) {
                    if g.event_id == event_id {
                        soul_core::feeds::attach_nfl_drive(g, &sum_json);
                    }
                }
                self.dirty |= topic::WEATHER | topic::VIEW;
            }
            Msg::Github(v) => {
                st.github = v;
                self.dirty |= topic::GITHUB;
            }
            Msg::Limits(accounts, found) => {
                if st.accounts != accounts || st.found != found {
                    (st.accounts, st.found) = (accounts, found);
                    self.dirty |= topic::LIMITS;
                }
                self.limits();
            }
            Msg::Release(a) => self.newest(a),
            Msg::Fetched(v) => {
                if st.update.busy() {
                    st.update.stage = Stage::Fetching(v);
                    self.dirty |= topic::UPDATE;
                }
            }
            Msg::Updated(Ok(())) => {
                st.update.stage = Stage::Ready;
                self.dirty |= topic::UPDATE;
                self.keep_timer();
                self.quit();
            }
            Msg::Updated(Err(e)) => {
                if self.panel() != Some(&What::Update) {
                    self.say(tr("That did not work"), &e);
                }
                self.st.update.stage = Stage::Failed(e);
                self.dirty |= topic::UPDATE;
            }
            Msg::Agents(now) => {
                if now != st.agents {
                    self.agents(now);
                }
            }
            Msg::Wallpaper(small, accent, blurred) => {
                st.wallpaper = Some(Bitmap::new(small.w, small.h, small.bgra));
                self.walls = blurred.into_iter().map(|(id, p)| (id, Bitmap::new(p.w, p.h, p.bgra))).collect();
                let accent = accent.unwrap_or(soul_core::color::rgb(0x7aa2f7));
                let glass = !self.walls.is_empty();
                if accent != st.accent || glass {
                    st.accent = accent;
                    self.look();
                    self.restyle();
                }
                self.dirty |= topic::WALL;
            }
            Msg::Wallpapers(v) => {
                st.wallpapers = v;
                self.dirty |= topic::WALL;
            }
            Msg::ChosenIcon(id, path) => self.set(move |c| {
                c.bar.icons.insert(id.clone(), path.clone());
            }),
            Msg::Picked(p) => self.picked(p),
            Msg::Displays(list, nl) => {
                st.displays = list;
                st.night_light = nl;
                self.dirty |= topic::POWER | topic::VIEW;
            }
            Msg::Storage(bin, rem) => {
                st.recycle_bin = bin;
                st.removable = rem;
                self.dirty |= topic::STATS | topic::VIEW;
            }
            Msg::Desktops(d) => {
                st.desktops = d;
                self.dirty |= topic::VIEW;
            }
            Msg::Ejected(letter, ok) => {
                if ok {
                    self.say(&format!("{} ({letter}:)", tr("Safe to remove")), "");
                } else {
                    self.say(&format!("{} ({letter}:)", tr("Drive is in use")), tr("Close open files on the drive and try again"));
                }
            }
            Msg::BinEmptied(ok) => {
                if ok {
                    self.say(tr("Recycle Bin emptied"), "");
                }
            }
            Msg::OcrDone(res) => match res {
                Ok(text) if !text.trim().is_empty() => {
                    if self.copy(&text) {
                        self.keep(StashKind::Text(text.clone()));
                        let preview: String = text.lines().next().unwrap_or("").chars().take(64).collect();
                        self.say(tr("Copied text from image"), &preview);
                    }
                }
                Ok(_) => self.say(tr("No text found in image"), ""),
                Err(e) => self.say(tr("OCR failed"), &e),
            },
            Msg::Ping(ms) => {
                if let Some(v) = ms {
                    if st.pings.len() >= 30 {
                        st.pings.pop_front();
                    }
                    st.pings.push_back(v);
                    self.dirty |= topic::NET | topic::VIEW;
                }
            }
            Msg::DnsFlushed(ok) => {
                self.say(if ok { tr("DNS cache flushed") } else { tr("That did not work") }, "");
            }
            Msg::DevPorts(list) => {
                st.dev_ports = list;
                self.dirty |= topic::VIEW;
            }
            Msg::ConfigReloaded => {
                if self.last_config_save.elapsed() < Duration::from_millis(900) {
                    return;
                }
                let mut loaded = Config::load(&file("config.toml"));
                loaded.repair();
                if loaded != self.st.cfg {
                    let was = std::mem::replace(&mut self.st.cfg, loaded);
                    self.apply_config_change(was);
                    self.say(tr("Settings reloaded"), "config.toml");
                }
            }
            Msg::PeekLoaded(data) => {
                if let Some(p) = data {
                    st.peek_img = match &p.kind {
                        os::peek::PeekKind::Image { pixels, .. } | os::peek::PeekKind::Pdf { pixels, .. } | os::peek::PeekKind::Thumbnail { pixels, .. } => {
                            Some(Bitmap::new(pixels.w, pixels.h, pixels.bgra.clone()))
                        }
                        _ => None,
                    };
                    st.peek = Some(p);
                    self.open(What::Peek, Some(self.here()), None);
                }
            }
            Msg::PeekPdfPage { path, rendered } => {
                if let (Some(p), Some((page, page_count, pixels))) = (st.peek.as_mut(), rendered) {
                    if p.path == path {
                        st.peek_img = Some(Bitmap::new(pixels.w, pixels.h, pixels.bgra.clone()));
                        let (width, height) = (pixels.w, pixels.h);
                        p.kind = os::peek::PeekKind::Pdf { page, page_count, width, height, pixels };
                        self.dirty |= topic::VIEW;
                    }
                }
            }
            Msg::ShelfZipped(res) => match res {
                Ok((path, count)) => {
                    st.shelf.add_paths(std::slice::from_ref(&path), util::now());
                    st.shelf_zip_status = format!("{} ({count} {})", tr("ZIP ready in Drop Shelf"), tr("items"));
                    self.unsaved.shelf = true;
                    self.after(Tick::Save, 500);
                    self.sync_beam_shared();
                    self.say(tr("ZIP created"), &util::file_stem(&path));
                    self.dirty |= topic::VIEW | topic::LISTS;
                }
                Err(e) => {
                    st.shelf_zip_status = e;
                    self.dirty |= topic::VIEW;
                }
            },
            Msg::Tweaks(all, drifted) => {
                let first_drift = self.st.tweaks_drifted.is_empty() && !drifted.is_empty();
                let drift_n = drifted.len();
                self.st.tweaks = all;
                self.st.tweaks_drifted = drifted;
                if first_drift {
                    self.say(tr("Update Drift Guard"), &format!("{drift_n} {}", tr("guarded tweaks were changed by Windows")));
                }
                self.dirty |= topic::VIEW;
            }
            Msg::Chat(ev) => self.chat_event(ev),
            Msg::ChatAvatar(thread_id, bytes) => {
                if let Ok(bmp) = os::image::decode(&bytes, 64) {
                    let key = crate::views::chat::avatar_key(&thread_id);
                    self.st.icons.borrow_mut().insert(key, Some(Bitmap::new(bmp.w, bmp.h, bmp.bgra)));
                    self.dirty |= topic::ICONS | topic::VIEW;
                }
            }
            Msg::Beam(ev) => match ev {
                os::beam::BeamEvent::Started { url, token, .. } => {
                    self.st.beam_url = Some(url);
                    self.st.beam_token = token;
                    self.st.beam_status.clear();
                    self.dirty |= topic::VIEW | topic::PILL;
                }
                os::beam::BeamEvent::Received(rcv) => {
                    let path_opt = rcv.path.clone();
                    let text_opt = rcv.text.clone();
                    let name = rcv.name.clone();
                    let at = rcv.at;
                    self.st.beam_received.insert(0, rcv);
                    self.st.beam_received.truncate(50);
                    if let Some(p) = path_opt {
                        self.st.shelf.add_paths(&[p], at);
                        self.unsaved.shelf = true;
                        self.after(Tick::Save, 500);
                        self.sync_beam_shared();
                        self.say(tr("Beamed to Drop Shelf"), &name);
                    } else if let Some(t) = text_opt {
                        let _ = self.copy(&t);
                        self.keep(StashKind::Text(t));
                        self.say(tr("Beamed to clipboard"), &name);
                    }
                    self.dirty |= topic::VIEW | topic::LISTS | topic::PILL;
                }
                os::beam::BeamEvent::Stopped(reason) => {
                    self.beam = None;
                    self.st.beam_url = None;
                    self.st.beam_token.clear();
                    self.st.beam_status = reason;
                    self.dirty |= topic::VIEW | topic::PILL;
                }
            },
            Msg::AppUpdates(res) => {
                self.st.updates_busy = false;
                match res {
                    Ok(list) => {
                        self.st.updates_status = format!("{} {}", list.len(), tr("available"));
                        self.st.app_updates = list;
                    }
                    Err(e) => self.st.updates_status = e,
                }
                self.dirty |= topic::VIEW;
            }
            Msg::AppUpgraded(id, res) => {
                self.st.updates_busy = false;
                match res {
                    Ok(()) => {
                        let msg = if let Some(id) = id {
                            self.st.app_updates.retain(|u| u.id != id);
                            format!("{} {id}", tr("Updated"))
                        } else {
                            self.st.app_updates.clear();
                            tr("All apps updated").into()
                        };
                        self.st.updates_status = msg.clone();
                        self.say(tr("App updates"), &msg);
                    }
                    Err(e) => self.st.updates_status = e,
                }
                self.dirty |= topic::VIEW;
            }
            Msg::StartupItems(list) => {
                self.st.startup_items = list;
                self.dirty |= topic::VIEW;
            }
            Msg::WidgetsDirChanged => {
                jobs::load_custom_widgets(&self.link);
            }
            Msg::CustomWidgetsReloaded(report) => {
                self.st.custom_widgets = report.widgets;
                self.st.custom_widget_errors = report.errors;
                self.refresh_custom_widgets(true);
                self.dirty |= topic::VIEW | topic::CLOCK;
            }
            Msg::CustomWidgetData(key, data) => {
                self.st.custom_data.insert(key, data);
                self.dirty |= topic::VIEW | topic::CLOCK;
            }
            Msg::InstanceWeather(inst_id, w) => {
                if let Some(w) = w {
                    self.st.instance_weather.insert(inst_id, w);
                    self.dirty |= topic::WEATHER | topic::VIEW;
                }
            }
        }
    }

    // The desktop around.

    /// Everything about how it looks: language, colours, motion.
    pub fn look(&mut self) {
        let (cfg, sys) = (&self.st.cfg, self.st.look);
        soul_core::i18n::set_polish(match cfg.general.language {
            Lang::Auto => sys.polish,
            Lang::En => false,
            Lang::Pl => true,
        });
        let dark = match cfg.look.theme {
            Theme::Dark => true,
            Theme::Light => false,
            Theme::Auto => sys.dark,
        };
        let accent = Color::parse(&cfg.look.accent).unwrap_or(self.st.accent);
        self.motion = Motion {
            style: if cfg.look.style == MotionStyle::Calm { Style::Calm } else { Style::Springy },
            speed: match cfg.look.speed {
                MotionSpeed::Relaxed => Speed::Relaxed,
                MotionSpeed::Normal => Speed::Normal,
                MotionSpeed::Snappy => Speed::Snappy,
            },
            reduced: !sys.animations,
        };
        self.st.pal = Palette::with_material(dark, accent, cfg.look.tint, cfg.look.material);
    }
    /// Without transparency in Windows there is nothing to blur.
    fn solid(&self) -> bool {
        !self.st.look.transparency || self.st.cfg.look.glass == Glass::Solid
    }
    pub fn restyle(&mut self) {
        let solid = self.solid();
        for s in &mut self.screens {
            let wall = self.walls.get(&s.m.id).filter(|_| self.st.cfg.look.glass == Glass::Wallpaper);
            let _ = s.restyle(&self.st, self.motion, solid, wall);
        }
        self.dirty = topic::ALL;
    }
    /// Rescale all overlays live without destroying windows, losing mouse capture, or flashing the taskbar.
    pub fn rescale(&mut self, update_strip: bool) {
        let solid = self.solid();
        for s in &mut self.screens {
            s.set_scale(&self.st);
            let wall = self.walls.get(&s.m.id).filter(|_| self.st.cfg.look.glass == Glass::Wallpaper);
            let _ = s.restyle(&self.st, self.motion, solid, wall);
        }
        if update_strip {
            self.reserve();
        }
        self.refresh(topic::ALL);
        self.dirty = topic::ALL;
    }
    pub fn wallpaper(&self) {
        let v = if self.st.cfg.look.glass == Glass::Wallpaper { self.screens.iter().map(|s| (s.m.id, s.m.x, s.m.y, s.m.w, s.m.h)).collect() } else { vec![] };
        let main = self.screens.first().map_or((0, 0), |s| (s.m.x + s.m.w / 2, s.m.y + s.m.h / 2));
        jobs::wallpaper(&self.link, main, v);
    }

    fn monitors(&self) -> Vec<util::Monitor> {
        let all = util::monitors();
        match self.run.screens {
            0 if self.st.cfg.bar.all_screens => all,
            0 => all.into_iter().take(1).collect(),
            bits => all.into_iter().enumerate().filter(|(n, _)| bits >> n & 1 == 1).map(|m| m.1).collect(),
        }
    }
    fn build(&mut self) -> Result<()> {
        self.screens.clear();
        for m in self.monitors() {
            self.screens.push(Overlay::new(&self.gfx, &self.st, &m)?);
        }
        for s in &self.screens {
            crate::drop::accept(s.input);
        }
        self.st.monitor = self.screens.first().map_or(0, |s| s.m.id);
        let px = if self.screens.iter().any(|s| s.scale > 1.55) { 96 } else { 64 };
        if crate::icons::SIZE.swap(px, Relaxed) != px {
            self.st.icons.borrow_mut().retain(|k, _| k.starts_with("tray:"));
        }
        self.restyle();
        self.reserve();
        Ok(())
    }
    /// Screens came, went or changed size.
    fn rebuild(&mut self) {
        let same = {
            let now = self.monitors();
            now.len() == self.screens.len() && now.iter().zip(&self.screens).all(|(a, b)| *a == b.m)
        };
        if same {
            if self.gfx.recover() {
                self.restyle();
            }
            return;
        }
        self.start_over();
        let _ = self.to.light.send(power::Cmd::Refresh);
    }
    pub fn start_over(&mut self) {
        (self.shown, self.hover, self.pointer, self.focus) = (Shown::default(), None, None, None);
        self.grab = crate::input::Grab::None;
        self.gfx.recover();
        if self.build().is_ok() {
            if self.failed >= GIVE_BACK {
                self.take_over();
            }
            if !self.run.trial && self.st.cfg.general.replace_taskbar {
                taskbar::cover();
                self.after(Tick::Cover, 300);
            }
            self.failed = 0;
        } else {
            self.after(Tick::Display, 2000);
            self.failed += 1;
            if self.failed == GIVE_BACK && !self.run.trial {
                // Nothing to show, so nobody should have to do without the real one.
                keys::stop();
                tray::stop();
                taskbar::give_back(Duration::ZERO);
            }
        }
        self.wallpaper();
        self.look_around();
    }

    /// Hide the taskbar, take the keys: whatever the settings say.
    pub fn take_over(&mut self) {
        let g = &self.st.cfg.general;
        let b = &self.st.cfg.board;
        let on = !self.run.trial;
        keys::WIN.store(on && g.win_key, Relaxed);
        keys::ALT_TAB.store(on && g.alt_tab, Relaxed);
        keys::VOLUME.store(on && g.media_keys, Relaxed);
        // The list of Windows does the job when ours has nothing to show.
        let clips = g.clips_key && self.st.cfg.feeds.clipboard;
        keys::CLIPS.store(on && clips, Relaxed);
        keys::WIN_W.store(on && b.win_w, Relaxed);
        keys::WIN_N.store(on && b.win_n, Relaxed);
        keys::WIN_X.store(on && b.win_x, Relaxed);
        keys::SNAP_KEYS.store(on && b.snap_keys, Relaxed);
        keys::MIC_KEY.store(on && b.mic_key, Relaxed);
        keys::PICKER_KEY.store(on && b.picker_key, Relaxed);
        keys::PLAIN_PASTE.store(on && b.plain_paste_key, Relaxed);
        keys::SHELF_KEY.store(on && b.shelf_key, Relaxed);
        keys::SPACE_PEEK.store(on && b.space_peek, Relaxed);
        let any_key = g.win_key || g.alt_tab || g.media_keys || clips || b.win_w || b.win_n || b.win_x || b.snap_keys || b.mic_key || b.picker_key || b.plain_paste_key || b.shelf_key || b.space_peek;
        if on && !self.game && any_key {
            keys::start(self.link.post(Msg::Key));
        } else {
            keys::stop();
        }
        if on && g.replace_taskbar {
            taskbar::hide();
            self.after(Tick::Cover, 500);
            // Better before there is a tray host of ours in between, but not at any price.
            taskbar::finish(Duration::from_millis(300));
            tray::start(self.link.post(Msg::Tray));
        } else if on {
            tray::stop();
            taskbar::give_back(Duration::ZERO);
            self.st.tray.clear();
        }
        self.reserve();
    }
    /// Keep maximised windows off the bar, or keep an eye on whether they reach it.
    pub fn reserve(&mut self) {
        let c = &self.st.cfg;
        wins::FOLLOW.store(c.bar.hide == Hide::Covered, Relaxed);
        let on = c.bar.reserve_space && c.bar.hide == Hide::Never && c.general.replace_taskbar && !self.run.trial;
        for s in &mut self.screens {
            s.reserve(&self.st, on);
        }
    }

    pub fn refresh_apps(&mut self) {
        if self.apps_at.is_none_or(|t| t.elapsed().as_secs() > 600) {
            self.apps_at = Some(Instant::now());
            jobs::apps(&self.link);
        }
    }
    /// Look at the apps again in `ms`, and twice more: Windows takes some seconds to put a new shortcut into its own
    /// list, or to drop one, and does not say when it has.
    fn apps_changed(&mut self, ms: u64) {
        self.apps_at = None;
        self.apps_again = vec![10_000, 4000];
        self.later(Tick::Apps, ms);
    }
    fn refresh_search(&mut self) {
        if self.panel() != Some(&What::Start) {
            return;
        }
        let q = self.st.draft(Field::Search).to_string();
        if q.trim().is_empty() {
            return;
        }
        self.st.results = crate::search::refresh(&self.st, &q, &self.st.results);
        self.st.selected = self.st.selected.min(self.st.results.len().saturating_sub(1));
    }

    /// Exchange pins that cannot be started for the apps they stand for.
    fn mend_pins(&mut self) {
        let st = &mut self.st;
        let apps: Vec<(&str, &str)> = st.apps.iter().map(|a| (a.id.as_str(), a.target.as_str())).collect();
        let mend = |v: &[String]| soul_core::tasks::mend(v, &st.shortcuts, &apps);
        let (bar, start) = (st.cfg.bar.pins.as_deref().map(mend), st.cfg.bar.start_pins.as_deref().map(mend));
        st.taskbar_pins = mend(&st.taskbar_pins);
        self.set(|c| (c.bar.pins, c.bar.start_pins) = (bar, start));
    }

    /// Read the list of windows and match them with apps.
    pub fn windows(&mut self) {
        let list = self.lister.list();
        let st = &mut self.st;
        let apps: Vec<(&str, &str)> = st.apps.iter().map(|a| (a.id.as_str(), a.target.as_str())).collect();
        let mut owner = HashMap::new();
        for w in &list {
            let own = soul_core::tasks::own_shortcut(&w.aumid, &st.shortcuts, &apps).map(str::to_string);
            let app = || soul_core::tasks::match_app(&w.aumid, &w.exe, &apps).map(|i| st.apps[i].id.clone());
            let id = own.or_else(app).unwrap_or_else(|| {
                // A pinned program that is not in the app list goes by its path.
                if !w.exe.is_empty() {
                    w.exe.clone()
                } else {
                    w.aumid.clone()
                }
            });
            owner.insert(w.hwnd, id);
        }
        let pairs: Vec<(isize, String)> = list.iter().map(|w| (w.hwnd, owner[&w.hwnd].clone())).collect();
        let pins = st.pins().to_vec();
        if st.cfg.bar.pins.is_none() && self.pins_were != pins {
            // The taskbar's pins arrive after the first look at the windows, and again with better ids. An arrangement
            // of one's own is in the settings.
            soul_core::tasks::pins_first(&mut st.order, &pins);
            self.pins_were.clone_from(&pins);
        }
        let tasks = soul_core::tasks::arrange(&mut st.order, &pins, &pairs, &st.cfg.bar.hidden_apps);
        for id in owner.values() {
            if id.contains(":\\") && !st.apps.iter().any(|a| a.id == *id) && !st.names.contains_key(id) {
                st.names.insert(id.clone(), util::file_stem(id));
                jobs::describe(&self.link, id.clone());
            }
        }
        if tasks != st.tasks || list != st.wins {
            self.dirty |= topic::APPS;
        }
        st.attention.retain(|h| owner.contains_key(h));
        (st.wins, st.owner, st.tasks) = (list, owner, tasks);
        self.activated();
        if let Some(p) = &self.passing {
            if let Some(h) = self.st.wins.iter().find(|w| !w.minimized && !p.known.contains(&w.hwnd)).map(|w| w.hwnd) {
                self.pass_to(h);
            }
        }
    }

    /// Step aside on screens where something covers everything; let go of the keys during games.
    pub fn look_around(&mut self) {
        let front = wins::foreground();
        let mut covered: Vec<isize> = vec![];
        self.reached.clear();
        let on_desktop = wins::is_desktop(front);
        for s in &self.screens {
            let reaches = |w: &wins::Win| !w.minimized && wins::reaches(w.hwnd, s.m.id, s.area(&self.st));
            if !on_desktop && self.st.cfg.bar.hide == Hide::Covered && self.st.wins.iter().any(reaches) {
                self.reached.push(s.m.id);
            }
            // What is in front on that screen decides, not only what has the keyboard — unless the user pressed Win+D to show the desktop.
            if !on_desktop {
                let top = self.st.wins.iter().find(|w| w.monitor == s.m.id && !w.minimized).map(|w| w.hwnd);
                if [Some(front), top].into_iter().flatten().any(|h| wins::fullscreen(h) == Some(s.m.id)) {
                    covered.push(s.m.id);
                }
            }
        }
        let game = self.st.cfg.games.step_aside && !covered.is_empty() && {
            let exe = self.st.wins.iter().find(|w| w.hwnd == front).map(|w| w.exe.to_lowercase()).unwrap_or_default();
            let known = exe.contains("\\steamapps\\common\\") || self.st.cfg.games.exes.iter().any(|e| exe.ends_with(&e.to_lowercase()));
            wins::fullscreen(front).is_some() && known || wins::game_running()
        };
        if game != self.game {
            self.game = game;
            if game {
                self.close(false);
            }
            for s in &self.screens {
                s.vanish(game);
            }
            self.dirty |= topic::CLOCK;
        }
        if let Some(m) = self.revealed {
            // Shown by the pointer at the edge; hidden again once the pointer is elsewhere.
            let near = !covered.contains(&m) && self.screens.iter().any(|s| s.m.id == m && self.near(s));
            let busy = self.shown.panel.is_some() || self.shown.menu.is_some() || !matches!(self.grab, crate::input::Grab::None);
            if !near && !busy {
                self.revealed = None;
            } else {
                self.after(Tick::Look, 400);
            }
        }
        self.covered = covered;
        self.aside();
    }
    /// Show as much of the bar on each screen as is wanted there.
    pub fn aside(&mut self) {
        for n in 0..self.screens.len() {
            let id = self.screens[n].m.id;
            let full = self.covered.contains(&id);
            self.screens[n].keep_off(&self.st, full);
            let s = &self.screens[n];
            let away = full || self.st.cfg.bar.hide == Hide::Always || self.reached.contains(&id);
            // It does not leave from under the pointer, except for something that is full screen.
            if away && !full && s.side == Side::Here && self.revealed.is_none() && self.near(s) {
                self.revealed = Some(id);
                self.after(Tick::Look, 400);
            }
            let s = &self.screens[n];
            let panel = self.shown.panel.as_ref().filter(|p| p.monitor == id).map(|p| in_the_middle(&p.what));
            let cargo = self.shown.cargo.as_ref().is_some_and(|c| s.concerns(c)) || self.taking.as_ref().is_some_and(|t| s.touches(t.size, t.at));
            let menu = self.shown.menu.as_ref().is_some_and(|p| p.monitor == id);
            // The card of a screenshot is the pill still, and the rest of the bar stays away.
            let shot = panel.is_some() && self.panel() == Some(&What::Shot);
            // Nor does the pill, while it is pointed at.
            let pointed = s.side == Side::Pill && matches!(&self.hover, Some((w, Slot::Bar(Island::Pill), _)) if *w == s.input);
            let side = Side::of(Scene {
                away,
                revealed: self.revealed == Some(id),
                used: panel == Some(false) && !shot || panel.is_none() && menu,
                middle: panel == Some(true) || cargo || self.shown.picker.as_ref().is_some_and(|p| p.monitor == id),
                news: pointed || shot || self.news(full),
            });
            if s.side != side {
                let from = self.along(&self.screens[n]);
                self.screens[n].step_aside(&self.st, self.motion, side, from);
                self.dirty |= topic::CLOCK;
            }
            if pointed {
                self.after(Tick::Look, 400);
            }
        }
    }
    /// Has the pill something to say that is worth coming out for? Over a video only the volume is.
    fn news(&self, full: bool) -> bool {
        let (st, now) = (&self.st, Instant::now());
        let secs = Duration::from_secs(st.cfg.alerts.seconds as u64);
        // A code is offered for longer than anyone wants the pill in the way.
        let code = st.code.as_ref().is_some_and(|c| c.until > now && (c.copied || c.until - now + secs > CODE));
        let shot = st.shot.is_some_and(|s| s.until > now);
        st.volume_until.is_some_and(|t| t > now) || !full && (shot || st.toast.as_ref().is_some_and(|t| t.until > now) || code)
    }
    /// Where the pointer is on the desktop. Automatic checks only pretend to have one.
    pub fn pointer(&self) -> (i32, i32) {
        if self.run.hands_off {
            self.last
        } else {
            util::cursor()
        }
    }
    /// How far the pointer is from the edge the bar is at, if it is on that screen.
    pub fn depth(&self, s: &Overlay) -> Option<i32> {
        let (x, y) = self.pointer();
        (util::monitor_at(x, y) == s.m.id).then_some(if self.st.cfg.bar.edge == Edge::Bottom { s.m.y + s.m.h - y } else { y - s.m.y })
    }
    /// Where along the bar the pointer is, if it is on that screen.
    fn along(&self, s: &Overlay) -> Option<f32> {
        let (x, y) = self.pointer();
        (util::monitor_at(x, y) == s.m.id).then(|| s.point(x - s.m.x, 0).0)
    }
    pub fn at_edge(&self, s: &Overlay) -> bool {
        self.depth(s).is_some_and(|d| (d as f32) <= (6.0 * s.scale).max(4.0))
    }
    fn near(&self, s: &Overlay) -> bool {
        self.depth(s).is_some_and(|d| (d as f32) < 80.0 * s.scale)
    }

    fn power(&mut self) {
        let b = power::battery();
        if b != self.st.battery {
            self.st.battery = b;
            self.dirty |= topic::POWER;
        }
    }
    /// Give the time since the last look to the app that was in front, unless nobody was there.
    fn screen_time(&mut self) {
        let now = util::now();
        let secs = now - self.used.1;
        self.used.1 = now;
        if self.visible && (1..=300).contains(&secs) && util::idle_seconds() < 180 && !self.used.0.is_empty() {
            let id = self.used.0.clone();
            self.st.screen.add(self.st.today(), &id, secs);
            self.unsaved.screen = true;
            self.after(Tick::Save, 60_000);
            self.dirty |= topic::SCREEN;
        }
    }

    // Panels.

    pub fn panel(&self) -> Option<&What> {
        self.shown.panel.as_ref().map(|p| &p.what)
    }
    /// The screen to open something on when nobody said which.
    pub fn here(&self) -> isize {
        let (x, y) = util::cursor();
        let m = util::monitor_at(x, y);
        if self.screens.iter().any(|s| s.m.id == m) {
            m
        } else {
            self.st.monitor
        }
    }
    pub fn screen(&self, id: isize) -> Option<&Overlay> {
        self.screens.iter().find(|s| s.m.id == id)
    }

    /// Open a panel. `from`: what it belongs to; found out when not given.
    pub fn open(&mut self, what: What, monitor: Option<isize>, from: Option<Rect>) {
        if self.game {
            for s in &self.screens {
                s.vanish(false);
            }
        }
        self.close_menu();
        self.cancel(Tick::Unhover);
        // A screen that has just lost its bar cannot show anything.
        let monitor = monitor.filter(|m| self.screen(*m).is_some()).unwrap_or_else(|| match &self.shown.panel {
            Some(p) => p.monitor,
            None => self.here(),
        });
        let has_card = |id: &str| self.st.cfg.bar.order.contains(&Island::Card(id.into()));
        let island = match &what {
            What::Widget(i) => i.clone(),
            What::Card(id) => Island::Card(id.clone()),
            What::Shelf if has_card("drop-shelf") => Island::Card("drop-shelf".into()),
            What::Beam if has_card("beam") => Island::Card("beam".into()),
            What::Totp if has_card("totp") => Island::Card("totp".into()),
            What::Agents if has_card("ai-agents") => Island::Card("ai-agents".into()),
            What::Clips if has_card("clipboard") => Island::Card("clipboard".into()),
            What::Quick(Quick::Sound) if has_card("audio-mixer") => Island::Card("audio-mixer".into()),
            What::Quick(Quick::Display) if has_card("display") => Island::Card("display".into()),
            What::Quick(Quick::Power) if has_card("battery") => Island::Card("battery".into()),
            What::Weather if has_card("weather") => Island::Card("weather".into()),
            What::Weather | What::Quick(_) => Island::Status,
            What::Windows(_) => Island::Apps,
            _ => Island::Pill,
        };
        let from = from.or_else(|| {
            let s = self.screen(monitor)?;
            s.island(&island).or_else(|| s.island(&Island::Pill))
        });
        let fresh = self.panel() != Some(&what);
        let was = std::mem::take(&mut self.soft);
        self.shown.panel = Some(Panel { what: what.clone(), monitor, from: from.unwrap_or(rect(0.0, 0.0, 0.0, 0.0)) });
        self.passing = None;
        self.shown.tip = None;
        self.st.monitor = monitor;
        self.focus = None;
        self.set_field(None);
        if fresh || was {
            self.prepare(&what);
        }
        self.dirty |= topic::VIEW;
        if what != What::Switcher && !self.run.hands_off {
            if let Some(h) = self.screen(monitor).map(|s| s.input) {
                let front = wins::foreground();
                if front != h {
                    if !self.screens.iter().any(|s| s.input == front) {
                        self.before = front;
                    }
                    win::focus(h);
                }
            }
        }
    }
    /// Open by pointing: no keyboard, and it leaves with the pointer.
    pub fn open_soft(&mut self, what: What, monitor: isize, from: Rect) {
        self.shown.panel = Some(Panel { what, monitor, from });
        self.shown.tip = None;
        self.soft = true;
        self.soft_anchor = self.pointer.map(|(_, x, y)| (x, y)).or(Some((from.cx(), from.cy())));
        self.dirty |= topic::VIEW;
    }
    /// Have ready what a panel is going to show.
    fn prepare(&mut self, w: &What) {
        let watch = matches!(w, What::Quick(Quick::Sound) | What::Board) || matches!(w, What::Card(id) if soul_core::widgets::parse_card_id(id).0 == "audio-mixer");
        let _ = self.to.audio.send(audio::Cmd::Watch(watch));
        match w {
            What::Start => {
                self.st.drafts.insert(Field::Search, TextBox::default());
                (self.st.results, self.st.selected) = (vec![], 0);
                self.set_field(Some(Field::Search));
                self.refresh_apps();
                if self.st.cfg.search.recent {
                    jobs::recent(&self.link);
                }
            }
            What::Clips => self.open_clips(),
            What::Home => {
                self.st.day = self.st.today();
                self.st.now = util::local_now();
            }
            What::Quick(q) => {
                self.st.mode = power::mode();
                self.st.plans = power::plans();
                let _ = self.to.light.send(power::Cmd::Refresh);
                match q {
                    Quick::Wifi | Quick::Bluetooth => {
                        self.forget_password();
                        self.after(Tick::Rescan, 0);
                    }
                    Quick::Main => {
                        let _ = self.to.net.send(net::Cmd::Refresh);
                        jobs::displays(&self.link);
                    }
                    Quick::Display => {
                        jobs::displays(&self.link);
                    }
                    _ => {}
                }
            }
            What::Board => {
                self.st.mode = power::mode();
                self.st.plans = power::plans();
                self.st.now = util::local_now();
                jobs::displays(&self.link);
                jobs::storage(&self.link);
                jobs::desktops(&self.link);
                jobs::dev_ports(&self.link);
                jobs::refresh_startup(&self.link);
                if self.st.cfg.board.widgets.iter().any(|w| w.id == "hearth") {
                    self.after(Tick::Hearth, 0);
                }
                if self.st.cfg.board.widgets.iter().any(|w| w.id == "sports") && !self.waiting(Tick::Game) {
                    self.after(Tick::Game, 0);
                }
                if self.st.cfg.board.widgets.iter().any(|w| w.id == "tweaks") {
                    jobs::refresh_tweaks(&self.link, self.st.cfg.tweaks.guarded.clone());
                }
                if self.st.board_gallery {
                    self.set_field(Some(Field::BoardSearch));
                }
                self.later(Tick::Stats, 0);
                self.after(Tick::Ping, 100);
                self.refresh_custom_widgets(false);
                let _ = self.refresh_instance_weather();
            }
            What::Update if self.st.update.release.is_none() => self.look_for_update(),
            What::Widget(Island::Wallpaper) => jobs::wallpapers(&self.link),
            What::Widget(Island::Ai) => self.after(Tick::Limits, 0),
            What::Widget(Island::ScreenTime) => {
                self.st.screen_day = 0;
                self.screen_time();
            }
            What::Widget(Island::Disk) => {
                jobs::storage(&self.link);
                self.later(Tick::Stats, 0);
            }
            What::Widget(Island::Memory | Island::Cpu | Island::Gpu | Island::Network) => {
                self.st.top.clear();
                self.later(Tick::Stats, 0);
            }
            What::Widget(Island::Hearth) => {
                self.after(Tick::Hearth, 0);
            }
            What::Widget(Island::Sports) => {
                self.after(Tick::Game, 0);
            }
            What::Agents => {
                self.after(Tick::Agents, 0);
            }
            What::Settings(page) => {
                let c = &self.st.cfg;
                let hs = jobs::load_hearth_sync();
                let aq = c.alerts.auto_quiet.join(", ");
                let h_url = if hs.url.is_empty() { jobs::DEFAULT_HEARTH_URL.to_string() } else { hs.url.clone() };
                let h_key = if hs.key.is_empty() { jobs::DEFAULT_HEARTH_KEY.to_string() } else { hs.key.clone() };
                let h_app = if hs.app_url.is_empty() { jobs::DEFAULT_HEARTH_APP_URL.to_string() } else { hs.app_url.clone() };
                let empty = String::new();
                for (f, t) in [
                    (Field::Name, &c.general.name),
                    (Field::Font, &c.look.font),
                    (Field::GlowColor, &c.look.glow_color),
                    (Field::Github, &c.feeds.github),
                    (Field::NflTeam, &c.feeds.nfl_team),
                    (Field::SportsTeams, &c.feeds.sports_teams),
                    (Field::AutoQuiet, &aq),
                    (Field::HearthPasscode, &empty),
                    (Field::HearthUrl, &h_url),
                    (Field::HearthKey, &h_key),
                    (Field::HearthHousehold, &hs.household_id),
                    (Field::HearthAppUrl, &h_app),
                ] {
                    self.st.drafts.insert(f, TextBox::new(t));
                }
                self.st.hearth_sync_ready = hs.is_connected();
                self.st.autostart = crate::install::autostart();
                self.st.claude_ready = crate::install::claude_ready();
                if *page == Page::Diagnostics {
                    self.st.own_ram = os::stats::own_memory_bytes();
                    self.st.surface_count = self.screens.len();
                    self.st.timer_count = self.timers.len();
                } else if *page == Page::Tweaks {
                    jobs::refresh_tweaks(&self.link, self.st.cfg.tweaks.guarded.clone());
                }
            }
            What::Card(id) => {
                self.st.now = util::local_now();
                let (base, _) = soul_core::widgets::parse_card_id(id);
                match base {
                    "display" | "window-rescue" => jobs::displays(&self.link),
                    "desktops" => jobs::desktops(&self.link),
                    "dev-ports" => jobs::dev_ports(&self.link),
                    "tweaks" => jobs::refresh_tweaks(&self.link, self.st.cfg.tweaks.guarded.clone()),
                    "battery" => {
                        self.st.mode = power::mode();
                        self.st.plans = power::plans();
                    }
                    b if b.starts_with("custom:") => {
                        self.refresh_custom_widgets(false);
                    }
                    _ => {}
                }
            }
            What::AppsMgr => {
                jobs::refresh_startup(&self.link);
            }
            What::Totp => {
                self.st.totp_error.clear();
                self.st.totp_copied_id = None;
                self.st.drafts.insert(Field::TotpAdd, TextBox::default());
            }
            What::Shelf if self.st.shelf.prune_missing() => {
                self.unsaved.shelf = true;
                self.after(Tick::Save, 500);
            }
            _ => {}
        }
    }
    /// Close what is open. `back`: return the keyboard to whoever had it.
    pub fn close(&mut self, back: bool) {
        self.close_menu();
        self.shown.tip = None;
        let Some(p) = self.shown.panel.take() else { return };
        if self.game {
            for s in &self.screens {
                s.vanish(true);
            }
        }
        self.commit_field();
        self.set_field(None);
        self.forget_password();
        self.st.widget_settings = None;
        if matches!(p.what, What::Welcome(_)) && !self.st.cfg.general.welcomed {
            self.set(|c| c.general.welcomed = true);
        }
        let _ = self.to.audio.send(audio::Cmd::Watch(false));
        self.focus = None;
        self.soft = false;
        self.soft_anchor = None;
        self.dirty |= topic::VIEW;
        self.later(Tick::Trim, 5000);
        let mine = wins::foreground();
        if back && self.before != 0 && self.screens.iter().any(|s| s.input == mine) && wins::exists(self.before) {
            wins::activate(self.before);
        }
        self.before = 0;
    }
    pub fn forget_password(&mut self) {
        self.st.wifi_ask = None;
        self.st.drafts.remove(&Field::WifiPassword);
    }
    pub fn close_menu(&mut self) {
        if self.shown.menu.take().is_some() {
            self.focus = None;
            self.dirty |= topic::VIEW;
        }
    }
    pub fn open_menu(&mut self, what: What, monitor: isize, x: f32, y: f32) {
        self.shown.tip = None;
        self.cancel(Tick::Tip);
        self.cancel(Tick::Unhover);
        self.focus = None;
        self.shown.menu = Some(Panel { what, monitor, from: rect(x, y, 0.0, 0.0) });
        self.dirty |= topic::VIEW;
        if !self.run.hands_off {
            if let Some(h) = self.screen(monitor).map(|s| s.input) {
                if wins::foreground() != h {
                    self.before = wins::foreground();
                    win::focus(h);
                }
            }
        }
    }
    /// Whether this is already open, in any of its variants.
    pub fn is_open(&self, w: &What, monitor: isize) -> bool {
        self.shown.panel.as_ref().is_some_and(|p| p.monitor == monitor && (p.what == *w || matches!((&p.what, w), (What::Quick(_), What::Quick(_)))))
    }

    // Things that happen to the user.

    fn notes(&mut self, e: notify::Event) {
        match e {
            notify::Event::Denied => self.st.notes_denied = true,
            notify::Event::All(v, new) => {
                self.st.notes_denied = false;
                self.st.notes = v;
                // Pictures of people go when their messages do.
                let notes = &self.st.notes;
                self.st.icons.borrow_mut().retain(|k, _| k.strip_prefix(FACE).is_none_or(|p| notes.iter().any(|n| n.face.as_ref().is_some_and(|f| f.path == p))));
                self.st.drafts.retain(|f, _| !matches!(f, Field::NoteReply(id) if !notes.iter().any(|n| n.id == *id)));
                if let Some(Field::NoteReply(id)) = self.st.field {
                    if !notes.iter().any(|n| n.id == id) {
                        self.set_field(None);
                    }
                }
                let fresh: Vec<_> = self.st.notes.iter().filter(|n| new.contains(&n.id) && !self.st.cfg.alerts.muted.contains(&n.aumid)).cloned().collect();
                for n in fresh.into_iter().rev() {
                    self.toast(n);
                }
            }
            notify::Event::FocusAssist { status, external } => {
                if self.st.apply_focus_assist(status, external) {
                    self.sync_focus_assist();
                }
                self.dirty |= topic::VIEW;
            }
            notify::Event::FallbackFocus { aumid, app } => {
                if !aumid.is_empty() {
                    let id = self.st.sender_id(&aumid, &app);
                    self.focus_app(&id);
                    self.close(false);
                }
            }
        }
        self.dirty |= topic::NOTES;
    }
    /// Push the effective Soul quiet/focus state to Windows Focus Assist (non-blocking).
    pub(crate) fn sync_focus_assist(&self) {
        let active = self.st.dnd_active() || self.st.timer.as_ref().is_some_and(|t| t.focus && t.paused.is_none());
        let level = if active { notify::FocusLevel::from(self.st.cfg.alerts.focus_profile) } else { notify::FocusLevel::Off };
        let _ = self.to.notes.send(notify::Cmd::SetFocusAssist(level));
    }
    /// Restore Windows Focus Assist after a Focus timer stops or finishes.
    pub(crate) fn restore_focus_assist(&mut self) {
        let prior = self.focus_prior.take();
        let target = if self.st.dnd_active() { notify::FocusLevel::from(self.st.cfg.alerts.focus_profile) } else { prior.unwrap_or(notify::FocusLevel::Off) };
        let _ = self.to.notes.send(notify::Cmd::SetFocusAssist(target));
    }
    pub fn quiet(&self) -> bool {
        if self.st.dnd_active() || self.st.timer.as_ref().is_some_and(|t| t.focus && t.paused.is_none()) {
            return true;
        }
        // Auto-quiet apps (e.g. Zoom, Teams, OBS) silence non-urgent pill toasts while focused.
        if !self.st.cfg.alerts.auto_quiet.is_empty() {
            if let Some(w) = self.st.wins.iter().find(|w| w.hwnd == self.st.active) {
                let stem = util::file_stem(&w.exe).to_ascii_lowercase();
                if self.st.cfg.alerts.auto_quiet.iter().any(|a| !a.is_empty() && stem == a.to_ascii_lowercase()) {
                    return true;
                }
            }
        }
        false
    }
    /// Let the pill say something.
    pub fn toast(&mut self, n: notify::Note) {
        // The same thing said twice: by a program and by the phone, or as a balloon that Windows
        // turns into a notification.
        let text = format!("{}\n{}", n.title, n.body);
        let again = self.said.0 == text && self.said.1.elapsed() < Duration::from_secs(4);
        self.said = (text, Instant::now());
        if again || self.told_by_shot(&n.aumid) {
            return;
        }
        // The agents of T3 Code are told about by `agents`, which knows the thread.
        if self.st.cfg.alerts.agents != Agents::Off && self.st.t3().is_some_and(|a| a.id == self.st.sender(&n)) {
            return;
        }
        let secs = Duration::from_secs(self.st.cfg.alerts.seconds as u64);
        if self.st.cfg.alerts.codes {
            if let Some(d) = soul_core::codes::find(&format!("{}\n{}", n.title, n.body)) {
                let from = if n.title.is_empty() { n.app.clone() } else { n.title.clone() };
                if self.st.cfg.alerts.clear_code_toast && n.id != 0 {
                    let _ = self.to.notes.send(notify::Cmd::Remove(n.id));
                }
                self.keep(StashKind::Code { code: d.clone(), from: from.clone() });
                self.st.code = Some(Code { digits: d, from, copied: false, until: Instant::now() + CODE });
                self.dirty |= topic::PILL;
                return;
            }
        }
        if self.st.cfg.alerts.in_pill && !self.quiet() {
            self.st.toast = Some(Toast { note: n, until: Instant::now() + secs, to: To::Sender, sticky: false });
            self.dirty |= topic::NOTES;
        }
    }
    /// A message of our own.
    pub fn say(&mut self, title: &str, body: &str) {
        let n = notify::Note { id: 0, app: soul_core::APP.into(), aumid: String::new(), title: title.into(), body: body.into(), at: util::now(), face: None, actions: vec![], inputs: vec![] };
        self.st.toast = Some(Toast { note: n, until: Instant::now() + Duration::from_secs(self.st.cfg.alerts.seconds as u64), to: To::Sender, sticky: false });
        crate::uia::announce(self, &format!("{title} {body}"));
        self.dirty |= topic::NOTES;
    }
    fn tray(&mut self, e: tray::Event) {
        match e {
            tray::Event::Icons(v) => {
                let mut icons = self.st.icons.borrow_mut();
                icons.retain(|k, _| !k.starts_with("tray:"));
                for (i, t) in v.iter().enumerate() {
                    let b = t.image.as_ref().map(|p| Bitmap::new(p.w, p.h, p.bgra.clone()));
                    icons.insert(format!("tray:{i}"), b);
                }
                drop(icons);
                self.st.tray = v;
                if let Some((old, _, _)) = &self.tray_hover {
                    if !self.st.tray.iter().any(|i| i.same_identity(old)) {
                        let (old, ox, oy) = self.tray_hover.take().unwrap();
                        tray::hover(&old, false, ox, oy);
                    }
                }
                self.dirty |= topic::TRAY;
            }
            tray::Event::Balloon { hwnd, title, body, info_flags: _, timeout: _ } => {
                let exe = self.st.tray.iter().find(|i| i.hwnd == hwnd).and_then(|i| util::process_path(tray::owner_pid(i))).unwrap_or_default();
                let id = self.st.apps.iter().find(|a| a.target.eq_ignore_ascii_case(&exe)).map_or(exe, |a| a.id.clone());
                if !self.st.cfg.alerts.muted.contains(&id) {
                    let app = self.st.app_name(&id);
                    self.toast(notify::Note { id: 0, app, aumid: id, title, body, at: util::now(), face: None, actions: vec![], inputs: vec![] });
                }
            }
        }
    }
    /// Say when a limit is nearly used up, and when it is back.
    fn limits(&mut self) {
        let now = util::now();
        let seats = usage::seats(&self.st.cfg.ai, &self.st.accounts);
        let mut news = vec![];
        for (p, seat) in self.st.accounts.iter().zip(seats) {
            for w in &p.windows {
                let is = w.current(now);
                let was = self.used_up.insert((p.id.clone(), w.label.clone(), w.length), is.used);
                if let Some(t) = was.and_then(|was| usage::turn(was, is.used)).filter(|_| seat != Seat::Hidden) {
                    news.push((p.name.clone(), t, is));
                }
            }
        }
        if self.st.cfg.ai.warn && !self.quiet() {
            for (name, t, w) in news {
                let what = crate::views::widgets::window_name(&w);
                let limit = |used| crate::views::bar::limit(&self.st.cfg.ai, used);
                match t {
                    Turn::NearlyOut if w.resets_at > now => {
                        self.say(&format!("{name}: {}", tr("limit nearly used up")), &format!("{what}: {}, {} {}", limit(w.used), tr("resets in"), soul_core::date::span(w.resets_at - now)))
                    }
                    Turn::NearlyOut => self.say(&format!("{name}: {}", tr("limit nearly used up")), &format!("{what}: {}", limit(w.used))),
                    Turn::Fresh => self.say(&format!("{name}: {}", tr("limit is back")), &what),
                }
            }
        }
    }
    /// Whether a catalog widget is pinned to the bar, placed on the board, or open in the active panel.
    fn widget_active(&self, id: &'static str) -> bool {
        let island = soul_core::widgets::find(id).map_or_else(|| Island::Card(id.into()), |w| w.bar_island());
        let target = crate::views::catalog::open_target(id);
        let on_bar = self.st.cfg.bar.order.iter().any(|i| *i == island || matches!(i, Island::Card(cid) if soul_core::widgets::parse_card_id(cid).0 == id));
        let on_board = self.st.cfg.board.widgets.iter().any(|w| w.id == id);
        let in_panel = self.panel().is_some_and(|p| *p == target || matches!(p, What::Card(cid) if soul_core::widgets::parse_card_id(cid).0 == id));
        on_bar || on_board || in_panel
    }
    /// Whether background agent polling should run (Antigravity watching, alerts, or active AI Agents widget).
    fn watches_agents(&self) -> bool {
        self.st.cfg.alerts.agents != Agents::Off || self.st.cfg.alerts.antigravity || self.widget_active("ai-agents")
    }
    /// Agents have moved on. What matters most is told, unless the user is already looking at it.
    fn agents(&mut self, now: Option<Vec<Agent>>) {
        let was = std::mem::replace(&mut self.st.agents, now);
        if let Some(list) = &self.st.agents {
            // Re-show a dismissed agent automatically if it transitions to a new phase or disappears.
            self.st.dismissed_agents.retain(|id, phase| list.iter().any(|a| a.id == *id && a.phase == *phase));
        } else {
            self.st.dismissed_agents.clear();
        }
        self.dirty |= topic::APPS | topic::PILL | topic::VIEW;
        let (Some(was), Some(now)) = (was, &self.st.agents) else { return };
        let mut news = soul_core::agents::news(&was, now);
        news.retain(|a| a.phase.wanted(self.st.cfg.alerts.agents) || (self.st.cfg.alerts.antigravity && a.id.starts_with("agy:") && a.phase.wanted(Agents::All)));
        let Some(a) = news.into_iter().max_by_key(|a| (a.phase.waits(), a.phase == Phase::Failed)).cloned() else { return };
        let is_agy = a.id.starts_with("agy:");
        let app = if is_agy { self.st.antigravity().map_or(String::new(), |a| a.id.clone()) } else { self.st.t3().map_or(String::new(), |a| a.id.clone()) };
        let looking = if is_agy { self.st.antigravity_active() } else { !app.is_empty() && self.st.owner.get(&self.st.active) == Some(&app) };
        if looking || self.quiet() {
            return;
        }
        let body = [crate::views::bar::doing(a.phase), a.project.as_str()].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" · ");
        self.say(&a.title, &body);
        if let Some(t) = &mut self.st.toast {
            (t.note.app, t.note.aumid, t.to) = (if is_agy { "Antigravity" } else { "T3 Code" }.into(), app, To::Thread(a.id));
            // Keep Antigravity alerts in the pill until clicked so finished/waiting threads are never missed.
            t.sticky = is_agy;
        }
    }
    // New versions.

    /// The first moments of this copy. If it is an update, or one that had to be taken back, that is worth a word.
    fn arrived(&mut self) {
        let kept = file("timer.json");
        if kept.exists() {
            let t: KeptTimer = store::load(&kept);
            let _ = std::fs::remove_file(kept);
            if let Some(ms) = t.now(util::now()) {
                let left = Duration::from_millis(ms as u64);
                self.st.timer = Some(Timer { total: t.total, ends: Instant::now() + left, paused: t.paused.then_some(left), focus: t.focus });
            }
        }
        let was = self.memory.clone();
        let own = Version::own();
        let news = self.memory.begin(own);
        if self.memory != was {
            crate::install::refresh();
            let _ = store::save(&crate::update::memory_file(), &self.memory);
        }
        // Whoever has just updated may ask at once what is new. Otherwise there is no hurry, and maybe no network yet.
        self.after(Tick::Update, if news == Some(News::Updated) { 1000 } else { 40_000 });
        // By then the old copy has seen that this one is well.
        self.after(Tick::Clean, 40_000);
        let own = own.to_string();
        match news {
            Some(News::Updated) => self.say_update(&tr("Windows Soul is now {}").replace("{}", &own), tr("Click to see what is new")),
            Some(News::Failed(v)) => self.say_update(&tr("Windows Soul {} did not start").replace("{}", &v), &tr("So this is {} again").replace("{}", &own)),
            None => {}
        }
    }
    /// A word about a version; a click on it shows more.
    fn say_update(&mut self, title: &str, body: &str) {
        self.say(title, body);
        if let Some(t) = &mut self.st.toast {
            t.to = To::Update;
            t.until += Duration::from_secs(6);
        }
    }
    pub fn look_for_update(&mut self) {
        if !self.st.update.busy() {
            self.st.update.stage = Stage::Looking;
            self.dirty |= topic::UPDATE;
            crate::update::look(&self.link);
        }
    }
    fn newest(&mut self, a: Answer) {
        let u = &mut self.st.update;
        if u.busy() {
            return;
        }
        let asked = u.stage == Stage::Looking;
        u.stage = Stage::Rest;
        match a {
            Answer::Newest(r) => (u.release, u.looked) = (Some(r), Some(util::local_now())),
            Answer::Nothing => u.looked = Some(util::local_now()),
            Answer::Silence => {
                if asked {
                    u.stage = Stage::Failed(tr("GitHub does not answer").into());
                }
                self.later(Tick::Update, 30 * 60_000);
            }
        }
        self.dirty |= topic::UPDATE;
        // Told once for each version, and not while somebody wants quiet. A later look tells it then.
        let Some(v) = self.st.update.newer().map(|r| r.version) else { return };
        let looking = asked || matches!(self.panel(), Some(What::Update));
        if (looking || !self.quiet() && !self.game) && self.memory.tell(v) {
            let _ = store::save(&crate::update::memory_file(), &self.memory);
            if looking {
                return;
            }
            self.say_update(&tr("Windows Soul {} is here").replace("{}", &v.to_string()), tr("Click to see what is new"));
        }
    }
    /// A timer goes on in the next copy.
    fn keep_timer(&self) {
        if let Some(t) = &self.st.timer {
            let t = KeptTimer { total: t.total, left: t.left().as_millis() as i64, at: util::now(), paused: t.paused.is_some(), focus: t.focus };
            let _ = store::save(&file("timer.json"), &t);
        }
    }

    fn timer_done(&mut self) {
        let Some(t) = self.st.timer.take() else { return };
        if t.focus {
            self.restore_focus_assist();
        }
        unsafe {
            let _ = windows::Win32::System::Diagnostics::Debug::MessageBeep(MB_ICONASTERISK);
        }
        let len = soul_core::date::exact(t.total);
        if t.focus && !self.st.pomo_break {
            self.st.pomo_round = (self.st.pomo_round % 4) + 1;
            self.st.pomo_break = true;
            let break_mins = if self.st.pomo_round == 4 { 15 } else { 5 };
            self.say(tr("Focus is over"), &format!("{} {}/4 · {} {break_mins}m", tr("Round"), self.st.pomo_round, tr("Break")));
        } else if self.st.pomo_break {
            self.st.pomo_break = false;
            self.say(tr("Break is over"), tr("Ready for the next round"));
        } else {
            self.say(tr("Time is up"), &len);
        }
        self.dirty |= topic::TIMER;
    }

    // Settings and files.

    /// Change the settings and do whatever follows from the change.
    pub fn set(&mut self, f: impl FnOnce(&mut Config)) {
        let was = self.st.cfg.clone();
        f(&mut self.st.cfg);
        self.st.cfg.repair();
        if was == self.st.cfg {
            return;
        }
        self.unsaved.config = true;
        self.after(Tick::Save, 400);
        self.apply_config_change(was);
    }

    /// Rebuild all overlays (e.g. after a scale or edge change) while keeping the open panel and scroll position.
    pub fn rebuild_keeping_panel(&mut self) {
        let open = self.shown.panel.clone();
        let saved_scroll = open
            .as_ref()
            .and_then(|p| self.screens.iter().find(|s| s.m.id == p.monitor))
            .and_then(|s| s.surface(&Slot::Sheet).or_else(|| s.surface(&Slot::Pop)))
            .map_or(0.0, |surf| surf.page.scroll_pos());
        self.start_over();
        // Stay in the settings at the same scroll position while trying things out.
        if let Some(p) = open {
            self.open(p.what.clone(), Some(p.monitor), None);
            if saved_scroll > 0.0 {
                self.aside();
                self.refresh(topic::ALL);
                if let Some(s) = self.screens.iter_mut().find(|s| s.m.id == p.monitor) {
                    let slot = if s.surface(&Slot::Sheet).is_some() { Slot::Sheet } else { Slot::Pop };
                    let _ = s.with(&self.st, self.motion, &slot, |cx, surf| surf.page.set_scroll(cx, &p.what, saved_scroll));
                }
            }
        }
    }

    /// Apply side effects of moving from `was` to `self.st.cfg` (shared by UI edits and config.toml hot-reload).
    fn apply_config_change(&mut self, was: Config) {
        let now = self.st.cfg.clone();
        if was.look != now.look || was.general.language != now.general.language {
            if was.look.font != now.look.font {
                self.gfx.shared.set_family(&now.look.font);
            }
            self.look();
            if was.look.glass != now.look.glass {
                self.wallpaper();
            }
            self.after(Tick::Restyle, 25);
        }
        let bar_scale_changed = (was.bar.scale - now.bar.scale).abs() > 0.001;
        let dragging_scale = matches!(self.grab, crate::input::Grab::Slide(Slide::BarScale, ..));
        if bar_scale_changed && was.bar.edge == now.bar.edge && was.bar.all_screens == now.bar.all_screens {
            // Live in-place rescale: no window teardown, no taskbar flash, and keep the AppBar strip steady while dragging.
            self.rescale(!dragging_scale);
        } else if was.bar.edge != now.bar.edge || was.bar.all_screens != now.bar.all_screens {
            self.rebuild_keeping_panel();
        }
        let g = |c: &Config| {
            let g = &c.general;
            let b = &c.board;
            (
                [
                    g.replace_taskbar,
                    g.win_key,
                    g.alt_tab,
                    g.media_keys,
                    g.clips_key && c.feeds.clipboard,
                    b.win_w,
                    b.win_n,
                    b.win_x,
                    b.snap_keys,
                    b.mic_key,
                    b.picker_key,
                    b.plain_paste_key,
                    b.shelf_key,
                    b.space_peek,
                    c.bar.reserve_space,
                ],
                c.bar.hide,
            )
        };
        if g(&was) != g(&now) {
            self.take_over();
            self.look_around();
        }
        if !now.alerts.shots || !now.feeds.clipboard {
            self.drop_shot();
        }
        if was.alerts.do_not_disturb != now.alerts.do_not_disturb || was.alerts.focus_profile != now.alerts.focus_profile {
            if was.alerts.do_not_disturb != now.alerts.do_not_disturb {
                self.st.focus_override = None;
            }
            self.sync_focus_assist();
        }
        if was.weather.town != now.weather.town {
            self.st.weather = None;
            self.st.towns.clear();
            self.later(Tick::Weather, 0);
        }
        if was.feeds.calendars != now.feeds.calendars {
            self.st.events.clear();
            self.later(Tick::Calendars, 0);
        }
        if was.search.roots != now.search.roots {
            os::files::set_roots(now.search.roots.clone());
        }
        if was.alerts.agents != now.alerts.agents || was.alerts.antigravity != now.alerts.antigravity {
            self.after(Tick::Agents, 0);
        }
        if was.bar.order != now.bar.order || was.board.widgets != now.board.widgets {
            if self.widget_active("hearth") && !self.waiting(Tick::Hearth) {
                self.after(Tick::Hearth, 0);
            }
            if self.widget_active("sports") && !self.waiting(Tick::Game) {
                self.after(Tick::Game, 0);
            }
            if self.watches_agents() {
                if !self.waiting(Tick::Agents) {
                    self.after(Tick::Agents, 0);
                }
            } else {
                self.after(Tick::Agents, 0);
            }
            let bar = self.visible && !self.game && self.screens.iter().any(|s| s.side == Side::Here);
            if dev_ports_polling_active(&self.st.cfg, self.panel(), bar) {
                if !self.waiting(Tick::DevPorts) {
                    self.after(Tick::DevPorts, 0);
                }
            } else {
                self.cancel(Tick::DevPorts);
            }
            if self.widget_active("updates") {
                if !self.waiting(Tick::AppUpdates) {
                    self.after(Tick::AppUpdates, 0);
                }
            } else {
                self.cancel(Tick::AppUpdates);
            }
            let had_tweaks = was.bar.order.iter().any(|i| matches!(i, Island::Card(cid) if soul_core::widgets::parse_card_id(cid).0 == "tweaks")) || was.board.widgets.iter().any(|w| w.id == "tweaks");
            if !had_tweaks && self.widget_active("tweaks") {
                jobs::refresh_tweaks(&self.link, self.st.cfg.tweaks.guarded.clone());
            }
        }
        if was.board.allow_command_widgets != now.board.allow_command_widgets || was.board.widgets != now.board.widgets || was.bar.order != now.bar.order {
            self.refresh_custom_widgets(was.board.allow_command_widgets != now.board.allow_command_widgets);
            let _ = self.refresh_instance_weather();
        }
        if was.ai != now.ai {
            self.after(Tick::Limits, 0);
        }
        if now.general.updates && !was.general.updates {
            self.look_for_update();
        }
        if was.feeds.github != now.feeds.github {
            self.st.github.clear();
            self.later(Tick::Github, 0);
        }
        if was.feeds.sports_teams != now.feeds.sports_teams || was.feeds.nfl_team != now.feeds.nfl_team {
            self.st.game = None;
            self.st.games.clear();
            self.later(Tick::Game, 0);
        }
        if was.bar.pins != now.bar.pins || was.bar.hidden_apps != now.bar.hidden_apps {
            self.windows();
        }
        if was.bar.pins != now.bar.pins || was.bar.start_pins != now.bar.start_pins {
            crate::search::pins_changed(&mut self.st);
        }
        if was.bar.icons != now.bar.icons || was.bar.magnify != now.bar.magnify {
            self.after(Tick::Restyle, 0);
        }
        self.dirty = topic::ALL;
    }

    pub fn save(&mut self) {
        let u = std::mem::take(&mut self.unsaved);
        let st = &self.st;
        let mut ok = true;
        if u.config {
            self.last_config_save = Instant::now();
            ok &= st.cfg.save(&file("config.toml")).is_ok();
        }
        if u.todos {
            ok &= store::save(&file("todos.json"), &st.todos).is_ok();
        }
        if u.own {
            ok &= store::save(&file("events.json"), &st.own).is_ok();
        }
        if u.stash {
            ok &= store::save(&file("stash.json"), &st.stash).is_ok();
        }
        if u.screen {
            ok &= store::save(&file("screen.json"), &st.screen).is_ok();
        }
        if u.frecency {
            ok &= store::save(&file("frecency.json"), &st.frecency).is_ok();
        }
        if u.vault {
            ok &= store::save(&file("vault.json"), &st.vault).is_ok();
        }
        if u.shelf {
            ok &= store::save(&file("shelf.json"), &st.shelf).is_ok();
        }
        if u.rescue {
            ok &= store::save(&file("rescue.json"), &st.rescue).is_ok();
        }
        if u.snippets {
            ok &= st.snippets.save(&file("snippets.toml")).is_ok();
        }
        if !ok {
            // The disk may be full or busy; what is not written yet is not forgotten.
            self.unsaved = u;
            self.later(Tick::Save, 30_000);
        }
    }

    pub fn quit(&mut self) {
        self.quit = true;
    }
    fn leave(&mut self) {
        self.screen_time();
        self.save();
        if let Some(b) = self.beam.take() {
            b.stop();
        }
        os::ambient::stop();
        power::keep_awake(false);
        audio::stop_listening();
        keys::stop();
        tray::stop();
        self.screens.clear();
        if !self.run.trial {
            taskbar::give_back(Duration::from_secs(2));
        }
    }

    // For the parts of the program that live in other files.

    pub fn link_host(&self) -> isize {
        self.host
    }
    /// Whose keyboard it was before a panel took it, or 0.
    pub fn before(&self) -> isize {
        self.before
    }

    /// Snapshot current open windows for the active monitor topology.
    pub fn snapshot_rescue_now(&mut self) -> usize {
        let mons: Vec<soul_core::rescue::MonitorRect> =
            util::monitors().into_iter().enumerate().map(|(i, m)| soul_core::rescue::MonitorRect { device: format!("M{i}"), x: m.x, y: m.y, w: m.w, h: m.h }).collect();
        let snap = wins::snapshot_windows(&self.st.wins);
        let n = snap.len();
        self.st.rescue.record(&mons, snap);
        self.unsaved.rescue = true;
        self.after(Tick::Save, 500);
        self.dirty |= topic::VIEW;
        n
    }

    /// Restore displaced windows back to the saved layout for the current monitor topology.
    pub fn restore_rescue_now(&mut self) -> usize {
        let mons: Vec<soul_core::rescue::MonitorRect> =
            util::monitors().into_iter().enumerate().map(|(i, m)| soul_core::rescue::MonitorRect { device: format!("M{i}"), x: m.x, y: m.y, w: m.w, h: m.h }).collect();
        let cur = wins::snapshot_windows(&self.st.wins);
        let moves = self.st.rescue.plan_restore(&mons, &cur);
        let n = wins::apply_rescue(&moves);
        if n > 0 {
            self.st.last_rescue_count = n;
            self.dirty |= topic::VIEW;
        }
        n
    }

    /// Start or stop Soul Beam local Wi-Fi transfer server.
    pub fn toggle_beam(&mut self) {
        if let Some(b) = self.beam.take() {
            b.stop();
            self.st.beam_url = None;
            self.st.beam_token.clear();
            self.dirty |= topic::VIEW | topic::PILL;
            return;
        }
        let initial = self.beam_shared_data();
        if let Some(h) = os::beam::start(initial, self.link.post(Msg::Beam)) {
            self.beam = Some(h);
        } else {
            self.st.beam_status = tr("Could not start local Wi-Fi listener").into();
            self.dirty |= topic::VIEW;
        }
    }

    fn beam_shared_data(&self) -> os::beam::SharedBeamData {
        let shelf = self.st.shelf.items.iter().filter(|i| !i.is_dir).map(|i| (i.path.clone(), i.name.clone(), i.size)).collect();
        let clipboard_text = self
            .st
            .stash
            .items
            .first()
            .and_then(|i| match &i.kind {
                StashKind::Text(t) => Some(t.clone()),
                _ => None,
            })
            .unwrap_or_default();
        os::beam::SharedBeamData { shelf, clipboard_text }
    }

    pub fn sync_beam_shared(&self) {
        if let Some(b) = &self.beam {
            if let Ok(mut g) = b.shared.lock() {
                *g = self.beam_shared_data();
            }
        }
    }

    /// Refresh all active custom TOML widgets (pinned on the board, pinned on the bar, or currently open).
    /// Schedules the next `Tick::CustomWidgets` strictly for the earliest due refresh (zero idle CPU when none are active).
    pub fn refresh_custom_widgets(&mut self, force: bool) {
        if self.st.custom_widgets.is_empty() {
            self.cancel(Tick::CustomWidgets);
            return;
        }
        let now = Instant::now();
        let allow_cmd = self.st.cfg.board.allow_command_widgets;
        // Collect unique (cache_key, widget_id, settings) targets.
        let mut targets: Vec<(String, String, std::collections::BTreeMap<String, String>)> = Vec::new();
        for w in &self.st.cfg.board.widgets {
            if w.id.starts_with("custom:") {
                let key = if w.instance_id.is_empty() { w.id.clone() } else { w.instance_id.clone() };
                if !targets.iter().any(|t| t.0 == key) {
                    targets.push((key, w.id.clone(), w.settings.clone()));
                }
            }
        }
        for island in &self.st.cfg.bar.order {
            if let Island::Card(cid) = island {
                let (base, inst) = soul_core::widgets::parse_card_id(cid);
                if base.starts_with("custom:") {
                    let key = inst.unwrap_or(base).to_string();
                    if !targets.iter().any(|t| t.0 == key) {
                        let settings = inst.and_then(|ii| self.st.cfg.board.widgets.iter().find(|w| w.instance_id == ii)).map(|w| w.settings.clone()).unwrap_or_default();
                        targets.push((key, base.to_string(), settings));
                    }
                }
            }
        }
        if let Some(What::Card(cid)) = self.panel() {
            let (base, inst) = soul_core::widgets::parse_card_id(cid);
            if base.starts_with("custom:") {
                let key = inst.unwrap_or(base).to_string();
                if !targets.iter().any(|t| t.0 == key) {
                    let settings = inst.and_then(|ii| self.st.cfg.board.widgets.iter().find(|w| w.instance_id == ii)).map(|w| w.settings.clone()).unwrap_or_default();
                    targets.push((key, base.to_string(), settings));
                }
            }
        }
        let mut next_ms: Option<u64> = None;
        for (key, wid, settings) in targets {
            let Some(def) = self.st.custom_widgets.iter().find(|d| d.id == wid).cloned() else {
                continue;
            };
            let interval = Duration::from_secs(def.source.effective_refresh_secs());
            let due = force || self.last_custom_fetch.get(&key).is_none_or(|t| now.saturating_duration_since(*t) >= interval);
            if due {
                self.last_custom_fetch.insert(key.clone(), now);
                jobs::fetch_custom_widget(&self.link, key, def, settings, allow_cmd);
                let ms = interval.as_millis() as u64;
                next_ms = Some(next_ms.map_or(ms, |cur| cur.min(ms)));
            } else if let Some(last) = self.last_custom_fetch.get(&key) {
                let rem = interval.saturating_sub(now.saturating_duration_since(*last)).as_millis() as u64;
                let rem = rem.max(1000);
                next_ms = Some(next_ms.map_or(rem, |cur| cur.min(rem)));
            }
        }
        self.cancel(Tick::CustomWidgets);
        if let Some(ms) = next_ms {
            self.after(Tick::CustomWidgets, ms);
        }
    }

    /// Fetch per-instance weather snapshots for any pinned `weather` board cards with custom `city` or `lat`/`lon`.
    /// Returns `true` if at least one per-instance weather widget is configured.
    pub fn refresh_instance_weather(&mut self) -> bool {
        let mut any = false;
        let items: Vec<(String, String, Option<f64>, Option<f64>)> = self
            .st
            .cfg
            .board
            .widgets
            .iter()
            .filter(|w| w.id == "weather")
            .filter_map(|w| {
                let city = w.settings.get("city").map(|s| s.trim()).unwrap_or("");
                let lat = w.settings.get("lat").and_then(|s| s.trim().parse::<f64>().ok());
                let lon = w.settings.get("lon").and_then(|s| s.trim().parse::<f64>().ok());
                if city.is_empty() && (lat.is_none() || lon.is_none()) {
                    return None;
                }
                let key = if w.instance_id.is_empty() { w.id.clone() } else { w.instance_id.clone() };
                Some((key, city.to_string(), lat, lon))
            })
            .collect();
        for (inst_id, city, lat, lon) in items {
            any = true;
            jobs::instance_weather(&self.link, inst_id, city, lat, lon);
        }
        any
    }

    fn chat_event(&mut self, ev: os::chat::ChatEvent) {
        match ev {
            os::chat::ChatEvent::Sync(threads) => {
                // Re-show a dismissed bubble if it now has unread messages.
                for t in &threads {
                    if t.unread > 0 {
                        self.st.chat_dismissed.remove(&t.id);
                    }
                    if !t.avatar_url.is_empty() {
                        self.fetch_chat_avatar(t.id.clone(), t.avatar_url.clone());
                    }
                }
                self.st.chat_threads = threads;
                self.dirty |= topic::VIEW | topic::ICONS | topic::APPS;
            }
            os::chat::ChatEvent::Message { thread_id, name, avatar_url, from_me, text, ts } => {
                if !from_me {
                    self.st.chat_dismissed.remove(&thread_id);
                }
                if let Some(t) = self.st.chat_threads.iter_mut().find(|x| x.id == thread_id) {
                    if !name.is_empty() {
                        t.name = name.clone();
                    }
                    if !avatar_url.is_empty() {
                        t.avatar_url = avatar_url.clone();
                    }
                    if !from_me {
                        t.unread = (t.unread + 1).min(99);
                    }
                    t.updated_at = ts;
                    // Skip duplicate echo of our own optimistic send.
                    let dup = from_me && t.messages.last().is_some_and(|m| m.from_me && m.text == text);
                    if !dup {
                        t.messages.push(os::chat::ChatMessage { from_me, text, ts });
                        if t.messages.len() > 30 {
                            let drop_n = t.messages.len() - 30;
                            t.messages.drain(..drop_n);
                        }
                    }
                } else {
                    self.st.chat_threads.insert(
                        0,
                        os::chat::ChatThread {
                            id: thread_id.clone(),
                            name: if name.is_empty() { "Messenger".into() } else { name },
                            avatar_url: avatar_url.clone(),
                            unread: if from_me { 0 } else { 1 },
                            messages: vec![os::chat::ChatMessage { from_me, text, ts }],
                            updated_at: ts,
                        },
                    );
                }
                if !avatar_url.is_empty() {
                    self.fetch_chat_avatar(thread_id, avatar_url);
                }
                self.dirty |= topic::VIEW | topic::ICONS | topic::APPS;
            }
            os::chat::ChatEvent::Ack { reply_id: _, ok, error } => {
                if ok {
                    self.st.chat_error = None;
                } else if let Some(What::Chat(id)) = self.panel().cloned() {
                    let msg = if error.is_empty() { "Could not send reply".into() } else { error };
                    self.st.chat_error = Some((id, msg));
                }
                self.dirty |= topic::VIEW;
            }
            os::chat::ChatEvent::FocusTab => {
                if let Some(w) = self.st.wins.iter().find(|w| w.title.to_ascii_lowercase().contains("facebook") || w.title.to_ascii_lowercase().contains("messenger")) {
                    wins::activate(w.hwnd);
                }
            }
        }
    }

    fn fetch_chat_avatar(&mut self, thread_id: String, url: String) {
        if !url.starts_with("https://") && !url.starts_with("http://") {
            return;
        }
        let key = crate::views::chat::avatar_key(&thread_id);
        if self.st.icons.borrow().contains_key(&key) || !self.st.chat_avatars_loading.insert(url.clone()) {
            return;
        }
        let link = self.link.clone();
        std::thread::Builder::new()
            .name("chat-avatar".into())
            .spawn(move || {
                if let Ok(bytes) = os::web::fetch(&url, 256 * 1024, |_| {}) {
                    link.send(Msg::ChatAvatar(thread_id, bytes));
                }
            })
            .ok();
    }
}

/// Whether localhost dev-port polling should run: only when `dev-ports` is pinned to a visible bar,
/// or when the Win+W board (containing `dev-ports`) or the standalone `dev-ports` card is open.
fn dev_ports_polling_active(cfg: &Config, panel: Option<&What>, bar_visible: bool) -> bool {
    let on_bar = bar_visible && cfg.bar.order.iter().any(|i| matches!(i, Island::Card(cid) if soul_core::widgets::parse_card_id(cid).0 == "dev-ports"));
    let on_open_board = panel == Some(&What::Board) && cfg.board.widgets.iter().any(|w| w.id == "dev-ports");
    let on_open_card = matches!(panel, Some(What::Card(cid)) if soul_core::widgets::parse_card_id(cid).0 == "dev-ports");
    on_bar || on_open_board || on_open_card
}

/// Start the interface and stay in it until the end.
pub fn start(run: Run) -> Result<()> {
    unsafe { RoInitialize(RO_INIT_SINGLETHREADED)? };
    // Animations need it for as long as the thread runs.
    let _queue =
        unsafe { CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })? };
    // For dragging things onto the bar.
    unsafe { windows::Win32::System::Ole::OleInitialize(None)? };
    App::new(run)?.main_loop();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use soul_core::config::PinnedWidget;

    #[test]
    fn dev_ports_polling_pauses_when_board_and_bar_pill_are_hidden() {
        let mut cfg = Config::default();
        if !cfg.board.widgets.iter().any(|w| w.id == "dev-ports") {
            cfg.board.widgets.push(PinnedWidget { id: "dev-ports".into(), size: soul_core::config::WidgetSize::Compact, instance_id: "dev-ports".into(), settings: Default::default() });
        }
        cfg.bar.order.retain(|i| !matches!(i, Island::Card(cid) if soul_core::widgets::parse_card_id(cid).0 == "dev-ports"));

        // Closed board & unpinned bar pill -> paused even when on the board.
        assert!(!dev_ports_polling_active(&cfg, None, true));
        assert!(!dev_ports_polling_active(&cfg, Some(&What::Home), true));

        // Opening Win+W board or the standalone card resumes polling.
        assert!(dev_ports_polling_active(&cfg, Some(&What::Board), true));
        assert!(dev_ports_polling_active(&cfg, Some(&What::Card("dev-ports".into())), false));

        // Removing dev-ports from the board keeps it paused even while the board is open.
        cfg.board.widgets.retain(|w| w.id != "dev-ports");
        assert!(!dev_ports_polling_active(&cfg, Some(&What::Board), true));

        // Pinning dev-ports to the bar polls only while the bar is visible.
        cfg.bar.order.push(Island::Card("dev-ports".into()));
        assert!(dev_ports_polling_active(&cfg, None, true));
        assert!(!dev_ports_polling_active(&cfg, None, false));
    }
}
