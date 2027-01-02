//! Everything the interface can show, and everything it can ask for.
use soul_compose::Bitmap;
use soul_core::agents::{Agent, Phase};
use soul_core::color::{Color, Palette};
use soul_core::config::{Agents, Config, Island};
use soul_core::date::Date;
use soul_core::edit::TextBox;
use soul_core::feeds::{SportsGame, Town, Weather};
use soul_core::ics::Event;
use soul_core::layout::SnapZone;
use soul_core::release::{Release, Version};
use soul_core::stash::{Sort, Stash};
use soul_core::store::{Frecency, OwnEvent, ScreenTime, Todo, Vault};
use soul_core::tasks::Task;
use soul_core::usage::Plan;
use soul_platform as os;
use soul_platform::image::Pixels;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Something that can be shown in a piece of glass.
#[derive(Clone, Debug, PartialEq)]
pub enum What {
    Island(Island),
    Home,
    Start,
    Code,
    /// What was copied, to choose from.
    Clips,
    /// The screenshot that was just taken.
    Shot,
    /// A new version, and what is new in it.
    Update,
    /// Multi-agent mission control (Antigravity & T3 Code).
    Agents,
    /// Native Win+W Glass Widgets Board + searchable Gallery.
    Board,
    /// Floating Drop Shelf (park files between apps, drag all, Zip all).
    Shelf,
    /// Instant Spacebar file preview (QuickLook / Peek).
    Peek,
    /// Soul Beam local Wi-Fi AirDrop (phone <-> PC).
    Beam,
    /// Local DPAPI-encrypted 2FA TOTP Vault.
    Totp,
    /// WinGet App Updater & Startup Tamer.
    AppsMgr,
    /// Facebook Messenger Chat Head inline-reply popover.
    Chat(String),
    Switcher,
    Quick(Quick),
    Widget(Island),
    /// Interactive floating glass popover for any pinned catalog widget on the bar.
    Card(&'static str),
    Weather,
    /// The windows of one app.
    Windows(String),
    /// One of them, taken from there by the pointer.
    Carried(isize),
    Menu(Menu),
    Tip(String),
    Settings(Page),
    Welcome(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quick {
    Main,
    Wifi,
    Bluetooth,
    Sound,
    Power,
    Display,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Menu {
    App(String),
    StartApp(String),
    /// Asks first: many uninstallers do not.
    Uninstall(String),
    File(String),
    Bar,
    /// Right-click menu on a specific removable bar island (offers 1-click Remove from bar).
    BarIsland(Island),
    Power,
    /// Native Win+X Power User menu.
    WinX,
    Stash(u64),
    /// A program that may have nothing but its icon in the notification area: stable icon ID and owner PID.
    Tray(String, u32),
    /// A running process from the CPU / Memory / GPU top list.
    Process(String),
    /// Per-app audio output device picker (PID, display name).
    SessionDevice(u32, String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    General,
    Look,
    Bar,
    Home,
    Search,
    Alerts,
    Keys,
    Tweaks,
    Ai,
    Feeds,
    Privacy,
    Diagnostics,
    About,
}
impl Page {
    pub const ALL: [Page; 13] =
        [Page::General, Page::Look, Page::Bar, Page::Home, Page::Search, Page::Alerts, Page::Keys, Page::Tweaks, Page::Ai, Page::Feeds, Page::Privacy, Page::Diagnostics, Page::About];
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Stash,
    Todo,
    Notes,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Field {
    Search,
    Todo,
    Agenda,
    Timer,
    WifiPassword,
    Town,
    Github,
    NflTeam,
    SportsTeams,
    HearthGrocery,
    HearthMsg,
    HearthPasscode,
    HearthUrl,
    HearthKey,
    HearthHousehold,
    HearthAppUrl,
    CustomBang,
    Calendar,
    /// A file or address with limits.
    Limits,
    Name,
    Font,
    Filter,
    /// The search in what was copied.
    Clips,
    /// Search inside the Win+W Widget Gallery.
    BoardSearch,
    /// Persistent scratchpad quick-add input.
    Scratchpad,
    /// Comma-separated executables that automatically silence toasts while focused.
    AutoQuiet,
    /// Inline reply input inside a Messenger Chat Head popup.
    ChatReply,
    /// Custom `#rrggbb` hex colour for glass backglow.
    GlowColor,
    /// Add a 2FA TOTP account (`otpauth://` URI or `Name: BASE32SECRET`).
    TotpAdd,
    /// Add a quick text snippet (`trigger | body`).
    SnippetAdd,
    /// Inline reply text input for a notification (`note_id`).
    NoteReply(u32),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Slide {
    Volume,
    MicVolume,
    AmbientVolume,
    Brightness(isize),
    App(String),
    Seek,
    Tint,
    GlowStrength,
    BarScale,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Session {
    Lock,
    Sleep,
    SignOut,
    Restart,
    ShutDown,
}

/// A change to the settings.
pub type Change = Rc<dyn Fn(&mut Config)>;

/// What happens when something is clicked.
#[derive(Clone)]
pub enum Act {
    None,
    Open(What),
    Toggle(What),
    Close,
    App(String),
    Windows(String),
    Launch(String),
    Admin(String),
    NewWindow(String),
    Pin(String),
    Unpin(String),
    StartPin(String, bool),
    Uninstall(String),
    HideApp(String),
    ChooseIcon(String),
    ResetIcon(String),
    CloseApp(String),
    EndTask(String),
    EndProcess(u32),
    Window(isize),
    CloseWindow(isize),
    MinimizeWindow(isize),
    ToggleTopmost(isize),
    SnapWindow(isize, SnapZone),
    HearthToggleChore(usize),
    HearthAddGrocery(String),
    HearthSendMsg(String),
    HearthConnect,
    HearthSaveSync,
    FocusMediaApp,
    MicMute,
    MicDevice(String),
    BluetoothToggle(String, String, bool),
    Media(os::media::Cmd),
    Timer(i64),
    Focus,
    TimerPause,
    TimerAdd(i64),
    TimerStop,
    PillCycle(i32),
    Tab(Tab),
    /// Copy it and put it where the user was writing.
    Paste(u64),
    StashCopy(u64),
    StashPin(u64),
    StashDelete(u64),
    StashClear,
    Sort(Sort),
    /// Draw on a picture.
    Edit(String),
    TodoDone(usize),
    TodoDelete(usize),
    NoteOpen(u32),
    /// Trigger a toast action button (`note_id`, `action_index`).
    NoteAction(u32, usize),
    /// Submit an inline reply for a notification (`note_id`).
    NoteReply(u32),
    /// Show a thread of T3 Code.
    Agent(String),
    AgentVoice(String),
    DismissAgent(String),
    ClearDoneAgents,
    ChatSend(String),
    ChatDismiss(String),
    ChatFocus,
    SportsLeague(String),
    SportsExpand(String),
    ToggleSportsTeam(String),
    WidgetSettings(Option<String>),
    SportsPickerLeague(String),
    NoteDismiss(u32),
    /// Dismiss all notifications grouped under an app key.
    NoteDismissApp(String),
    NotesClear,
    /// Toggle Do Not Disturb / Quiet mode explicitly from user interaction.
    ToggleDnd,
    CopyCode,
    Day(Date),
    Month,
    EventDelete(usize),
    Field(Field),
    Submit(Field),
    Slide(Slide),
    Result(usize),
    Session(Session),
    Wifi(bool),
    Bluetooth(bool),
    Connect(String, bool),
    ForgetWifi(String),
    Disconnect,
    Output(String),
    Mute,
    MuteApp(String, bool),
    /// Route a specific app PID to an output device ID (empty resets to system default).
    SessionDevice(u32, String),
    Mode(os::power::Mode),
    Plan(u128),
    Tray(usize),
    TrayMenu(usize),
    PinTray(String),
    UnpinTray(String),
    HideTray(String),
    Wallpaper(String),
    ScreenDay(i64),
    Url(String),
    Reveal(String),
    Copy(String),
    Town(Town),
    Set(Change),
    Autostart(bool),
    ClaudeSetup,
    /// Ask for a new version now.
    LookForUpdate,
    Update,
    ColorPicker,
    /// Keep-awake ("Caffeine") mode: None = off, Some(0) = indefinite, Some(mins) = timed.
    KeepAwake(Option<u64>),
    SetRefreshRate(String, u32),
    SetHdr(u32, i32, u32, bool),
    SetMonitorInput(isize, u8),
    SelectDisplay(usize),
    ToggleNightLight,
    RescueSnapshot,
    RescueRestore,
    RescueUndo,
    ShelfAdd(Vec<String>),
    ShelfRemove(String),
    ShelfClear,
    ShelfZip,
    ShelfCopyPaths,
    ShelfDragAll,
    ShelfDragOne(String),
    Peek(String),
    PeekPage(i32),
    PlainPaste,
    PasteSnippet(String),
    DeleteSnippet(String),
    ToggleTweak(&'static str, bool),
    GuardTweak(&'static str, bool),
    RestoreDriftedTweaks,
    BeamToggle,
    BeamCopyUrl,
    BeamOpenFolder,
    AppsMgrTab(bool),
    CheckAppUpdates,
    UpgradeApp(String),
    UpgradeAllApps,
    ToggleStartup(usize),
    TotpCopy(String),
    TotpAdd,
    TotpDelete(String),
    EmptyRecycleBin,
    EjectDrive(char),
    DesktopPrev,
    DesktopNext,
    DesktopNew,
    DesktopClose,
    DesktopGo(usize),
    BoardTab(bool),
    BoardCat(soul_core::widgets::WidgetCat),
    BoardEdit,
    BoardPin(String),
    BoardUnpin(String),
    BoardResize(String),
    BoardMove(String, i32),
    CopyImage(String),
    OcrImage(String),
    StashTransform(u64, soul_core::stash::Transform),
    SetProfile(soul_core::config::Profile),
    NoteAdd(String),
    NoteRemove(u64),
    NoteCopy(u64),
    FlushDns,
    Soundscape(os::ambient::Soundscape),
    ExportBackup,
    Quit,
    RestartExplorer,
}

#[derive(Clone, Debug, PartialEq)]
pub enum IconRef {
    Glyph(char),
    App(String),
    File(String),
}

#[derive(Clone)]
pub struct Hit {
    pub title: String,
    pub sub: String,
    pub icon: IconRef,
    pub act: Act,
    pub kind: &'static str,
    /// Optional colour swatch for hex/rgb colour queries.
    pub swatch: Option<Color>,
    /// Key for frecency boosting when launched.
    pub frecency_key: String,
    /// Further things to do: glyph, name, action.
    pub more: Vec<(char, &'static str, Act)>,
    pub score: i32,
}

#[derive(Clone, Debug)]
pub struct Timer {
    pub total: i64,
    pub ends: Instant,
    pub paused: Option<Duration>,
    pub focus: bool,
}
impl Timer {
    pub fn left(&self) -> Duration {
        self.paused.unwrap_or_else(|| self.ends.saturating_duration_since(Instant::now()))
    }
}

/// Something the pill says for a few seconds.
#[derive(Clone, Debug)]
pub struct Toast {
    pub note: os::notify::Note,
    pub until: Instant,
    /// Where a click leads.
    pub to: To,
    /// Stays in the pill until clicked instead of timing out (e.g. Antigravity finished/waiting).
    pub sticky: bool,
}
#[derive(Clone, Debug, PartialEq)]
pub enum To {
    /// Whoever sent it.
    Sender,
    /// A thread of T3 Code.
    Thread(String),
    Update,
}

/// What is known about new versions.
#[derive(Clone, Debug, Default)]
pub struct Update {
    /// The newest one, which may be the one that is running.
    pub release: Option<Release>,
    pub stage: Stage,
    /// When GitHub answered last, in local time.
    pub looked: Option<i64>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Stage {
    #[default]
    Rest,
    Looking,
    Fetching(f32),
    /// In place; this copy is about to end.
    Ready,
    Failed(String),
}
impl Update {
    /// A version newer than this one.
    pub fn newer(&self) -> Option<&Release> {
        self.release.as_ref().filter(|r| r.version > Version::own())
    }
    pub fn busy(&self) -> bool {
        matches!(self.stage, Stage::Fetching(_) | Stage::Ready)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Code {
    pub digits: String,
    pub from: String,
    pub copied: bool,
    pub until: Instant,
}

/// A screenshot the pill has on offer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shot {
    pub id: u64,
    pub until: Instant,
    /// Its picture is still on the way there.
    pub away: bool,
}

/// What the pill is showing while closed.
#[derive(Clone, Debug, PartialEq)]
pub enum Pill {
    /// Agents that wait or work, when there is nothing else to tell.
    Agents,
    Volume,
    Toast,
    Shot,
    Code,
    Call,
    Timer,
    Download,
    Transfer,
    Media,
    Next(usize),
    Idle,
}

/// Stable identity for persistent activities so user selection survives reordering and transient interrupts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PillKind {
    Call,
    Timer,
    Download,
    Transfer,
    Media,
    Agents,
    Next,
}

impl Pill {
    pub fn kind(&self) -> Option<PillKind> {
        match self {
            Pill::Call => Some(PillKind::Call),
            Pill::Timer => Some(PillKind::Timer),
            Pill::Download => Some(PillKind::Download),
            Pill::Transfer => Some(PillKind::Transfer),
            Pill::Media => Some(PillKind::Media),
            Pill::Agents => Some(PillKind::Agents),
            Pill::Next(_) => Some(PillKind::Next),
            Pill::Volume | Pill::Toast | Pill::Shot | Pill::Code | Pill::Idle => None,
        }
    }
}

pub struct State {
    pub cfg: Config,
    pub look: os::util::SystemLook,
    pub pal: Palette,
    /// Taken from the wallpaper.
    pub accent: Color,
    /// Local time in seconds.
    pub now: i64,
    pub user: String,

    pub apps: Vec<os::apps::App>,
    pub wins: Vec<os::wins::Win>,
    /// Window → app id.
    pub owner: HashMap<isize, String>,
    pub names: HashMap<String, String>,
    pub active: isize,
    pub attention: HashSet<isize>,
    pub tasks: Vec<Task>,
    pub order: Vec<String>,
    pub taskbar_pins: Vec<String>,
    /// The same pins as Windows keeps them.
    pub shortcuts: Vec<soul_core::tasks::Shortcut>,
    pub icons: RefCell<HashMap<String, Option<Rc<Bitmap>>>>,
    pub wanted: RefCell<HashSet<String>>,
    /// Decoded Windows Soul emblem (owned by State so it drops before Direct2D shuts down).
    pub mark: Option<Rc<Bitmap>>,

    pub track: Option<os::media::Track>,
    pub cover: Option<(Arc<Pixels>, Rc<Bitmap>, Option<Color>)>,
    pub levels: [f32; os::audio::BANDS],
    pub sound: os::audio::Sound,
    pub net: os::net::Net,
    pub battery: Option<os::power::Battery>,
    pub screens: Vec<os::power::Screen>,
    pub mode: Option<os::power::Mode>,
    pub plans: Vec<os::power::Plan>,
    pub displays: Vec<os::display::DisplayInfo>,
    pub display_idx: usize,
    pub night_light: Option<bool>,
    /// Keep-awake ("Caffeine") state: None = off, Some(None) = indefinite, Some(Some(until)) = timed.
    pub keep_awake: Option<Option<Instant>>,
    pub recycle_bin: os::storage::RecycleBin,
    pub removable: Vec<os::storage::RemovableDrive>,
    pub desktops: os::desktops::DesktopState,
    pub in_use: os::privacy::InUse,
    /// Active partial downloads in the user's Downloads folder.
    pub downloads: Vec<os::downloads::Download>,
    /// User-selected persistent activity in the pill queue; resets only when that activity ends.
    pub pill_selected: Option<PillKind>,

    pub stats: os::stats::Stats,
    pub cpu: VecDeque<f32>,
    pub gpu: VecDeque<f32>,
    pub traffic: VecDeque<(f32, f32)>,
    pub pings: VecDeque<u32>,
    pub top: Vec<os::stats::Process>,
    pub dev_ports: Vec<os::dev::DevPort>,
    pub pomo_round: u8,
    pub pomo_break: bool,
    pub ambient: os::ambient::Soundscape,
    pub ambient_vol: f32,
    pub own_ram: u64,
    pub surface_count: usize,
    pub timer_count: usize,

    pub notes: Vec<os::notify::Note>,
    pub notes_denied: bool,
    /// Live Windows Focus Assist sync status (from WNF).
    pub focus_sync: os::notify::FocusSync,
    /// Transient runtime DND override from OS-initiated Focus Assist changes (never persisted to config.toml).
    pub focus_override: Option<bool>,
    pub toast: Option<Toast>,
    /// The threads of T3 Code, once they are known.
    pub agents: Option<Vec<Agent>>,
    /// Agent notifications dismissed by the user (id -> phase when dismissed).
    pub dismissed_agents: HashMap<String, Phase>,
    /// Live Facebook Messenger Chat Head threads synced from the companion extension.
    pub chat_threads: Vec<os::chat::ChatThread>,
    /// Thread IDs the user closed until a new message arrives.
    pub chat_dismissed: HashSet<String>,
    /// Last delivery error for a thread (thread_id, error text).
    pub chat_error: Option<(String, String)>,
    /// Avatar URLs currently being fetched on a worker thread.
    pub chat_avatars_loading: HashSet<String>,
    /// Selected Game Day tab: `""` = My Teams, or `"nfl"`, `"nba"`, `"mlb"`, `"nhl"`.
    pub sports_league: String,
    /// Full-league games for the selected league tab.
    pub league_games: Vec<soul_core::feeds::SportsGame>,
    /// Currently expanded game ID (or matchup key) in Game Day.
    pub sports_expanded: Option<String>,
    /// Active inline per-widget settings flip view (e.g. Some("sports"), Some("weather"), Some("github")).
    pub widget_settings: Option<String>,
    /// Expanded collapsible league section inside Game Day settings ("nfl", "nba", "mlb", "nhl").
    pub sports_picker_league: Option<String>,
    pub code: Option<Code>,
    pub shot: Option<Shot>,
    pub volume_until: Option<Instant>,
    pub tray: Vec<os::tray::Icon>,

    pub weather: Option<Weather>,
    pub towns: Vec<Town>,
    pub events: Vec<Event>,
    pub own: Vec<OwnEvent>,
    pub todos: Vec<Todo>,
    pub stash: Stash,
    pub screen: ScreenTime,
    pub accounts: Vec<Plan>,
    pub found: crate::jobs::Found,
    pub hearth: Option<soul_core::feeds::Hearth>,
    pub hearth_sync_ready: bool,
    pub hearth_status: String,
    pub last_hearth_msg: Option<String>,
    pub game: Option<SportsGame>,
    pub games: Vec<SportsGame>,
    pub frecency: Frecency,
    pub vault: Vault,
    pub github: Vec<(Date, u8, u32)>,
    pub update: Update,
    pub wallpaper: Option<Rc<Bitmap>>,
    pub wallpapers: Vec<String>,
    pub recent: Vec<(String, String)>,
    pub timer: Option<Timer>,

    // The interface itself.
    pub tab: Tab,
    pub day: Date,
    pub month: bool,
    pub drafts: BTreeMap<Field, TextBox>,
    pub field: Option<Field>,
    pub results: Vec<Hit>,
    /// What the list of copied things shows, and which part of them.
    pub clips: Vec<u64>,
    pub sort: Sort,
    /// Which of them, in search, in that list and in the switcher.
    pub selected: usize,
    pub screen_day: i64,
    pub wifi_ask: Option<String>,
    pub switch: Vec<isize>,
    /// When set in Alt+Tab (`~`), filters windows to this single app id.
    pub switch_app: Option<String>,
    pub board_gallery: bool,
    pub board_edit: bool,
    pub board_cat: soul_core::widgets::WidgetCat,
    /// Floating Drop Shelf parked files.
    pub shelf: soul_core::shelf::Shelf,
    pub shelf_zip_status: String,
    /// Instant Spacebar file preview data + decoded image bitmap.
    pub peek: Option<os::peek::PeekData>,
    pub peek_img: Option<Rc<Bitmap>>,
    /// Multi-Monitor Window Rescue snapshots + undo history.
    pub rescue: soul_core::rescue::WindowRescue,
    pub last_rescue_count: usize,
    /// Windows 11 Annoyance Shield live registry state + drifted guarded tweaks.
    pub tweaks: Vec<os::tweaks::TweakState>,
    pub tweaks_drifted: Vec<(String, String, bool)>,
    /// Quick text snippets book.
    pub snippets: soul_core::snippets::SnippetBook,
    /// Soul Beam local LAN transfer server state.
    pub beam_url: Option<String>,
    pub beam_token: String,
    pub beam_received: Vec<os::beam::BeamReceived>,
    pub beam_status: String,
    /// WinGet App Updater & Startup Tamer state.
    pub app_updates: Vec<os::apps_mgr::AppUpdate>,
    pub updates_busy: bool,
    pub updates_status: String,
    pub apps_mgr_startup_tab: bool,
    pub startup_items: Vec<os::apps_mgr::StartupItem>,
    /// DPAPI-encrypted local 2FA TOTP accounts.
    pub totp_accounts: Vec<soul_core::totp::TotpAccount>,
    pub totp_error: String,
    pub totp_copied_id: Option<(String, Instant)>,
    pub monitor: isize,
    pub claude_ready: bool,
    pub autostart: bool,
}

impl State {
    pub fn new(cfg: Config, look: os::util::SystemLook) -> State {
        let accent = soul_core::color::rgb(0x7aa2f7);
        let now = os::util::local_now();
        State {
            pal: Palette::new(true, accent, cfg.look.tint),
            cfg,
            look,
            accent,
            now,
            user: String::new(),
            apps: vec![],
            wins: vec![],
            owner: Default::default(),
            names: Default::default(),
            active: 0,
            attention: Default::default(),
            agents: None,
            dismissed_agents: Default::default(),
            chat_threads: vec![],
            chat_dismissed: Default::default(),
            chat_error: None,
            chat_avatars_loading: Default::default(),
            sports_league: String::new(),
            league_games: vec![],
            sports_expanded: None,
            widget_settings: None,
            sports_picker_league: None,
            tasks: vec![],
            order: vec![],
            taskbar_pins: vec![],
            shortcuts: vec![],
            icons: Default::default(),
            wanted: Default::default(),
            mark: crate::ui::decode_mark(),
            track: None,
            cover: None,
            levels: Default::default(),
            sound: Default::default(),
            net: Default::default(),
            battery: None,
            screens: vec![],
            mode: None,
            plans: vec![],
            displays: vec![],
            display_idx: 0,
            night_light: None,
            keep_awake: None,
            recycle_bin: Default::default(),
            removable: vec![],
            desktops: Default::default(),
            in_use: Default::default(),
            downloads: vec![],
            pill_selected: None,
            stats: Default::default(),
            cpu: Default::default(),
            gpu: Default::default(),
            traffic: Default::default(),
            pings: Default::default(),
            top: vec![],
            dev_ports: vec![],
            pomo_round: 0,
            pomo_break: false,
            ambient: os::ambient::Soundscape::Off,
            ambient_vol: 0.35,
            own_ram: 0,
            surface_count: 0,
            timer_count: 0,
            notes: vec![],
            notes_denied: false,
            focus_sync: os::notify::FocusSync::Unknown,
            focus_override: None,
            toast: None,
            code: None,
            shot: None,
            volume_until: None,
            tray: vec![],
            weather: None,
            towns: vec![],
            events: vec![],
            own: vec![],
            todos: vec![],
            stash: Default::default(),
            screen: Default::default(),
            accounts: vec![],
            found: Default::default(),
            hearth: None,
            hearth_sync_ready: false,
            hearth_status: String::new(),
            last_hearth_msg: None,
            game: None,
            games: vec![],
            frecency: Default::default(),
            vault: Default::default(),
            github: vec![],
            update: Update::default(),
            wallpaper: None,
            wallpapers: vec![],
            recent: vec![],
            timer: None,
            tab: Tab::Stash,
            day: Date::of(now),
            month: false,
            drafts: Default::default(),
            field: None,
            results: vec![],
            clips: vec![],
            sort: Sort::All,
            selected: 0,
            screen_day: 0,
            wifi_ask: None,
            switch: vec![],
            switch_app: None,
            board_gallery: false,
            board_edit: false,
            board_cat: soul_core::widgets::WidgetCat::All,
            shelf: Default::default(),
            shelf_zip_status: String::new(),
            peek: None,
            peek_img: None,
            rescue: Default::default(),
            last_rescue_count: 0,
            tweaks: vec![],
            tweaks_drifted: vec![],
            snippets: Default::default(),
            beam_url: None,
            beam_token: String::new(),
            beam_received: vec![],
            beam_status: String::new(),
            app_updates: vec![],
            updates_busy: false,
            updates_status: String::new(),
            apps_mgr_startup_tab: false,
            startup_items: vec![],
            totp_accounts: vec![],
            totp_error: String::new(),
            totp_copied_id: None,
            monitor: 0,
            claude_ready: false,
            autostart: false,
        }
    }
    pub fn today(&self) -> Date {
        Date::of(self.now)
    }
    pub fn is_totp_copied(&self, id: &str) -> bool {
        self.totp_copied_id.as_ref().is_some_and(|(cur, until)| cur == id && *until > Instant::now())
    }
    pub fn h24(&self) -> bool {
        use soul_core::config::Clock;
        match self.cfg.general.clock {
            Clock::Auto => self.look.h24,
            Clock::H24 => true,
            Clock::H12 => false,
        }
    }
    pub fn clock(&self, minutes: i64) -> String {
        soul_core::date::clock(minutes, self.h24())
    }
    pub fn draft(&self, f: Field) -> &str {
        self.drafts.get(&f).map_or("", |t| t.text.as_str())
    }
    /// Which of the listed clips to begin with: the one copied last. Those kept for good stand above
    /// it. In a search the best is always the first.
    pub fn newest(&self) -> usize {
        let kept = |id: &u64| self.stash.get(*id).is_some_and(|i| i.pinned);
        self.clips.iter().position(|id| !kept(id)).filter(|_| self.draft(Field::Clips).trim().is_empty()).unwrap_or(0)
    }
    /// The picture for an app or file, or nothing yet; a missing one is asked for.
    pub fn icon(&self, key: &str) -> Option<Rc<Bitmap>> {
        let icons = self.icons.borrow();
        match icons.get(key) {
            Some(i) => i.clone(),
            None => {
                self.wanted.borrow_mut().insert(key.to_string());
                None
            }
        }
    }
    /// The app behind a notification. Some programs send theirs under a name of their own.
    pub fn sender(&self, n: &os::notify::Note) -> String {
        self.sender_id(&n.aumid, &n.app)
    }
    pub fn sender_id(&self, id: &str, name: &str) -> String {
        let under = |a: &str| id.strip_prefix(a).is_some_and(|r| r.starts_with('.'));
        let app = self.apps.iter().find(|a| a.id == id).or_else(|| self.apps.iter().filter(|a| under(&a.id)).max_by_key(|a| a.id.len()));
        app.or_else(|| self.apps.iter().find(|a| !name.is_empty() && a.name == name)).map_or(id, |a| a.id.as_str()).to_string()
    }
    pub fn app_name(&self, id: &str) -> String {
        if let Some(a) = self.app(id) {
            return a.name.clone();
        }
        self.names.get(id).cloned().unwrap_or_else(|| os::util::file_stem(id))
    }
    pub fn app(&self, id: &str) -> Option<&os::apps::App> {
        self.apps.iter().find(|a| a.id == id)
    }
    pub fn pins(&self) -> &[String] {
        self.cfg.bar.pins.as_deref().unwrap_or(&self.taskbar_pins)
    }
    /// Transient interrupts that temporarily preempt persistent activities.
    pub fn transient_pill(&self) -> Option<Pill> {
        let now = Instant::now();
        let toast = self.toast.as_ref().filter(|t| t.sticky || t.until > now).map(|t| t.until);
        let shot = self.shot.map(|s| s.until).filter(|t| *t > now);
        if self.volume_until.is_some_and(|t| t > now) {
            Some(Pill::Volume)
        } else if shot.is_some() && shot > toast {
            // Of these two whichever came last.
            Some(Pill::Shot)
        } else if toast.is_some() {
            Some(Pill::Toast)
        } else if self.code.as_ref().is_some_and(|c| c.until > now) {
            Some(Pill::Code)
        } else {
            None
        }
    }
    /// Active persistent activities in priority order, filtered by user provider toggles.
    pub fn persistent_activities(&self) -> Vec<Pill> {
        let p = &self.cfg.pill;
        let mut out = Vec::new();
        if p.calls && (!self.in_use.microphone.is_empty() || !self.in_use.camera.is_empty()) {
            out.push(Pill::Call);
        }
        if p.timer && self.timer.is_some() {
            out.push(Pill::Timer);
        }
        if p.downloads && !self.downloads.is_empty() {
            out.push(Pill::Download);
        }
        if p.transfers && (self.beam_url.is_some() || !self.shelf.items.is_empty()) {
            out.push(Pill::Transfer);
        }
        let playing = p.media && self.track.as_ref().is_some_and(|t| t.playing);
        if playing {
            out.push(Pill::Media);
        }
        if p.agents && (!self.busy_agents().is_empty() || (self.cfg.alerts.antigravity && self.antigravity_open())) {
            out.push(Pill::Agents);
        }
        if p.calendar {
            if let Some(i) = self.next_event() {
                out.push(Pill::Next(i));
            }
        }
        if p.media && !playing && self.track.is_some() {
            out.push(Pill::Media);
        }
        out
    }
    /// Resets the user-selected persistent activity only once that activity has ended.
    pub fn sync_pill_selection(&mut self) {
        if let Some(sel) = self.pill_selected {
            let active = self.persistent_activities();
            if !active.iter().any(|p| p.kind() == Some(sel)) {
                self.pill_selected = None;
            }
        }
    }
    /// Cycles through active persistent activities by `delta` (+1 forward, -1 backward).
    pub fn cycle_pill(&mut self, delta: i32) -> bool {
        if delta == 0 || self.transient_pill().is_some() {
            return false;
        }
        let active = self.persistent_activities();
        if active.len() < 2 {
            self.pill_selected = None;
            return false;
        }
        let cur = self.pill_selected.and_then(|sel| active.iter().position(|p| p.kind() == Some(sel))).unwrap_or(0) as isize;
        let len = active.len() as isize;
        let next = (cur + delta as isize).rem_euclid(len) as usize;
        self.pill_selected = active[next].kind();
        true
    }
    pub fn pill(&self) -> Pill {
        if let Some(t) = self.transient_pill() {
            return t;
        }
        let active = self.persistent_activities();
        if let Some(sel) = self.pill_selected {
            if let Some(found) = active.iter().find(|p| p.kind() == Some(sel)) {
                return found.clone();
            }
        }
        active.into_iter().next().unwrap_or(Pill::Idle)
    }
    /// T3 Code, if it is installed.
    pub fn t3(&self) -> Option<&os::apps::App> {
        self.apps.iter().find(|a| a.name.starts_with("T3 Code"))
    }
    /// Antigravity, if it is installed.
    pub fn antigravity(&self) -> Option<&os::apps::App> {
        self.apps.iter().find(|a| a.name.to_ascii_lowercase().contains("antigravity") || a.target.to_ascii_lowercase().contains("antigravity"))
    }
    /// Whether an Antigravity window is currently focused.
    pub fn antigravity_active(&self) -> bool {
        self.wins.iter().find(|w| w.hwnd == self.active).is_some_and(|w| w.exe.to_ascii_lowercase().contains("antigravity") || w.title.to_ascii_lowercase().contains("antigravity"))
    }
    /// Whether any Antigravity window is currently open.
    pub fn antigravity_open(&self) -> bool {
        self.wins.iter().any(|w| w.exe.to_ascii_lowercase().contains("antigravity") || w.title.to_ascii_lowercase().contains("antigravity"))
    }
    /// Whether any window of `t` is pinned Always-on-Top.
    pub fn has_topmost(&self, t: &Task) -> bool {
        t.windows.iter().any(|h| self.wins.iter().any(|w| w.hwnd == *h && w.topmost))
    }
    /// Agents that haven't been dismissed at their current phase.
    pub fn visible_agents(&self) -> Vec<&Agent> {
        self.agents.iter().flatten().filter(|a| self.dismissed_agents.get(&a.id) != Some(&a.phase)).collect()
    }
    /// Messenger Chat Head threads that haven't been dismissed.
    pub fn visible_chat_threads(&self) -> Vec<&os::chat::ChatThread> {
        self.chat_threads.iter().filter(|t| !self.chat_dismissed.contains(&t.id)).collect()
    }
    /// The agents that wait for the user, or else those at work, if that is of interest.
    pub fn busy_agents(&self) -> Vec<&Agent> {
        let visible = self.visible_agents();
        let waiting: Vec<_> = visible.iter().copied().filter(|a| a.phase.waits()).collect();
        if !waiting.is_empty() {
            return waiting;
        }
        visible.into_iter().filter(|a| a.phase == Phase::Working && (self.cfg.alerts.agents == Agents::All || (self.cfg.alerts.antigravity && a.id.starts_with("agy:")))).collect()
    }
    /// Does a program want the user?
    pub fn alert(&self, t: &Task) -> bool {
        t.windows.iter().any(|w| self.attention.contains(w)) || !t.windows.is_empty() && self.t3().is_some_and(|a| a.id == t.id) && self.agents.iter().flatten().any(|a| a.phase.waits())
    }
    /// An event starting within the hour.
    fn next_event(&self) -> Option<usize> {
        self.events.iter().position(|e| !e.all_day && e.start >= self.now - 300 && e.start <= self.now + 3600)
    }
    /// Events of one day, own ones included, in order: start, end, title, place, index of an own event.
    pub fn agenda(&self, day: Date) -> Vec<(i64, i64, String, String, Option<usize>)> {
        let (a, b) = (day.at(0), day.add(1).at(0));
        let mut v: Vec<_> = self
            .events
            .iter()
            .filter(|e| e.start < b && e.end.max(e.start + 1) > a)
            .map(|e| (if e.all_day { a } else { e.start }, if e.all_day { b } else { e.end }, e.title.clone(), e.place.clone(), None))
            .collect();
        v.extend(self.own.iter().enumerate().filter(|(_, e)| e.start >= a && e.start < b).map(|(i, e)| (e.start, e.start, e.title.clone(), String::new(), Some(i))));
        v.sort_by(|a, b| a.0.cmp(&b.0).then(a.2.cmp(&b.2)));
        v
    }
    pub fn unread(&self) -> usize {
        self.notes.len()
    }
    /// Unread notifications belonging to a task/app ID.
    pub fn unread_for(&self, id: &str) -> usize {
        self.notes.iter().filter(|n| self.sender(n) == id).count()
    }
    /// Effective Do Not Disturb state, factoring in transient OS Focus Assist changes
    /// without mutating the user's persisted `cfg.alerts.do_not_disturb`.
    pub fn dnd_active(&self) -> bool {
        self.focus_override.unwrap_or(self.cfg.alerts.do_not_disturb)
    }
    /// Apply a WNF Focus Assist update to runtime state without mutating persisted `cfg`.
    /// Returns `true` when startup should push the user's persisted DND setting to Windows.
    pub fn apply_focus_assist(&mut self, status: os::notify::FocusSync, external: bool) -> bool {
        self.focus_sync = status;
        let os::notify::FocusSync::Synced(level) = status else { return false };
        let focus_active = self.timer.as_ref().is_some_and(|t| t.focus && t.paused.is_none());
        if !external && focus_active {
            return false;
        }
        let os_quiet = level != os::notify::FocusLevel::Off;
        if external {
            self.focus_override = (os_quiet != self.cfg.alerts.do_not_disturb).then_some(os_quiet);
            false
        } else if self.cfg.alerts.do_not_disturb && !os_quiet {
            self.focus_override = None;
            true
        } else {
            self.focus_override = (os_quiet != self.cfg.alerts.do_not_disturb).then_some(os_quiet);
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_holiday_lasts_all_day() {
        let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, polish: false });
        let d = Date::new(2026, 12, 24);
        st.events = vec![Event { title: "Holiday".into(), place: String::new(), url: None, start: d.at(0), end: d.add(2).at(0), all_day: true }];
        for day in [d, d.add(1)] {
            let v = st.agenda(day);
            assert_eq!((v.len(), v[0].0, v[0].1), (1, day.at(0), day.add(1).at(0)));
        }
        assert!(st.agenda(d.add(2)).is_empty());
    }

    #[test]
    fn antigravity_working_shows_in_pill_when_antigravity_watch_is_on() {
        let mut cfg = Config::default();
        cfg.alerts.agents = Agents::Off;
        cfg.alerts.antigravity = true;
        let mut st = State::new(cfg, os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, polish: false });
        st.agents = Some(vec![
            Agent { id: "agy:conv-1".into(), title: "Windows Soul".into(), project: "Antigravity".into(), run: "1".into(), phase: Phase::Working },
            Agent { id: "t3:conv-2".into(), title: "Other".into(), project: "T3".into(), run: "1".into(), phase: Phase::Working },
        ]);
        let busy = st.busy_agents();
        assert_eq!(busy.len(), 1);
        assert_eq!(busy[0].id, "agy:conv-1");
        assert_eq!(st.pill(), Pill::Agents);
        // Turning antigravity off hides it again when alerts.agents is Off.
        st.cfg.alerts.antigravity = false;
        assert!(st.busy_agents().is_empty());
    }

    #[test]
    fn pill_queue_cycles_preserves_across_transients_and_resets_when_ended() {
        let mut cfg = Config::default();
        cfg.alerts.agents = Agents::All;
        let mut st = State::new(cfg, os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, polish: false });
        st.timer = Some(Timer { total: 300, ends: Instant::now() + Duration::from_secs(300), paused: None, focus: true });
        st.track = Some(os::media::Track {
            title: "Track".into(),
            artist: "Artist".into(),
            app: "Spotify".into(),
            playing: true,
            position: 10.0,
            duration: 180.0,
            at: Instant::now(),
            can_prev: true,
            can_next: true,
            can_seek: true,
            sources: 1,
            cover: None,
        });
        st.agents = Some(vec![Agent { id: "t3:1".into(), title: "Review".into(), project: "P".into(), run: "1".into(), phase: Phase::Approval }]);

        // All three persistent activities are queued in priority order.
        assert_eq!(st.persistent_activities(), vec![Pill::Timer, Pill::Media, Pill::Agents]);
        assert_eq!(st.pill(), Pill::Timer);

        // Cycling advances through Timer -> Media -> Agents -> Timer.
        assert!(st.cycle_pill(1));
        assert_eq!(st.pill(), Pill::Media);
        assert!(st.cycle_pill(1));
        assert_eq!(st.pill(), Pill::Agents);
        assert!(st.cycle_pill(-1));
        assert_eq!(st.pill(), Pill::Media);

        // Transient Volume preempts without losing Media selection.
        st.volume_until = Some(Instant::now() + Duration::from_secs(2));
        assert_eq!(st.pill(), Pill::Volume);
        st.volume_until = None;
        assert_eq!(st.pill(), Pill::Media);

        // Ending an unrelated activity (Timer) keeps Media selected.
        st.timer = None;
        st.sync_pill_selection();
        assert_eq!(st.pill(), Pill::Media);

        // Ending the selected activity (Media) resets selection back to highest priority (Agents).
        st.track = None;
        st.sync_pill_selection();
        assert_eq!(st.pill_selected, None);
        assert_eq!(st.pill(), Pill::Agents);
    }

    #[test]
    fn pill_providers_respect_config_toggles_and_priority() {
        let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, polish: false });
        st.in_use.microphone.push("zoom.exe".into());
        st.downloads.push(os::downloads::Download { name: "iso.zip".into(), path: "C:\\Downloads\\iso.zip.crdownload".into(), bytes: 1024, total: Some(4096), speed: 512.0, progress: Some(0.25) });
        st.beam_url = Some("http://192.168.1.5:8080/?t=ABC".into());
        assert_eq!(st.persistent_activities(), vec![Pill::Call, Pill::Download, Pill::Transfer]);
        assert_eq!(st.pill(), Pill::Call);

        st.cfg.pill.calls = false;
        assert_eq!(st.persistent_activities(), vec![Pill::Download, Pill::Transfer]);
        assert_eq!(st.pill(), Pill::Download);

        st.cfg.pill.downloads = false;
        assert_eq!(st.persistent_activities(), vec![Pill::Transfer]);
        assert_eq!(st.pill(), Pill::Transfer);
    }

    #[test]
    fn transient_os_focus_assist_does_not_overwrite_persisted_dnd() {
        use os::notify::{FocusLevel, FocusSync};
        let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, polish: false });
        assert!(!st.cfg.alerts.do_not_disturb);
        assert!(!st.dnd_active());

        // OS enables Focus Assist (e.g. Game Mode): runtime DND becomes true, config stays false.
        assert!(!st.apply_focus_assist(FocusSync::Synced(FocusLevel::PriorityOnly), true));
        assert!(st.dnd_active());
        assert!(!st.cfg.alerts.do_not_disturb);

        // OS disables Focus Assist when Game Mode ends: runtime DND returns to false.
        assert!(!st.apply_focus_assist(FocusSync::Synced(FocusLevel::Off), true));
        assert!(!st.dnd_active());
        assert_eq!(st.focus_override, None);
        assert!(!st.cfg.alerts.do_not_disturb);

        // Startup with persisted DND = true while Windows Focus Assist is Off requests push-sync.
        st.cfg.alerts.do_not_disturb = true;
        assert!(st.apply_focus_assist(FocusSync::Synced(FocusLevel::Off), false));
        assert!(st.dnd_active());
        assert!(st.cfg.alerts.do_not_disturb);

        // External Windows toggle turning Focus Assist Off updates runtime without mutating config.
        assert!(!st.apply_focus_assist(FocusSync::Synced(FocusLevel::Off), true));
        assert!(!st.dnd_active());
        assert!(st.cfg.alerts.do_not_disturb);
    }
}
