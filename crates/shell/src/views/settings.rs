//! Settings. Each page is a list of rows; every change applies at once.
use super::bar::{limit, utc};
use super::welcome::mark;
use crate::state::*;
use crate::ui::*;
use soul_core::config::*;
use soul_core::date::minutes;
use soul_core::i18n::{plural, tr};
use soul_core::release::Version;
use soul_core::usage::seats;
use soul_core::{rect, Rect};
use std::rc::Rc;

pub const W: f32 = 880.0;
pub const H: f32 = 620.0;
const NAV: f32 = 216.0;
const ROW_PAD: f32 = 16.0;
const ROW_RADIUS: f32 = 14.0;

fn page(p: Page) -> (char, &'static str) {
    match p {
        Page::General => (g::SETTINGS, tr("General")),
        Page::Look => (g::BRUSH, tr("Appearance")),
        Page::Bar => (g::APPS, tr("Bar")),
        Page::Home => (g::HOME, tr("Home panel")),
        Page::Search => (g::SEARCH, tr("Start and search")),
        Page::Alerts => (g::BELL, tr("Notifications")),
        Page::Keys => (g::KEYBOARD, tr("Shortcuts")),
        Page::Tweaks => (g::SHIELD, tr("Windows")),
        Page::Ai => (g::BOLT, tr("AI limits")),
        Page::Feeds => (g::GLOBE, tr("Weather and accounts")),
        Page::Privacy => (g::SHIELD, tr("Privacy")),
        Page::Diagnostics => (g::SPEED, tr("Diagnostics")),
        Page::About => (g::INFO, tr("About")),
    }
}

pub fn draw(ui: &mut Ui, p: Page) {
    let c = ui.c;
    let mut a = ui.p.area();
    let mut nav = a.cut_left(NAV).inset(12.0, 14.0);
    let mut top = nav.cut_top(46.0);
    top.cut_left(8.0);
    mark(ui, top.cut_left(22.0).center(20.0, 20.0));
    top.cut_left(10.0);
    ui.text(soul_core::APP, top, 15.0, 600, c.text);
    nav.cut_top(6.0);
    for x in Page::ALL {
        let r = nav.cut_top(37.0).inset(0.0, 1.5);
        let on = x == p;
        let (gl, name) = page(x);
        if on {
            ui.out.ring = Some((r, 12.0));
        }
        ui.spot(r, name, 12.0, Act::Open(What::Settings(x))).role = Role::Radio(on);
        let mut q = r.inset(11.0, 0.0);
        ui.p.icon(gl, q.cut_left(18.0), 15.0, if on { c.accent } else { c.dim });
        q.cut_left(11.0);
        ui.text(name, q, 13.0, if on { 600 } else { 400 }, c.text);
        if x == Page::About && ui.st.update.newer().is_some() {
            ui.p.circle(r.right() - 14.0, r.cy(), 3.5, c.accent);
        }
    }
    ui.p.fill(rect(a.x, a.y + 16.0, 1.0, a.h - 32.0), 0.0, c.line);
    let mut a = a.inset(26.0, 16.0);
    let mut head = a.cut_top(42.0);
    ui.icon_button(head.cut_right(34.0).center(32.0, 32.0), g::CLOSE, tr("Close"), Act::Close);
    ui.text(page(p).1, head, 20.0, 600, c.text);
    a.cut_top(8.0);
    // Measure the page by laying it out without painting.
    let h = {
        let mut l = List { ui, a: rect(0.0, 0.0, a.w, 1e5), dry: true };
        rows(&mut l, p);
        1e5 - l.a.h
    };
    ui.out.body = Some((a, h + 12.0));
}

pub fn body(ui: &mut Ui, p: Page) {
    let a = ui.p.area();
    rows(&mut List { ui, a, dry: false }, p);
}

struct List<'u, 'a, 'p> {
    ui: &'u mut Ui<'a, 'p>,
    a: Rect,
    dry: bool,
}

type Pick<'x> = (&'x str, bool, Change);

impl List<'_, '_, '_> {
    fn section(&mut self, s: &str) {
        self.a.cut_top(8.0);
        let r = self.a.cut_top(28.0);
        if !self.dry {
            self.ui.text(s, r.inset(4.0, 0.0), 12.5, 600, self.ui.c.dim);
        }
    }
    /// Inline controls use the padded content area. A switch uses the entire card.
    fn row(&mut self, title: &str, sub: &str, ctl: f32) -> Option<Rect> {
        self.card(title, sub, ctl).map(|r| r.inset(ROW_PAD, 0.0))
    }
    fn card(&mut self, title: &str, sub: &str, ctl: f32) -> Option<Rect> {
        let r = self.a.cut_top(if sub.is_empty() { 50.0 } else { 62.0 }).inset(0.0, 3.0);
        if self.dry {
            return None;
        }
        let c = self.ui.c;
        self.ui.p.fill(r, ROW_RADIUS, c.card);
        let q = r.inset(ROW_PAD, 0.0);
        let w = q.w - ctl - 14.0;
        if sub.is_empty() {
            self.ui.text(title, rect(q.x, q.y, w, q.h), 13.5, 400, c.text);
        } else {
            self.ui.text(title, rect(q.x, q.y + 9.0, w, 20.0), 13.5, 400, c.text);
            self.ui.text(sub, rect(q.x, q.y + 29.0, w, 18.0), 12.0, 400, c.faint);
        }
        Some(r)
    }
    fn toggle(&mut self, title: &str, sub: &str, on: bool, f: fn(&mut Config)) {
        self.switch(title, sub, on, Act::Set(Rc::new(f)));
    }
    fn switch(&mut self, title: &str, sub: &str, on: bool, act: Act) {
        if let Some(r) = self.card(title, sub, 44.0) {
            self.ui.toggle(r, ROW_PAD, ROW_RADIUS, on, title, act);
        }
    }
    fn pick(&mut self, title: &str, sub: &str, items: &[Pick]) {
        let w = items.iter().map(|i| self.ui.p.measure(i.0, 12.5, 600)).fold(0.0, f32::max) + 26.0;
        let w = (w * items.len() as f32).min((self.a.w - 2.0 * ROW_PAD) * 0.62);
        let Some(q) = self.row(title, sub, w) else { return };
        let r = rect(q.right() - w, q.cy() - 17.0, w, 34.0);
        let v: Vec<_> = items.iter().map(|(l, on, f)| (l.to_string(), *on, Act::Set(f.clone()))).collect();
        let from = self.ui.out.spots.len();
        self.ui.segments(r, &v);
        // Whoever cannot see the row hears which one it is.
        self.ui.out.spots[from..].iter_mut().for_each(|s| s.detail = title.into());
    }
    fn button(&mut self, title: &str, sub: &str, label: &str, act: Act) {
        let w = self.ui.p.measure(label, 13.0, 600) + 32.0;
        if let Some(q) = self.row(title, sub, w) {
            self.ui.button(rect(q.right() - w, q.cy() - 16.0, w, 32.0), None, label, Kind::Normal, act).detail =
                [title, sub].iter().filter(|s| !s.is_empty()).map(|s| s.to_string()).collect::<Vec<_>>().join(", ");
        }
    }
    fn field(&mut self, title: &str, sub: &str, f: Field, hint: &str) {
        let w = (self.a.w - 2.0 * ROW_PAD) * 0.36;
        if let Some(q) = self.row(title, sub, w) {
            self.ui.field(rect(q.right() - w, q.cy() - 17.0, w, 34.0), f, hint, None, 13.0);
            if let Some(s) = self.ui.out.spots.last_mut() {
                s.detail = title.into();
            }
        }
    }
    fn note(&mut self, s: &str) {
        let w = self.a.w - 8.0;
        let h = self.ui.p.shared().measure(s, 12.5, 400, Some(w)).1;
        let r = self.a.cut_top(h + 12.0);
        if !self.dry {
            self.ui.para(s, rect(r.x + 4.0, r.y + 4.0, w, h), 12.5, self.ui.c.dim);
        }
    }
}

macro_rules! picks {
    ($cur:expr, $a:ident . $b:ident; $($label:expr => $val:expr),+ $(,)?) => {
        &[$(($label, $cur == $val, Rc::new(|c: &mut Config| c.$a.$b = $val) as Change)),+]
    };
}

pub fn island_name(i: Island) -> &'static str {
    match i {
        Island::Status => tr("Clock and status"),
        Island::Pill => tr("Pill"),
        Island::Apps => tr("Apps"),
        Island::Memory => tr("Memory"),
        Island::Cpu => tr("Processor"),
        Island::Gpu => tr("Graphics"),
        Island::Disk => tr("Disks"),
        Island::Network => tr("Network"),
        Island::Ai => tr("AI limits"),
        Island::Hearth => "Hearth",
        Island::Sports => tr("Game day"),
        Island::Github => "GitHub",
        Island::ScreenTime => tr("Screen time"),
        Island::Wallpaper => tr("Wallpaper"),
        Island::Board => tr("Widgets"),
        Island::Card(id) => soul_core::widgets::find(id).map_or(id, |w| tr(w.name)),
    }
}

fn rows(l: &mut List, p: Page) {
    let st = l.ui.st;
    let cfg = &st.cfg;
    match p {
        Page::General => {
            l.section(tr("Basics"));
            l.pick(tr("Language"), "", picks!(cfg.general.language, general.language; tr("Automatic") => Lang::Auto, "English" => Lang::En, "Polski" => Lang::Pl));
            l.field(tr("What to call you"), "", Field::Name, st.user.split(' ').next().unwrap_or(""));
            l.pick(tr("Clock"), "", picks!(cfg.general.clock, general.clock; tr("Automatic") => Clock::Auto, "24 h" => Clock::H24, "12 h" => Clock::H12));
            l.toggle(tr("Week starts on Monday"), "", cfg.general.week_starts_monday, |c| c.general.week_starts_monday ^= true);
            l.section("Windows");
            l.switch(tr("Start with Windows"), "", st.autostart, Act::Autostart(!st.autostart));
            l.toggle(tr("Replace the taskbar"), tr("The Windows taskbar hides while this runs"), cfg.general.replace_taskbar, |c| c.general.replace_taskbar ^= true);
            l.toggle(tr("Step aside for games"), tr("Hides everything and lets go of the keyboard while a game is full screen"), cfg.games.step_aside, |c| c.games.step_aside ^= true);
        }
        Page::Look => {
            l.section(tr("Glass"));
            l.pick(tr("Theme"), "", picks!(cfg.look.theme, look.theme; tr("Dark") => Theme::Dark, tr("Light") => Theme::Light, tr("Like Windows") => Theme::Auto));
            l.pick(
                tr("Background"),
                tr("Live blurs what is behind; wallpaper costs less"),
                picks!(cfg.look.glass, look.glass; tr("Live") => Glass::Live, tr("Wallpaper") => Glass::Wallpaper, tr("Solid") => Glass::Solid),
            );
            material_picker(l);
            if let Some(q) = l.row(tr("Tint"), tr("How strongly the glass is coloured"), 230.0) {
                let r = rect(q.right() - 220.0, q.cy() - 15.0, 220.0, 30.0);
                l.ui.slider(r, (cfg.look.tint - 0.3) / 0.65, None, tr("Tint"), Slide::Tint);
            }
            accent(l);
            backglow(l);
            l.field(tr("Typeface"), tr("Name of an installed font; empty for the system one"), Field::Font, "Segoe UI");
            l.section(tr("Motion"));
            l.pick(tr("Character"), "", picks!(cfg.look.style, look.style; tr("Springy") => MotionStyle::Springy, tr("Calm") => MotionStyle::Calm));
            l.pick(tr("Speed"), "", picks!(cfg.look.speed, look.speed; tr("Relaxed") => MotionSpeed::Relaxed, tr("Normal") => MotionSpeed::Normal, tr("Snappy") => MotionSpeed::Snappy));
            l.toggle(tr("Scroll long titles"), "", cfg.look.marquee, |c| c.look.marquee ^= true);
            l.toggle(tr("Colour from the album cover"), "", cfg.look.album_colour, |c| c.look.album_colour ^= true);
            l.pick(
                tr("Visualizer style"),
                tr("Live audio bars on the media pill"),
                picks!(cfg.look.wave_style, look.wave_style;
                    tr("Bars") => WaveStyle::Bars,
                    tr("Wave") => WaveStyle::Wave,
                    tr("Pulse") => WaveStyle::Pulse,
                    tr("Minimal") => WaveStyle::Minimal
                ),
            );
            l.toggle(tr("Pill progress hairline"), tr("Subtle progress line along the pill for media and timers"), cfg.look.pill_progress, |c| c.look.pill_progress ^= true);
            if !st.look.animations {
                l.note(tr("Animation effects are switched off in Windows, so everything appears at once here too."));
            }
        }
        Page::Bar => {
            l.section(tr("Position"));
            let sc = cfg.bar.scale.clamp(0.70, 1.35);
            l.pick(
                tr("Interface scale"),
                tr("Unified size for the bar and all panels"),
                &[
                    ("85%", (sc - 0.85).abs() < 0.03, Rc::new(|c: &mut Config| c.bar.scale = 0.85) as Change),
                    ("100%", (sc - 1.00).abs() < 0.03, Rc::new(|c: &mut Config| c.bar.scale = 1.00) as Change),
                    ("115%", (sc - 1.15).abs() < 0.03, Rc::new(|c: &mut Config| c.bar.scale = 1.15) as Change),
                    ("130%", (sc - 1.30).abs() < 0.03, Rc::new(|c: &mut Config| c.bar.scale = 1.30) as Change),
                ],
            );
            let pct = format!("{}%", (sc * 100.0).round() as u32);
            if let Some(q) = l.row(tr("Fine scale"), &pct, 230.0) {
                let r = rect(q.right() - 220.0, q.cy() - 15.0, 220.0, 30.0);
                l.ui.slider(r, (sc - 0.70) / 0.65, None, tr("Fine scale"), Slide::BarScale);
            }
            l.pick(tr("Place on the screen"), "", picks!(cfg.bar.edge, bar.edge; tr("Bottom") => Edge::Bottom, tr("Top") => Edge::Top));
            l.toggle(tr("On every screen"), "", cfg.bar.all_screens, |c| c.bar.all_screens ^= true);
            l.pick(
                tr("Hide by itself"),
                tr("Touch the edge of the screen to bring it back"),
                picks!(cfg.bar.hide, bar.hide; tr("Never") => Hide::Never, tr("When in the way") => Hide::Covered, tr("Always") => Hide::Always),
            );
            match cfg.bar.hide {
                Hide::Never => l.toggle(tr("Keep space for the bar"), tr("Maximised windows end above it"), cfg.bar.reserve_space, |c| c.bar.reserve_space ^= true),
                Hide::Covered => l.note(tr("The bar leaves while a window reaches it. The pill still comes out for notifications, codes and the volume.")),
                Hide::Always => l.note(tr("The pill still comes out for notifications, codes and the volume.")),
            }
            l.section(tr("Islands"));
            l.note(tr("Drag islands along the bar to arrange them."));
            for i in Island::ALL.iter().copied().filter(|i| !i.fixed()) {
                let on = cfg.bar.order.contains(&i);
                l.switch(island_name(i), "", on, Act::Set(Rc::new(move |c| if on { c.bar.order.retain(|x| *x != i) } else { c.bar.order.push(i) })));
            }
            let custom_cards: Vec<&'static str> = cfg
                .bar
                .order
                .iter()
                .filter_map(|i| match i {
                    Island::Card(id) => Some(*id),
                    _ => None,
                })
                .collect();
            for id in custom_cards {
                let isl = Island::Card(id);
                l.switch(island_name(isl), tr("Pinned from Widgets gallery"), true, Act::Set(Rc::new(move |c| c.bar.order.retain(|x| *x != isl))));
            }
            l.section(tr("Quick settings tiles"));
            l.note(tr("Choose up to 8 tiles shown inside Quick Settings."));
            let tile_names: [(&str, &str); 12] = [
                ("quiet", tr("Quiet")),
                ("focus", tr("Focus")),
                ("theme", tr("Dark")),
                ("mic", tr("Mic mute")),
                ("caffeine", tr("Keep awake")),
                ("night", tr("Night light")),
                ("display", tr("Display")),
                ("picker", tr("Colour picker")),
                ("shot", tr("Screenshot")),
                ("cast", tr("Cast")),
                ("board", tr("Widgets")),
                ("soundscape", tr("Soundscape")),
            ];
            for (key, name) in tile_names {
                let on = cfg.quick.tiles.iter().any(|k| k == key);
                let k = key.to_string();
                l.switch(
                    name,
                    "",
                    on,
                    Act::Set(Rc::new(move |c| {
                        if let Some(p) = c.quick.tiles.iter().position(|x| x == &k) {
                            c.quick.tiles.remove(p);
                        } else {
                            c.quick.tiles.push(k.clone());
                            if c.quick.tiles.len() > 8 {
                                c.quick.tiles.remove(0);
                            }
                        }
                    })),
                );
            }
            l.section(tr("Apps"));
            l.toggle("Open pills on hover", "Rest on any island or pill to peek, move away to fold back", cfg.bar.hover_open, |c| c.bar.hover_open ^= true);
            l.toggle(tr("Magnify icons"), "", cfg.bar.magnify, |c| c.bar.magnify ^= true);
            l.toggle(tr("Show names while pointing"), "", cfg.bar.labels, |c| c.bar.labels ^= true);
            for id in &cfg.bar.hidden_apps {
                let k = id.clone();
                l.button(&st.app_name(id), tr("Hidden from the bar"), tr("Show again"), Act::Set(Rc::new(move |c| c.bar.hidden_apps.retain(|x| *x != k))));
            }
        }
        Page::Home => {
            l.section(tr("What the pill opens"));
            l.toggle(tr("Music"), "", cfg.home.media, |c| c.home.media ^= true);
            l.toggle(tr("Timer and focus"), "", cfg.home.timer, |c| c.home.timer ^= true);
            l.toggle(tr("Stash"), tr("Remembers what you copied"), cfg.home.stash, |c| c.home.stash ^= true);
            l.toggle(tr("To do"), "", cfg.home.todo, |c| c.home.todo ^= true);
            l.toggle(tr("Notifications"), "", cfg.home.notifications, |c| c.home.notifications ^= true);
            l.toggle(tr("Calendar"), "", cfg.home.calendar, |c| c.home.calendar ^= true);
            l.section(tr("Focus"));
            l.pick(tr("Length"), "", picks!(cfg.home.focus_minutes, home.focus_minutes; "15" => 15, "25" => 25, "45" => 45, "60" => 60, "90" => 90));
        }
        Page::Search => {
            l.section(tr("Search"));
            l.pick(
                tr("Search the web with"),
                "",
                picks!(cfg.search.engine, search.engine; "Google" => Engine::Google, "DuckDuckGo" => Engine::DuckDuckGo, "Bing" => Engine::Bing, "Brave" => Engine::Brave),
            );
            l.toggle(tr("Find files"), tr("Uses the index Windows already keeps"), cfg.search.files, |c| c.search.files ^= true);
            l.section(tr("Start"));
            l.toggle(tr("Show recent files"), "", cfg.search.recent, |c| c.search.recent ^= true);
            l.toggle(tr("Show all apps"), tr("Without them only the pinned ones; search still finds everything"), cfg.search.all_apps, |c| c.search.all_apps ^= true);
            l.section(tr("Custom search bangs"));
            for (k, url) in &cfg.search.bangs {
                let rem = k.clone();
                l.button(
                    &format!("{k} …"),
                    &short_url(url),
                    tr("Remove"),
                    Act::Set(Rc::new(move |c| {
                        c.search.bangs.remove(&rem);
                    })),
                );
            }
            l.field(tr("Add a bang"), tr("Format: key https://site.com/search?q={}"), Field::CustomBang, "mdn https://developer.mozilla.org/search?q={}");
            l.section(tr("Good to know"));
            l.note(tr("Try math, unit conversions (72f to c, 320ft to m), #hex colours, timer 10, snap left, kill app, clip query, hearth item, or yt/gh/wiki/maps."));
        }
        Page::Alerts => {
            l.section(tr("Notifications"));
            l.toggle(tr("Do not disturb"), tr("New ones wait quietly in the home panel"), cfg.alerts.do_not_disturb, |c| c.alerts.do_not_disturb ^= true);
            l.toggle(tr("Show in the pill"), "", cfg.alerts.in_pill, |c| c.alerts.in_pill ^= true);
            l.pick(tr("For how long"), "", picks!(cfg.alerts.seconds, alerts.seconds; "4 s" => 4, "6 s" => 6, "10 s" => 10, "20 s" => 20));
            l.toggle(tr("Offer login codes"), tr("A code from a message is one click from the clipboard"), cfg.alerts.codes, |c| c.alerts.codes ^= true);
            l.toggle(tr("Auto-clear code notifications"), tr("Removes the Windows toast right after grabbing a code so Action Center stays empty"), cfg.alerts.clear_code_toast, |c| {
                c.alerts.clear_code_toast ^= true
            });
            l.toggle(tr("Screenshots"), tr("They wait in the pill for a moment, to be dragged where you need them"), cfg.alerts.shots, |c| c.alerts.shots ^= true);
            l.section(tr("AI Agents"));
            l.pick(
                tr("Agents"),
                tr("The pill shows active and waiting sessions; click opens Mission Control"),
                picks!(cfg.alerts.agents, alerts.agents; tr("Off") => Agents::Off, tr("When needed") => Agents::Needed, tr("Also when done") => Agents::All),
            );
            l.toggle("Antigravity", tr("Watch local Antigravity brain transcripts"), cfg.alerts.antigravity, |c| c.alerts.antigravity ^= true);
            l.section(tr("Auto-quiet apps"));
            l.field(tr("Silence toasts while focused"), tr("Comma-separated executable names (e.g. zoom, ms-teams, obs64)"), Field::AutoQuiet, "zoom, ms-teams, obs64");
            l.section(tr("From other programs"));
            for id in &cfg.alerts.muted {
                let k = id.clone();
                l.button(&st.app_name(id), tr("Muted"), tr("Unmute"), Act::Set(Rc::new(move |c| c.alerts.muted.retain(|x| *x != k))));
            }
            if st.notes_denied {
                l.button(tr("Windows is not sharing notifications"), tr("Allow access in Windows settings"), tr("Open settings"), Act::Url("ms-settings:privacy-notifications".into()));
            }
            l.button(tr("Windows shows its own banners too"), tr("You can switch them off there"), tr("Open settings"), Act::Url("ms-settings:notifications".into()));
        }
        Page::Keys => {
            l.section(tr("Taken over from Windows"));
            l.toggle(tr("Windows key"), tr("Start, Win+1–9, Win+A, Win+B, Win+S"), cfg.general.win_key, |c| c.general.win_key ^= true);
            l.toggle("Alt+Tab", tr("Live window switcher; type to filter, Del closes"), cfg.general.alt_tab, |c| c.general.alt_tab ^= true);
            l.toggle(tr("Volume keys"), tr("The pill shows the volume instead of the Windows bubble"), cfg.general.media_keys, |c| c.general.media_keys ^= true);
            l.toggle(
                "Win+V",
                if cfg.feeds.clipboard { tr("What you copied, with pictures and a search") } else { tr("Needs “Remember what I copy”, under Privacy") },
                cfg.general.clips_key,
                |c| c.general.clips_key ^= true,
            );
            l.toggle("Win+W", tr("Open the Glass Widgets Board and widgets gallery"), cfg.board.win_w, |c| c.board.win_w ^= true);
            l.toggle("Win+N", tr("Open Notifications directly"), cfg.board.win_n, |c| c.board.win_n ^= true);
            l.toggle("Win+X", tr("Open the Power User menu"), cfg.board.win_x, |c| c.board.win_x ^= true);
            l.toggle("Win+Alt+Arrows", tr("Snap, center, pin on top and move windows across screens"), cfg.board.snap_keys, |c| c.board.snap_keys ^= true);
            l.toggle("Win+Shift+M", tr("Mute or unmute the microphone from anywhere"), cfg.board.mic_key, |c| c.board.mic_key ^= true);
            l.toggle("Win+Shift+C", tr("Pick any colour on screen and copy its hex code"), cfg.board.picker_key, |c| c.board.picker_key ^= true);
            l.toggle("Win+Shift+V", tr("Strip formatting and paste plain text into any app"), cfg.board.plain_paste_key, |c| c.board.plain_paste_key ^= true);
            l.toggle("Win+Shift+D", tr("Open the floating Drop Shelf for parked files"), cfg.board.shelf_key, |c| c.board.shelf_key ^= true);
            l.toggle(tr("Spacebar file preview"), tr("Tap Space on a selected file in File Explorer for instant QuickLook"), cfg.board.space_peek, |c| c.board.space_peek ^= true);
            l.section(tr("All shortcuts"));
            for (k, t) in [
                ("Win", tr("Start and search")),
                ("Win + 1…9", tr("Open or switch to an app on the bar")),
                ("Win + Shift + 1…9", tr("New window of that app")),
                ("Win + A", tr("Quick settings")),
                ("Win + B", tr("Apps in the background")),
                ("Win + V", tr("What you copied")),
                ("Win + Shift + V", tr("Paste as plain text")),
                ("Win + Shift + D", tr("Drop Shelf")),
                ("Space (Explorer)", tr("Quick preview")),
                ("Win + W", tr("Widgets")),
                ("Win + N", tr("Notifications")),
                ("Win + X", tr("Power User menu")),
                ("Win + Shift + M", tr("Mute microphone")),
                ("Win + Shift + C", tr("Colour picker")),
                ("Win + Alt + ←/→/↑/↓", tr("Snap active window")),
                ("Win + Alt + C / T", tr("Center focus or toggle Always on top")),
                ("Alt + Tab", tr("Switch windows")),
                ("Ctrl + ↵", tr("Open a result as administrator")),
                ("Esc", tr("Close")),
            ] {
                if let Some(q) = l.row(t, "", 190.0) {
                    let w = l.ui.p.measure(k, 12.5, 600) + 20.0;
                    let r = rect(q.right() - w, q.cy() - 13.0, w, 26.0);
                    l.ui.p.fill(r, 8.0, l.ui.c.track);
                    l.ui.center(k, r, 12.5, 600, l.ui.c.dim);
                }
            }
            l.note(tr("While a window that runs as administrator is in front, Windows keeps these keys to itself."));
        }
        Page::Tweaks => {
            if !st.tweaks_drifted.is_empty() {
                l.section(tr("Update Drift Guard"));
                let msg = format!("{} {}", st.tweaks_drifted.len(), tr("guarded tweaks were changed by Windows"));
                l.button(&msg, tr("Click Restore to re-apply your locked preferences"), tr("Restore all"), Act::RestoreDriftedTweaks);
            }
            l.section(tr("Annoyance Shield"));
            l.note(tr("Safe, reversible per-user Windows 11 fixes (no admin required). Guarded switches alert you if Windows Update resets them."));
            for t in &st.tweaks {
                let guarded = cfg.tweaks.guarded.contains_key(t.id);
                if let Some(r) = l.card(tr(t.name), tr(t.summary), 124.0) {
                    let gw = l.ui.p.measure(if guarded { tr("Guarded") } else { tr("Guard") }, 11.5, 600) + 18.0;
                    let gr = rect(r.right() - ROW_PAD - 44.0 - 10.0 - gw, r.cy() - 13.0, gw, 26.0);
                    l.ui.p.fill(gr, 8.0, if guarded { l.ui.c.accent.alpha(0.22) } else { l.ui.c.track });
                    l.ui.center(if guarded { tr("Guarded") } else { tr("Guard") }, gr, 11.5, 600, if guarded { l.ui.c.accent } else { l.ui.c.dim });
                    l.ui.spot(gr, tr("Guard against Windows Updates"), 8.0, Act::GuardTweak(t.id, !guarded)).role = Role::Toggle(guarded);
                    let sw_r = rect(r.right() - ROW_PAD - 44.0, r.y, 44.0 + ROW_PAD, r.h);
                    l.ui.toggle(sw_r, ROW_PAD, ROW_RADIUS, t.enabled, tr(t.name), Act::ToggleTweak(t.id, !t.enabled));
                }
            }
            l.button(tr("Apply Explorer tweaks"), tr("Classic right-click menu needs a quick File Explorer restart"), tr("Restart Explorer"), Act::RestartExplorer);
            l.section(tr("Multi-Monitor Window Rescue"));
            l.toggle(tr("Auto-restore windows after sleep"), tr("Snapshots open window positions per display setup and rescues displaced windows on wake"), cfg.tweaks.auto_rescue, |c| {
                c.tweaks.auto_rescue ^= true
            });
            l.button(tr("Save current layout"), tr("Snapshot all visible windows for this monitor setup"), tr("Snapshot"), Act::RescueSnapshot);
            l.button(tr("Restore saved layout"), tr("Put windows back where they belong on these monitors"), tr("Restore"), Act::RescueRestore);
            l.section(tr("Quick Snippets"));
            for s in &st.snippets.items {
                l.button(&format!("{}  ·  {}", s.trigger, s.title), &s.body, tr("Remove"), Act::DeleteSnippet(s.trigger.clone()));
            }
            l.field(tr("Add a snippet"), tr("Format: ;trigger | text (supports {{date}}, {{time}}, {{iso}}, {{clip}})"), Field::SnippetAdd, ";sig | Best, Gage");
        }
        Page::Ai => {
            l.section(tr("Where the numbers come from"));
            match st.found.t3 {
                Some(n) => {
                    let sub = format!("{} {}", tr("Found:"), plural(n as u64, "account with limits", "accounts with limits", ["konto z limitami", "konta z limitami", "kont z limitami"]));
                    l.toggle("T3 Code", &sub, cfg.ai.t3, |c| c.ai.t3 ^= true)
                }
                None => {
                    l.row("T3 Code", tr("Not on this PC. It knows the limits of all accounts you use in it"), 0.0);
                }
            }
            if st.claude_ready {
                l.row("Claude Code", tr("Connected: limits update while you use it"), 0.0);
            } else {
                l.button("Claude Code", tr("Reads your limits from its status line, never your account"), tr("Connect"), Act::ClaudeSetup);
            }
            l.toggle("Gemini", "Reads gemini-limits.json in your Windows Soul data folder", cfg.ai.gemini, |c| c.ai.gemini ^= true);
            l.toggle("Codex", tr("Reads what it writes down on this PC"), cfg.ai.codex, |c| c.ai.codex ^= true);
            for (i, s) in cfg.ai.sources.iter().enumerate() {
                let name = if s.starts_with("https://") { short_url(s) } else { soul_platform::util::file_stem(s) };
                let sub = match st.found.own.get(i) {
                    Some(0) => tr("No limits in there").to_string(),
                    Some(n) => plural(*n as u64, "account with limits", "accounts with limits", ["konto z limitami", "konta z limitami", "kont z limitami"]),
                    None => String::new(),
                };
                let gone = s.clone();
                l.button(&name, &sub, tr("Remove"), Act::Set(Rc::new(move |c| c.ai.sources.retain(|x| *x != gone))));
            }
            l.field(tr("Something else"), tr("A JSON file or an https:// address"), Field::Limits, "C:\\…\\limits.json");
            l.button(tr("Example of such a file"), tr("Any program or script can write one"), tr("Copy"), Act::Copy(EXAMPLE.into()));
            if !st.accounts.is_empty() {
                l.section(tr("Accounts"));
                for (p, seat) in st.accounts.iter().zip(seats(&cfg.ai, &st.accounts)) {
                    let used = p.main(cfg.ai.number, utc(st)).map_or(String::new(), |w| limit(&cfg.ai, w.used));
                    let sub = if p.maker == p.name { used } else { format!("{}, {used}", p.maker) };
                    let to = |s: Seat| -> Change {
                        let id = p.id.clone();
                        Rc::new(move |c: &mut Config| {
                            c.ai.accounts.insert(id.clone(), s);
                        })
                    };
                    l.pick(&p.name, &sub, &[(tr("On the bar"), Seat::Bar), (tr("In the panel"), Seat::Panel), (tr("Hidden"), Seat::Hidden)].map(|(n, s)| (n, seat == s, to(s))));
                }
            }
            l.section(tr("On the bar"));
            l.pick(
                tr("How much to show"),
                tr("A click always shows everything"),
                picks!(cfg.ai.detail, ai.detail; tr("Only rings") => Detail::Rings, tr("Numbers") => Detail::Numbers, tr("Names too") => Detail::Names),
            );
            l.pick(tr("Numbers and rings show"), "", picks!(cfg.ai.count, ai.count; tr("What is left") => Count::Left, tr("What is used") => Count::Used));
            l.pick(tr("Which limit"), "", picks!(cfg.ai.number, ai.number; tr("The most used") => Number::Fullest, tr("Session") => Number::Session, tr("Week") => Number::Week));
            let on = cfg.bar.order.contains(&Island::Ai);
            l.switch(tr("Show this island"), "", on, Act::Set(Rc::new(move |c| if on { c.bar.order.retain(|x| *x != Island::Ai) } else { c.bar.order.push(Island::Ai) })));
            l.section(tr("Notifications"));
            l.toggle(tr("Tell me about my limits"), tr("When one is nearly used up, and when it is back"), cfg.ai.warn, |c| c.ai.warn ^= true);
        }
        Page::Feeds => {
            l.section(tr("Weather"));
            match &cfg.weather.town {
                Some(t) => l.button(&t.name, &t.region, tr("Remove"), Act::Set(Rc::new(|c| c.weather.town = None))),
                None => {
                    l.field(tr("Town"), tr("Weather comes from Open-Meteo once you choose one"), Field::Town, tr("Search for a town"));
                    for t in st.towns.iter().take(6) {
                        l.button(&t.name, &t.region, tr("Choose"), Act::Town(t.clone()));
                    }
                }
            }
            l.pick(tr("Units"), "", picks!(cfg.weather.units, weather.units; "°C" => Units::Celsius, "°F" => Units::Fahrenheit));
            l.toggle("Show wind on the bar", "Handy for disc golf and outdoor plans", cfg.weather.show_wind, |c| c.weather.show_wind ^= true);
            l.section(tr("Calendars"));
            for acct in &st.cal_accounts {
                let is_default = st.cal_default_id.as_deref() == Some(acct.id.as_str());
                let title = format!("{} · {}", acct.provider.display_name(), acct.label);
                let sub = if !acct.last_error.is_empty() {
                    format!("{} · {}", tr("Offline / cached"), acct.last_error)
                } else if is_default {
                    tr("Default write calendar · Syncs every 3 min").to_string()
                } else {
                    tr("Connected · Syncs every 3 min").to_string()
                };
                let disc_label = tr("Disconnect");
                let def_label = if is_default { tr("Default") } else { tr("Set default") };
                let disc_w = l.ui.p.measure(disc_label, 13.0, 600) + 28.0;
                let def_w = l.ui.p.measure(def_label, 13.0, 600) + 28.0;
                let total_w = disc_w + def_w + 8.0;
                if let Some(q) = l.row(&title, &sub, total_w) {
                    let disc_r = rect(q.right() - disc_w, q.cy() - 16.0, disc_w, 32.0);
                    let def_r = rect(disc_r.x - 8.0 - def_w, q.cy() - 16.0, def_w, 32.0);
                    let def_kind = if is_default { Kind::Primary } else { Kind::Normal };
                    l.ui.button(def_r, None, def_label, def_kind, Act::CalSetDefault(acct.id.clone()));
                    l.ui.button(disc_r, None, disc_label, Kind::Normal, Act::CalDisconnect(acct.id.clone()));
                }
            }
            if !st.cal_accounts.is_empty() || !st.cal_status.is_empty() {
                let status = if !st.cal_status.is_empty() {
                    st.cal_status.clone()
                } else if st.cal_pending > 0 {
                    format!("{} {}", st.cal_pending, tr("queued changes waiting to sync"))
                } else {
                    tr("Two-way sync active (tokens encrypted with Windows DPAPI)").to_string()
                };
                l.button(tr("Calendar sync"), &status, tr("Sync now"), Act::CalSyncNow);
            }
            l.field(tr("Google OAuth Client ID"), tr("Desktop OAuth 2.0 PKCE client ID (or SOUL_GOOGLE_CLIENT_ID)"), Field::CalGoogleClientId, "….apps.googleusercontent.com");
            l.field(tr("Google OAuth Client Secret"), tr("Desktop OAuth client secret (or SOUL_GOOGLE_CLIENT_SECRET, encrypted with DPAPI)"), Field::CalGoogleClientSecret, tr("Client secret…"));
            l.button("Google Calendar", tr("Two-way OAuth 2.0 PKCE sync with Google Meet links"), tr("Connect"), Act::CalConnectGoogle);
            l.field(tr("Outlook OAuth Client ID"), tr("Microsoft Entra app client ID (or SOUL_OUTLOOK_CLIENT_ID)"), Field::CalOutlookClientId, "xxxxxxxx-xxxx-…");
            l.button("Microsoft Outlook", tr("Two-way Microsoft Graph sync with Teams links"), tr("Connect"), Act::CalConnectOutlook);
            l.field(tr("CalDAV server URL"), tr("HTTPS calendar collection URL (Fastmail, Nextcloud, iCloud)"), Field::CalDavUrl, "https://…");
            l.field(tr("CalDAV username"), tr("Account email or username"), Field::CalDavUser, "you@example.com");
            l.field(tr("CalDAV password"), tr("App-specific password (encrypted locally with DPAPI)"), Field::CalDavPass, tr("App password…"));
            l.button("CalDAV", tr("Two-way WebDAV / iCalendar sync with ETag change detection"), tr("Connect"), Act::CalConnectCalDav);
            for (i, u) in cfg.feeds.calendars.iter().enumerate() {
                l.button(
                    &short_url(u),
                    tr("Read-only .ics feed · Refreshes every half hour"),
                    tr("Remove"),
                    Act::Set(Rc::new(move |c| {
                        if i < c.feeds.calendars.len() {
                            c.feeds.calendars.remove(i);
                        }
                    })),
                );
            }
            l.field(tr("Add a calendar"), tr("Private .ics address from Google, Outlook or Apple"), Field::Calendar, "https://…");
            l.section(tr("Accounts"));
            l.field("GitHub", tr("Shows public contributions of this user"), Field::Github, tr("User name"));
            l.field(tr("Game day teams"), tr("Comma-separated: nfl:DAL, nba:DAL, mlb:TEX, nhl:DAL"), Field::SportsTeams, "nfl:DAL");
            l.section("Hearth");
            l.field(tr("Household passcode"), tr("Enter your Hearth passcode and press Connect (encrypted locally with DPAPI)"), Field::HearthPasscode, tr("Enter Hearth passcode…"));
            let h_status = if !st.hearth_status.is_empty() {
                st.hearth_status.as_str()
            } else if st.hearth_sync_ready {
                tr("Connected — syncing live every 45s")
            } else {
                tr("Enter your passcode above to connect live")
            };
            l.button(tr("Hearth live sync"), h_status, tr("Connect"), Act::HearthConnect);
            l.field(tr("Hearth Supabase URL"), tr("Project REST URL for live household sync"), Field::HearthUrl, "https://….supabase.co");
            l.field(tr("Hearth API key"), tr("Publishable or anon key (stored locally only)"), Field::HearthKey, "sb_publishable_…");
            l.field(tr("Household ID"), tr("Filled automatically when you connect with passcode"), Field::HearthHousehold, "xxxxxxxx-xxxx-…");
            l.field(tr("Hearth web URL"), tr("Optional link for the Open button"), Field::HearthAppUrl, "https://…");
            l.button(tr("Custom Hearth settings"), tr("Save custom server URL or household ID"), tr("Save"), Act::HearthSaveSync);
        }
        Page::Privacy => {
            l.section(tr("What stays here"));
            l.note(tr("There is no account and no tracking. Notes, codes, clipboard and screen time live in one folder on this PC and are never sent anywhere."));
            l.toggle(tr("Remember what I copy"), tr("Passwords from password managers are always skipped"), cfg.feeds.clipboard, |c| c.feeds.clipboard ^= true);
            l.section(tr("What goes online"));
            l.note(tr("GitHub is asked for new versions, unless you switch that off. The rest only if you switch it on: weather (Open-Meteo), calendars at the addresses you add, public contributions from GitHub. Web searches open in your browser."));
            l.button(tr("Your data"), "", tr("Open folder"), Act::Url(soul_platform::util::data_dir().to_string_lossy().into_owned()));
        }
        Page::Diagnostics => {
            l.section(tr("Runtime health"));
            let ram = if st.own_ram > 0 { bytes(st.own_ram) } else { "—".into() };
            if let Some(mut q) = l.row(tr("Working set memory"), tr("Native Rust + DirectComposition footprint"), 110.0) {
                l.ui.right(&ram, q.cut_right(110.0), 15.0, 600, l.ui.c.accent);
            }
            l.note(&format!(
                "{}: {ram} · {}: {} · {}: {} · {}: {}",
                tr("Memory"),
                tr("Cached icons"),
                st.icons.borrow().len(),
                tr("Screens"),
                st.surface_count.max(1),
                tr("Active timers"),
                st.timer_count
            ));
            l.section(tr("Displays"));
            if st.displays.is_empty() {
                for m in soul_platform::util::monitors() {
                    let sub = format!("{}×{} @ {}% DPI", m.w, m.h, (m.scale * 100.0).round() as u32);
                    l.row(if m.primary { tr("Primary monitor") } else { tr("Monitor") }, &sub, 0.0);
                }
            } else {
                for d in &st.displays {
                    let hdr = if d.hdr_enabled { " · HDR" } else { "" };
                    let sub = format!("{}×{} @ {} Hz{hdr}", d.width, d.height, d.hz);
                    l.row(&d.name, &sub, 0.0);
                }
            }
            l.section(tr("Configuration & backup"));
            l.note(tr("Editing config.toml directly hot-reloads appearance, bar layout and hotkeys automatically."));
            l.button(tr("Export settings backup"), tr("Save a timestamped copy of config.toml"), tr("Export"), Act::ExportBackup);
            l.button(tr("Data folder"), tr("Config, logs, vault and clipboard cache"), tr("Open folder"), Act::Url(soul_platform::util::data_dir().to_string_lossy().into_owned()));
        }
        Page::About => {
            l.section(soul_core::APP);
            let u = &st.update;
            let title = format!("{} {}", tr("Version"), Version::own());
            let last = || u.looked.map_or(String::new(), |t| format!("{} {}", tr("looked at"), st.clock(minutes(t))));
            match (&u.stage, u.newer()) {
                (Stage::Fetching(_) | Stage::Ready, _) => drop(l.row(&title, tr("Fetching the new version"), 0.0)),
                (_, Some(r)) => l.button(&title, &tr("Windows Soul {} is here").replace("{}", &r.version.to_string()), tr("See what is new"), Act::Open(What::Update)),
                (Stage::Looking, _) => drop(l.row(&title, tr("Looking for a new version…"), 0.0)),
                (Stage::Failed(e), _) => l.button(&title, e, tr("Look again"), Act::LookForUpdate),
                (Stage::Rest, None) if u.looked.is_some() => l.button(&title, &format!("{} · {}", tr("This is the newest version"), last()), tr("Look again"), Act::LookForUpdate),
                (Stage::Rest, None) => l.button(&title, "", tr("Look for a new one"), Act::LookForUpdate),
            }
            l.toggle(tr("Look for new versions"), tr("Asks GitHub a few times a day; nothing is installed by itself"), cfg.general.updates, |c| c.general.updates ^= true);
            l.note(tr("Free software under the GPL 3.0 licence. An independent project, not connected with Microsoft."));
            l.button(tr("Quit"), tr("The Windows taskbar comes back at once"), tr("Quit"), Act::Quit);
        }
    }
}

/// Limits from anywhere, in the format of `usage::own`.
const EXAMPLE: &str = r#"{"name": "Budget", "windows": [{"label": "Tokens", "used": 40, "of": 200, "resets_at": "2027-02-01", "minutes": 43200}]}"#;

fn material_picker(l: &mut List) {
    use soul_core::color::{rgb, Material};
    let r = l.a.cut_top(134.0).inset(0.0, 3.0);
    if l.dry {
        return;
    }
    let c = l.ui.c;
    let cur = l.ui.st.cfg.look.material;
    l.ui.p.fill(r, ROW_RADIUS, c.card);
    let mut q = r.inset(ROW_PAD, 10.0);
    l.ui.text(tr("Material"), q.cut_top(20.0), 13.5, 400, c.text);
    l.ui.text(tr("Curated glass tint, optical grain and rim sheen"), q.cut_top(18.0), 12.0, 400, c.faint);
    q.cut_top(8.0);
    let items: [(Material, &str, soul_core::color::Color); 6] = [
        (Material::Adaptive, tr("Adaptive"), l.ui.st.accent),
        (Material::Obsidian, "Obsidian", rgb(0x161820)),
        (Material::Quartz, "Quartz", rgb(0xe6eaf4)),
        (Material::Liquid, tr("Liquid"), rgb(0x74b9ff)),
        (Material::WarmHearth, "Hearth", rgb(0xe09f67)),
        (Material::Midnight, "Midnight", rgb(0x283668)),
    ];
    for row in items.chunks(3) {
        let strip = q.cut_top(30.0);
        q.cut_top(6.0);
        for ((m, name, swatch), cell) in row.iter().zip(strip.columns(3, 8.0)) {
            let on = *m == cur;
            l.ui.p.fill(cell, 9.0, if on { c.accent.alpha(0.22) } else { c.track });
            if on {
                l.ui.p.stroke(cell.inset(0.5, 0.5), 8.5, 1.5, c.accent);
            }
            let dot = rect(cell.x + 8.0, cell.cy() - 6.0, 12.0, 12.0);
            l.ui.p.circle(dot.cx(), dot.cy(), 6.0, *swatch);
            l.ui.p.stroke(dot, 6.0, 1.0, c.line);
            l.ui.text(name, rect(cell.x + 26.0, cell.y, cell.w - 30.0, cell.h), 12.0, if on { 600 } else { 400 }, c.text);
            let m = *m;
            l.ui.spot(cell, name, 9.0, Act::Set(Rc::new(move |cfg| cfg.look.material = m))).role = Role::Radio(on);
        }
    }
}

fn backglow(l: &mut List) {
    let st = l.ui.st;
    let cfg = &st.cfg.look;
    l.toggle(tr("Glass backglow"), tr("Soft coloured ambient halo behind every island and panel"), cfg.glow, |c| c.look.glow ^= true);
    if !cfg.glow {
        return;
    }
    let cur = cfg.glow_color.clone();
    if let Some(q) = l.row(tr("Backglow colour"), tr("Automatic follows the active accent"), 290.0) {
        let c = l.ui.c;
        let choices = ["", "#7aa2f7", "#a78bfa", "#f472b6", "#fb7185", "#f6c46e", "#fb923c", "#4ade80", "#2dd4bf"];
        let mut x = q.right();
        for hex in choices.iter().rev() {
            let r = rect(x - 28.0, q.cy() - 13.0, 26.0, 26.0);
            x -= 31.0;
            let col = soul_core::color::Color::parse(hex).unwrap_or(st.pal.accent);
            l.ui.p.circle(r.cx(), r.cy(), 10.0, col);
            if hex.is_empty() {
                l.ui.center("A", r, 11.0, 600, soul_core::color::rgb(0x101014));
            }
            if *hex == cur {
                l.ui.p.ring(r.cx(), r.cy(), 12.6, 1.8, 1.0, c.text, c.text);
            }
            let v = hex.to_string();
            let name = if hex.is_empty() { tr("Automatic") } else { hex };
            l.ui.spot(r, name, 13.0, Act::Set(Rc::new(move |c| c.look.glow_color = v.clone()))).role = Role::Radio(*hex == cur);
        }
    }
    l.field(tr("Custom backglow hex"), tr("Any #rrggbb colour; empty follows accent"), Field::GlowColor, "#ff55aa");
    let pct = format!("{}%", (cfg.glow_strength * 100.0).round() as u32);
    if let Some(q) = l.row(tr("Backglow intensity"), &pct, 230.0) {
        let r = rect(q.right() - 220.0, q.cy() - 15.0, 220.0, 30.0);
        l.ui.slider(r, (cfg.glow_strength - 0.15) / 0.85, None, tr("Backglow intensity"), Slide::GlowStrength);
    }
}

fn accent(l: &mut List) {
    let st = l.ui.st;
    let cur = st.cfg.look.accent.clone();
    let Some(q) = l.row(tr("Accent"), tr("Automatic follows the wallpaper"), 290.0) else { return };
    let c = l.ui.c;
    let choices = ["", "#7aa2f7", "#a78bfa", "#f472b6", "#fb7185", "#fb923c", "#facc15", "#4ade80", "#2dd4bf"];
    let mut x = q.right();
    for hex in choices.iter().rev() {
        let r = rect(x - 28.0, q.cy() - 13.0, 26.0, 26.0);
        x -= 31.0;
        let col = soul_core::color::Color::parse(hex).unwrap_or(st.accent);
        l.ui.p.circle(r.cx(), r.cy(), 10.0, col);
        if hex.is_empty() {
            l.ui.center("A", r, 11.0, 600, soul_core::color::rgb(0x101014));
        }
        if *hex == cur {
            l.ui.p.ring(r.cx(), r.cy(), 12.6, 1.8, 1.0, c.text, c.text);
        }
        let v = hex.to_string();
        let name = if hex.is_empty() { tr("Automatic") } else { hex };
        l.ui.spot(r, name, 13.0, Act::Set(Rc::new(move |c| c.look.accent = v.clone()))).role = Role::Radio(*hex == cur);
    }
}

fn short_url(u: &str) -> String {
    let host = u.split("//").nth(1).unwrap_or(u).split('/').next().unwrap_or(u);
    format!("{host}/…")
}
