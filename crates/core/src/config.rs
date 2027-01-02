//! Settings. One TOML file; anything missing or wrong falls back to its default.
use crate::color::{Color, Material};
use crate::feeds::Town;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

macro_rules! choice {
    ($(#[$m:meta])* $n:ident { $($v:ident),+ }) => {
        $(#[$m])*
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(rename_all = "kebab-case")]
        pub enum $n { #[default] $($v),+ }
        impl $n { pub const ALL: &'static [$n] = &[$($n::$v),+]; }
    };
}

choice!(Edge { Bottom, Top });
choice!(
    /// When the bar leaves by itself.
    Hide { Never, Covered, Always }
);
choice!(
    /// Which limit of an account stands for all of them.
    Number { Fullest, Session, Week }
);
choice!(
    /// What the numbers and rings of the AI limits stand for.
    Count { Left, Used }
);
choice!(
    /// How much of the AI limits the bar shows: only rings, one inside the other, or also words.
    Detail { Rings, Numbers, Names }
);
choice!(
    /// Which news of the agents in T3 Code the pill tells: none, only when one cannot go on alone, or also when one is done.
    Agents { Off, Needed, All }
);
choice!(
    /// Which Windows Focus Assist level Soul activates when Quiet or Focus mode is on.
    FocusProfile { PriorityOnly, AlarmsOnly }
);
choice!(
    /// Where an AI account is shown.
    Seat { Bar, Panel, Hidden }
);
choice!(Glass { Live, Wallpaper, Solid });
choice!(Theme { Dark, Light, Auto });
choice!(MotionStyle { Springy, Calm });
choice!(MotionSpeed { Normal, Relaxed, Snappy });
choice!(Clock { Auto, H24, H12 });
choice!(Units { Celsius, Fahrenheit });
choice!(Lang { Auto, En, Pl });
choice!(Size { Normal, Small, Large, Larger });
choice!(
    /// Visual style of the live audio visualizer in the media pill.
    WaveStyle { Bars, Wave, Pulse, Minimal }
);
choice!(
    /// Active profile preset for quick environment switching.
    Profile { Default, Work, Gaming, Chill }
);
choice!(
    /// Size tier for a pinned card on the Win+W Glass Widgets Board.
    WidgetSize { Compact, Wide, Large }
);

impl Size {
    pub fn factor(self) -> f32 {
        match self {
            Size::Small => 0.88,
            Size::Normal => 1.0,
            Size::Large => 1.14,
            Size::Larger => 1.3,
        }
    }
}

impl Engine {
    pub fn url(self, q: &str) -> String {
        let base = match self {
            Engine::Google => "https://www.google.com/search?q=",
            Engine::DuckDuckGo => "https://duckduckgo.com/?q=",
            Engine::Bing => "https://www.bing.com/search?q=",
            Engine::Brave => "https://search.brave.com/search?q=",
        };
        format!("{base}{}", crate::search::encode(q))
    }
    pub fn name(self) -> &'static str {
        match self {
            Engine::Google => "Google",
            Engine::DuckDuckGo => "DuckDuckGo",
            Engine::Bing => "Bing",
            Engine::Brave => "Brave",
        }
    }
}

choice!(Engine { Google, DuckDuckGo, Bing, Brave });

#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Island {
    Status,
    Pill,
    Apps,
    Memory,
    Cpu,
    Gpu,
    Disk,
    Network,
    Ai,
    Hearth,
    Sports,
    Github,
    ScreenTime,
    Wallpaper,
    Board,
    /// Any built-in, custom, or multi-instance widget pinned directly onto the floating bar (`"card:<id>"` or `"card:<id>#<instance_id>"`).
    Card(String),
}

impl Serialize for Island {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let name: std::borrow::Cow<'static, str> = match self {
            Island::Status => "status".into(),
            Island::Pill => "pill".into(),
            Island::Apps => "apps".into(),
            Island::Memory => "memory".into(),
            Island::Cpu => "cpu".into(),
            Island::Gpu => "gpu".into(),
            Island::Disk => "disk".into(),
            Island::Network => "network".into(),
            Island::Ai => "ai".into(),
            Island::Hearth => "hearth".into(),
            Island::Sports => "sports".into(),
            Island::Github => "github".into(),
            Island::ScreenTime => "screen-time".into(),
            Island::Wallpaper => "wallpaper".into(),
            Island::Board => "board".into(),
            Island::Card(id) => format!("card:{id}").into(),
        };
        s.serialize_str(&name)
    }
}

impl Island {
    /// Parse a serialized island name, migrating merged legacy widget cards cleanly.
    pub fn parse_migrated(raw: &str) -> Option<Self> {
        match raw {
            "status" => Some(Island::Status),
            "pill" => Some(Island::Pill),
            "apps" => Some(Island::Apps),
            "memory" => Some(Island::Memory),
            "cpu" => Some(Island::Cpu),
            "gpu" => Some(Island::Gpu),
            "disk" => Some(Island::Disk),
            "network" => Some(Island::Network),
            "ai" => Some(Island::Ai),
            "hearth" => Some(Island::Hearth),
            "sports" => Some(Island::Sports),
            "github" => Some(Island::Github),
            "screen-time" => Some(Island::ScreenTime),
            "wallpaper" => Some(Island::Wallpaper),
            "board" => Some(Island::Board),
            "card:startup" => Some(Island::Card("updates".into())),
            "card:workspaces" => Some(Island::Card("window-rescue".into())),
            "card:recycle-bin" | "card:usb-eject" => Some(Island::Disk),
            s if s.starts_with("card:") => {
                let card = &s[5..];
                let (base, inst) = crate::widgets::parse_card_id(card);
                let valid_inst = inst.is_none_or(crate::custom_widgets::is_valid_slug);
                if !valid_inst {
                    return None;
                }
                if crate::widgets::find(base).is_some() || crate::custom_widgets::is_valid_custom_id(base) {
                    Some(Island::Card(card.to_string()))
                } else {
                    None
                }
            }
            _ => None,
        }
    }
}

impl<'de> Deserialize<'de> for Island {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(d)?;
        Island::parse_migrated(&raw).ok_or_else(|| serde::de::Error::custom("unknown island"))
    }
}

/// Deserialize `bar.order` leniently so a single removed or unknown card ID never wipes the user's bar layout.
fn deserialize_order<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<Island>, D::Error> {
    let raw = Vec::<String>::deserialize(d)?;
    Ok(raw.iter().filter_map(|s| Island::parse_migrated(s)).collect())
}

impl Island {
    pub const ALL: &'static [Island] = &[
        Island::Status,
        Island::Pill,
        Island::Apps,
        Island::Memory,
        Island::Cpu,
        Island::Gpu,
        Island::Disk,
        Island::Network,
        Island::Ai,
        Island::Hearth,
        Island::Sports,
        Island::Github,
        Island::ScreenTime,
        Island::Wallpaper,
        Island::Board,
    ];
    /// The pill and the apps are the bar itself; the rest can be switched off.
    pub fn fixed(&self) -> bool {
        matches!(self, Island::Pill | Island::Apps | Island::Status)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub general: General,
    pub look: Look,
    pub bar: Bar,
    pub home: Home,
    pub weather: WeatherCfg,
    pub search: SearchCfg,
    pub alerts: Alerts,
    pub games: Games,
    pub feeds: Feeds,
    pub ai: Ai,
    pub board: BoardCfg,
    pub quick: QuickCfg,
    pub tweaks: TweaksCfg,
}

/// Pinned card on the Win+W Glass Widgets Board.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PinnedWidget {
    pub id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub instance_id: String,
    pub size: WidgetSize,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub settings: BTreeMap<String, String>,
}
impl Default for PinnedWidget {
    fn default() -> Self {
        Self { id: String::new(), instance_id: String::new(), size: WidgetSize::Compact, settings: BTreeMap::new() }
    }
}
impl PinnedWidget {
    pub fn new(id: impl Into<String>, instance_id: impl Into<String>, size: WidgetSize) -> Self {
        Self { id: id.into(), instance_id: instance_id.into(), size, settings: BTreeMap::new() }
    }
}

/// Generate a unique deterministic `instance_id` for a widget ID given existing pinned widgets.
pub fn next_instance_id(widgets: &[PinnedWidget], widget_id: &str) -> String {
    let used: std::collections::HashSet<&str> = widgets.iter().map(|w| w.instance_id.as_str()).filter(|s| !s.is_empty()).collect();
    let slug = widget_id.strip_prefix(crate::custom_widgets::CUSTOM_PREFIX).unwrap_or(widget_id);
    for n in 1usize.. {
        let cand = format!("{slug}-{n}");
        if !used.contains(cand.as_str()) {
            return cand;
        }
    }
    format!("{slug}-1")
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BoardCfg {
    pub widgets: Vec<PinnedWidget>,
    /// Opt-in gate allowing custom TOML widgets with `source.type = "command"` to execute local commands.
    pub allow_command_widgets: bool,
    pub win_w: bool,
    pub win_n: bool,
    pub win_x: bool,
    pub snap_keys: bool,
    pub mic_key: bool,
    pub picker_key: bool,
    /// Spacebar QuickLook preview on selected File Explorer items.
    pub space_peek: bool,
    /// Win+Shift+V strips formatting and pastes plain text anywhere.
    pub plain_paste_key: bool,
    /// Win+Shift+D opens the floating Drop Shelf.
    pub shelf_key: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TweaksCfg {
    /// Automatically restore window layouts after monitor sleep/wake or KVM reconnect.
    pub auto_rescue: bool,
    /// Guarded Windows tweaks (id -> desired enabled state) watched for Windows Update drift.
    pub guarded: BTreeMap<String, bool>,
}
impl Default for TweaksCfg {
    fn default() -> Self {
        Self { auto_rescue: true, guarded: BTreeMap::new() }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct QuickCfg {
    /// Ordered tile keys shown in Quick Settings (8 tiles).
    pub tiles: Vec<String>,
    pub profile: Profile,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct General {
    pub language: Lang,
    pub name: String,
    pub size: Size,
    pub replace_taskbar: bool,
    pub win_key: bool,
    pub alt_tab: bool,
    pub media_keys: bool,
    /// Win+V opens our list of copied things.
    pub clips_key: bool,
    pub clock: Clock,
    pub week_starts_monday: bool,
    pub welcomed: bool,
    /// Ask GitHub for new versions.
    pub updates: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    pub theme: Theme,
    pub glass: Glass,
    /// Hand-curated material preset tuning tint, saturation, micro-grain, and specular rim.
    pub material: Material,
    /// 0.3 (clear) – 0.95 (nearly solid).
    pub tint: f32,
    /// `#rrggbb`; empty follows the wallpaper.
    pub accent: String,
    /// Ambient coloured backglow behind every floating island and panel.
    pub glow: bool,
    /// Custom `#rrggbb` backglow colour; empty follows the active accent colour.
    pub glow_color: String,
    /// Backglow intensity (0.15 – 1.0).
    pub glow_strength: f32,
    pub font: String,
    pub style: MotionStyle,
    pub speed: MotionSpeed,
    pub marquee: bool,
    pub album_colour: bool,
    /// Audio visualizer style in the media pill.
    pub wave_style: WaveStyle,
    /// Subtle progress underline along the pill for timers, media, and downloads.
    pub pill_progress: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Bar {
    pub edge: Edge,
    /// Continuous bar scale multiplier (0.65 – 1.30).
    pub scale: f32,
    #[serde(deserialize_with = "deserialize_order")]
    pub order: Vec<Island>,
    pub all_screens: bool,
    pub hide: Hide,
    /// Only while the bar never hides.
    pub reserve_space: bool,
    /// Full-width themed backdrop strip behind the floating islands.
    pub backdrop: bool,
    pub magnify: bool,
    pub labels: bool,
    /// Open islands and pills on hover (folds back when the pointer leaves).
    pub hover_open: bool,
    /// App ids. `None` until the first change: then the taskbar's own pins are used.
    pub pins: Option<Vec<String>>,
    pub hidden_apps: Vec<String>,
    /// Stable identities of tray icons pinned directly onto the floating bar.
    pub pinned_tray: Vec<String>,
    /// Stable identities of tray icons hidden from both the bar and Quick Settings.
    pub hidden_tray: Vec<String>,
    pub icons: BTreeMap<String, String>,
    pub start_pins: Option<Vec<String>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Home {
    pub media: bool,
    pub timer: bool,
    pub stash: bool,
    pub todo: bool,
    pub notifications: bool,
    pub calendar: bool,
    pub focus_minutes: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WeatherCfg {
    pub town: Option<Town>,
    pub units: Units,
    /// Show wind speed next to the temperature on the bar (great for disc golf / outdoor sports).
    pub show_wind: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SearchCfg {
    pub engine: Engine,
    pub files: bool,
    pub recent: bool,
    /// Every app below the pins in Start; without it the search still finds them.
    pub all_apps: bool,
    /// User-defined web search bangs: keyword -> URL template (with `{}` or query appended).
    pub bangs: BTreeMap<String, String>,
    /// Extra folders or drives to index and search (in addition to default user profile folders).
    pub roots: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Alerts {
    pub do_not_disturb: bool,
    /// Windows Focus Assist profile used when Do not disturb or Focus mode is active.
    pub focus_profile: FocusProfile,
    pub in_pill: bool,
    pub codes: bool,
    /// Remove the underlying Windows notification right after capturing a login code (keeps Action Center spotless).
    pub clear_code_toast: bool,
    pub seconds: u32,
    pub agents: Agents,
    /// Watch local Antigravity agent sessions.
    pub antigravity: bool,
    /// Screenshots wait in the pill for a moment, to be dragged somewhere.
    pub shots: bool,
    pub muted: Vec<String>,
    /// Executable stems that automatically silence non-urgent toasts while focused (e.g. zoom, obs64).
    pub auto_quiet: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Games {
    pub step_aside: bool,
    pub exes: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Feeds {
    pub github: String,
    pub calendars: Vec<String>,
    pub clipboard: bool,
    /// Optional NFL team abbreviation (legacy single-team field; migrated into `sports_teams`).
    pub nfl_team: String,
    /// Comma-separated teams across NFL/NBA/MLB/NHL, e.g. `"nfl:DAL, nba:DAL, mlb:TEX"`.
    pub sports_teams: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ai {
    /// Read what T3 Code knows.
    pub t3: bool,
    pub codex: bool,
    /// Read Gemini limits from `gemini-limits.json` in the data folder.
    pub gemini: bool,
    /// Files and https addresses with numbers of one's own.
    pub sources: Vec<String>,
    pub number: Number,
    pub count: Count,
    pub detail: Detail,
    pub warn: bool,
    /// By account. For the others see `usage::seats`.
    pub accounts: BTreeMap<String, Seat>,
}

impl Default for General {
    fn default() -> Self {
        Self {
            language: Lang::Auto,
            name: String::new(),
            size: Size::Normal,
            replace_taskbar: true,
            win_key: true,
            alt_tab: true,
            media_keys: true,
            clips_key: true,
            clock: Clock::Auto,
            week_starts_monday: true,
            welcomed: false,
            updates: true,
        }
    }
}
impl Default for Look {
    fn default() -> Self {
        Self {
            theme: Theme::Auto,
            glass: Glass::Live,
            material: Material::Adaptive,
            tint: 0.62,
            accent: String::new(),
            glow: false,
            glow_color: String::new(),
            glow_strength: 0.55,
            font: String::new(),
            style: MotionStyle::Springy,
            speed: MotionSpeed::Normal,
            marquee: true,
            album_colour: true,
            wave_style: WaveStyle::Bars,
            pill_progress: true,
        }
    }
}
impl Default for Bar {
    fn default() -> Self {
        use Island::*;
        Self {
            edge: Edge::Bottom,
            scale: 1.0,
            order: vec![Disk, Memory, Cpu, Gpu, Status, Pill, Apps, Ai, Hearth, Board],
            all_screens: true,
            hide: Hide::Never,
            reserve_space: true,
            backdrop: false,
            magnify: true,
            labels: true,
            hover_open: true,
            pins: None,
            hidden_apps: vec![],
            pinned_tray: vec![],
            hidden_tray: vec![],
            icons: BTreeMap::new(),
            start_pins: None,
        }
    }
}
impl Default for Home {
    fn default() -> Self {
        Self { media: true, timer: true, stash: true, todo: true, notifications: true, calendar: true, focus_minutes: 25 }
    }
}
impl Default for WeatherCfg {
    fn default() -> Self {
        Self { town: None, units: Units::Celsius, show_wind: true }
    }
}
impl Default for SearchCfg {
    fn default() -> Self {
        Self { engine: Engine::Google, files: true, recent: true, all_apps: true, bangs: BTreeMap::new(), roots: vec![] }
    }
}
impl Default for Alerts {
    fn default() -> Self {
        Self {
            do_not_disturb: false,
            focus_profile: FocusProfile::PriorityOnly,
            in_pill: true,
            codes: true,
            clear_code_toast: true,
            seconds: 6,
            agents: Agents::Off,
            antigravity: true,
            shots: true,
            muted: vec![],
            auto_quiet: vec!["zoom".into(), "ms-teams".into(), "obs64".into()],
        }
    }
}
impl Default for Games {
    fn default() -> Self {
        Self { step_aside: true, exes: vec![] }
    }
}
impl Default for Feeds {
    fn default() -> Self {
        Self { github: String::new(), calendars: vec![], clipboard: true, nfl_team: String::new(), sports_teams: String::new() }
    }
}
impl Default for BoardCfg {
    fn default() -> Self {
        let p = |id: &str, size: WidgetSize| PinnedWidget::new(id, format!("{id}-1"), size);
        Self {
            widgets: vec![
                p("clock", WidgetSize::Compact),
                p("weather", WidgetSize::Wide),
                p("hearth", WidgetSize::Large),
                p("media", WidgetSize::Wide),
                p("cpu", WidgetSize::Compact),
                p("gpu", WidgetSize::Compact),
                p("memory", WidgetSize::Compact),
                p("quick-toggles", WidgetSize::Wide),
                p("ai-limits", WidgetSize::Wide),
                p("todo", WidgetSize::Wide),
                p("scratchpad", WidgetSize::Wide),
                p("dev-ports", WidgetSize::Compact),
            ],
            allow_command_widgets: false,
            win_w: true,
            win_n: true,
            win_x: true,
            snap_keys: true,
            mic_key: true,
            picker_key: true,
            space_peek: true,
            plain_paste_key: true,
            shelf_key: true,
        }
    }
}
impl Default for QuickCfg {
    fn default() -> Self {
        Self { tiles: ["quiet", "focus", "theme", "mic", "caffeine", "night", "display", "picker"].into_iter().map(String::from).collect(), profile: Profile::Default }
    }
}

impl Default for Ai {
    fn default() -> Self {
        Self { t3: true, codex: true, gemini: true, sources: vec![], number: Number::Fullest, count: Count::Left, detail: Detail::Rings, warn: true, accounts: BTreeMap::new() }
    }
}
impl Ai {
    /// What to show for a limit of which this share, 0–1, is used.
    pub fn shown(&self, used: f32) -> f32 {
        match self.count {
            Count::Left => 1.0 - used,
            Count::Used => used,
        }
    }
}
impl Config {
    /// One bad value must not throw away the whole file, so each section is read on its own.
    pub fn parse(text: &str) -> Config {
        let Ok(t) = text.parse::<toml::Table>() else { return Config::default() };
        fn section<T: for<'a> Deserialize<'a> + Default + Serialize>(t: &toml::Table, k: &str) -> T {
            let Some(v) = t.get(k) else { return T::default() };
            if let Ok(x) = v.clone().try_into() {
                return x;
            }
            // Drop the keys that do not parse, keep the rest.
            let mut good = toml::Table::new();
            for (key, val) in v.as_table().into_iter().flatten() {
                let mut one = toml::Table::new();
                one.insert(key.clone(), val.clone());
                if toml::Value::Table(one).try_into::<T>().is_ok() {
                    good.insert(key.clone(), val.clone());
                }
            }
            toml::Value::Table(good).try_into().unwrap_or_default()
        }
        let mut c = Config {
            general: section(&t, "general"),
            look: section(&t, "look"),
            bar: section(&t, "bar"),
            home: section(&t, "home"),
            weather: section(&t, "weather"),
            search: section(&t, "search"),
            alerts: section(&t, "alerts"),
            games: section(&t, "games"),
            feeds: section(&t, "feeds"),
            ai: section(&t, "ai"),
            board: section(&t, "board"),
            quick: section(&t, "quick"),
            tweaks: section(&t, "tweaks"),
        };
        c.repair();
        c
    }
    pub fn repair(&mut self) {
        let mut seen = std::collections::HashSet::new();
        self.bar.order.retain(|i| seen.insert(i.clone()));
        for (must, at) in [(Island::Pill, self.bar.order.len() / 2), (Island::Status, 0), (Island::Apps, usize::MAX)] {
            if !self.bar.order.contains(&must) {
                self.bar.order.insert(at.min(self.bar.order.len()), must);
            }
        }
        // Unify legacy `general.size` into `bar.scale` cleanly once, preventing double scaling.
        if !self.bar.scale.is_finite() {
            self.bar.scale = 1.0;
        }
        if (self.bar.scale - 1.0).abs() < 0.001 && self.general.size != Size::Normal {
            self.bar.scale = self.general.size.factor();
        }
        self.general.size = Size::Normal;
        self.bar.scale = self.bar.scale.clamp(0.70, 1.35);
        // Migrate legacy single NFL team into `sports_teams`.
        if self.feeds.sports_teams.trim().is_empty() && !self.feeds.nfl_team.trim().is_empty() {
            self.feeds.sports_teams = format!("nfl:{}", self.feeds.nfl_team.trim().to_ascii_uppercase());
        }
        self.look.tint = if self.look.tint.is_finite() { self.look.tint.clamp(0.3, 0.95) } else { 0.62 };
        if !self.look.accent.is_empty() && Color::parse(&self.look.accent).is_none() {
            self.look.accent.clear();
        }
        self.look.glow_strength = if self.look.glow_strength.is_finite() { self.look.glow_strength.clamp(0.15, 1.0) } else { 0.55 };
        if !self.look.glow_color.is_empty() {
            match Color::parse(&self.look.glow_color) {
                Some(col) => self.look.glow_color = col.hex(),
                None => self.look.glow_color.clear(),
            }
        }
        self.alerts.seconds = self.alerts.seconds.clamp(2, 60);
        self.home.focus_minutes = self.home.focus_minutes.clamp(1, 240);
        if self.quick.tiles.is_empty() {
            self.quick.tiles = QuickCfg::default().tiles;
        }
        // Migrate merged legacy board widgets, keep valid built-in & custom widgets,
        // allow multiple instances of the same widget ID, and assign deterministic instance_ids.
        let mut migrated_disks = false;
        let mut kept = Vec::with_capacity(self.board.widgets.len());
        for mut w in std::mem::take(&mut self.board.widgets) {
            let legacy_disk = matches!(w.id.as_str(), "recycle-bin" | "usb-eject");
            match w.id.as_str() {
                "startup" => w.id = "updates".into(),
                "workspaces" => w.id = "window-rescue".into(),
                "recycle-bin" | "usb-eject" => w.id = "disks".into(),
                _ => {}
            }
            let valid = crate::widgets::find(&w.id).is_some() || crate::custom_widgets::is_valid_custom_id(&w.id);
            if !valid {
                continue;
            }
            if legacy_disk && w.instance_id.is_empty() {
                if migrated_disks {
                    continue;
                }
                migrated_disks = true;
            }
            kept.push(w);
        }
        let mut used_instances = std::collections::HashSet::new();
        for w in &mut kept {
            if !w.instance_id.is_empty() && used_instances.insert(w.instance_id.clone()) {
                continue;
            }
            let slug = w.id.strip_prefix(crate::custom_widgets::CUSTOM_PREFIX).unwrap_or(&w.id);
            let mut n = 1usize;
            loop {
                let cand = format!("{slug}-{n}");
                if used_instances.insert(cand.clone()) {
                    w.instance_id = cand;
                    break;
                }
                n += 1;
            }
        }
        self.board.widgets = kept;
    }
    pub fn load(path: &Path) -> Config {
        let Some(t) = crate::store::read(path) else { return Config::default() };
        if t.parse::<toml::Table>().is_err() {
            // A slip made by hand would otherwise be lost for good with the next change.
            let _ = std::fs::copy(path, path.with_extension("broken.toml"));
        }
        Config::parse(&t)
    }
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let text = toml::to_string_pretty(self).map_err(std::io::Error::other)?;
        crate::store::write_atomic(path, text.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn round_trip() {
        let mut c = Config::default();
        c.bar.icons.insert("app".into(), "C:\\x.png".into());
        c.weather.town = Some(Town { name: "Łódź".into(), region: "PL".into(), lat: 51.7, lon: 19.4 });
        c.bar.pins = Some(vec!["a".into()]);
        c.look.material = Material::Obsidian;
        c.look.wave_style = WaveStyle::Pulse;
        c.look.glow = true;
        c.look.glow_color = "#ff55aa".into();
        c.look.glow_strength = 0.72;
        c.bar.scale = 1.15;
        c.quick.profile = Profile::Gaming;
        c.alerts.auto_quiet = vec!["zoom".into(), "obs64".into()];
        c.search.bangs.insert("mdn".into(), "https://developer.mozilla.org/search?q={}".into());
        c.feeds.sports_teams = "nfl:DAL, nba:DAL".into();
        c.bar.order.push(Island::Card("audio-mixer".into()));
        c.bar.order.push(Island::Card("beam".into()));
        c.bar.order.push(Island::Card("custom:ci-status".into()));
        c.bar.pinned_tray = vec!["guid:50487227000000000000000000000000".into(), "exe:c:\\vpn\\app.exe:1".into()];
        c.bar.hidden_tray = vec!["exe:c:\\noisy\\helper.exe:2".into()];
        c.search.roots = vec![r"D:\Projects".into(), r"E:\Archive".into()];
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
    }
    #[test]
    fn one_bad_value_costs_one_value() {
        let c = Config::parse("[look]\ntint = \"lots\"\nglass = \"solid\"\n[general]\nname = \"Ola\"\nsize = \"gigantic\"\n[bar]\norder = [\"cpu\", \"cpu\"]\n");
        assert_eq!((c.look.glass, c.look.tint, c.general.name.as_str(), c.general.size), (Glass::Solid, 0.62, "Ola", Size::Normal));
        for must in [Island::Pill, Island::Apps, Island::Status] {
            assert_eq!(c.bar.order.iter().filter(|i| **i == must).count(), 1);
        }
        assert_eq!(Config::parse("not toml ["), Config::default());
    }
    #[test]
    fn limits_count_down_unless_told_otherwise() {
        let ai = |s: &str| Config::parse(s).ai;
        assert_eq!((ai("").shown(0.25), ai("[ai]\ncount = \"used\"\n").shown(0.25)), (0.75, 0.25));
    }
    #[test]
    fn a_broken_file_is_kept() {
        let p = std::env::temp_dir().join(format!("soul-{}.toml", std::process::id()));
        std::fs::write(&p, "[look\ntint = 0.5").unwrap();
        assert_eq!(Config::load(&p), Config::default());
        let copy = p.with_extension("broken.toml");
        assert_eq!(std::fs::read_to_string(&copy).unwrap(), "[look\ntint = 0.5");
        let _ = (std::fs::remove_file(p), std::fs::remove_file(copy));
    }
    #[test]
    fn values_are_clamped() {
        let c = Config::parse("[look]\ntint = 9.0\naccent = \"red\"\n[alerts]\nseconds = 0\n");
        assert_eq!((c.look.tint, c.look.accent.as_str(), c.alerts.seconds), (0.95, "", 2));
    }
    #[test]
    fn removed_bar_and_board_widgets_migrate_without_reset() {
        let toml = r#"
[bar]
order = ["status", "pill", "apps", "hearth", "card:habits", "card:startup", "card:workspaces", "card:recycle-bin", "card:beam", "card:nonexistent"]

[board]
widgets = [
  { id = "clock", size = "compact" },
  { id = "habits", size = "wide" },
  { id = "startup", size = "wide" },
  { id = "workspaces", size = "wide" },
  { id = "recycle-bin", size = "compact" },
  { id = "usb-eject", size = "compact" },
  { id = "beam", size = "wide" },
]
"#;
        let c = Config::parse(toml);
        assert_eq!(
            c.bar.order,
            vec![Island::Status, Island::Pill, Island::Apps, Island::Hearth, Island::Card("updates".into()), Island::Card("window-rescue".into()), Island::Disk, Island::Card("beam".into()),]
        );
        let ids: Vec<&str> = c.board.widgets.iter().map(|w| w.id.as_str()).collect();
        assert_eq!(ids, vec!["clock", "updates", "window-rescue", "disks", "beam"]);
        assert_eq!(c.board.widgets[0].instance_id, "clock-1");
    }

    #[test]
    fn multi_instance_and_custom_widgets_round_trip() {
        let toml = r#"
[bar]
order = ["status", "pill", "apps", "card:custom:ci-status", "card:clock#clock-2"]

[board]
widgets = [
  { id = "clock", size = "compact", settings = { label = "Home" } },
  { id = "clock", size = "compact", settings = { label = "Tokyo", tz_offset = "+9" } },
  { id = "custom:ci-status", size = "wide", settings = { repo = "acme/app" } },
]
"#;
        let c = Config::parse(toml);
        assert!(!c.board.allow_command_widgets);
        assert_eq!(c.board.widgets.len(), 3);
        assert_eq!(c.board.widgets[0].instance_id, "clock-1");
        assert_eq!(c.board.widgets[1].instance_id, "clock-2");
        assert_eq!(c.board.widgets[1].settings.get("tz_offset").map(String::as_str), Some("+9"));
        assert_eq!(c.board.widgets[2].id, "custom:ci-status");
        assert_eq!(c.board.widgets[2].instance_id, "ci-status-1");
        assert!(c.bar.order.contains(&Island::Card("custom:ci-status".into())));
        assert!(c.bar.order.contains(&Island::Card("clock#clock-2".into())));
        // Survives full TOML save/reload without deduplication.
        let reloaded = Config::parse(&toml::to_string_pretty(&c).unwrap());
        assert_eq!(reloaded, c);
    }
    #[test]
    fn focus_profile_defaults_and_round_trips() {
        assert_eq!(Config::default().alerts.focus_profile, FocusProfile::PriorityOnly);
        assert_eq!(Config::parse("[alerts]\ndo_not_disturb = true\n").alerts.focus_profile, FocusProfile::PriorityOnly);
        let c = Config::parse("[alerts]\nfocus_profile = \"alarms-only\"\n");
        assert_eq!(c.alerts.focus_profile, FocusProfile::AlarmsOnly);
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()).alerts.focus_profile, FocusProfile::AlarmsOnly);
    }
    #[test]
    fn search_roots_round_trip_and_default_empty() {
        assert!(Config::default().search.roots.is_empty());
        let toml = "[search]\nroots = [\"D:\\\\Work\", \"E:\\\\Media\"]\n";
        let parsed = Config::parse(toml);
        assert_eq!(parsed.search.roots, vec![r"D:\Work", r"E:\Media"]);
        let serialized = toml::to_string_pretty(&parsed).unwrap();
        assert_eq!(Config::parse(&serialized).search.roots, parsed.search.roots);
    }
}
