//! The bar: the islands and the pill at rest.
use crate::state::*;
use crate::ui::*;
use soul_compose::painter::Shared;
use soul_compose::Align;
use soul_core::agents::Phase;
use soul_core::color::{Color, Palette};
use soul_core::config::{Ai, Count, Detail, Island};
use soul_core::date::{countdown, minutes, span, Date};
use soul_core::feeds::Sky;
use soul_core::i18n::{plural, tr, weekday_short};
use soul_core::{rect, Rect};

pub const H: f32 = 40.0;
pub const PILL_H: f32 = 46.0;
/// Width of the bar when docked vertically on the Left or Right edge.
pub const V_W: f32 = 48.0;
pub const SLOT: f32 = 42.0;
const ICON: f32 = 26.0;
/// The sprite of the mark, among those of the apps.
const START: &str = "start:";
/// The picture of a screenshot in the pill.
const SHOT_H: f32 = 34.0;
const SHOT_GAP: f32 = 6.0;
pub const SHOT_ROUND: f32 = 10.0;
pub const CODE_SIZE: (f32, f32) = (400.0, 196.0);

/// Lays things out from left to right. Without a painter it only measures.
struct Flow<'u, 'a, 'p> {
    ui: Option<&'u mut Ui<'a, 'p>>,
    sh: &'u Shared,
    c: Palette,
    x: f32,
    h: f32,
}
impl<'a, 'p> Flow<'_, 'a, 'p> {
    fn add(&mut self, w: f32, f: impl FnOnce(&mut Ui<'a, 'p>, Rect)) {
        let r = rect(self.x, 0.0, w, self.h);
        if let Some(ui) = &mut self.ui {
            f(ui, r);
        }
        self.x += w;
    }
    fn gap(&mut self, w: f32) {
        self.x += w;
    }
    fn text(&mut self, s: &str, size: f32, weight: u16, col: Color) {
        self.sized(s, s, size, weight, col);
    }
    /// Text in the space `like` would take, so that the island does not twitch with every digit.
    fn sized(&mut self, s: &str, like: &str, size: f32, weight: u16, col: Color) {
        let w = self.sh.measure(s, size, weight, None).0.max(self.sh.measure(like, size, weight, None).0).ceil() + 1.0;
        self.add(w, |ui, r| ui.text(s, r, size, weight, col));
    }
    fn icon(&mut self, glyph: char, size: f32, col: Color) {
        self.add(size + 2.0, |ui, r| ui.p.icon(glyph, r, size, col));
    }
}

/// Lays things out top to bottom inside a vertical island. Without a painter it only measures.
struct VFlow<'u, 'a, 'p> {
    ui: Option<&'u mut Ui<'a, 'p>>,
    c: Palette,
    y: f32,
    w: f32,
}
impl<'a, 'p> VFlow<'_, 'a, 'p> {
    fn add(&mut self, h: f32, f: impl FnOnce(&mut Ui<'a, 'p>, Rect)) {
        let r = rect(0.0, self.y, self.w, h);
        if let Some(ui) = &mut self.ui {
            f(ui, r);
        }
        self.y += h;
    }
    fn gap(&mut self, h: f32) {
        self.y += h;
    }
    fn text(&mut self, s: &str, h: f32, size: f32, weight: u16, col: Color) {
        self.add(h, |ui, r| ui.center(s, r.inset(2.0, 0.0), size, weight, col));
    }
    fn icon(&mut self, glyph: char, h: f32, size: f32, col: Color) {
        self.add(h, |ui, r| ui.p.icon(glyph, r, size, col));
    }
}

pub fn size(st: &State, sh: &Shared, ctx: Ctx, i: Island) -> (f32, f32) {
    if st.cfg.bar.edge.vertical() {
        let mut f = VFlow { ui: None, c: st.pal, y: 0.0, w: V_W };
        island_vertical(&mut f, st, ctx, i);
        return (V_W, f.y.ceil().max(V_W));
    }
    let h = if i == Island::Pill { pill_height(st) } else { H };
    let mut f = Flow { ui: None, sh, c: st.pal, x: 0.0, h };
    island(&mut f, st, ctx, i);
    (f.x.ceil(), h)
}
fn pill_height(st: &State) -> f32 {
    match st.pill() {
        Pill::Toast => 62.0,
        _ => PILL_H,
    }
}
pub fn draw(ui: &mut Ui, i: Island) {
    let (st, ctx, c, area) = (ui.st, ui.ctx, ui.c, ui.p.area());
    let sh = ui.p.shared();
    if let Some(whole) = whole(st, i) {
        let a = ui.p.area();
        let s = ui.spot(a, &whole.0, (a.w.min(a.h) / 2.0).min(24.0), whole.1);
        s.alt = if i.fixed() { Act::Open(What::Menu(Menu::Bar)) } else { Act::Open(What::Menu(Menu::BarIsland(i))) };
        s.detail = detail(st, i);
        s.take = st.shot.map(|s| s.id).filter(|_| i == Island::Pill && st.pill() == Pill::Shot);
        // Without words on it, it says them when pointed at.
        s.tip = if matches!(i, Island::Card(_)) || (i == Island::Ai && st.cfg.ai.detail == Detail::Rings) {
            if !s.detail.is_empty() {
                Some(s.detail.clone())
            } else if st.cfg.bar.edge.vertical() {
                Some(whole.0.clone())
            } else {
                None
            }
        } else if st.cfg.bar.edge.vertical() {
            Some(if s.detail.is_empty() { whole.0.clone() } else { format!("{}: {}", whole.0, s.detail) })
        } else {
            None
        };
    }
    if st.cfg.bar.edge.vertical() {
        island_vertical(&mut VFlow { ui: Some(ui), c, y: 0.0, w: area.w }, st, ctx, i);
    } else {
        island(&mut Flow { ui: Some(ui), sh, c, x: 0.0, h: area.h }, st, ctx, i);
    }
}

/// What an island says, in words.
fn detail(st: &State, i: Island) -> String {
    let s = &st.stats;
    match i {
        Island::Memory if s.mem_total > 0 => format!("{}, {}", percent(s.mem_used as f32 / s.mem_total as f32), bytes(s.mem_used)),
        Island::Cpu => percent(s.cpu),
        Island::Gpu => {
            if s.vram_total > 0 {
                format!("{}, {} / {}", percent(s.gpu), bytes(s.vram_used), bytes(s.vram_total))
            } else {
                percent(s.gpu)
            }
        }
        Island::Disk => s.disks.first().map_or(String::new(), |d| format!("{}: {} {}", d.letter, bytes(d.free), tr("free"))),
        Island::Network => format!("{} {}, {} {}", tr("Download"), speed(s.down), tr("Upload"), speed(s.up)),
        Island::Sports => st.game.as_ref().map_or_else(String::new, |g| format!("{} · {}", g.matchup, g.status)),
        Island::Hearth => st.hearth.as_ref().map_or_else(String::new, |h| h.dinner.clone()),
        Island::Ai => {
            let all: Vec<_> = on_bar(st).map(|(p, w)| format!("{} {}", p.name, percent(st.cfg.ai.shown(w.used / 100.0)))).collect();
            let what = if st.cfg.ai.count == Count::Left && !all.is_empty() { format!("{} ", tr("Left:")) } else { String::new() };
            what + &all.join(", ")
        }
        Island::ScreenTime => span(st.screen.total(Date::of(st.now))),
        Island::Card("chat") => {
            let n = st.visible_chat_threads().len();
            if n > 0 {
                format!("Messenger ({n})")
            } else {
                "Messenger".into()
            }
        }
        Island::Card(id) => card_detail(st, id),
        _ => String::new(),
    }
}

/// Active operational quick toggles (Quiet, Focus, Mic mute, Keep awake, Night light).
fn active_quick_toggles(st: &State) -> Vec<&'static str> {
    let mut on = Vec::with_capacity(5);
    if st.dnd_active() {
        on.push(tr("Quiet"));
    }
    if st.timer.as_ref().is_some_and(|t| t.focus) {
        on.push(tr("Focus"));
    }
    if st.sound.mic_muted {
        on.push(tr("Mic mute"));
    }
    if st.keep_awake.is_some() {
        on.push(tr("Keep awake"));
    }
    if st.night_light == Some(true) {
        on.push(tr("Night light"));
    }
    on
}

/// Descriptive live tooltip and accessibility detail for any catalog bar pill.
fn card_detail(st: &State, id: &'static str) -> String {
    match id {
        "audio-mixer" => {
            let dev = st.sound.devices.iter().find(|d| d.id == st.sound.device).map_or(tr("Sound"), |d| d.name.as_str());
            let vol = if st.sound.muted { tr("Muted").to_string() } else { percent(st.sound.volume) };
            let apps = st.sound.sessions.len();
            if apps > 0 {
                format!("{dev} · {vol} · {apps} {}", tr("Apps"))
            } else {
                format!("{dev} · {vol}")
            }
        }
        "beam" => {
            if st.beam_url.is_some() {
                format!("{} · {} · PIN {} · {} {}", tr("Soul Beam"), tr("Live"), st.beam_token, st.beam_received.len(), tr("received"))
            } else {
                format!("{} · {}", tr("Soul Beam"), tr("Off"))
            }
        }
        "drop-shelf" => {
            let n = st.shelf.items.len();
            if n > 0 {
                format!("{} · {n} {}", tr("Drop Shelf"), tr("items"))
            } else {
                format!("{} · {}", tr("Drop Shelf"), tr("Empty"))
            }
        }
        "totp" => {
            let unix = soul_platform::util::now().max(0) as u64;
            if let Some(acc) = st.totp_accounts.first() {
                if let Some((code, rem)) = acc.code_at(unix) {
                    return format!("{} · {} · {} ({rem}s)", tr("2FA Vault"), acc.display_name(), spaced(&code));
                }
                format!("{} · {}", tr("2FA Vault"), st.totp_accounts.len())
            } else {
                format!("{} · {}", tr("2FA Vault"), tr("No 2FA accounts yet"))
            }
        }
        "updates" => {
            let n = st.app_updates.len();
            if st.updates_busy {
                format!("{} · {}", tr("Updates & Startup"), tr("Scanning…"))
            } else if n > 0 {
                format!("{} · {n} {}", tr("Updates & Startup"), tr("updates available"))
            } else {
                format!("{} · {}", tr("Updates & Startup"), tr("Up to date"))
            }
        }
        "tweaks" => {
            let drift = st.tweaks_drifted.len();
            let on_n = st.tweaks.iter().filter(|t| t.enabled).count();
            if drift > 0 {
                format!("{} · {drift} {}", tr("Annoyance Shield"), tr("drifted"))
            } else if !st.tweaks.is_empty() {
                format!("{} · {on_n}/{}", tr("Annoyance Shield"), st.tweaks.len())
            } else {
                format!("{} · {}", tr("Annoyance Shield"), tr("Up to date"))
            }
        }
        "soundscape" => format!("{} · {}", tr("Soundscape"), tr(st.ambient.label())),
        "display" => {
            let sel = st.display_idx.min(st.displays.len().saturating_sub(1));
            if let Some(d) = st.displays.get(sel) {
                let mut parts = vec![format!("{} · {}×{} · {} Hz", d.name, d.width, d.height, d.hz)];
                if d.hdr_enabled {
                    parts.push("HDR".into());
                }
                if st.night_light == Some(true) {
                    parts.push(tr("Night light").into());
                }
                parts.join(" · ")
            } else if st.night_light == Some(true) {
                format!("{} · {}", tr("Display & HDR"), tr("Night light"))
            } else {
                format!("{} · {}", tr("Display & HDR"), tr("No displays found"))
            }
        }
        "color-studio" => {
            if let Some(hex) = st.vault.colors.colors.first() {
                format!("{} · {hex} ({})", tr("Color studio"), st.vault.colors.colors.len())
            } else {
                format!("{} · {}", tr("Color studio"), tr("Empty"))
            }
        }
        "pomodoro" => {
            if let Some(t) = &st.timer {
                let left = soul_core::date::exact(t.left().as_secs() as i64);
                let kind = if t.focus { tr("Focus") } else { tr("Timer") };
                if t.paused.is_some() {
                    format!("{kind} · {left} ({})", tr("Paused"))
                } else {
                    format!("{kind} · {left}")
                }
            } else {
                format!("{} · {} {}/4", tr("Focus"), tr("Round"), st.pomo_round.max(1))
            }
        }
        "weather" => {
            if let Some(w) = &st.weather {
                format!("{} · {}", degrees(st, w.temp), wind_speed(st, w.wind))
            } else {
                format!("{} · {}", tr("Weather"), tr("No location set"))
            }
        }
        "clipboard" => format!("{} · {} {}", tr("Clipboard"), st.stash.items.len(), tr("items")),
        "desktops" => {
            let cur = st.desktops.current + 1;
            let total = st.desktops.count.max(1);
            if let Some(name) = st.desktops.names.get(st.desktops.current).filter(|n| !n.is_empty()) {
                format!("{} · {cur}/{total} · {name}", tr("Virtual desktops"))
            } else {
                format!("{} · {cur}/{total}", tr("Virtual desktops"))
            }
        }
        "dev-ports" => {
            if st.dev_ports.is_empty() {
                format!("{} · 0", tr("Localhost Dev Ports"))
            } else {
                let ports: Vec<String> = st.dev_ports.iter().take(3).map(|p| format!(":{}", p.port)).collect();
                format!("{} · {} ({})", tr("Localhost Dev Ports"), st.dev_ports.len(), ports.join(", "))
            }
        }
        "ai-agents" => {
            let busy = st.busy_agents();
            let all_n = st.agents.as_ref().map_or(0, Vec::len);
            if let Some(first) = busy.first() {
                if busy.len() == 1 {
                    format!("{} · {}: {}", tr("AI Agents"), first.title, doing(first.phase))
                } else {
                    format!("{} · {} ({})", tr("AI Agents"), busy.len(), first.title)
                }
            } else if all_n > 0 {
                format!("{} · {all_n}", tr("AI Agents"))
            } else {
                format!("{} · {}", tr("AI Agents"), tr("Idle"))
            }
        }
        "battery" => {
            if let Some(b) = &st.battery {
                let sub = if b.charging {
                    tr("Charging")
                } else if b.plugged {
                    tr("Plugged in")
                } else {
                    tr("On battery")
                };
                format!("{} · {}% · {sub}", tr("Power"), b.percent)
            } else {
                format!("{} · {}", tr("Power"), tr("AC Desktop"))
            }
        }
        "media" => {
            if let Some(t) = &st.track {
                if t.artist.is_empty() {
                    t.title.clone()
                } else {
                    format!("{} – {}", t.title, t.artist)
                }
            } else {
                format!("{} · {}", tr("Now playing"), tr("Nothing is playing"))
            }
        }
        "todo" => {
            let left = st.todos.iter().filter(|t| !t.done).count();
            format!("{} · {left} {}", tr("To do"), tr("left"))
        }
        "clock" => format!("{} · {}", st.clock(minutes(st.now)), soul_core::i18n::capital(&soul_core::i18n::long_date(st.today()))),
        "calendar" => {
            let evs = st.agenda(st.today());
            if evs.is_empty() {
                format!("{} · {}", tr("Today's agenda"), tr("Nothing planned today"))
            } else {
                let next = evs.iter().find(|(_, end, _, _, _)| *end > st.now).unwrap_or(&evs[0]);
                let all_day = next.1 - next.0 >= 86_400 || (minutes(next.0) == 0 && (next.4.is_some() || (next.1 > next.0 && minutes(next.1) == 0)));
                let when = if all_day { tr("All day").to_string() } else { st.clock(minutes(next.0)) };
                format!("{} ({}) · {when} {}", tr("Today's agenda"), evs.len(), next.2)
            }
        }
        "scratchpad" => {
            let n = st.vault.notes.len();
            if let Some(first) = st.vault.notes.first() {
                let preview: String = first.body.chars().take(40).collect();
                format!("{} ({n}) · {preview}", tr("Scratchpad"))
            } else {
                format!("{} · 0", tr("Scratchpad"))
            }
        }
        "window-rescue" => {
            let saved = st.rescue.snapshots.len();
            if st.last_rescue_count > 0 {
                format!("{} · {saved} · {} {}", tr("Window Rescue"), st.last_rescue_count, tr("windows rescued"))
            } else {
                format!("{} · {saved}", tr("Window Rescue"))
            }
        }
        "snippets" => {
            let n = st.snippets.items.len();
            if let Some(first) = st.snippets.items.first() {
                format!("{} ({n}) · {}", tr("Quick Snippets"), first.trigger)
            } else {
                format!("{} · 0", tr("Quick Snippets"))
            }
        }
        "quick-toggles" => {
            let on = active_quick_toggles(st);
            if on.is_empty() {
                format!("{} · {}", tr("Quick Toggles"), tr("Off"))
            } else {
                format!("{} · {}", tr("Quick Toggles"), on.join(", "))
            }
        }
        other => soul_core::widgets::find(other).map_or_else(|| other.to_string(), |w| tr(w.name).to_string()),
    }
}

/// Islands that are one big button: what they are called and what they open.
fn whole(st: &State, i: Island) -> Option<(String, Act)> {
    let w = |s: &'static str| Some((tr(s).to_string(), Act::Toggle(What::Widget(i))));
    match i {
        Island::Pill => Some(match st.pill() {
            Pill::Toast => {
                let t = st.toast.as_ref()?;
                (
                    format!("{}: {}. {}", t.note.app, t.note.title, t.note.body),
                    match &t.to {
                        To::Sender => Act::NoteOpen(t.note.id),
                        To::Thread(id) => Act::Agent(id.clone()),
                        To::Update => Act::Open(What::Update),
                    },
                )
            }
            Pill::Agents => {
                let busy = st.busy_agents();
                match busy[..] {
                    [a] => (format!("{}: {}", a.title, doing(a.phase)), Act::Toggle(What::Agents)),
                    _ => (tr("AI Agents").into(), Act::Toggle(What::Agents)),
                }
            }
            Pill::Shot => (tr("Screenshot").into(), Act::Open(What::Shot)),
            Pill::Code => (format!("{}: {}", tr("Copy"), st.code.as_ref()?.digits), Act::CopyCode),
            Pill::Media => (st.track.as_ref().map(|t| format!("{} – {}", t.title, t.artist))?, Act::Toggle(What::Home)),
            _ => (tr("Home").to_string(), Act::Toggle(What::Home)),
        }),
        Island::Memory => w("Memory"),
        Island::Cpu => w("Processor"),
        Island::Gpu => w("Graphics"),
        Island::Disk => w("Disks"),
        Island::Network => w("Network"),
        Island::Ai => w("AI limits"),
        Island::Hearth => w("Hearth"),
        Island::Sports => w("Game day"),
        Island::Github => w("GitHub"),
        Island::ScreenTime => w("Screen time"),
        Island::Wallpaper => w("Wallpaper"),
        Island::Board => Some((tr("Widgets").to_string(), Act::Toggle(What::Board))),
        Island::Card("chat") => None,
        Island::Card(id) => {
            let name = soul_core::widgets::find(id).map_or(id, |s| tr(s.name)).to_string();
            Some((name, Act::Toggle(super::catalog::open_target(id))))
        }
        Island::Status | Island::Apps => None,
    }
}

/// The AI accounts on the bar, each with the limit that stands for it.
fn on_bar(st: &State) -> impl Iterator<Item = (&soul_core::usage::Plan, soul_core::usage::Window)> {
    let seats = soul_core::usage::seats(&st.cfg.ai, &st.accounts);
    st.accounts.iter().zip(seats).filter(|x| x.1 == soul_core::config::Seat::Bar).filter_map(|(p, _)| Some((p, p.main(st.cfg.ai.number, utc(st))?)))
}

pub fn percent(v: f32) -> String {
    format!("{}%", (v.clamp(0.0, 1.0) * 100.0).round() as u32)
}
pub fn load_color(c: &Palette, v: f32) -> Color {
    if v > 0.92 {
        c.bad
    } else if v > 0.8 {
        c.warn
    } else {
        c.accent
    }
}
/// The empty part next to it. That is all there is to see of a limit with nothing left, so it has to say so.
pub fn load_track(c: &Palette, v: f32) -> Color {
    if v > 0.8 {
        load_color(c, v).alpha(0.3)
    } else {
        c.track
    }
}
/// How far a limit is used, in words.
pub fn limit(ai: &Ai, used: f32) -> String {
    let p = percent(ai.shown(used / 100.0));
    match ai.count {
        Count::Left => tr("{} left").replace("{}", &p),
        Count::Used => p,
    }
}
pub fn speed(v: f64) -> String {
    format!("{}/s", bytes(v as u64))
}

fn gauge(f: &mut Flow, v: f32, glyph: char) {
    let c = f.c;
    f.add(24.0, |ui, r| {
        ui.p.ring(r.cx(), r.cy(), 11.0, 2.4, v, load_color(&c, v), c.track);
        ui.p.icon(glyph, r, 10.0, c.dim);
    });
}

pub fn sky_glyph(s: Sky, day: bool) -> &'static str {
    match s {
        Sky::Clear if day => "☀️",
        Sky::Clear => "🌙",
        Sky::Partly if day => "⛅",
        Sky::Partly | Sky::Cloudy => "☁️",
        Sky::Fog => "🌫️",
        Sky::Rain => "🌧️",
        Sky::Snow => "🌨️",
        Sky::Storm => "⛈️",
    }
}
pub fn degrees(st: &State, t: f32) -> String {
    let t = if st.cfg.weather.units == soul_core::config::Units::Fahrenheit { t * 1.8 + 32.0 } else { t };
    format!("{}°", t.round() as i32)
}
pub fn wind_speed(st: &State, kmh: f32) -> String {
    if st.cfg.weather.units == soul_core::config::Units::Fahrenheit {
        format!("{:.0} mph", kmh * 0.621_371)
    } else {
        format!("{:.0} km/h", kmh)
    }
}
pub fn net_glyph(st: &State) -> char {
    let n = &st.net;
    if n.name.is_empty() {
        g::OFFLINE
    } else if n.wireless {
        g::WIFI[n.bars.min(4) as usize]
    } else {
        g::ETHERNET
    }
}
pub fn volume_glyph(st: &State) -> char {
    let s = &st.sound;
    match (s.volume * 100.0) as u32 {
        _ if s.muted => g::MUTE,
        0 => g::VOLUME[0],
        1..=33 => g::VOLUME[1],
        34..=66 => g::VOLUME[2],
        _ => g::VOLUME[3],
    }
}
pub fn battery_glyph(b: &soul_platform::power::Battery) -> char {
    let i = (b.percent as usize + 5) / 10;
    if b.plugged {
        g::CHARGING[i.min(10)]
    } else {
        g::BATTERY[i.min(10)]
    }
}

fn island(f: &mut Flow, st: &State, ctx: Ctx, i: Island) {
    let c = f.c;
    let day = Date::of(st.now);
    match i {
        Island::Pill => return pill(f, st),
        Island::Apps => return apps(f, st, ctx),
        Island::Card("chat") => return chat_heads(f, st),
        Island::Status => {
            f.gap(6.0);
            let chunk = |f: &mut Flow, label: &str, detail: String, act: Act, draw: &mut dyn FnMut(&mut Flow)| {
                let from = f.x;
                // The clickable area goes under what is drawn, so reserve it first.
                f.gap(9.0);
                draw(f);
                f.gap(9.0);
                let r = rect(from, 4.0, f.x - from, f.h - 8.0);
                if let Some(ui) = &mut f.ui {
                    let s = ui.spot(r, label, 16.0, act);
                    s.alt = Act::Open(What::Menu(Menu::Bar));
                    s.detail = detail;
                }
            };
            if let Some(w) = &st.weather {
                chunk(f, tr("Weather"), degrees(st, w.temp), Act::Toggle(What::Weather), &mut |f| {
                    f.text(sky_glyph(w.sky, w.day), 14.0, 400, c.text);
                    f.gap(5.0);
                    f.text(&degrees(st, w.temp), 13.0, 600, c.text);
                    if st.cfg.weather.show_wind {
                        f.gap(6.0);
                        f.text(&wind_speed(st, w.wind), 11.5, 400, c.dim);
                    }
                });
            }
            let pinned = super::quick::pinned_tray(st);
            if !pinned.is_empty() {
                f.gap(2.0);
                for idx in pinned {
                    f.add(28.0, |ui, r| {
                        super::quick::draw_tray_icon(ui, idx, r.center(28.0, 32.0), 16.0, 10.0);
                    });
                }
                f.gap(2.0);
            }
            let now = format!("{}, {}", if st.net.name.is_empty() { tr("Not connected") } else { &st.net.name }, percent(st.sound.volume));
            chunk(f, tr("Quick settings"), now, Act::Toggle(What::Quick(Quick::Main)), &mut |f| {
                if st.sound.mic_muted {
                    f.icon(g::MIC_OFF, 13.0, c.bad);
                    f.gap(7.0);
                } else if !st.in_use.microphone.is_empty() {
                    f.icon(g::MIC, 13.0, c.warn);
                    f.gap(7.0);
                }
                if !st.in_use.camera.is_empty() {
                    f.icon(g::CAMERA, 13.0, c.good);
                    f.gap(7.0);
                }
                if st.keep_awake.is_some() {
                    f.icon(g::COFFEE, 13.5, c.warn);
                    f.gap(7.0);
                }
                f.icon(net_glyph(st), 15.0, if st.net.online { c.text } else { c.dim });
                f.gap(8.0);
                f.icon(volume_glyph(st), 15.0, if st.sound.muted { c.dim } else { c.text });
                if let Some(b) = &st.battery {
                    f.gap(8.0);
                    f.icon(battery_glyph(b), 17.0, if b.percent <= 10 && !b.plugged { c.bad } else { c.text });
                    f.gap(3.0);
                    f.sized(&format!("{}%", b.percent), "88%", 12.5, 400, c.dim);
                }
            });
            let now = soul_core::i18n::long_date(day) + ", " + &st.clock(minutes(st.now));
            chunk(f, tr("Home"), now, Act::Toggle(What::Home), &mut |f| {
                f.text(&format!("{} {}", weekday_short(day.weekday()), day.d), 13.0, 400, c.dim);
                f.gap(7.0);
                f.sized(&st.clock(minutes(st.now)), &st.clock(20 * 60), 13.5, 600, c.text);
            });
            f.gap(6.0);
            return;
        }
        _ => {}
    }
    f.gap(10.0);
    match i {
        Island::Memory => {
            let s = &st.stats;
            let v = if s.mem_total > 0 { s.mem_used as f32 / s.mem_total as f32 } else { 0.0 };
            gauge(f, v, g::MEMORY);
            f.gap(8.0);
            f.sized(&percent(v), "88%", 13.0, 600, c.text);
            f.gap(6.0);
            f.sized(&bytes(s.mem_used), &bytes(s.mem_total), 12.5, 400, c.dim);
        }
        Island::Cpu => {
            let v = st.stats.cpu;
            f.icon(g::CPU, 15.0, c.dim);
            f.gap(7.0);
            f.sized(&percent(v), "88%", 13.0, 600, c.text);
            f.gap(8.0);
            f.add(52.0, |ui, r| {
                let mut h: Vec<f32> = st.cpu.iter().copied().collect();
                while h.len() < 30 {
                    h.insert(0, 0.0);
                }
                ui.p.chart(rect(r.x, 11.0, r.w, r.h - 22.0), &h[h.len() - 30..], 1.6, load_color(&c, v), true);
            });
        }
        Island::Gpu => {
            let s = &st.stats;
            let v = s.gpu;
            let vram = if s.vram_total > 0 { s.vram_used as f32 / s.vram_total as f32 } else { v };
            gauge(f, vram, g::GPU);
            f.gap(7.0);
            f.sized(&percent(v), "88%", 13.0, 600, c.text);
            if s.vram_total > 0 {
                f.gap(6.0);
                f.sized(&bytes(s.vram_used), "16.0 GB", 12.0, 400, c.dim);
            }
        }
        Island::Sports => {
            if let Some(g) = st.game.as_ref() {
                if g.live {
                    f.add(10.0, |ui, r| ui.p.circle(r.cx(), r.cy(), 3.6, c.good));
                    f.gap(5.0);
                } else {
                    f.icon(g::TROPHY, 13.5, if g.today { c.accent } else { c.dim });
                    f.gap(6.0);
                }
                f.text(&g.matchup, 12.5, 600, if g.live { c.text } else { c.dim });
                if !g.status.is_empty() {
                    f.gap(6.0);
                    let short: String = g.status.chars().take(16).collect();
                    f.text(&short, 11.5, 400, if g.live { c.accent } else { c.faint });
                }
            } else {
                f.icon(g::TROPHY, 14.0, c.dim);
                f.gap(6.0);
                f.text(tr("Game day"), 12.5, 400, c.dim);
            }
        }
        Island::Board => {
            f.icon(g::BOARD, 14.5, c.accent);
            f.gap(6.0);
            f.text(tr("Widgets"), 12.5, 600, c.text);
        }
        Island::Disk => {
            let d = st.stats.disks.first().cloned().unwrap_or_default();
            let v = if d.total > 0 { 1.0 - d.free as f32 / d.total as f32 } else { 0.0 };
            gauge(f, v, g::DISK);
            f.gap(8.0);
            f.text(&bytes(d.free), 13.0, 600, c.text);
            f.gap(5.0);
            f.text(tr("free"), 12.5, 400, c.dim);
        }
        Island::Network => {
            for (glyph, v) in [('↓', st.stats.down), ('↑', st.stats.up)] {
                f.text(&glyph.to_string(), 13.0, 600, c.accent);
                f.gap(4.0);
                f.sized(&speed(v), "88.8 MB/s", 12.5, 400, c.text);
                f.gap(if glyph == '↓' { 8.0 } else { 0.0 });
            }
        }
        Island::Ai => {
            let mut any = false;
            let cfg = &st.cfg.ai;
            if cfg.detail == Detail::Rings && on_bar(st).next().is_some() {
                // One small thing, quiet until a limit is nearly used up. The rest is a click away.
                f.x = (f.h - 24.0) / 2.0;
                f.add(24.0, |ui, r| {
                    for (i, (_, w)) in on_bar(st).take(3).enumerate() {
                        let v = w.used / 100.0;
                        ui.p.ring(r.cx(), r.cy(), 10.6 - 3.7 * i as f32, 2.3, cfg.shown(v), if v > 0.8 { load_color(&c, v) } else { c.dim }, load_track(&c, v));
                    }
                });
                f.x += (f.h - 24.0) / 2.0;
                return;
            }
            for (p, w) in on_bar(st) {
                let v = w.used / 100.0;
                let shown = cfg.shown(v);
                f.gap(if any { 12.0 } else { 0.0 });
                any = true;
                f.add(20.0, |ui, r| ui.p.ring(r.cx(), r.cy(), 8.5, 3.0, shown, load_color(&c, v), load_track(&c, v)));
                f.gap(7.0);
                if cfg.detail == Detail::Names {
                    f.text(&p.name, 12.5, 400, c.dim);
                    f.gap(5.0);
                }
                f.sized(&percent(shown), "88%", 13.0, 600, c.text);
            }
            if !any {
                f.icon(g::BOLT, 14.0, c.dim);
                f.gap(7.0);
                f.text(tr("AI limits"), 12.5, 400, c.dim);
            }
        }
        Island::Hearth => {
            f.icon(g::HOME, 14.0, c.accent);
            f.gap(7.0);
            if let Some(h) = &st.hearth {
                let todo = h.chores.iter().filter(|x| !x.done).count();
                if !h.dinner.is_empty() {
                    let short: String = h.dinner.chars().take(20).collect();
                    f.text(&short, 12.5, 600, c.text);
                    if todo > 0 {
                        f.gap(7.0);
                        f.text(&format!("{todo}"), 12.0, 600, c.accent);
                    }
                } else if todo > 0 {
                    f.text(&format!("{todo} chores"), 12.5, 600, c.text);
                } else {
                    f.text("Hearth", 12.5, 600, c.text);
                }
            } else {
                f.text("Hearth", 12.5, 400, c.dim);
            }
        }
        Island::Github => {
            let today = st.github.iter().find(|d| d.0 == day).map_or(0, |d| d.2);
            f.icon(g::CODE, 14.0, c.dim);
            f.gap(8.0);
            f.text(&today.to_string(), 13.0, 600, c.text);
            f.gap(5.0);
            f.text(tr("today"), 12.5, 400, c.dim);
            f.gap(9.0);
            for i in (0..7).rev() {
                let level = st.github.iter().find(|d| d.0 == day.add(-i)).map_or(0, |d| d.1);
                f.add(10.0, |ui, r| ui.p.fill(r.center(10.0, 10.0), 3.0, level_color(&c, level)));
                f.gap(if i > 0 { 3.0 } else { 0.0 });
            }
        }
        Island::ScreenTime => {
            for (id, _) in st.screen.top(day, 3) {
                f.add(20.0, |ui, r| ui.picture(&IconRef::App(id), r.center(20.0, 20.0)));
                f.gap(3.0);
            }
            f.gap(5.0);
            f.text(&span(st.screen.total(day)), 13.0, 600, c.text);
        }
        Island::Wallpaper => {
            f.x = 5.0;
            f.add(74.0, |ui, r| {
                let r = r.inset(0.0, 5.0);
                match &st.wallpaper {
                    Some(b) => ui.p.image(b, r, r.h / 2.0, 1.0),
                    None => ui.p.fill(r, r.h / 2.0, c.track),
                }
            });
            f.gap(5.0);
            return;
        }
        Island::Card(id) => {
            card_island(f, st, id);
        }
        _ => {}
    }
    f.gap(14.0);
}

/// Individual circular Messenger Chat Head bubbles inside the bar.
fn chat_heads(f: &mut Flow, st: &State) {
    let c = f.c;
    let threads = st.visible_chat_threads();
    if threads.is_empty() {
        return;
    }
    f.gap(8.0);
    for (idx, t) in threads.iter().take(5).enumerate() {
        if idx > 0 {
            f.gap(6.0);
        }
        let tip = if t.unread > 0 { format!("{} ({} unread)", t.name, t.unread) } else { t.name.clone() };
        let id = t.id.clone();
        let name = t.name.clone();
        let unread = t.unread;
        f.add(30.0, |ui, r| {
            let br = r.center(30.0, 30.0);
            super::chat::draw_avatar(ui, &id, &name, br, c.accent);
            if unread > 0 {
                let badge = rect(br.right() - 11.0, br.y - 2.0, 14.0, 14.0);
                ui.p.fill(badge, 7.0, c.bad);
                let txt = if unread > 9 { "9+".into() } else { unread.to_string() };
                ui.center(&txt, badge, 9.0, 700, c.on_accent);
            }
            ui.spot(br, &tip, 15.0, Act::Toggle(What::Chat(id.clone())));
        });
    }
    f.gap(8.0);
}

/// Live compact glass bar pill for any of the curated catalog widgets pinned to the bar.
fn card_island(f: &mut Flow, st: &State, id: &'static str) {
    let c = f.c;
    match id {
        "audio-mixer" => {
            f.icon(volume_glyph(st), 14.5, if st.sound.muted { c.dim } else { c.accent });
            f.gap(6.0);
            let txt = if st.sound.muted { tr("Muted").to_string() } else { percent(st.sound.volume) };
            f.sized(&txt, "100%", 12.5, 600, c.text);
        }
        "beam" => {
            let on = st.beam_url.is_some();
            if on {
                f.add(9.0, |ui, r| ui.p.circle(r.cx(), r.cy(), 3.6, c.good));
                f.gap(5.0);
            } else {
                f.icon(g::CAST, 14.0, c.dim);
                f.gap(6.0);
            }
            f.text(if on { tr("Live") } else { tr("Beam") }, 12.5, 600, if on { c.text } else { c.dim });
        }
        "drop-shelf" => {
            let n = st.shelf.items.len();
            f.icon(g::STASH, 14.0, if n > 0 { c.accent } else { c.dim });
            f.gap(6.0);
            let lbl = if n > 0 { format!("{n}") } else { tr("Drop Shelf").to_string() };
            f.text(&lbl, 12.5, 600, if n > 0 { c.text } else { c.dim });
        }
        "totp" => {
            let unix = soul_platform::util::now().max(0) as u64;
            if let Some(acc) = st.totp_accounts.first() {
                if st.is_totp_copied(&acc.id) {
                    f.icon(g::CHECK, 14.0, c.good);
                    f.gap(6.0);
                    f.text(tr("Copied"), 12.5, 600, c.good);
                } else if let Some((code, rem)) = acc.code_at(unix) {
                    let urgent = rem <= 5;
                    f.icon(g::KEY, 14.0, if urgent { c.warn } else { c.accent });
                    f.gap(6.0);
                    f.sized(&spaced(&code), "888 888", 12.5, 600, if urgent { c.warn } else { c.text });
                } else {
                    f.icon(g::KEY, 14.0, c.accent);
                    f.gap(6.0);
                    f.text(&format!("{}", st.totp_accounts.len()), 12.5, 600, c.text);
                }
            } else {
                f.icon(g::KEY, 14.0, c.dim);
                f.gap(6.0);
                f.text("2FA", 12.5, 600, c.dim);
            }
        }
        "updates" => {
            let n = st.app_updates.len();
            f.icon(g::DOWNLOAD, 14.0, if n > 0 { c.accent } else { c.dim });
            f.gap(6.0);
            let lbl = if st.updates_busy {
                "…".into()
            } else if n > 0 {
                format!("{n}")
            } else {
                tr("Up to date").into()
            };
            f.text(&lbl, 12.5, 600, if n > 0 { c.text } else { c.dim });
        }
        "tweaks" => {
            let drift = st.tweaks_drifted.len();
            f.icon(g::SHIELD, 14.0, if drift > 0 { c.warn } else { c.accent });
            f.gap(6.0);
            let lbl = if drift > 0 { format!("{drift}!") } else { tr("Windows").into() };
            f.text(&lbl, 12.5, 600, if drift > 0 { c.warn } else { c.text });
        }
        "soundscape" => {
            let on = st.ambient != soul_platform::ambient::Soundscape::Off;
            f.icon(g::HEADPHONES, 14.0, if on { c.accent } else { c.dim });
            f.gap(6.0);
            f.text(if on { tr(st.ambient.label()) } else { tr("Soundscape") }, 12.5, 600, if on { c.text } else { c.dim });
        }
        "display" => {
            f.icon(g::MONITOR, 14.0, c.dim);
            f.gap(6.0);
            let lbl = st.displays.first().map_or_else(|| tr("Display").into(), |d| format!("{} Hz", d.hz));
            f.text(&lbl, 12.5, 600, c.text);
        }
        "color-studio" => {
            if let Some(col) = st.vault.colors.colors.first().and_then(|h| soul_core::color::Color::parse(h)) {
                f.add(16.0, |ui, r| ui.p.fill(r.center(14.0, 14.0), 4.0, col));
                f.gap(6.0);
                f.text(&st.vault.colors.colors[0], 12.0, 600, c.text);
            } else {
                f.icon(g::PICKER, 14.0, c.dim);
                f.gap(6.0);
                f.text(tr("Color studio"), 12.5, 500, c.dim);
            }
        }
        "pomodoro" => {
            f.icon(g::FOCUS, 14.0, if st.timer.is_some() { c.accent } else { c.dim });
            f.gap(6.0);
            let lbl = st.timer.as_ref().map_or_else(|| tr("Focus").into(), |t| soul_core::date::exact(t.left().as_secs() as i64));
            f.text(&lbl, 12.5, 600, c.text);
        }
        "weather" => {
            if let Some(w) = &st.weather {
                f.text(sky_glyph(w.sky, w.day), 13.5, 400, c.accent);
                f.gap(5.0);
                f.text(&degrees(st, w.temp), 12.5, 600, c.text);
            } else {
                f.icon(g::SUN, 14.0, c.dim);
                f.gap(6.0);
                f.text(tr("Weather"), 12.5, 500, c.dim);
            }
        }
        "clipboard" => {
            f.icon(g::STASH, 14.0, c.dim);
            f.gap(6.0);
            f.text(&format!("{}", st.stash.items.len()), 12.5, 600, c.text);
        }
        "desktops" => {
            f.icon(g::APPS, 14.0, c.dim);
            f.gap(6.0);
            f.text(&format!("{}/{}", st.desktops.current + 1, st.desktops.count.max(1)), 12.5, 600, c.text);
        }
        "dev-ports" => {
            f.icon(g::CODE, 14.0, if !st.dev_ports.is_empty() { c.accent } else { c.dim });
            f.gap(6.0);
            f.text(&format!(":{}", st.dev_ports.len()), 12.5, 600, c.text);
        }
        "ai-agents" => {
            let busy = st.busy_agents();
            let all_n = st.agents.as_ref().map_or(0, Vec::len);
            let waits = busy.iter().any(|a| a.phase.waits());
            let working = busy.iter().any(|a| a.phase == Phase::Working);
            let has_agy = busy.iter().any(|a| a.id.starts_with("agy:")) || st.agents.iter().flatten().any(|a| a.id.starts_with("agy:")) || st.cfg.alerts.antigravity;
            if has_agy {
                f.add(20.0, |ui, r| {
                    if let Some(app) = st.antigravity() {
                        ui.picture(&IconRef::App(app.id.clone()), r.center(20.0, 20.0));
                    } else {
                        ui.p.icon(
                            g::BOLT,
                            r,
                            14.0,
                            if waits {
                                c.warn
                            } else if working {
                                c.accent
                            } else {
                                c.dim
                            },
                        );
                    }
                });
            } else {
                f.icon(
                    g::BOLT,
                    14.0,
                    if waits {
                        c.warn
                    } else if working {
                        c.accent
                    } else {
                        c.dim
                    },
                );
            }
            if waits || working {
                f.gap(5.0);
                f.add(8.0, |ui, r| ui.p.circle(r.cx(), r.cy(), 3.4, if waits { c.warn } else { c.accent }));
            }
            f.gap(6.0);
            let lbl = if waits {
                if busy.len() == 1 {
                    tr("Waiting").into()
                } else {
                    format!("{} {}", busy.len(), tr("waiting"))
                }
            } else if working {
                if busy.len() == 1 {
                    tr("Working").into()
                } else {
                    format!("{} {}", busy.len(), tr("active"))
                }
            } else if all_n > 0 {
                format!("{all_n}")
            } else {
                "Antigravity".into()
            };
            f.text(
                &lbl,
                12.5,
                600,
                if waits {
                    c.warn
                } else if working {
                    c.text
                } else {
                    c.dim
                },
            );
        }
        "battery" => {
            if let Some(b) = &st.battery {
                f.icon(battery_glyph(b), 14.5, c.text);
                f.gap(5.0);
                f.text(&format!("{}%", b.percent), 12.5, 600, c.text);
            } else {
                f.icon(g::BOLT, 14.0, c.dim);
                f.gap(5.0);
                f.text(tr("Power"), 12.5, 500, c.dim);
            }
        }
        "media" => {
            let playing = st.track.as_ref().is_some_and(|t| t.playing);
            f.icon(if playing { g::PAUSE } else { g::PLAY }, 13.0, if playing { c.accent } else { c.dim });
            f.gap(6.0);
            let t: String = st.track.as_ref().map_or_else(|| tr("Media").into(), |t| t.title.chars().take(16).collect());
            f.text(&t, 12.5, 600, c.text);
        }
        "todo" => {
            let left = st.todos.iter().filter(|t| !t.done).count();
            f.icon(g::TODO, 14.0, if left > 0 { c.accent } else { c.dim });
            f.gap(6.0);
            f.text(&format!("{left}"), 12.5, 600, c.text);
        }
        "clock" => {
            f.icon(g::CLOCK, 14.0, c.accent);
            f.gap(6.0);
            let time = st.clock(minutes(st.now));
            let like = if st.h24() { "23:59" } else { "12:59 PM" };
            f.sized(&time, like, 12.5, 600, c.text);
        }
        "calendar" => {
            let evs = st.agenda(st.today());
            let next_timed = evs.iter().find(|(start, end, _, _, own)| {
                let all_day = end - start >= 86_400 || (minutes(*start) == 0 && (own.is_some() || (*end > *start && minutes(*end) == 0)));
                !all_day && *end > st.now
            });
            f.icon(g::CALENDAR, 14.0, if evs.is_empty() { c.dim } else { c.accent });
            f.gap(6.0);
            if let Some((start, _, _, _, _)) = next_timed {
                let time = st.clock(minutes(*start));
                let like = if st.h24() { "23:59" } else { "12:59 PM" };
                f.sized(&time, like, 12.5, 600, c.text);
            } else {
                f.text(&format!("{}", evs.len()), 12.5, 600, if evs.is_empty() { c.dim } else { c.text });
            }
        }
        "scratchpad" => {
            let n = st.vault.notes.len();
            f.icon(g::NOTE, 14.0, if n > 0 { c.accent } else { c.dim });
            f.gap(6.0);
            f.text(&format!("{n}"), 12.5, 600, if n > 0 { c.text } else { c.dim });
        }
        "window-rescue" => {
            let saved = st.rescue.snapshots.len();
            f.icon(g::WINDOW, 14.0, if saved > 0 { c.accent } else { c.dim });
            f.gap(6.0);
            f.text(&format!("{saved}"), 12.5, 600, if saved > 0 { c.text } else { c.dim });
        }
        "snippets" => {
            let n = st.snippets.items.len();
            f.icon(g::TEXT, 14.0, if n > 0 { c.accent } else { c.dim });
            f.gap(6.0);
            f.text(&format!("{n}"), 12.5, 600, if n > 0 { c.text } else { c.dim });
        }
        "quick-toggles" => {
            let active = active_quick_toggles(st).len();
            f.icon(g::SETTINGS, 14.0, if active > 0 { c.accent } else { c.dim });
            f.gap(6.0);
            f.text(&format!("{active}/5"), 12.5, 600, if active > 0 { c.text } else { c.dim });
        }
        other => {
            let lbl = soul_core::widgets::find(other).map_or(other, |w| tr(w.name));
            f.icon(g::BOARD, 14.0, c.accent);
            f.gap(6.0);
            f.text(lbl, 12.5, 600, c.text);
        }
    }
}

/// Seconds since 1970 in UTC; the state keeps local time.
pub fn utc(_: &State) -> i64 {
    soul_platform::util::now()
}
pub fn level_color(c: &Palette, level: u8) -> Color {
    match level {
        0 => c.track,
        n => c.accent.alpha([0.35, 0.55, 0.78, 1.0][(n as usize - 1).min(3)]),
    }
}

fn apps(f: &mut Flow, st: &State, ctx: Ctx) {
    let c = f.c;
    let tasks = st.tasks_for(ctx.monitor);
    f.gap(5.0);
    f.add(SLOT, |ui, r| {
        let a = r.center(36.0, 32.0);
        ui.out.sprites.push(Sprite { key: START.into(), r: a.center(ICON, ICON), draw: Drawn::Mark, magnify: true });
        let s = ui.spot(a, tr("Start"), 11.0, Act::Toggle(What::Start));
        s.alt = Act::Open(What::Menu(Menu::Power));
        s.pic = Some(START.into());
    });
    let n = tasks.len().min(ctx.apps);
    for t in &tasks[..n] {
        f.add(SLOT, |ui, r| {
            let name = st.app_name(&t.id);
            let on = t.windows.contains(&st.active);
            let alert = st.alert(t);
            let unread = st.unread_for(&t.id);
            let open = if t.windows.is_empty() { String::new() } else { format!(", {}", plural(t.windows.len() as u64, "window", "windows", ["okno", "okna", "okien"])) };
            let tip = if unread > 0 { format!("{name}{open} ({unread} unread)") } else { format!("{name}{open}") };
            let s = ui.spot(r.center(38.0, 34.0), &tip, 11.0, Act::App(t.id.clone()));
            s.alt = Act::Open(What::Menu(Menu::App(t.id.clone())));
            s.tip = Some(if unread > 0 { format!("{name} ({unread})") } else { name.clone() });
            s.drag = Some(t.id.clone());
            s.pic = s.drag.clone();
            let icon = rect(r.cx() - ICON / 2.0, r.cy() - ICON / 2.0 - 1.0, ICON, ICON);
            let key = st.cfg.bar.icons.get(&t.id).unwrap_or(&t.id);
            let draw = match ui.st.icon(key) {
                Some(b) => Drawn::Icon(b, 1.0),
                None => Drawn::Letter(name),
            };
            ui.out.sprites.push(Sprite { key: t.id.clone(), r: icon, draw, magnify: true });
            if unread > 0 {
                let txt = if unread > 9 { "9+".into() } else { unread.to_string() };
                let bw = if unread > 9 { 18.0 } else { 14.0 };
                let badge = rect(r.right() - bw + 2.0, r.y + 1.0, bw, 14.0);
                ui.out.sprites.push(Sprite { key: format!("badge:{}", t.id), r: badge, draw: Drawn::Badge(txt, c.bad, c.on_accent), magnify: false });
            }
            if !t.windows.is_empty() {
                let w = if on {
                    16.0
                } else if t.windows.len() > 1 {
                    9.0
                } else {
                    4.0
                };
                let col = if alert {
                    c.warn
                } else if on {
                    c.accent
                } else {
                    c.faint
                };
                ui.out.sprites.push(Sprite { key: format!("dot:{}", t.id), r: rect(r.cx() - w / 2.0, r.bottom() - 6.0, w, 3.4), draw: Drawn::Dot(col), magnify: false });
                if unread == 0 && st.has_topmost(t) {
                    ui.out.sprites.push(Sprite { key: format!("pin:{}", t.id), r: rect(r.right() - 10.0, r.y + 4.0, 5.0, 5.0), draw: Drawn::Dot(c.accent2), magnify: false });
                }
            }
        });
    }
    if n < tasks.len() {
        f.add(SLOT, |ui, r| {
            let alert = tasks[n..].iter().any(|t| st.alert(t));
            ui.p.icon(g::MORE, r, 16.0, if alert { c.warn } else { c.dim });
            ui.spot(r.center(36.0, 32.0), tr("More apps"), 11.0, Act::Toggle(What::Widget(Island::Apps)));
        });
    }
    f.gap(5.0);
}

/// Compact vertical island rendering for Left and Right dock edges.
fn island_vertical(f: &mut VFlow, st: &State, ctx: Ctx, i: Island) {
    let c = f.c;
    let day = Date::of(st.now);
    match i {
        Island::Apps => apps_vertical(f, st, ctx),
        Island::Status => {
            f.gap(6.0);
            let chunk = |f: &mut VFlow, label: &str, detail: String, act: Act, draw: &mut dyn FnMut(&mut VFlow)| {
                let from = f.y;
                f.gap(5.0);
                draw(f);
                f.gap(5.0);
                let r = rect(4.0, from, f.w - 8.0, f.y - from);
                if let Some(ui) = &mut f.ui {
                    let s = ui.spot(r, label, 14.0, act);
                    s.alt = Act::Open(What::Menu(Menu::Bar));
                    s.detail = detail;
                }
            };
            if let Some(w) = &st.weather {
                chunk(f, tr("Weather"), degrees(st, w.temp), Act::Toggle(What::Weather), &mut |f| {
                    f.text(sky_glyph(w.sky, w.day), 18.0, 13.0, 400, c.text);
                    f.text(&degrees(st, w.temp), 15.0, 11.0, 600, c.text);
                });
            }
            let now = format!("{}, {}", if st.net.name.is_empty() { tr("Not connected") } else { &st.net.name }, percent(st.sound.volume));
            chunk(f, tr("Quick settings"), now, Act::Toggle(What::Quick(Quick::Main)), &mut |f| {
                f.icon(net_glyph(st), 20.0, 14.0, if st.net.online { c.text } else { c.dim });
                f.icon(volume_glyph(st), 20.0, 14.0, if st.sound.muted { c.dim } else { c.text });
                if let Some(b) = &st.battery {
                    f.icon(battery_glyph(b), 18.0, 15.0, if b.percent <= 10 && !b.plugged { c.bad } else { c.text });
                    f.text(&format!("{}%", b.percent), 14.0, 10.5, 500, c.dim);
                }
            });
            let time = st.clock(minutes(st.now));
            let now = soul_core::i18n::long_date(day) + ", " + &time;
            chunk(f, tr("Home"), now, Act::Toggle(What::Home), &mut |f| {
                f.text(&time, 16.0, 11.5, 600, c.text);
                f.text(&format!("{} {}", weekday_short(day.weekday()), day.d), 14.0, 10.0, 400, c.dim);
            });
            f.gap(6.0);
        }
        Island::Pill => {
            f.gap(8.0);
            match st.pill() {
                Pill::Media => {
                    let accent = music_color(st);
                    f.add(32.0, |ui, r| {
                        let art = r.center(30.0, 30.0);
                        match &st.cover {
                            Some((_, b, _)) => ui.p.image(b, art, 9.0, 1.0),
                            None => ui.p.fill(art, 9.0, accent.alpha(0.28)),
                        }
                        if st.track.as_ref().is_some_and(|t| t.playing) {
                            ui.p.circle(art.right() - 4.0, art.bottom() - 4.0, 3.2, accent);
                        }
                    });
                }
                Pill::Timer => {
                    let left = st.timer.as_ref().map_or(0, |t| t.left().as_secs() as i64);
                    f.icon(g::TIMER, 20.0, 14.0, c.accent);
                    f.text(&countdown(left), 14.0, 10.0, 600, c.text);
                }
                Pill::Volume => {
                    f.icon(volume_glyph(st), 20.0, 15.0, if st.sound.muted { c.dim } else { c.accent });
                    f.text(&percent(st.sound.volume), 14.0, 10.5, 600, c.text);
                }
                Pill::Toast => {
                    f.icon(g::BELL, 24.0, 15.0, c.accent);
                }
                Pill::Code => {
                    f.icon(g::KEY, 20.0, 14.0, c.accent);
                    f.text("2FA", 14.0, 10.0, 600, c.text);
                }
                Pill::Shot => {
                    f.icon(g::CAMERA, 24.0, 15.0, c.accent);
                }
                Pill::Agents => {
                    let waits = st.busy_agents().iter().any(|a| a.phase.waits());
                    f.icon(g::BOLT, 24.0, 15.0, if waits { c.warn } else { c.accent });
                }
                Pill::Next(_) => {
                    f.icon(g::CALENDAR, 24.0, 15.0, c.accent);
                }
                Pill::Idle => {
                    f.add(32.0, |ui, r| {
                        ui.p.circle(r.cx(), r.cy(), 5.0, c.accent);
                    });
                }
            }
            f.gap(8.0);
        }
        Island::Memory => {
            let s = &st.stats;
            let v = if s.mem_total > 0 { s.mem_used as f32 / s.mem_total as f32 } else { 0.0 };
            v_gauge(f, v, g::MEMORY, &percent(v));
        }
        Island::Cpu => {
            let v = st.stats.cpu;
            v_gauge(f, v, g::CPU, &percent(v));
        }
        Island::Gpu => {
            let s = &st.stats;
            let v = if s.vram_total > 0 { s.vram_used as f32 / s.vram_total as f32 } else { s.gpu };
            v_gauge(f, v, g::GPU, &percent(s.gpu));
        }
        Island::Disk => {
            let d = st.stats.disks.first().cloned().unwrap_or_default();
            let v = if d.total > 0 { 1.0 - d.free as f32 / d.total as f32 } else { 0.0 };
            v_gauge(f, v, g::DISK, &percent(v));
        }
        Island::Network => {
            f.gap(7.0);
            f.icon(g::NETWORK, 20.0, 14.0, c.accent);
            f.text(&format!("↓{}", short_speed(st.stats.down)), 14.0, 9.5, 600, c.text);
            f.gap(7.0);
        }
        Island::Ai => {
            f.gap(8.0);
            let cfg = &st.cfg.ai;
            if on_bar(st).next().is_some() {
                f.add(28.0, |ui, r| {
                    for (idx, (_, w)) in on_bar(st).take(3).enumerate() {
                        let v = w.used / 100.0;
                        ui.p.ring(r.cx(), r.cy(), 10.6 - 3.7 * idx as f32, 2.3, cfg.shown(v), if v > 0.8 { load_color(&c, v) } else { c.dim }, load_track(&c, v));
                    }
                });
            } else {
                f.icon(g::BOLT, 24.0, 15.0, c.dim);
            }
            f.gap(8.0);
        }
        Island::Hearth => {
            f.gap(8.0);
            f.icon(g::HOME, 22.0, 15.0, c.accent);
            if let Some(h) = &st.hearth {
                let todo = h.chores.iter().filter(|x| !x.done).count();
                if todo > 0 {
                    f.text(&todo.to_string(), 14.0, 10.5, 600, c.text);
                }
            }
            f.gap(8.0);
        }
        Island::Sports => {
            f.gap(8.0);
            let live = st.game.as_ref().is_some_and(|g| g.live);
            f.icon(g::TROPHY, 24.0, 15.0, if live { c.good } else { c.dim });
            f.gap(8.0);
        }
        Island::Github => {
            let today = st.github.iter().find(|d| d.0 == day).map_or(0, |d| d.2);
            f.gap(7.0);
            f.icon(g::CODE, 20.0, 14.0, c.dim);
            f.text(&today.to_string(), 14.0, 10.5, 600, c.text);
            f.gap(7.0);
        }
        Island::ScreenTime => {
            f.gap(7.0);
            f.icon(g::CLOCK, 20.0, 14.0, c.dim);
            f.text(&span(st.screen.total(day)), 14.0, 9.5, 600, c.text);
            f.gap(7.0);
        }
        Island::Wallpaper => {
            f.gap(6.0);
            f.add(36.0, |ui, r| {
                let pic = r.center(34.0, 34.0);
                match &st.wallpaper {
                    Some(b) => ui.p.image(b, pic, 12.0, 1.0),
                    None => ui.p.fill(pic, 12.0, c.track),
                }
            });
            f.gap(6.0);
        }
        Island::Board => {
            f.gap(8.0);
            f.icon(g::BOARD, 28.0, 16.0, c.text);
            f.gap(8.0);
        }
        Island::Card("chat") => chat_heads_vertical(f, st),
        Island::Card(id) => {
            f.gap(8.0);
            let (gl, col) = match id {
                "audio-mixer" => (volume_glyph(st), if st.sound.muted { c.dim } else { c.accent }),
                "beam" => (g::CAST, if st.beam_url.is_some() { c.good } else { c.dim }),
                "drop-shelf" => (g::STASH, if !st.shelf.items.is_empty() { c.accent } else { c.dim }),
                "totp" => (g::KEY, c.accent),
                "updates" => (g::DOWNLOAD, if !st.app_updates.is_empty() { c.accent } else { c.dim }),
                "tweaks" => (g::SHIELD, if !st.tweaks_drifted.is_empty() { c.warn } else { c.accent }),
                "soundscape" => (g::HEADPHONES, if st.ambient != soul_platform::ambient::Soundscape::Off { c.accent } else { c.dim }),
                "display" => (g::MONITOR, c.dim),
                "color-studio" => (g::PICKER, c.accent),
                "pomodoro" => (g::FOCUS, if st.timer.is_some() { c.accent } else { c.dim }),
                "weather" => (g::SUN, c.accent),
                "clipboard" => (g::STASH, c.dim),
                "desktops" => (g::APPS, c.dim),
                "dev-ports" => (g::CODE, if !st.dev_ports.is_empty() { c.accent } else { c.dim }),
                "ai-agents" => (g::BOLT, if st.busy_agents().iter().any(|a| a.phase.waits()) { c.warn } else { c.accent }),
                "battery" => (st.battery.as_ref().map_or(g::BOLT, battery_glyph), c.text),
                "media" => (if st.track.as_ref().is_some_and(|t| t.playing) { g::PAUSE } else { g::PLAY }, c.accent),
                "todo" => (g::TODO, c.accent),
                "quick-toggles" => (g::SETTINGS, c.accent),
                "window-rescue" => (g::WINDOW, c.accent),
                "clock" => (g::CLOCK, c.accent),
                "scratchpad" => (g::NOTE, c.accent),
                "calendar" => (g::CALENDAR, c.accent),
                "snippets" => (g::TEXT, c.accent),
                _ => (g::BOARD, c.accent),
            };
            f.icon(gl, 28.0, 15.0, col);
            f.gap(8.0);
        }
    }
}

/// Individual circular Messenger Chat Head bubbles stacked vertically inside a vertical bar.
fn chat_heads_vertical(f: &mut VFlow, st: &State) {
    let c = f.c;
    let threads = st.visible_chat_threads();
    if threads.is_empty() {
        return;
    }
    f.gap(8.0);
    for (idx, t) in threads.iter().take(5).enumerate() {
        if idx > 0 {
            f.gap(6.0);
        }
        let tip = if t.unread > 0 { format!("{} ({} unread)", t.name, t.unread) } else { t.name.clone() };
        let id = t.id.clone();
        let name = t.name.clone();
        let unread = t.unread;
        f.add(30.0, |ui, r| {
            let br = r.center(30.0, 30.0);
            super::chat::draw_avatar(ui, &id, &name, br, c.accent);
            if unread > 0 {
                let badge = rect(br.right() - 11.0, br.y - 2.0, 14.0, 14.0);
                ui.p.fill(badge, 7.0, c.bad);
                let txt = if unread > 9 { "9+".into() } else { unread.to_string() };
                ui.center(&txt, badge, 9.0, 700, c.on_accent);
            }
            ui.spot(br, &tip, 15.0, Act::Toggle(What::Chat(id.clone())));
        });
    }
    f.gap(8.0);
}

fn v_gauge(f: &mut VFlow, v: f32, glyph: char, label: &str) {
    let c = f.c;
    f.gap(7.0);
    f.add(24.0, |ui, r| {
        ui.p.ring(r.cx(), r.cy(), 10.5, 2.3, v, load_color(&c, v), c.track);
        ui.p.icon(glyph, r, 9.5, c.dim);
    });
    f.text(label, 14.0, 10.0, 600, c.text);
    f.gap(6.0);
}

fn short_speed(v: f64) -> String {
    if v >= 1_048_576.0 {
        format!("{:.0}M", v / 1_048_576.0)
    } else if v >= 1024.0 {
        format!("{:.0}K", v / 1024.0)
    } else {
        format!("{:.0}B", v)
    }
}

fn apps_vertical(f: &mut VFlow, st: &State, ctx: Ctx) {
    let c = f.c;
    let left = st.cfg.bar.edge == soul_core::config::Edge::Left;
    let tasks = st.tasks_for(ctx.monitor);
    f.gap(5.0);
    f.add(SLOT, |ui, r| {
        let a = r.center(36.0, 36.0);
        ui.out.sprites.push(Sprite { key: START.into(), r: a.center(ICON, ICON), draw: Drawn::Mark, magnify: true });
        let s = ui.spot(a, tr("Start"), 11.0, Act::Toggle(What::Start));
        s.alt = Act::Open(What::Menu(Menu::Power));
        s.pic = Some(START.into());
    });
    let n = tasks.len().min(ctx.apps);
    for t in &tasks[..n] {
        f.add(SLOT, |ui, r| {
            let name = st.app_name(&t.id);
            let on = t.windows.contains(&st.active);
            let alert = st.alert(t);
            let unread = st.unread_for(&t.id);
            let open = if t.windows.is_empty() { String::new() } else { format!(", {}", plural(t.windows.len() as u64, "window", "windows", ["okno", "okna", "okien"])) };
            let tip = if unread > 0 { format!("{name}{open} ({unread} unread)") } else { format!("{name}{open}") };
            let s = ui.spot(r.center(36.0, 38.0), &tip, 11.0, Act::App(t.id.clone()));
            s.alt = Act::Open(What::Menu(Menu::App(t.id.clone())));
            s.tip = Some(if unread > 0 { format!("{name} ({unread})") } else { name.clone() });
            s.drag = Some(t.id.clone());
            s.pic = s.drag.clone();
            let icon = rect(r.cx() - ICON / 2.0, r.cy() - ICON / 2.0, ICON, ICON);
            let key = st.cfg.bar.icons.get(&t.id).unwrap_or(&t.id);
            let draw = match ui.st.icon(key) {
                Some(b) => Drawn::Icon(b, 1.0),
                None => Drawn::Letter(name),
            };
            ui.out.sprites.push(Sprite { key: t.id.clone(), r: icon, draw, magnify: true });
            if unread > 0 {
                let txt = if unread > 9 { "9+".into() } else { unread.to_string() };
                let bw = if unread > 9 { 18.0 } else { 14.0 };
                let badge = rect(r.right() - bw + 1.0, r.y + 1.0, bw, 14.0);
                ui.out.sprites.push(Sprite { key: format!("badge:{}", t.id), r: badge, draw: Drawn::Badge(txt, c.bad, c.on_accent), magnify: false });
            }
            if !t.windows.is_empty() {
                let h = if on {
                    16.0
                } else if t.windows.len() > 1 {
                    9.0
                } else {
                    4.0
                };
                let col = if alert {
                    c.warn
                } else if on {
                    c.accent
                } else {
                    c.faint
                };
                let dx = if left { 2.5 } else { r.right() - 5.9 };
                ui.out.sprites.push(Sprite { key: format!("dot:{}", t.id), r: rect(dx, r.cy() - h / 2.0, 3.4, h), draw: Drawn::Dot(col), magnify: false });
                if unread == 0 && st.has_topmost(t) {
                    ui.out.sprites.push(Sprite { key: format!("pin:{}", t.id), r: rect(r.right() - 9.0, r.y + 4.0, 5.0, 5.0), draw: Drawn::Dot(c.accent2), magnify: false });
                }
            }
        });
    }
    if n < tasks.len() {
        f.add(SLOT, |ui, r| {
            let alert = tasks[n..].iter().any(|t| st.alert(t));
            ui.p.icon(g::MORE, r, 16.0, if alert { c.warn } else { c.dim });
            ui.spot(r.center(36.0, 36.0), tr("More apps"), 11.0, Act::Toggle(What::Widget(Island::Apps)));
        });
    }
    f.gap(5.0);
}

/// What an agent is up to.
pub fn doing(p: Phase) -> &'static str {
    match p {
        Phase::Question => tr("Waiting for your answer"),
        Phase::Approval => tr("Waiting for your permission"),
        Phase::Failed => tr("Stopped by an error"),
        Phase::Done => tr("Finished"),
        Phase::Working | Phase::Idle => tr("At work"),
    }
}
pub fn greeting(st: &State) -> String {
    let hello = match minutes(st.now) / 60 {
        5..=11 => tr("Good morning"),
        12..=17 => tr("Good afternoon"),
        18..=22 => tr("Good evening"),
        _ => tr("Good night"),
    };
    let name = if st.cfg.general.name.is_empty() { st.user.split(' ').next().unwrap_or("") } else { &st.cfg.general.name };
    if name.is_empty() {
        hello.into()
    } else {
        format!("{hello}, {name}")
    }
}
/// The colour of the album cover, if that is wanted and there is one.
pub fn music_color(st: &State) -> Color {
    st.cover.as_ref().and_then(|c| c.2).filter(|_| st.cfg.look.album_colour).unwrap_or(st.pal.accent)
}

/// Where the picture of a screenshot sits in the pill.
pub fn shot_place(st: &State) -> Option<Rect> {
    let p = st.stash.get(st.shot?.id)?.picture?;
    let w = (SHOT_H * p.w as f32 / p.h.max(1) as f32).clamp(SHOT_H, 64.0).round();
    Some(rect(SHOT_GAP, (PILL_H - SHOT_H) / 2.0, w, SHOT_H))
}

fn pill(f: &mut Flow, st: &State) {
    let c = f.c;
    match st.pill() {
        Pill::Idle => {
            f.gap(18.0);
            f.add(8.0, |ui, r| ui.p.circle(r.cx(), r.cy(), 3.5, c.accent));
            f.gap(9.0);
            f.text(&greeting(st), 13.5, 600, c.text);
            f.gap(20.0);
        }
        Pill::Agents => {
            let list = st.busy_agents();
            let recent_done = st.visible_agents().into_iter().filter(|a| a.id.starts_with("agy:") && a.phase == Phase::Done).count();
            let (waits, is_agy, title, sub) = if let Some(a) = list.first() {
                let waits = a.phase.waits();
                let n = list.len() as u64;
                let title = match n {
                    1 => a.title.clone(),
                    _ if waits => plural(n, "agent waits for you", "agents wait for you", ["agent czeka na Ciebie", "agenci czekają na Ciebie", "agentów czeka na Ciebie"]),
                    _ => plural(n, "agent at work", "agents at work", ["agent pracuje", "agenci pracują", "agentów pracuje"]),
                };
                (waits, a.id.starts_with("agy:"), title, (n == 1).then_some(doing(a.phase)))
            } else if recent_done > 0 {
                (false, true, "Antigravity".into(), Some(if recent_done == 1 { "1 done" } else { "Recent ready" }))
            } else {
                (false, true, "Antigravity".into(), Some("Ready"))
            };
            f.gap(11.0);
            f.add(26.0, |ui, r| {
                if is_agy {
                    if let Some(app) = st.antigravity() {
                        ui.picture(&IconRef::App(app.id.clone()), r.center(26.0, 26.0));
                    } else {
                        super::welcome::mark(ui, r.center(24.0, 24.0));
                    }
                } else if let Some(app) = st.t3() {
                    ui.picture(&IconRef::App(app.id.clone()), r.center(26.0, 26.0));
                } else {
                    ui.p.icon(g::BOLT, r, 16.0, if waits { c.warn } else { c.accent });
                }
            });
            f.gap(10.0);
            let w = f.sh.measure(&title, 13.0, 600, None).0.ceil() + 2.0;
            f.add(w.clamp(60.0, 230.0), |ui, r| {
                let Some(sub) = sub else {
                    return ui.text(&title, r, 13.0, 600, if waits { c.warn } else { c.text });
                };
                ui.text(&title, rect(r.x, 6.0, r.w, 18.0), 13.0, 600, c.text);
                ui.text(sub, rect(r.x, 23.0, r.w, 16.0), 11.5, 400, if waits { c.warn } else { c.dim });
            });
            f.gap(18.0);
        }
        Pill::Media => {
            let Some(t) = &st.track else { return };
            f.gap(8.0);
            f.add(30.0, |ui, r| {
                let r = r.center(30.0, 30.0);
                match &st.cover {
                    Some(k) => ui.p.image(&k.1, r, 9.0, 1.0),
                    None => ui.picture(&IconRef::App(t.app.clone()), r),
                }
                ui.spot(r, &t.title, 9.0, Act::FocusMediaApp).glow = None;
            });
            f.gap(10.0);
            let w = f.sh.measure(&t.title, 13.0, 600, None).0.max(f.sh.measure(&t.artist, 11.5, 400, None).0).ceil() + 2.0;
            let shown = w.clamp(60.0, 210.0);
            f.add(shown, |ui, r| {
                let full = ui.p.measure(&t.title, 13.0, 600);
                let (title, artist) = if t.artist.is_empty() { (r, None) } else { (rect(r.x, 6.0, r.w, 18.0), Some(rect(r.x, 23.0, r.w, 16.0))) };
                let style = Ui::style(13.0, 600, c.text, Align::Left);
                if full > r.w && st.cfg.look.marquee && st.look.animations {
                    ui.out.marquee = Some((title, t.title.clone(), style));
                } else {
                    ui.p.text(&t.title, title, style);
                }
                if let Some(a) = artist {
                    ui.text(&t.artist, a, 11.5, 400, c.dim);
                }
            });
            f.gap(10.0);
            f.add(24.0, |ui, r| {
                let b = r.center(24.0, 24.0);
                ui.icon_button(b, if t.playing { g::PAUSE } else { g::PLAY }, if t.playing { tr("Pause") } else { tr("Play") }, Act::Media(soul_platform::media::Cmd::Toggle));
            });
            f.gap(6.0);
            f.add(26.0, |ui, r| ui.out.wave = Some((r.center(26.0, 20.0), music_color(st))));
            f.gap(14.0);
            // Subtle bottom progress hairline when duration is known.
            if st.cfg.look.pill_progress && t.duration > 0.0 {
                let progress = (t.now() / t.duration).clamp(0.0, 1.0) as f32;
                let total_w = f.x;
                if let Some(ui) = &mut f.ui {
                    let bar_w = (total_w - 36.0).max(0.0);
                    if bar_w > 12.0 {
                        let line = rect(18.0, PILL_H - 2.5, bar_w, 2.0);
                        ui.p.fill(line, 1.0, c.track.alpha(0.35));
                        ui.p.fill(rect(line.x, line.y, bar_w * progress, line.h), 1.0, music_color(st).alpha(0.85));
                    }
                }
            }
        }
        Pill::Timer => {
            let Some(t) = &st.timer else { return };
            let left = t.left().as_secs_f32();
            f.gap(10.0);
            f.add(28.0, |ui, r| {
                ui.p.ring(r.cx(), r.cy(), 12.0, 3.0, left / t.total.max(1) as f32, c.accent, c.track);
                ui.p.icon(if t.focus { g::FOCUS } else { g::TIMER }, r, 11.0, c.dim);
            });
            f.gap(10.0);
            f.sized(&countdown(left.ceil() as i64), &countdown(t.total), 15.0, 600, c.text);
            f.gap(8.0);
            f.text(
                if t.paused.is_some() {
                    tr("Paused")
                } else if t.focus {
                    tr("Focus")
                } else {
                    tr("Timer")
                },
                12.5,
                400,
                c.dim,
            );
            f.gap(10.0);
            f.add(30.0, |ui, r| {
                let r = r.center(30.0, 30.0);
                let (gl, l) = if t.paused.is_some() { (g::PLAY, tr("Resume")) } else { (g::PAUSE, tr("Pause")) };
                ui.icon_button(r, gl, l, Act::TimerPause);
            });
            f.gap(8.0);
            if st.cfg.look.pill_progress && t.total > 0 {
                let progress = (1.0 - left / t.total as f32).clamp(0.0, 1.0);
                let total_w = f.x;
                if let Some(ui) = &mut f.ui {
                    let bar_w = (total_w - 32.0).max(0.0);
                    if bar_w > 12.0 {
                        let line = rect(16.0, PILL_H - 2.5, bar_w, 2.0);
                        ui.p.fill(line, 1.0, c.track.alpha(0.35));
                        ui.p.fill(rect(line.x, line.y, bar_w * progress, line.h), 1.0, c.accent.alpha(0.85));
                    }
                }
            }
        }
        Pill::Toast => {
            let Some(Toast { note: n, .. }) = &st.toast else { return };
            f.gap(16.0);
            f.add(32.0, |ui, r| match soul_core::color::Color::parse(&n.body) {
                _ if !n.aumid.is_empty() || n.face.is_some() => ui.sender(n, r.center(34.0, 34.0)),
                Some(picked) => ui.p.fill(r.center(30.0, 30.0), 9.0, picked),
                None if n.app == soul_core::APP => super::welcome::mark(ui, r.center(26.0, 26.0)),
                None => ui.p.icon(g::BELL, r, 20.0, c.dim),
            });
            f.gap(13.0);
            let body = n.body.replace('\n', " · ");
            let w = f.sh.measure(&n.title, 13.5, 600, None).0.max(f.sh.measure(&body, 12.5, 400, None).0).clamp(150.0, 330.0).ceil() + 2.0;
            f.add(w, |ui, r| {
                ui.text(if n.title.is_empty() { &n.app } else { &n.title }, rect(r.x, 11.0, r.w, 20.0), 13.5, 600, c.text);
                ui.text(if body.is_empty() { &n.app } else { &body }, rect(r.x, 31.0, r.w, 18.0), 12.5, 400, c.dim);
            });
            f.gap(8.0);
            f.add(30.0, |ui, r| {
                ui.icon_button(r.center(28.0, 28.0), g::CLOSE, tr("Dismiss"), Act::NoteDismiss(n.id));
            });
            f.gap(12.0);
        }
        Pill::Shot => {
            let Some((shot, item, place)) = st.shot.and_then(|s| Some((s, st.stash.get(s.id)?, shot_place(st)?))) else { return };
            f.gap(SHOT_GAP);
            f.add(place.w, |ui, r| {
                let r = r.center(place.w, place.h);
                match item.face().and_then(|p| st.icon(&format!("{}{p}", crate::icons::BIG))) {
                    Some(b) if !shot.away => {
                        ui.p.image(&b, r, SHOT_ROUND, 1.0);
                        ui.p.stroke(r, SHOT_ROUND, 1.0, c.line);
                    }
                    // Its place, until it is there.
                    _ => ui.p.fill(r, SHOT_ROUND, c.track),
                }
            });
            f.gap(11.0);
            let (title, sub) = (tr("Screenshot"), tr("Drag it anywhere"));
            let w = f.sh.measure(title, 13.0, 600, None).0.max(f.sh.measure(sub, 11.5, 400, None).0).ceil() + 2.0;
            f.add(w, |ui, r| {
                ui.text(title, rect(r.x, 6.0, r.w, 18.0), 13.0, 600, c.text);
                ui.text(sub, rect(r.x, 23.0, r.w, 16.0), 11.5, 400, c.dim);
            });
            f.gap(20.0);
        }
        Pill::Code => {
            let Some(k) = &st.code else { return };
            f.gap(18.0);
            f.icon(g::KEY, 14.0, c.dim);
            f.gap(9.0);
            f.text(&spaced(&k.digits), 16.0, 600, c.text);
            f.gap(10.0);
            f.icon(if k.copied { g::CHECK } else { g::COPY }, 14.0, if k.copied { c.good } else { c.dim });
            f.gap(18.0);
        }
        Pill::Volume => {
            let v = if st.sound.muted { 0.0 } else { st.sound.volume };
            f.gap(16.0);
            f.icon(volume_glyph(st), 16.0, c.text);
            f.gap(12.0);
            f.add(130.0, |ui, r| {
                let b = rect(r.x, r.cy() - 3.0, r.w, 6.0);
                ui.p.fill(b, 3.0, c.track);
                ui.p.fill(rect(b.x, b.y, (b.w * v).max(if v > 0.0 { 6.0 } else { 0.0 }), b.h), 3.0, c.accent);
            });
            f.gap(12.0);
            f.sized(&percent(v), "100%", 13.0, 600, c.text);
            f.gap(16.0);
        }
        Pill::Next(i) => {
            let e = &st.events[i];
            let min = (e.start - st.now + 59) / 60;
            f.gap(16.0);
            f.icon(g::CALENDAR, 15.0, c.accent);
            f.gap(10.0);
            let w = f.sh.measure(&e.title, 13.0, 600, None).0.min(210.0).ceil() + 1.0;
            f.add(w, |ui, r| ui.text(&e.title, r, 13.0, 600, c.text));
            f.gap(8.0);
            f.text(&if min > 0 { format!("{} {min} min", tr("in")) } else { tr("now").to_string() }, 12.5, 400, c.dim);
            f.gap(18.0);
        }
    }
}

/// `482913` → `482 913`.
pub fn spaced(d: &str) -> String {
    let n = d.chars().count();
    if n < 5 || d.contains(['-', ' ']) {
        return d.into();
    }
    d.chars().take(n / 2).chain([' ']).chain(d.chars().skip(n / 2)).collect()
}

/// A one-time code from a notification.
pub fn code(ui: &mut Ui) {
    let Some(k) = &ui.st.code else { return };
    let c = ui.c;
    let mut a = ui.p.area().inset(22.0, 20.0);
    let mut head = a.cut_top(22.0);
    ui.icon_button(head.cut_right(24.0), g::CLOSE, tr("Close"), Act::Close);
    ui.p.icon(g::KEY, head.cut_left(18.0), 14.0, c.dim);
    head.cut_left(8.0);
    ui.text(&format!("{} {}", tr("Code from"), k.from), head, 13.0, 400, c.dim);
    a.cut_top(16.0);
    let row = a.cut_top(60.0);
    let n = k.digits.chars().count();
    let half = if n >= 5 { n / 2 } else { n };
    let (w, gap, mid) = (((row.w - 16.0) / n as f32 - 6.0).min(48.0), 6.0, 14.0);
    let total = n as f32 * w + (n as f32 - 1.0) * gap + if half < n { mid - gap } else { 0.0 };
    let mut x = row.cx() - total / 2.0;
    for (i, ch) in k.digits.chars().enumerate() {
        let r = rect(x, row.y, w, row.h);
        ui.p.fill(r, 13.0, if k.copied { c.good.alpha(0.22) } else { c.card });
        ui.center(&ch.to_string(), r, 28.0, 600, if k.copied { c.good } else { c.text });
        x += w + if i + 1 == half { mid } else { gap };
    }
    let b = a.cut_bottom(38.0);
    let (gl, l) = if k.copied { (g::CHECK, tr("Copied")) } else { (g::COPY, tr("Copy")) };
    ui.button(b, Some(gl), l, if k.copied { Kind::Normal } else { Kind::Primary }, Act::CopyCode);
}

#[cfg(test)]
mod tests {
    use super::*;
    use soul_core::config::{Config, Island};
    use soul_core::widgets::CATALOG;

    #[test]
    fn codes_are_split_in_half() {
        assert_eq!(spaced("482913"), "482 913");
        assert_eq!(spaced("1234"), "1234");
        assert_eq!(spaced("AB-12-CD"), "AB-12-CD");
    }

    #[test]
    fn every_card_island_has_non_empty_detail() {
        let st = State::new(Config::default(), soul_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, polish: false });
        let mut count = 0;
        for spec in CATALOG {
            if let Island::Card(id) = spec.bar_island() {
                count += 1;
                let text = detail(&st, Island::Card(id));
                assert!(!text.is_empty(), "empty detail/tooltip for Island::Card({id:?})");
            }
        }
        assert_eq!(count, 24);
    }
}
