//! Quick settings: what the status island grows into.
use super::bar::{battery_glyph, net_glyph, percent, volume_glyph};
use crate::state::*;
use crate::ui::*;
use soul_core::i18n::tr;
use soul_core::{rect, Rect};
use soul_platform::power::Mode;
use std::rc::Rc;

const W: f32 = 384.0;
const PAD: f32 = 16.0;
const TRAY_COLS: usize = 8;

fn tray(st: &State) -> Vec<usize> {
    st.tray
        .iter()
        .enumerate()
        .filter(|(_, i)| {
            if i.hidden || i.of_windows() {
                return false;
            }
            let id = i.stable_id();
            !st.cfg.bar.hidden_tray.contains(&id) && !st.cfg.bar.pinned_tray.contains(&id)
        })
        .map(|(i, _)| i)
        .collect()
}

/// Visible, non-hidden tray icons pinned directly to the floating bar, in pin order.
pub fn pinned_tray(st: &State) -> Vec<usize> {
    let mut out = vec![];
    for key in &st.cfg.bar.pinned_tray {
        if st.cfg.bar.hidden_tray.contains(key) {
            continue;
        }
        if let Some((idx, _)) = st.tray.iter().enumerate().find(|(_, i)| !i.hidden && !i.of_windows() && i.stable_id() == *key) {
            if !out.contains(&idx) {
                out.push(idx);
            }
        }
    }
    out
}

/// Human-readable label for a tray icon's `stable_id`, preferring a live icon's tooltip or exe name.
pub fn tray_label(st: &State, stable_id: &str) -> String {
    if let Some(t) = st.tray.iter().find(|i| i.stable_id() == stable_id) {
        let tip = t.tip.lines().find(|l| !l.trim().is_empty()).unwrap_or("").trim();
        if !tip.is_empty() {
            return tip.to_string();
        }
        if !t.exe.is_empty() {
            let stem = soul_platform::util::file_stem(&t.exe);
            if !stem.is_empty() {
                return stem;
            }
        }
    }
    if let Some(rest) = stable_id.strip_prefix("exe:") {
        let path = rest.rsplit_once(':').map_or(rest, |(p, _)| p);
        let stem = soul_platform::util::file_stem(path);
        if !stem.is_empty() {
            return stem;
        }
    }
    stable_id.to_string()
}

/// Render a single tray icon (or a clear fallback glyph when no bitmap is available)
/// and register its click/menu/tooltip spot.
pub fn draw_tray_icon(ui: &mut Ui, idx: usize, q: Rect, icon_size: f32, radius: f32) {
    let t = &ui.st.tray[idx];
    let tip = if t.tip.is_empty() { tr("App in the background").to_string() } else { t.tip.replace(['\r', '\n'], " ") };
    let s = ui.spot(q, &tip, radius, Act::Tray(idx));
    s.alt = Act::TrayMenu(idx);
    // v4+ icons without NIF_SHOWTIP draw their own popup on NIN_POPUPOPEN.
    if t.version < 4 || t.show_tip {
        s.tip = Some(tip);
    }
    let ir = q.center(icon_size, icon_size);
    if t.image.is_some() {
        ui.picture(&IconRef::File(format!("tray:{idx}")), ir);
    } else {
        ui.p.icon(g::APPS, ir, icon_size * 0.8, ui.c.dim);
    }
}
fn brightness(st: &State, ctx: Ctx) -> Option<&soul_platform::power::Screen> {
    st.screens.iter().find(|s| s.monitor == ctx.monitor)
}

#[test]
fn brightness_never_controls_a_different_screen() {
    let look = soul_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, polish: false };
    let mut st = State::new(Default::default(), look);
    let ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 };
    st.screens.push(soul_platform::power::Screen { monitor: 2, level: 0.5 });
    assert!(brightness(&st, ctx).is_none());
    st.screens.push(soul_platform::power::Screen { monitor: 1, level: 0.3 });
    assert_eq!(brightness(&st, ctx).unwrap().level, 0.3);
}

#[test]
fn tray_filtering_keeps_bitmapless_and_splits_pinned_and_hidden() {
    let look = soul_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, polish: false };
    let mut st = State::new(Default::default(), look);
    let make = |uid: u32, exe: &str| {
        let mut icon = soul_platform::tray::Icon::default();
        icon.hwnd = 100 + uid as isize;
        icon.uid = uid;
        icon.tip = format!("App {uid}");
        icon.show_tip = true;
        icon.exe = exe.into();
        icon.version = 4;
        icon
    };
    st.tray.push(make(1, r"C:\Apps\Vpn.exe"));
    st.tray.push(make(2, r"C:\Apps\Chat.exe"));
    st.tray.push(make(3, r"C:\Apps\Noisy.exe"));
    st.cfg.bar.pinned_tray = vec![st.tray[0].stable_id()];
    st.cfg.bar.hidden_tray = vec![st.tray[2].stable_id()];
    assert_eq!(pinned_tray(&st), vec![0]);
    assert_eq!(tray(&st), vec![1]);
    assert_eq!(tray_label(&st, &st.tray[2].stable_id()), "App 3");
    assert_eq!(tray_label(&st, r"exe:c:\tools\helper.exe:9"), "helper");
}

pub fn size(st: &State, ctx: Ctx, q: Quick) -> (f32, f32) {
    let h = match q {
        Quick::Main => {
            let sliders = 1.0 + brightness(st, ctx).is_some() as u8 as f32;
            let n = tray(st).len().div_ceil(TRAY_COLS) as f32;
            PAD * 2.0 + 2.0 * 62.0 + 8.0 + 12.0 + sliders * 48.0 + 2.0 * 66.0 + 8.0 + 44.0 + 12.0 + if n > 0.0 { 28.0 + n * 42.0 + 8.0 } else { 0.0 } + 36.0
        }
        Quick::Wifi | Quick::Bluetooth => 440.0,
        Quick::Sound => {
            let guard = if !st.in_use.microphone.is_empty() || !st.in_use.camera.is_empty() { 44.0 } else { 0.0 };
            let mics = if st.sound.mic_devices.is_empty() { 0.0 } else { 32.0 + 46.0 + st.sound.mic_devices.len() as f32 * 44.0 };
            (PAD * 2.0 + 48.0 + guard + 28.0 + st.sound.devices.len() as f32 * 44.0 + mics + 44.0 + st.sound.sessions.len().max(1) as f32 * 56.0).min(640.0)
        }
        Quick::Power => PAD * 2.0 + 48.0 + 78.0 + if st.battery.is_some() { 76.0 } else { 0.0 } + if st.mode.is_some() { 28.0 + 40.0 + 12.0 } else { 0.0 } + 28.0 + st.plans.len() as f32 * 42.0 + 44.0,
        Quick::Display => {
            let cards: f32 = st.displays.iter().map(|d| 88.0 + if d.hdr_supported { 38.0 } else { 0.0 } + if !d.inputs.is_empty() { 38.0 } else { 0.0 }).sum();
            (PAD * 2.0 + 48.0 + 56.0 + cards.max(100.0) + 84.0 + 46.0).min(640.0)
        }
    };
    (W, h.min(ctx.h - 24.0))
}

pub fn draw(ui: &mut Ui, q: Quick) {
    let a = ui.p.area().inset(PAD, PAD);
    match q {
        Quick::Main => main(ui, a),
        Quick::Wifi => wifi(ui, a),
        Quick::Bluetooth => bluetooth(ui, a),
        Quick::Sound => {
            let mut a = a;
            head(ui, &mut a, tr("Sound"), None);
            let st = ui.st;
            let guard = if !st.in_use.microphone.is_empty() || !st.in_use.camera.is_empty() { 44.0 } else { 0.0 };
            let mics = if st.sound.mic_devices.is_empty() { 0.0 } else { 32.0 + 46.0 + st.sound.mic_devices.len() as f32 * 44.0 };
            ui.out.body = Some((a, guard + 28.0 + st.sound.devices.len() as f32 * 44.0 + mics + 44.0 + st.sound.sessions.len().max(1) as f32 * 56.0));
        }
        Quick::Power => power(ui, a),
        Quick::Display => display(ui, a),
    }
}

fn head(ui: &mut Ui, a: &mut Rect, title: &str, switch: Option<(bool, Act)>) {
    let mut h = a.cut_top(36.0);
    a.cut_top(12.0);
    ui.icon_button(h.cut_left(34.0).center(32.0, 32.0), g::BACK, tr("Back"), Act::Open(What::Quick(Quick::Main)));
    h.cut_left(8.0);
    if let Some((on, act)) = switch {
        ui.toggle(h.cut_right(46.0), 0.0, 12.0, on, title, act);
    }
    ui.text(title, h, 15.0, 600, ui.c.text);
}

/// A wide tile: the left part switches, the arrow leads further.
#[allow(clippy::too_many_arguments)]
fn wide(ui: &mut Ui, r: Rect, glyph: char, title: &str, sub: &str, on: bool, act: Act, more: Option<Act>) {
    let c = ui.c;
    ui.p.fill(r, 17.0, if on { c.accent.alpha(0.24) } else { c.card });
    let s = ui.spot(r, &format!("{title}: {sub}"), 17.0, act);
    s.role = Role::Toggle(on);
    let mut a = r.inset(11.0, 0.0);
    let i = a.cut_left(36.0).center(36.0, 36.0);
    ui.p.circle(i.cx(), i.cy(), 18.0, if on { c.accent } else { c.track });
    ui.p.icon(glyph, i, 16.0, if on { c.on_accent } else { c.text });
    a.cut_left(10.0);
    if let Some(m) = more {
        let b = a.cut_right(22.0);
        ui.p.icon(g::RIGHT, b, 11.0, c.dim);
        ui.spot(rect(b.x - 6.0, r.y, r.right() - b.x + 6.0, r.h), &format!("{title}: {}", tr("more")), 17.0, m);
    }
    ui.text(title, rect(a.x, a.cy() - 18.0, a.w, 18.0), 13.0, 600, c.text);
    ui.text(sub, rect(a.x, a.cy() + 1.0, a.w, 16.0), 11.5, 400, c.dim);
}

fn small(ui: &mut Ui, r: Rect, glyph: char, label: &str, on: Option<bool>, act: Act) {
    let c = ui.c;
    let lit = on == Some(true);
    ui.p.fill(r, 15.0, if lit { c.accent } else { c.card });
    ui.p.icon(glyph, rect(r.x, r.y + 9.0, r.w, 24.0), 17.0, if lit { c.on_accent } else { c.text });
    ui.center(label, rect(r.x + 3.0, r.bottom() - 25.0, r.w - 6.0, 16.0), 10.8, 400, if lit { c.on_accent } else { c.dim });
    let s = ui.spot(r, label, 15.0, act);
    if let Some(v) = on {
        s.role = Role::Toggle(v);
    }
}

pub fn mode_name(m: Mode) -> &'static str {
    match m {
        Mode::Efficiency => tr("Efficiency"),
        Mode::Balanced => tr("Balanced"),
        Mode::Performance => tr("Performance"),
    }
}

fn main(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let n = &st.net;
    let row = a.cut_top(62.0).columns(2, 8.0);
    let name = if n.name.is_empty() { tr("Not connected") } else { &n.name };
    match n.wifi {
        Some(on) if n.wireless || n.name.is_empty() => {
            wide(ui, row[0], if on { net_glyph(st) } else { g::WIFI[0] }, "Wi-Fi", if on { name } else { tr("Off") }, on, Act::Wifi(!on), Some(Act::Open(What::Quick(Quick::Wifi))))
        }
        w => wide(
            ui,
            row[0],
            net_glyph(st),
            tr("Network"),
            name,
            n.online,
            if w.is_some() { Act::Open(What::Quick(Quick::Wifi)) } else { Act::Url("ms-settings:network".into()) },
            w.map(|_| Act::Open(What::Quick(Quick::Wifi))),
        ),
    }
    let bt = n.bluetooth.unwrap_or(false);
    let sub = match n.devices.iter().find(|d| d.connected) {
        _ if n.bluetooth.is_none() => tr("Not available"),
        _ if !bt => tr("Off"),
        Some(d) => &d.name,
        None => tr("On"),
    };
    wide(ui, row[1], g::BLUETOOTH, "Bluetooth", sub, bt, Act::Bluetooth(!bt), n.bluetooth.map(|_| Act::Open(What::Quick(Quick::Bluetooth))));
    a.cut_top(8.0);
    let row = a.cut_top(62.0).columns(2, 8.0);
    let out = st.sound.devices.iter().find(|d| d.id == st.sound.device);
    wide(
        ui,
        row[0],
        if out.is_some_and(|d| d.headphones) { g::HEADPHONES } else { g::SPEAKER },
        tr("Sound"),
        out.map_or(tr("No output"), |d| &d.name),
        !st.sound.muted && out.is_some(),
        Act::Mute,
        Some(Act::Open(What::Quick(Quick::Sound))),
    );
    let plan = st.mode.map(mode_name).or(st.plans.iter().find(|p| p.active).map(|p| p.name.as_str())).unwrap_or("");
    let saver = st.battery.is_some_and(|b| b.saver) || st.mode == Some(Mode::Efficiency);
    wide(ui, row[1], if saver { g::LEAF } else { g::SPEED }, tr("Power"), plan, saver, Act::Open(What::Quick(Quick::Power)), Some(Act::Open(What::Quick(Quick::Power))));
    a.cut_top(12.0);
    if let Some(s) = brightness(st, ui.ctx) {
        ui.slider(a.cut_top(38.0), s.level, Some(g::SUN), tr("Brightness"), Slide::Brightness(s.monitor));
        a.cut_top(10.0);
    }
    ui.slider(a.cut_top(38.0), if st.sound.muted { 0.0 } else { st.sound.volume }, Some(volume_glyph(st)), tr("Volume"), Slide::Volume);
    a.cut_top(10.0);

    let focus = st.timer.as_ref().is_some_and(|t| t.focus);
    let awake = st.keep_awake.is_some();
    let nl = st.night_light;
    let dark = c.dark;
    let ambient_on = st.ambient != soul_platform::ambient::Soundscape::Off;
    let tile_spec = |key: &str| -> (char, &'static str, Option<bool>, Act) {
        match key {
            "quiet" => (g::BELL, tr("Quiet"), Some(st.dnd_active()), Act::ToggleDnd),
            "focus" => (g::FOCUS, tr("Focus"), Some(focus), if focus { Act::TimerStop } else { Act::Focus }),
            "theme" => (
                g::BRUSH,
                if dark { tr("Dark") } else { tr("Light") },
                Some(dark),
                Act::Set(Rc::new(move |c| c.look.theme = if dark { soul_core::config::Theme::Light } else { soul_core::config::Theme::Dark })),
            ),
            "mic" => (if st.sound.mic_muted { g::MIC_OFF } else { g::MIC }, tr("Mic mute"), Some(st.sound.mic_muted), Act::MicMute),
            "caffeine" => (g::COFFEE, tr("Keep awake"), Some(awake), Act::KeepAwake(if awake { None } else { Some(60) })),
            "night" => (g::NIGHT, tr("Night light"), nl, Act::ToggleNightLight),
            "display" => (g::MONITOR, tr("Display"), None, Act::Open(What::Quick(Quick::Display))),
            "picker" => (g::PICKER, tr("Colour picker"), None, Act::ColorPicker),
            "shot" => (g::PICTURE, tr("Screenshot"), None, Act::Url("ms-screenclip:".into())),
            "cast" => (g::CAST, tr("Cast"), None, Act::Url("ms-settings-connectabledevices:devicediscovery".into())),
            "board" => (g::BOARD, tr("Widgets"), None, Act::Open(What::Board)),
            "soundscape" => {
                (g::HEADPHONES, tr("Soundscape"), Some(ambient_on), Act::Soundscape(if ambient_on { soul_platform::ambient::Soundscape::Off } else { soul_platform::ambient::Soundscape::Rain }))
            }
            _ => (g::MONITOR, tr("Display"), None, Act::Open(What::Quick(Quick::Display))),
        }
    };
    let default_tiles = ["quiet", "focus", "theme", "mic", "caffeine", "night", "display", "picker"];
    let keys: Vec<&str> = if st.cfg.quick.tiles.len() >= 8 { st.cfg.quick.tiles.iter().take(8).map(String::as_str).collect() } else { default_tiles.to_vec() };
    let mut it = keys.into_iter().map(tile_spec);
    for _ in 0..2 {
        for r in a.cut_top(66.0).columns(4, 8.0) {
            if let Some((gl, l, on, act)) = it.next() {
                small(ui, r, gl, l, on, act);
            }
        }
        a.cut_top(8.0);
    }
    // Action profiles strip (Default / Work / Gaming / Chill).
    use soul_core::config::Profile;
    let profs = [
        (tr("Default").to_string(), st.cfg.quick.profile == Profile::Default, Act::SetProfile(Profile::Default)),
        (tr("Work").to_string(), st.cfg.quick.profile == Profile::Work, Act::SetProfile(Profile::Work)),
        (tr("Gaming").to_string(), st.cfg.quick.profile == Profile::Gaming, Act::SetProfile(Profile::Gaming)),
        (tr("Chill").to_string(), st.cfg.quick.profile == Profile::Chill, Act::SetProfile(Profile::Chill)),
    ];
    ui.segments(a.cut_top(34.0), &profs);
    a.cut_top(10.0);
    a.cut_top(4.0);
    let icons = tray(st);
    if !icons.is_empty() {
        ui.text(tr("In the background"), a.cut_top(28.0).inset(4.0, 0.0), 12.5, 600, c.dim);
        for row in icons.chunks(TRAY_COLS) {
            for (i, r) in row.iter().zip(a.cut_top(42.0).columns(TRAY_COLS, 0.0)) {
                draw_tray_icon(ui, *i, r.center(38.0, 38.0), 20.0, 11.0);
            }
        }
        a.cut_top(8.0);
    }
    let mut foot = a.cut_top(36.0);
    ui.icon_button(foot.cut_right(36.0), g::POWER, tr("Power"), Act::Open(What::Menu(Menu::Power)));
    ui.icon_button(foot.cut_right(36.0), g::SETTINGS, tr("Settings"), Act::Open(What::Settings(Page::General)));
    ui.icon_button(foot.cut_right(36.0), g::LOCK, tr("Lock"), Act::Session(Session::Lock));
    if let Some(b) = &st.battery {
        ui.p.icon(battery_glyph(b), foot.cut_left(24.0), 18.0, c.text);
        foot.cut_left(6.0);
        let left = b.minutes.map(|m| format!(" · {}", soul_core::date::span(m as i64 * 60))).unwrap_or_default();
        ui.text(&format!("{}%{left}", b.percent), foot, 12.5, 400, c.dim);
    } else if let Some(m) = st.in_use.microphone.first() {
        ui.p.icon(g::MIC, foot.cut_left(20.0), 14.0, c.warn);
        foot.cut_left(6.0);
        ui.text(&format!("{} {}", st.app_name(m), tr("is listening")), foot, 12.5, 400, c.dim);
    }
}

fn wifi(ui: &mut Ui, mut a: Rect) {
    let st = ui.st;
    let on = st.net.wifi.unwrap_or(false);
    head(ui, &mut a, "Wi-Fi", st.net.wifi.map(|on| (on, Act::Wifi(!on))));
    let foot = a.cut_bottom(36.0);
    ui.button(foot, None, tr("Network settings"), Kind::Normal, Act::Url("ms-settings:network-wifi".into()));
    a.cut_bottom(10.0);
    if !on {
        ui.empty(a, g::WIFI[0], tr("Wi-Fi is off"), "");
    } else if st.net.blocked {
        ui.empty(rect(a.x, a.y, a.w, a.h - 40.0), g::PLACE, tr("Windows hides the network list"), tr("Allow location access for desktop apps"));
        ui.button(rect(a.cx() - 90.0, a.bottom() - 110.0, 180.0, 34.0), None, tr("Open settings"), Kind::Normal, Act::Url("ms-settings:privacy-location".into()));
    } else if st.net.networks.is_empty() {
        ui.empty(a, g::WIFI[4], tr("Looking for networks…"), "");
    } else {
        let ask = st.wifi_ask.is_some() as u8 as f32 * 46.0;
        ui.out.body = Some((a, st.net.networks.len() as f32 * 48.0 + ask));
    }
}

fn bluetooth(ui: &mut Ui, mut a: Rect) {
    let st = ui.st;
    let on = st.net.bluetooth.unwrap_or(false);
    head(ui, &mut a, "Bluetooth", st.net.bluetooth.map(|on| (on, Act::Bluetooth(!on))));
    let foot = a.cut_bottom(36.0);
    ui.button(foot, Some(g::ADD), tr("Devices"), Kind::Normal, Act::Url("ms-settings:bluetooth".into()));
    a.cut_bottom(10.0);
    if !on {
        ui.empty(a, g::BLUETOOTH, tr("Bluetooth is off"), "");
    } else if st.net.devices.is_empty() {
        ui.empty(a, g::BLUETOOTH, tr("No paired devices"), "");
    } else {
        ui.out.body = Some((a, st.net.devices.len() as f32 * 48.0));
    }
}

fn power(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    head(ui, &mut a, tr("Power"), None);
    if let Some(b) = &st.battery {
        let mut r = a.cut_top(64.0);
        a.cut_top(12.0);
        ui.card(r);
        r = r.inset(16.0, 0.0);
        let ring = r.cut_left(44.0);
        let col = if b.percent <= 15 && !b.plugged { c.bad } else { c.good };
        ui.p.ring(ring.cx(), ring.cy(), 18.0, 4.5, b.percent as f32 / 100.0, col, c.track);
        r.cut_left(12.0);
        ui.text(&format!("{}%", b.percent), rect(r.x, r.cy() - 21.0, r.w, 22.0), 17.0, 600, c.text);
        let sub = if b.charging {
            tr("Charging").to_string()
        } else if b.plugged {
            tr("Plugged in").to_string()
        } else {
            b.minutes.map_or(tr("On battery").to_string(), |m| format!("{} {}", soul_core::date::span(m as i64 * 60), tr("left")))
        };
        ui.text(&sub, rect(r.x, r.cy() + 2.0, r.w, 18.0), 12.5, 400, c.dim);
    }
    ui.text(tr("Keep awake"), a.cut_top(26.0).inset(4.0, 0.0), 12.5, 600, c.dim);
    let awake_items: Vec<_> = [
        (tr("Off").to_string(), st.keep_awake.is_none(), Act::KeepAwake(None)),
        ("30m".into(), false, Act::KeepAwake(Some(30))),
        ("1h".into(), false, Act::KeepAwake(Some(60))),
        ("2h".into(), false, Act::KeepAwake(Some(120))),
        ("∞".into(), matches!(st.keep_awake, Some(None)), Act::KeepAwake(Some(0))),
    ]
    .into_iter()
    .collect();
    ui.segments(a.cut_top(38.0), &awake_items);
    a.cut_top(14.0);
    if let Some(m) = st.mode {
        ui.text(tr("Mode"), a.cut_top(28.0).inset(4.0, 0.0), 12.5, 600, c.dim);
        let items: Vec<_> = [Mode::Efficiency, Mode::Balanced, Mode::Performance].into_iter().map(|x| (mode_name(x).to_string(), x == m, Act::Mode(x))).collect();
        ui.segments(a.cut_top(40.0), &items);
        a.cut_top(12.0);
    }
    ui.text(tr("Plan"), a.cut_top(28.0).inset(4.0, 0.0), 12.5, 600, c.dim);
    for p in &st.plans {
        let r = a.cut_top(42.0).inset(0.0, 2.0);
        choice(ui, r, &p.name, p.active, Act::Plan(p.id));
    }
    a.cut_top(8.0);
    ui.button(a.cut_top(36.0), None, tr("Power settings"), Kind::Normal, Act::Url("ms-settings:powersleep".into()));
}

fn display(ui: &mut Ui, mut a: Rect) {
    let st = ui.st;
    head(ui, &mut a, tr("Display & HDR"), None);
    let foot = a.cut_bottom(36.0);
    ui.button(foot, None, tr("Display settings"), Kind::Normal, Act::Url("ms-settings:display".into()));
    a.cut_bottom(10.0);
    let cards: f32 = st.displays.iter().map(|d| 88.0 + if d.hdr_supported { 38.0 } else { 0.0 } + if !d.inputs.is_empty() { 38.0 } else { 0.0 }).sum();
    ui.out.body = Some((a, 56.0 + cards.max(100.0) + 84.0));
}

fn display_body(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let nl = st.night_light.unwrap_or(false);
    let nl_row = a.cut_top(46.0);
    a.cut_top(10.0);
    ui.card(nl_row);
    let mut nq = nl_row.inset(14.0, 0.0);
    ui.p.icon(g::NIGHT, nq.cut_left(20.0), 15.0, if nl { c.accent } else { c.dim });
    nq.cut_left(10.0);
    ui.text(tr("Night light"), nq, 13.0, 600, c.text);
    ui.toggle(nl_row, 14.0, 14.0, nl, tr("Night light"), Act::ToggleNightLight);

    if st.displays.is_empty() {
        ui.empty(a.cut_top(100.0), g::MONITOR, tr("No displays found"), "");
    } else {
        for d in &st.displays {
            let has_in = !d.inputs.is_empty();
            let h = 80.0 + if d.hdr_supported { 38.0 } else { 0.0 } + if has_in { 38.0 } else { 0.0 };
            let card = a.cut_top(h);
            a.cut_top(8.0);
            ui.card(card);
            let mut q = card.inset(14.0, 11.0);
            let mut top = q.cut_top(20.0);
            ui.right(&format!("{}×{}", d.width, d.height), top.cut_right(90.0), 11.5, 400, c.dim);
            ui.text(&d.name, top, 13.0, 600, c.text);
            q.cut_top(8.0);
            let mut rates = q.cut_top(30.0);
            let shown: Vec<u32> = d.rates.iter().copied().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect();
            for hz in shown {
                let lbl = format!("{hz} Hz");
                let w = ui.p.measure(&lbl, 11.5, 600) + 18.0;
                let pill = rates.cut_left(w);
                let on = hz == d.hz;
                ui.p.fill(pill, 9.0, if on { c.accent } else { c.track });
                ui.center(&lbl, pill, 11.5, 600, if on { c.on_accent } else { c.text });
                ui.spot(pill, &lbl, 9.0, Act::SetRefreshRate(d.device.clone(), hz)).role = Role::Radio(on);
                rates.cut_left(6.0);
            }
            if has_in {
                q.cut_top(8.0);
                let mut ins = q.cut_top(28.0);
                ui.text(tr("Input"), ins.cut_left(44.0), 11.5, 600, c.dim);
                for inp in d.inputs.iter().take(4) {
                    let w = ui.p.measure(&inp.name, 11.5, 600) + 18.0;
                    let pill = ins.cut_left(w.min(ins.w));
                    let on = d.current_input == Some(inp.code);
                    ui.p.fill(pill, 8.0, if on { c.accent } else { c.track });
                    ui.center(&inp.name, pill, 11.5, 600, if on { c.on_accent } else { c.text });
                    ui.spot(pill, &inp.name, 8.0, Act::SetMonitorInput(d.monitor, inp.code)).role = Role::Radio(on);
                    ins.cut_left(5.0);
                }
            }
            if d.hdr_supported {
                q.cut_top(8.0);
                let hrow = q.cut_top(28.0);
                ui.text("HDR", hrow, 12.5, 600, if d.hdr_enabled { c.accent } else { c.dim });
                ui.toggle(hrow, 0.0, 8.0, d.hdr_enabled, "HDR", Act::SetHdr(d.adapter_low, d.adapter_high, d.target_id, !d.hdr_enabled));
            }
        }
    }
    // Multi-Monitor Window Rescue quick actions.
    let rescue_card = a.cut_top(76.0);
    ui.card(rescue_card);
    let mut rq = rescue_card.inset(14.0, 10.0);
    let mut rhead = rq.cut_top(20.0);
    ui.right(tr("Multi-monitor layout"), rhead.cut_right(140.0), 11.0, 400, c.dim);
    ui.text(tr("Window Rescue"), rhead, 12.5, 600, c.text);
    rq.cut_top(8.0);
    let has_undo = !st.rescue.undo.is_empty();
    let cols = rq.cut_top(28.0).columns(if has_undo { 3 } else { 2 }, 6.0);
    ui.button(cols[0], None, tr("Snapshot"), Kind::Normal, Act::RescueSnapshot);
    ui.button(cols[1], None, tr("Restore"), Kind::Primary, Act::RescueRestore);
    if has_undo {
        ui.button(cols[2], None, tr("Undo"), Kind::Quiet, Act::RescueUndo);
    }
}

fn choice(ui: &mut Ui, r: Rect, label: &str, on: bool, act: Act) {
    let c = ui.c;
    ui.p.fill(r, 12.0, if on { c.accent.alpha(0.22) } else { c.card });
    let mut a = r.inset(14.0, 0.0);
    if on {
        ui.p.icon(g::CHECK, a.cut_right(20.0), 13.0, c.accent);
    }
    ui.text(label, a, 13.0, if on { 600 } else { 400 }, c.text);
    ui.spot(r, label, 12.0, act).role = Role::Radio(on);
}

pub fn body(ui: &mut Ui, q: Quick) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    match q {
        Quick::Wifi => {
            for w in &st.net.networks {
                let mut row = a.cut_top(48.0).inset(0.0, 2.0);
                let forget_rect = if w.known {
                    let label = tr("Forget");
                    let fw = ui.p.measure(label, 11.5, 600) + 16.0;
                    let fr = row.cut_right(fw).center(fw, 26.0);
                    row.cut_right(4.0);
                    Some(fr)
                } else {
                    None
                };
                let act = if w.connected {
                    Act::Disconnect
                } else if w.security.is_enterprise() {
                    Act::Url("ms-settings:network-wifi".into())
                } else {
                    Act::Connect(w.ssid.clone(), w.security.needs_password() && !w.known)
                };
                ui.spot(row, &w.ssid, 12.0, act).role = Role::Radio(w.connected);
                let mut r = row.inset(12.0, 0.0);
                ui.p.icon(g::WIFI[(w.signal as usize / 25).clamp(1, 4)], r.cut_left(20.0), 16.0, if w.connected { c.accent } else { c.text });
                r.cut_left(12.0);
                if w.secure {
                    ui.p.icon(g::LOCK, r.cut_right(18.0), 11.0, c.faint);
                }
                if w.connected {
                    ui.text(&w.ssid, rect(r.x, r.y + 4.0, r.w, 20.0), 13.0, 600, c.text);
                    let sub = if w.security.is_enterprise() { tr("Connected · Enterprise") } else { tr("Connected") };
                    ui.text(sub, rect(r.x, r.y + 22.0, r.w, 16.0), 11.5, 400, c.dim);
                } else if st.net.failed.as_deref() == Some(&w.ssid) {
                    ui.text(&w.ssid, rect(r.x, r.y + 4.0, r.w, 20.0), 13.0, 400, c.text);
                    ui.text(tr("Could not connect"), rect(r.x, r.y + 22.0, r.w, 16.0), 11.5, 400, c.warn);
                } else if w.security.is_enterprise() {
                    ui.text(&w.ssid, rect(r.x, r.y + 4.0, r.w, 20.0), 13.0, 400, c.text);
                    ui.text(tr("Enterprise · open Settings"), rect(r.x, r.y + 22.0, r.w, 16.0), 11.5, 400, c.dim);
                } else {
                    ui.text(&w.ssid, r, 13.0, 400, c.text);
                }
                if let Some(fr) = forget_rect {
                    let profile = if w.profile.is_empty() { w.ssid.clone() } else { w.profile.clone() };
                    ui.p.fill(fr, 8.0, c.track);
                    ui.center(tr("Forget"), fr, 11.5, 600, c.dim);
                    ui.spot(fr, tr("Forget"), 8.0, Act::ForgetWifi(profile));
                }
                if st.wifi_ask.as_deref() == Some(&w.ssid) {
                    let mut f = a.cut_top(46.0).inset(0.0, 4.0);
                    ui.button(f.cut_right(90.0), None, tr("Connect"), Kind::Primary, Act::Submit(Field::WifiPassword));
                    f.cut_right(8.0);
                    ui.field(f, Field::WifiPassword, tr("Password"), Some(g::KEY), 13.0);
                }
            }
        }
        Quick::Bluetooth => {
            for d in &st.net.devices {
                let row = a.cut_top(48.0).inset(0.0, 2.0);
                ui.p.fill(row, 12.0, if d.connected { c.accent.alpha(0.18) } else { c.card });
                let can_toggle = d.can_toggle();
                let act = if can_toggle { Act::BluetoothToggle(d.address.clone(), d.name.clone(), !d.connected) } else { Act::Url("ms-settings:bluetooth".into()) };
                ui.spot(row, &d.name, 12.0, act).role = if can_toggle { Role::Toggle(d.connected) } else { Role::Button };
                let mut r = row.inset(12.0, 0.0);
                ui.p.icon(g::BLUETOOTH, r.cut_left(20.0), 15.0, if d.connected { c.accent } else { c.dim });
                r.cut_left(12.0);
                if let Some(b) = d.battery {
                    ui.right(&format!("{b}%"), r.cut_right(44.0), 12.5, 600, c.dim);
                }
                ui.text(&d.name, rect(r.x, r.y + 4.0, r.w, 20.0), 13.0, 600, c.text);
                let sub = match (d.connected, can_toggle) {
                    (true, true) => tr("Connected · click to disconnect"),
                    (false, true) => tr("Paired · click to connect"),
                    (true, false) => tr("Connected · manage in Settings"),
                    (false, false) => tr("Paired · manage in Settings"),
                };
                ui.text(sub, rect(r.x, r.y + 22.0, r.w, 16.0), 11.5, 400, c.dim);
            }
        }
        Quick::Sound => {
            if !st.in_use.microphone.is_empty() || !st.in_use.camera.is_empty() {
                let guard = a.cut_top(36.0);
                a.cut_top(8.0);
                ui.p.fill(guard, 11.0, c.warn.alpha(0.16));
                let mut gq = guard.inset(11.0, 0.0);
                let (gl, text) = if let Some(m) = st.in_use.microphone.first() {
                    (g::MIC, format!("{} {}", st.app_name(m), tr("is listening")))
                } else {
                    (g::CAMERA, format!("{} ({})", st.app_name(&st.in_use.camera[0]), tr("Camera")))
                };
                ui.p.icon(gl, gq.cut_left(18.0), 13.5, c.warn);
                gq.cut_left(8.0);
                ui.text(&text, gq, 12.0, 600, c.text);
            }
            ui.text(tr("Play through"), a.cut_top(28.0).inset(4.0, 0.0), 12.5, 600, c.dim);
            for d in &st.sound.devices {
                let r = a.cut_top(44.0).inset(0.0, 2.0);
                choice(ui, r, &d.name, d.id == st.sound.device, Act::Output(d.id.clone()));
            }
            if !st.sound.mic_devices.is_empty() {
                a.cut_top(8.0);
                let mut mh = a.cut_top(24.0).inset(4.0, 0.0);
                let mlabel = if st.sound.mic_muted { tr("Muted") } else { tr("Active") };
                let mw = ui.p.measure(mlabel, 13.0, 600) + 24.0;
                ui.button(mh.cut_right(mw).center(mw, 24.0), None, mlabel, if st.sound.mic_muted { Kind::Primary } else { Kind::Quiet }, Act::MicMute);
                ui.text(tr("Microphone"), mh, 12.5, 600, c.dim);
                ui.slider(
                    a.cut_top(38.0).inset(0.0, 3.0),
                    if st.sound.mic_muted { 0.0 } else { st.sound.mic_volume },
                    Some(if st.sound.mic_muted { g::MIC_OFF } else { g::MIC }),
                    tr("Microphone"),
                    Slide::MicVolume,
                );
                a.cut_top(8.0);
                for d in &st.sound.mic_devices {
                    let r = a.cut_top(44.0).inset(0.0, 2.0);
                    choice(ui, r, &d.name, d.id == st.sound.mic_device, Act::MicDevice(d.id.clone()));
                }
            }
            a.cut_top(12.0);
            ui.text(tr("Apps"), a.cut_top(28.0).inset(4.0, 0.0), 12.5, 600, c.dim);
            a.cut_top(4.0);
            if st.sound.sessions.is_empty() {
                ui.text(tr("Nothing is playing"), a.cut_top(40.0).inset(4.0, 0.0), 13.0, 400, c.faint);
            }
            for s in &st.sound.sessions {
                let mut r = a.cut_top(56.0).inset(4.0, 2.0);
                let name = if s.exe.is_empty() { tr("System sounds").to_string() } else { st.app_name(&s.exe) };
                let i = r.cut_left(32.0).center(30.0, 30.0);
                if s.exe.is_empty() {
                    ui.p.icon(g::SPEAKER, i, 18.0, c.dim);
                } else {
                    ui.picture(&IconRef::App(s.exe.clone()), i);
                }
                ui.spot(i, &format!("{} {name}", if s.muted { tr("Unmute") } else { tr("Mute") }), 9.0, Act::MuteApp(s.exe.clone(), !s.muted)).role = Role::Toggle(s.muted);
                r.cut_left(12.0);
                let mut top = r.cut_top(24.0);
                ui.right(&if s.muted { tr("Muted").to_string() } else { percent(s.volume) }, top.cut_right(46.0), 11.5, 400, c.dim);
                if s.pid != 0 && st.sound.devices.len() > 1 {
                    let dev_label: String = if s.output.is_empty() {
                        tr("Default").to_string()
                    } else {
                        st.sound
                            .devices
                            .iter()
                            .find(|d| d.id == s.output)
                            .map(|d| d.name.split('(').next().unwrap_or(&d.name).trim().chars().take(16).collect())
                            .unwrap_or_else(|| tr("Custom").to_string())
                    };
                    let dw = (ui.p.measure(&dev_label, 10.5, 600) + 18.0).min(130.0);
                    let pill = top.cut_right(dw).center(dw, 20.0);
                    ui.p.fill(pill, 7.0, if s.output.is_empty() { c.track } else { c.accent.alpha(0.24) });
                    ui.center(&dev_label, pill, 10.5, 600, if s.output.is_empty() { c.dim } else { c.accent });
                    ui.spot(pill, &format!("{name} · {}", tr("Output device")), 7.0, Act::Open(What::Menu(Menu::SessionDevice(s.pid, name.clone()))));
                    top.cut_right(6.0);
                }
                ui.text(&name, top, 12.5, 600, c.text);
                let line = r.cut_top(18.0);
                let v = if s.muted { 0.0 } else { s.volume };
                let b = rect(line.x, line.cy() - 3.0, line.w, 6.0);
                ui.p.fill(b, 3.0, c.track);
                ui.p.fill(rect(b.x, b.y, (b.w * v).max(6.0), 6.0), 3.0, c.accent);
                ui.p.circle(b.x + 6.0 + (b.w - 12.0) * v, b.cy(), 7.0, c.accent.mix(c.text, 0.35));
                let s = ui.spot(line, &name, 0.0, Act::Slide(Slide::App(s.exe.clone())));
                s.role = Role::Slider;
                s.glow = None;
                s.value = v;
            }
        }
        Quick::Display => display_body(ui, a),
        _ => {}
    }
}
