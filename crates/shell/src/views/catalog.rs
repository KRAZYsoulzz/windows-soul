//! All 50 hand-curated, natively integrated Windows Soul widgets rendered inside the `Win+W`
//! Glass Widgets Board (supporting `Compact` 1×1, `Wide` 2×1, and `Large` 2×2 layouts).
use super::bar::{degrees, greeting, level_color, limit, load_color, music_color, percent, sky_glyph, speed, utc, wind_speed};
use crate::state::*;
use crate::ui::*;
use soul_core::config::{Island, Profile, WidgetSize};
use soul_core::date::{countdown, minutes, span, Date};
use soul_core::i18n::{capital, long_date, tr};
use soul_core::widgets;
use soul_core::{rect, Rect};
use soul_platform::ambient::Soundscape;
use soul_platform::power::Mode;
use std::rc::Rc;

/// Which full panel or live popover opens when clicking a widget card (in Gallery, Board, or Bar).
pub fn open_target(id: &'static str) -> What {
    match id {
        "cpu" => What::Widget(Island::Cpu),
        "gpu" => What::Widget(Island::Gpu),
        "memory" => What::Widget(Island::Memory),
        "disks" => What::Widget(Island::Disk),
        "network" => What::Widget(Island::Network),
        "ai-limits" => What::Widget(Island::Ai),
        "hearth" => What::Widget(Island::Hearth),
        "sports" => What::Widget(Island::Sports),
        "github" => What::Widget(Island::Github),
        "screen-time" => What::Widget(Island::ScreenTime),
        "wallpaper" => What::Widget(Island::Wallpaper),
        "audio-mixer" => What::Quick(Quick::Sound),
        "display" => What::Quick(Quick::Display),
        "battery" => What::Quick(Quick::Power),
        "weather" => What::Weather,
        "ai-agents" => What::Agents,
        "clipboard" => What::Clips,
        "drop-shelf" => What::Shelf,
        "beam" => What::Beam,
        "totp" => What::Totp,
        "updates" | "startup" => What::AppsMgr,
        "tweaks" => What::Settings(Page::Tweaks),
        "media" | "todo" | "calendar" => What::Home,
        _ => What::Card(id),
    }
}

/// Floating glass popover dimensions when a `What::Card` widget opens from the bar or gallery.
pub fn card_size(id: &str) -> (f32, f32) {
    match id {
        "quick-toggles" | "scratchpad" | "dev-ports" | "git-repos" | "snippets" | "habits" | "world-clock" | "workspaces" | "top-procs" | "bookmarks" | "color-studio" => (420.0, 240.0),
        _ => (380.0, 196.0),
    }
}

/// Render a standalone floating glass card for any widget (`What::Card`).
pub fn draw_card_panel(ui: &mut Ui, id: &'static str) {
    let r = ui.p.area();
    draw_widget(ui, id, r, WidgetSize::Wide);
}

fn header(ui: &mut Ui, a: &mut Rect, glyph: char, title: &str, right: &str) {
    let c = ui.c;
    let mut h = a.cut_top(22.0);
    a.cut_top(6.0);
    ui.p.icon(glyph, h.cut_left(18.0), 13.5, c.accent);
    h.cut_left(6.0);
    if !right.is_empty() && !ui.st.board_edit {
        let w = ui.p.measure(right, 11.5, 600) + 4.0;
        ui.right(right, h.cut_right(w), 11.5, 600, c.dim);
    }
    ui.text(title, h, 13.0, 600, c.text);
}

pub fn draw_widget(ui: &mut Ui, id: &str, r: Rect, size: WidgetSize) {
    let (st, c) = (ui.st, ui.c);
    let mut a = r.inset(14.0, 12.0);
    let large = size == WidgetSize::Large;
    let compact = size == WidgetSize::Compact;

    match id {
        // ══════════════════════════════════════════════════════════════════════
        // 1–8: SYSTEM & HARDWARE
        // ══════════════════════════════════════════════════════════════════════
        "cpu" => {
            let v = st.stats.cpu;
            header(ui, &mut a, g::CPU, tr("Processor"), &percent(v));
            let mut h: Vec<f32> = st.cpu.iter().copied().collect();
            while h.len() < 30 {
                h.insert(0, 0.0);
            }
            ui.p.chart(a.cut_top(if large { 140.0 } else { 60.0 }), &h[h.len() - 30..], 2.0, load_color(&c, v), true);
            ui.text(&format!("{} {}", soul_platform::stats::cpu_cores(), tr("cores")), a.cut_bottom(18.0), 11.5, 400, c.faint);
            ui.spot(r, tr("Processor"), 18.0, Act::Open(What::Widget(Island::Cpu))).glow = None;
        }
        "gpu" => {
            let s = &st.stats;
            header(ui, &mut a, g::GPU, tr("Graphics"), &percent(s.gpu));
            let vfrac = if s.vram_total > 0 { s.vram_used as f32 / s.vram_total as f32 } else { 0.0 };
            let name = if s.gpu_name.is_empty() { tr("GPU") } else { &s.gpu_name };
            ui.text(name, a.cut_top(18.0), 11.5, 400, c.dim);
            a.cut_top(10.0);
            ui.text(&format!("VRAM {} / {}", bytes(s.vram_used), bytes(s.vram_total)), a.cut_top(18.0), 12.0, 600, c.text);
            a.cut_top(6.0);
            let bar = a.cut_top(8.0);
            ui.p.fill(bar, 4.0, c.track);
            if vfrac > 0.0 {
                ui.p.fill(rect(bar.x, bar.y, (bar.w * vfrac.min(1.0)).max(8.0), bar.h), 4.0, load_color(&c, vfrac));
            }
            ui.spot(r, tr("Graphics"), 18.0, Act::Open(What::Widget(Island::Gpu))).glow = None;
        }
        "memory" => {
            let s = &st.stats;
            let v = if s.mem_total > 0 { s.mem_used as f32 / s.mem_total as f32 } else { 0.0 };
            header(ui, &mut a, g::MEMORY, tr("Memory"), &percent(v));
            let mut row = a.cut_top(64.0);
            let ring = row.cut_left(64.0);
            ui.p.ring(ring.cx(), ring.cy(), 24.0, 5.5, v, load_color(&c, v), c.track);
            ui.center(&percent(v), ring, 13.0, 600, c.text);
            row.cut_left(10.0);
            ui.text(&bytes(s.mem_used), rect(row.x, row.y + 12.0, row.w, 22.0), 16.0, 600, c.text);
            ui.text(&format!("{} {}", tr("of"), bytes(s.mem_total)), rect(row.x, row.y + 34.0, row.w, 18.0), 12.0, 400, c.dim);
            ui.spot(r, tr("Memory"), 18.0, Act::Open(What::Widget(Island::Memory))).glow = None;
        }
        "disks" => {
            header(ui, &mut a, g::DISK, tr("Disks"), "");
            for d in st.stats.disks.iter().take(if large { 5 } else { 2 }) {
                let mut row = a.cut_top(38.0);
                let mut t = row.cut_top(18.0);
                ui.right(&format!("{} {}", bytes(d.free), tr("free")), t.cut_right(96.0), 11.5, 400, c.dim);
                let label = if d.label.is_empty() { format!("{}:", d.letter) } else { format!("{} ({}:)", d.label, d.letter) };
                ui.text(&label, t, 12.0, 600, c.text);
                let b = rect(row.x, row.y + 5.0, row.w, 6.0);
                let frac = 1.0 - d.free as f32 / d.total.max(1) as f32;
                ui.p.fill(b, 3.0, c.track);
                ui.p.fill(rect(b.x, b.y, (b.w * frac).max(6.0), b.h), 3.0, load_color(&c, frac));
                a.cut_top(4.0);
            }
            ui.spot(r, tr("Disks"), 18.0, Act::Open(What::Widget(Island::Disk))).glow = None;
        }
        "network" => {
            let ping = st.pings.back().map_or_else(String::new, |m| format!("{m} ms"));
            header(ui, &mut a, g::WIFI[4], tr("Network"), &ping);
            let cols = a.cut_top(48.0).columns(2, 8.0);
            for (cr, (l, v, col)) in cols.into_iter().zip([(tr("Download"), st.stats.down, c.accent), (tr("Upload"), st.stats.up, c.good)]) {
                ui.p.fill(cr, 10.0, c.track);
                ui.text(l, rect(cr.x + 10.0, cr.y + 6.0, cr.w - 16.0, 16.0), 11.0, 400, c.dim);
                ui.text(&speed(v), rect(cr.x + 10.0, cr.y + 23.0, cr.w - 16.0, 20.0), 13.5, 600, col);
            }
            let ip = if st.net.local_ip.is_empty() { "—" } else { &st.net.local_ip };
            ui.text(&format!("IP: {ip}"), a.cut_bottom(18.0), 11.5, 400, c.faint);
            ui.spot(r, tr("Network"), 18.0, Act::Open(What::Widget(Island::Network))).glow = None;
        }
        "battery" => {
            let mode_lbl = st.mode.map(super::quick::mode_name).unwrap_or("");
            header(ui, &mut a, g::BOLT, tr("Power"), mode_lbl);
            if let Some(b) = &st.battery {
                let sub = if b.charging {
                    tr("Charging").to_string()
                } else if b.plugged {
                    tr("Plugged in").to_string()
                } else {
                    b.minutes.map_or(tr("On battery").to_string(), |m| format!("{} {}", span(m as i64 * 60), tr("left")))
                };
                ui.text(&format!("{}% · {sub}", b.percent), a.cut_top(26.0), 15.0, 600, c.text);
            } else {
                ui.text(tr("AC Desktop"), a.cut_top(26.0), 14.0, 600, c.text);
            }
            a.cut_top(8.0);
            let cur = st.mode.unwrap_or(Mode::Balanced);
            let segs = [
                (tr("Eco").to_string(), cur == Mode::Efficiency, Act::Mode(Mode::Efficiency)),
                (tr("Bal").to_string(), cur == Mode::Balanced, Act::Mode(Mode::Balanced)),
                (tr("Perf").to_string(), cur == Mode::Performance, Act::Mode(Mode::Performance)),
            ];
            ui.segments(a.cut_top(32.0), &segs);
        }
        "uptime" => {
            header(ui, &mut a, g::SPEED, tr("System uptime"), "");
            let up = span(soul_platform::stats::uptime_secs() as i64);
            ui.text(&up, a.cut_top(34.0), 22.0, 600, c.text);
            let ram = if st.own_ram > 0 { format!(" · {} {}", soul_core::APP, bytes(st.own_ram)) } else { String::new() };
            ui.text(&format!("{} {}{ram}", soul_platform::stats::cpu_cores(), tr("cores")), a.cut_top(20.0), 11.5, 400, c.dim);
        }
        "top-procs" => {
            header(ui, &mut a, g::APPS, tr("Top processes"), "");
            if st.top.is_empty() {
                ui.text(tr("Sampling active processes…"), a, 12.0, 400, c.dim);
            } else {
                for p in st.top.iter().take(if large { 7 } else { 3 }) {
                    let mut row = a.cut_top(28.0);
                    let name = soul_platform::util::file_stem(&p.exe);
                    let icon = row.cut_left(22.0).center(18.0, 18.0);
                    ui.picture(&IconRef::File(p.exe.clone()), icon);
                    row.cut_left(6.0);
                    let val = if p.cpu >= 0.01 { format!("{} · {}", percent(p.cpu), bytes(p.memory)) } else { bytes(p.memory) };
                    ui.right(&val, row.cut_right(112.0), 11.5, 600, c.dim);
                    ui.text(&name, row, 12.5, 400, c.text);
                    if let Some(w) = st.wins.iter().find(|w| w.exe.eq_ignore_ascii_case(&p.exe)) {
                        ui.spot(rect(row.x - 28.0, row.y, row.w + 140.0, row.h), &name, 8.0, Act::Window(w.hwnd));
                    }
                }
            }
        }

        // ══════════════════════════════════════════════════════════════════════
        // 9–16: WINDOWS NATIVE CONTROL
        // ══════════════════════════════════════════════════════════════════════
        "quick-toggles" => {
            header(ui, &mut a, g::BOLT, tr("Quick toggles"), "");
            let focus = st.timer.as_ref().is_some_and(|t| t.focus);
            let awake = st.keep_awake.is_some();
            let nl = st.night_light == Some(true);
            let dark = c.dark;
            let items: [(char, &str, bool, Act); 6] = [
                (g::BELL, tr("Quiet"), st.cfg.alerts.do_not_disturb, Act::Set(Rc::new(|cfg| cfg.alerts.do_not_disturb ^= true))),
                (g::FOCUS, tr("Focus"), focus, if focus { Act::TimerStop } else { Act::Focus }),
                (if st.sound.mic_muted { g::MIC_OFF } else { g::MIC }, tr("Mic mute"), st.sound.mic_muted, Act::MicMute),
                (g::COFFEE, tr("Keep awake"), awake, Act::KeepAwake(if awake { None } else { Some(60) })),
                (g::NIGHT, tr("Night light"), nl, Act::ToggleNightLight),
                (
                    g::BRUSH,
                    if dark { tr("Dark") } else { tr("Light") },
                    dark,
                    Act::Set(Rc::new(move |cfg| cfg.look.theme = if dark { soul_core::config::Theme::Light } else { soul_core::config::Theme::Dark })),
                ),
            ];
            let count = if compact { 2 } else { 3 };
            for row in items.chunks(count).take(2) {
                let strip = a.cut_top(42.0);
                a.cut_top(6.0);
                for ((gl, lbl, on, act), cell) in row.iter().zip(strip.columns(count, 6.0)) {
                    ui.p.fill(cell, 11.0, if *on { c.accent } else { c.track });
                    let mut q = cell.inset(10.0, 0.0);
                    ui.p.icon(*gl, q.cut_left(18.0), 14.0, if *on { c.on_accent } else { c.text });
                    q.cut_left(6.0);
                    ui.text(lbl, q, 11.5, 600, if *on { c.on_accent } else { c.text });
                    ui.spot(cell, lbl, 11.0, act.clone()).role = Role::Toggle(*on);
                }
            }
        }
        "display" => {
            header(ui, &mut a, g::MONITOR, tr("Display & HDR"), if st.night_light == Some(true) { tr("Night light") } else { "" });
            if let Some(d) = st.displays.first() {
                ui.text(&format!("{} · {}×{} · {} Hz", d.name, d.width, d.height, d.hz), a.cut_top(20.0), 12.0, 600, c.text);
                a.cut_top(8.0);
                let mut strip = a.cut_top(30.0);
                for &hz in d.rates.iter().rev().take(4).collect::<Vec<_>>().into_iter().rev() {
                    let lbl = format!("{hz} Hz");
                    let w = ui.p.measure(&lbl, 11.5, 600) + 18.0;
                    let pill = strip.cut_left(w);
                    let on = hz == d.hz;
                    ui.p.fill(pill, 9.0, if on { c.accent } else { c.track });
                    ui.center(&lbl, pill, 11.5, 600, if on { c.on_accent } else { c.text });
                    ui.spot(pill, &lbl, 9.0, Act::SetRefreshRate(d.device.clone(), hz));
                    strip.cut_left(6.0);
                }
                if d.hdr_supported {
                    a.cut_top(6.0);
                    ui.button(
                        a.cut_top(28.0),
                        Some(g::SUN),
                        if d.hdr_enabled { "HDR On" } else { "HDR Off" },
                        if d.hdr_enabled { Kind::Primary } else { Kind::Normal },
                        Act::SetHdr(d.adapter_low, d.adapter_high, d.target_id, !d.hdr_enabled),
                    );
                }
            } else {
                ui.button(a.cut_top(34.0), Some(g::MONITOR), tr("Display"), Kind::Normal, Act::Open(What::Quick(Quick::Display)));
            }
        }
        "caffeine" => {
            let on = st.keep_awake.is_some();
            header(ui, &mut a, g::COFFEE, tr("Keep awake"), if on { tr("Active") } else { tr("Off") });
            let sub = match st.keep_awake {
                None => tr("Screen sleeps normally").to_string(),
                Some(None) => tr("Indefinite").to_string(),
                Some(Some(until)) => format!("{} {}", span(until.saturating_duration_since(std::time::Instant::now()).as_secs() as i64), tr("left")),
            };
            ui.text(&sub, a.cut_top(24.0), 12.5, 400, if on { c.accent } else { c.dim });
            a.cut_top(10.0);
            let cols = a.cut_top(32.0).columns(4, 5.0);
            for ((lbl, mins), cr) in [(tr("Off"), None), ("30m", Some(30)), ("1h", Some(60)), ("∞", Some(0))].into_iter().zip(cols) {
                ui.button(cr, None, lbl, if (mins.is_none() && !on) || (mins == Some(0) && matches!(st.keep_awake, Some(None))) { Kind::Primary } else { Kind::Normal }, Act::KeepAwake(mins));
            }
        }
        "recycle-bin" => {
            header(ui, &mut a, g::DELETE, tr("Recycle Bin"), &bytes(st.recycle_bin.bytes));
            ui.text(&format!("{} {}", st.recycle_bin.items, tr("items")), a.cut_top(24.0), 15.0, 600, c.text);
            a.cut_top(12.0);
            if st.recycle_bin.items > 0 {
                ui.button(a.cut_top(32.0), Some(g::DELETE), tr("Empty Recycle Bin"), Kind::Normal, Act::EmptyRecycleBin);
            } else {
                ui.text(tr("Already clean"), a.cut_top(24.0), 12.0, 400, c.good);
            }
        }
        "usb-eject" => {
            header(ui, &mut a, g::EJECT, tr("Removable drives"), "");
            if st.removable.is_empty() {
                ui.text(tr("No USB drives attached"), a.cut_top(28.0), 12.0, 400, c.dim);
            } else {
                for d in st.removable.iter().take(if large { 5 } else { 2 }) {
                    let mut row = a.cut_top(34.0);
                    let name = if d.label.is_empty() { format!("USB ({}:)", d.letter) } else { format!("{} ({}:)", d.label, d.letter) };
                    let ew = ui.p.measure(tr("Eject"), 13.0, 600) + 48.0;
                    ui.button(row.cut_right(ew), Some(g::EJECT), tr("Eject"), Kind::Normal, Act::EjectDrive(d.letter));
                    ui.text(&name, row, 12.5, 600, c.text);
                    a.cut_top(4.0);
                }
            }
        }
        "desktops" => {
            header(ui, &mut a, g::APPS, tr("Virtual desktops"), &format!("{} / {}", st.desktops.current + 1, st.desktops.count.max(1)));
            let mut strip = a.cut_top(34.0);
            let n = st.desktops.count.clamp(1, 5);
            for i in 0..n {
                let name = st.desktops.names.get(i).cloned().unwrap_or_else(|| format!("Desktop {}", i + 1));
                let w = ((strip.w - 64.0) / n as f32).clamp(58.0, 112.0);
                let cell = strip.cut_left(w - 6.0);
                let on = i == st.desktops.current;
                ui.p.fill(cell, 10.0, if on { c.accent } else { c.track });
                ui.center(&name, cell, 11.5, 600, if on { c.on_accent } else { c.text });
                ui.spot(cell, &name, 10.0, Act::DesktopGo(i));
                strip.cut_left(6.0);
            }
            if st.desktops.count > 1 {
                ui.icon_button(strip.cut_right(28.0), g::CLOSE, tr("Close"), Act::DesktopClose);
            }
            ui.icon_button(strip.cut_right(30.0), g::ADD, tr("New desktop"), Act::DesktopNew);
            a.cut_top(10.0);
            let cols = a.cut_top(30.0).columns(2, 8.0);
            ui.button(cols[0], Some(g::BACK), tr("Previous"), Kind::Normal, Act::DesktopPrev);
            ui.button(cols[1], Some(g::RIGHT), tr("Next"), Kind::Normal, Act::DesktopNext);
        }
        "workspaces" => {
            header(ui, &mut a, g::WINDOW, tr("Window layouts"), "");
            let foot = a.cut_bottom(30.0);
            a.cut_bottom(6.0);
            ui.button(foot, Some(g::PIN), tr("Save window layout"), Kind::Normal, Act::WorkspaceSave(String::new()));
            if st.vault.workspaces.is_empty() {
                ui.text(tr("Save open window arrangements for 1-click restore"), a, 11.5, 400, c.dim);
            } else {
                for (idx, ws) in st.vault.workspaces.iter().take(if large { 5 } else { 2 }).enumerate() {
                    let mut row = a.cut_top(28.0);
                    ui.icon_button(row.cut_right(26.0), g::DELETE, tr("Delete"), Act::WorkspaceDelete(idx));
                    let rw = ui.p.measure(tr("Restore"), 12.0, 600) + 18.0;
                    ui.button(row.cut_right(rw).center(rw, 24.0), None, tr("Restore"), Kind::Quiet, Act::WorkspaceRestore(idx));
                    ui.text(&format!("{} ({})", ws.name, ws.windows.len()), row, 12.0, 600, c.text);
                }
            }
        }
        "privacy" => {
            header(ui, &mut a, g::SHIELD, tr("Mic & Cam guard"), if st.sound.mic_muted { tr("Muted") } else { tr("Active") });
            let mic_app = st.in_use.microphone.first().map(|m| st.app_name(m));
            let cam_app = st.in_use.camera.first().map(|m| st.app_name(m));
            let line = match (mic_app, cam_app) {
                (Some(m), _) => format!("{m} {}", tr("is listening")),
                (None, Some(cam)) => format!("{cam} ({})", tr("Camera")),
                (None, None) => tr("No apps using mic or camera").into(),
            };
            ui.text(&line, a.cut_top(24.0), 12.0, 400, c.dim);
            ui.button(a.cut_bottom(32.0), Some(if st.sound.mic_muted { g::MIC_OFF } else { g::MIC }), tr("Mic mute"), if st.sound.mic_muted { Kind::Primary } else { Kind::Normal }, Act::MicMute);
        }

        // ══════════════════════════════════════════════════════════════════════
        // 17–25: PRODUCTIVITY & TIME
        // ══════════════════════════════════════════════════════════════════════
        "clock" => {
            ui.text(&greeting(st), a.cut_top(18.0), 12.0, 600, c.accent);
            a.cut_top(4.0);
            ui.text(&st.clock(minutes(st.now)), a.cut_top(42.0), 34.0, 600, c.text);
            ui.text(&capital(&long_date(st.today())), a.cut_top(20.0), 12.5, 400, c.dim);
            if let Some(t) = &st.timer {
                let left = countdown(t.left().as_secs_f32().ceil() as i64);
                ui.text(&format!("{} · {left}", if t.focus { tr("Focus") } else { tr("Timer") }), a.cut_bottom(18.0), 11.5, 600, c.accent);
            }
        }
        "world-clock" => {
            header(ui, &mut a, g::GLOBE, tr("World clocks"), "");
            let now_utc = utc(st);
            let default_clocks = [("Tokyo", 9 * 60), ("London", 0), ("New York", -5 * 60)];
            if st.vault.clocks.is_empty() {
                let cols = a.cut_top(74.0).columns(3, 8.0);
                for ((city, off), cr) in default_clocks.into_iter().zip(cols) {
                    let local_s = now_utc + off as i64 * 60;
                    ui.p.fill(cr, 12.0, c.track);
                    ui.text(city, rect(cr.x + 10.0, cr.y + 10.0, cr.w - 16.0, 18.0), 12.0, 600, c.dim);
                    ui.text(&st.clock(minutes(local_s)), rect(cr.x + 10.0, cr.y + 32.0, cr.w - 16.0, 28.0), 20.0, 600, c.text);
                }
            } else {
                let n = st.vault.clocks.len().clamp(1, 3);
                let cols = a.cut_top(74.0).columns(n, 8.0);
                for ((idx, (city, off)), cr) in st.vault.clocks.iter().take(3).enumerate().zip(cols) {
                    let local_s = now_utc + *off as i64 * 60;
                    ui.p.fill(cr, 12.0, c.track);
                    if st.board_edit {
                        ui.icon_button(rect(cr.right() - 24.0, cr.y + 4.0, 20.0, 20.0), g::CLOSE, tr("Delete"), Act::WorldClockDelete(idx));
                    }
                    ui.text(city, rect(cr.x + 10.0, cr.y + 10.0, cr.w - 28.0, 18.0), 12.0, 600, c.dim);
                    ui.text(&st.clock(minutes(local_s)), rect(cr.x + 10.0, cr.y + 32.0, cr.w - 16.0, 28.0), 20.0, 600, c.text);
                }
            }
        }
        "pomodoro" => {
            let round = format!("{} {}/4", tr("Round"), st.pomo_round.max(1));
            header(ui, &mut a, g::FOCUS, tr("Focus"), &round);
            if let Some(t) = &st.timer {
                let left = t.left().as_secs_f32();
                let mut row = a.cut_top(46.0);
                let ring = row.cut_left(44.0);
                ui.p.ring(ring.cx(), ring.cy(), 17.0, 3.8, left / t.total.max(1) as f32, c.accent, c.track);
                row.cut_left(8.0);
                ui.text(&countdown(left.ceil() as i64), row, 22.0, 600, c.text);
                let cols = a.cut_bottom(30.0).columns(2, 6.0);
                let pl = if t.paused.is_some() { tr("Resume") } else { tr("Pause") };
                ui.button(cols[0], None, pl, Kind::Primary, Act::TimerPause);
                ui.button(cols[1], None, tr("End"), Kind::Normal, Act::TimerStop);
            } else {
                ui.text(if st.pomo_break { tr("Take a quick breather") } else { tr("Ready for deep work") }, a.cut_top(26.0), 12.0, 400, c.dim);
                let cols = a.cut_bottom(32.0).columns(3, 6.0);
                ui.button(cols[0], None, "15m", Kind::Normal, Act::Timer(15 * 60));
                ui.button(cols[1], None, "25m", Kind::Primary, Act::Focus);
                ui.button(cols[2], None, "45m", Kind::Normal, Act::Timer(45 * 60));
            }
        }
        "stopwatch" => {
            let total = st.stopwatch.total();
            let running = st.stopwatch.started.is_some();
            header(ui, &mut a, g::TIMER, tr("Stopwatch"), if running { tr("Active") } else { "" });
            let secs = total.as_secs();
            let display = format!("{:02}:{:02}", secs / 60, secs % 60);
            ui.text(&display, a.cut_top(36.0), 26.0, 600, c.text);
            if let Some(lap) = st.stopwatch.laps.first() {
                let ls = lap.as_secs();
                ui.text(&format!("Lap {}: {:02}:{:02}", st.stopwatch.laps.len(), ls / 60, ls % 60), a.cut_top(18.0), 11.0, 400, c.dim);
            }
            let cols = a.cut_bottom(30.0).columns(3, 5.0);
            ui.button(cols[0], None, if running { tr("Pause") } else { tr("Start") }, Kind::Primary, Act::StopwatchToggle);
            ui.button(cols[1], None, tr("Lap"), Kind::Normal, Act::StopwatchLap);
            ui.button(cols[2], None, tr("Reset"), Kind::Normal, Act::StopwatchReset);
        }
        "todo" => {
            let left = st.todos.iter().filter(|t| !t.done).count();
            header(ui, &mut a, g::TODO, tr("To do"), &format!("{left} {}", tr("left")));
            if st.todos.is_empty() {
                ui.text(tr("All done"), a, 12.5, 400, c.dim);
            } else {
                for (i, t) in st.todos.iter().take(if large { 7 } else { 3 }).enumerate() {
                    let mut row = a.cut_top(26.0);
                    let b = row.cut_left(18.0).center(16.0, 16.0);
                    if t.done {
                        ui.p.fill(b, 5.0, c.accent);
                        ui.p.icon(g::CHECK, b, 9.5, c.on_accent);
                    } else {
                        ui.p.stroke(b, 5.0, 1.4, c.dim);
                    }
                    ui.spot(rect(row.x - 18.0, row.y, row.w + 18.0, row.h), &t.text, 6.0, Act::TodoDone(i));
                    row.cut_left(6.0);
                    ui.text(&t.text, row, 12.0, if t.done { 400 } else { 600 }, if t.done { c.faint } else { c.text });
                }
            }
        }
        "scratchpad" => {
            header(ui, &mut a, g::NOTE, tr("Scratchpad"), &format!("{}", st.vault.notes.len()));
            let mut input_row = a.cut_bottom(30.0);
            a.cut_bottom(6.0);
            let add_btn = input_row.cut_right(30.0);
            input_row.cut_right(5.0);
            ui.field(input_row, Field::Scratchpad, tr("Jot a quick note…"), None, 12.0);
            ui.icon_button(add_btn, g::ADD, tr("Save note"), Act::Submit(Field::Scratchpad));
            if st.vault.notes.is_empty() {
                ui.text(tr("Type 'note ...' in Start to pin a sticky note"), a, 12.0, 400, c.dim);
            } else {
                for n in st.vault.notes.iter().take(if large { 6 } else { 2 }) {
                    let mut row = a.cut_top(26.0);
                    ui.icon_button(row.cut_right(24.0), g::DELETE, tr("Delete"), Act::NoteRemove(n.id));
                    ui.icon_button(row.cut_right(24.0), g::COPY, tr("Copy"), Act::NoteCopy(n.id));
                    ui.text(&n.body, row, 12.0, 400, c.text);
                }
            }
        }
        "calendar" => {
            let today = st.today();
            let evs = st.agenda(today);
            header(ui, &mut a, g::CALENDAR, tr("Today's agenda"), &format!("{}", evs.len()));
            if evs.is_empty() {
                ui.text(tr("Nothing planned today"), a, 12.5, 400, c.dim);
            } else {
                for (start, end, title, _, own) in evs.iter().take(if large { 7 } else { 3 }) {
                    let mut row = a.cut_top(26.0);
                    ui.p.fill(rect(row.x, row.y + 5.0, 3.0, row.h - 10.0), 1.5, c.accent);
                    row.cut_left(10.0);
                    let all_day = end - start >= 86400 || minutes(*start) == 0 && (own.is_some() || end > start && minutes(*end) == 0);
                    let time = if all_day { tr("All day").to_string() } else { st.clock(minutes(*start)) };
                    ui.right(&time, row.cut_right(70.0), 11.5, 600, c.accent);
                    ui.text(title, row, 12.0, 600, c.text);
                }
            }
        }
        "countdown" => {
            header(ui, &mut a, g::CALENDAR, tr("Milestones"), "");
            let today = st.today();
            if st.vault.milestones.is_empty() {
                ui.text(tr("Track upcoming birthdays & deadlines"), a, 12.0, 400, c.dim);
            } else {
                for (idx, m) in st.vault.milestones.iter().take(if large { 6 } else { 3 }).enumerate() {
                    let mut row = a.cut_top(28.0);
                    let days = m.date.days() - today.days();
                    let badge = if days == 0 {
                        tr("Today").to_string()
                    } else if days > 0 {
                        format!("{days}d")
                    } else {
                        format!("{}d ago", -days)
                    };
                    if st.board_edit {
                        ui.icon_button(row.cut_right(24.0), g::CLOSE, tr("Delete"), Act::MilestoneDelete(idx));
                    }
                    ui.right(&badge, row.cut_right(54.0), 12.0, 600, if (0..=7).contains(&days) { c.accent } else { c.dim });
                    ui.text(&m.title, row, 12.5, 600, c.text);
                }
            }
        }
        "habits" => {
            let today = st.today();
            header(ui, &mut a, g::CHECK, tr("Daily habits"), "");
            if st.vault.habits.is_empty() {
                ui.text(tr("Type 'habit Hydrate' in Start to track streaks"), a, 12.0, 400, c.dim);
            } else {
                for (idx, h) in st.vault.habits.iter().take(if large { 6 } else { 3 }).enumerate() {
                    let mut row = a.cut_top(28.0);
                    let done = h.done_on(today);
                    let box_r = row.cut_left(20.0).center(16.0, 16.0);
                    if done {
                        ui.p.fill(box_r, 5.0, c.good);
                        ui.p.icon(g::CHECK, box_r, 9.5, c.on_accent);
                    } else {
                        ui.p.stroke(box_r, 5.0, 1.4, c.dim);
                    }
                    let streak = h.streak(today);
                    ui.right(&format!("{streak}d"), row.cut_right(38.0), 11.5, 600, if streak > 0 { c.accent } else { c.faint });
                    ui.spot(rect(row.x - 20.0, row.y, row.w + 58.0, row.h), &h.name, 6.0, Act::HabitToggle(idx));
                    row.cut_left(6.0);
                    ui.text(&h.name, row, 12.5, if done { 400 } else { 600 }, if done { c.dim } else { c.text });
                }
            }
        }

        // ══════════════════════════════════════════════════════════════════════
        // 26–30: MEDIA, AUDIO & VISUAL CRAFT
        // ══════════════════════════════════════════════════════════════════════
        "media" => {
            if let Some(t) = &st.track {
                let tint = music_color(st);
                ui.p.fill_gradient(r, 18.0, &[(0.0, tint.alpha(0.24)), (1.0, c.accent2.alpha(0.08))], true);
                let cover = a.cut_left(104.0).center(96.0, 96.0);
                match &st.cover {
                    Some(k) => ui.p.image(&k.1, cover, 12.0, 1.0),
                    None => {
                        ui.p.fill(cover, 12.0, c.track);
                        ui.picture(&IconRef::App(t.app.clone()), cover.center(42.0, 42.0));
                    }
                }
                a.cut_left(12.0);
                ui.text(&t.title, a.cut_top(22.0), 14.5, 600, c.text);
                ui.text(if t.artist.is_empty() { tr("Unknown artist") } else { &t.artist }, a.cut_top(18.0), 12.0, 400, c.dim);
                let mut ctl = a.cut_bottom(34.0);
                use soul_platform::media::Cmd;
                ui.icon_button(ctl.cut_left(34.0), g::PREV, tr("Previous"), Act::Media(Cmd::Prev));
                ui.icon_button(ctl.cut_left(36.0), if t.playing { g::PAUSE } else { g::PLAY }, if t.playing { tr("Pause") } else { tr("Play") }, Act::Media(Cmd::Toggle));
                ui.icon_button(ctl.cut_left(34.0), g::NEXT, tr("Next"), Act::Media(Cmd::Next));
            } else {
                header(ui, &mut a, g::SPEAKER, tr("Now playing"), "");
                ui.text(tr("Nothing is playing"), a, 12.5, 400, c.dim);
            }
        }
        "audio-mixer" => {
            if !st.board_edit {
                ui.spot(r, tr("Audio mixer"), 18.0, Act::Open(What::Quick(Quick::Sound))).glow = None;
            }
            let out_name = st.sound.devices.iter().find(|d| d.id == st.sound.device).map_or(tr("Sound"), |d| d.name.as_str());
            header(ui, &mut a, g::SPEAKER, tr("Audio mixer"), out_name);
            ui.slider(a.cut_top(34.0), if st.sound.muted { 0.0 } else { st.sound.volume }, Some(super::bar::volume_glyph(st)), tr("Volume"), Slide::Volume);
            a.cut_top(8.0);
            let count = st.sound.devices.len().clamp(1, 3);
            let devs = a.cut_top(30.0);
            for (d, cell) in st.sound.devices.iter().take(count).zip(devs.columns(count, 6.0)) {
                let on = d.id == st.sound.device;
                ui.p.fill(cell, 9.0, if on { c.accent.alpha(0.24) } else { c.track });
                ui.center(&d.name, cell.inset(6.0, 0.0), 11.5, if on { 600 } else { 400 }, c.text);
                ui.spot(cell, &d.name, 9.0, Act::Output(d.id.clone()));
            }
        }
        "soundscape" => {
            header(ui, &mut a, g::HEADPHONES, tr("Soundscape"), tr(st.ambient.label()));
            let modes = [Soundscape::Rain, Soundscape::Brown, Soundscape::Pink, Soundscape::Fireplace];
            let cols = a.cut_top(36.0).columns(4, 6.0);
            for (m, cr) in modes.into_iter().zip(cols) {
                let on = st.ambient == m;
                ui.p.fill(cr, 10.0, if on { c.accent } else { c.track });
                let short = match m {
                    Soundscape::Rain => tr("Rain"),
                    Soundscape::Brown => tr("Brown"),
                    Soundscape::Pink => tr("Pink"),
                    Soundscape::Fireplace => tr("Fire"),
                    Soundscape::Off => tr("Off"),
                };
                ui.center(short, cr, 11.5, 600, if on { c.on_accent } else { c.text });
                ui.spot(cr, tr(m.label()), 10.0, Act::Soundscape(m)).role = Role::Toggle(on);
            }
            a.cut_top(12.0);
            ui.slider(a.cut_top(34.0), st.ambient_vol, Some(g::SPEAKER), tr("Soundscape"), Slide::AmbientVolume);
        }
        "wallpaper" => {
            header(ui, &mut a, g::PICTURE, tr("Wallpaper"), "");
            if st.wallpapers.is_empty() {
                ui.button(a.cut_top(34.0), Some(g::PICTURE), tr("Open wallpapers"), Kind::Normal, Act::Open(What::Widget(Island::Wallpaper)));
            } else {
                let cols = a.cut_top(if large { 140.0 } else { 80.0 }).columns(4, 6.0);
                for (p, cr) in st.wallpapers.iter().take(4).zip(cols) {
                    match st.icon(&format!("wall:{p}")) {
                        Some(b) => ui.p.image(&b, cr, 10.0, 1.0),
                        None => ui.p.fill(cr, 10.0, c.track),
                    }
                    ui.spot(cr, &soul_platform::util::file_stem(p), 10.0, Act::Wallpaper(p.clone()));
                }
            }
        }
        "color-studio" => {
            header(ui, &mut a, g::PICKER, tr("Color studio"), "");
            let mut row = a.cut_top(36.0);
            if st.vault.colors.colors.is_empty() {
                ui.text(tr("Pick any pixel with Win+Shift+C"), row, 12.0, 400, c.dim);
            } else {
                for hex in st.vault.colors.colors.iter().take(8) {
                    if let Some(col) = soul_core::color::Color::parse(hex) {
                        let sw = row.cut_left(30.0).center(26.0, 26.0);
                        ui.p.fill(sw, 8.0, col);
                        ui.p.stroke(sw, 8.0, 1.0, c.line);
                        ui.spot(sw, hex, 8.0, Act::Copy(hex.clone())).tip = Some(hex.clone());
                        row.cut_left(4.0);
                    }
                }
                if let Some(first) = st.vault.colors.colors.first().and_then(|h| soul_core::color::Color::parse(h)) {
                    let ratio = first.contrast(soul_core::color::rgb(0x111116));
                    ui.text(&format!("{} · Dark {ratio:.1}:1", st.vault.colors.colors[0]), a.cut_top(18.0), 11.0, 400, c.dim);
                }
            }
            ui.button(a.cut_bottom(30.0), Some(g::PICKER), tr("Colour picker"), Kind::Normal, Act::ColorPicker);
        }

        // ══════════════════════════════════════════════════════════════════════
        // 31–35: HOME, WEATHER & LIFE
        // ══════════════════════════════════════════════════════════════════════
        "hearth" => {
            let heading = st.hearth.as_ref().map_or("Hearth", |h| if h.household.is_empty() { "Hearth" } else { &h.household });
            header(ui, &mut a, g::HOME, heading, "");
            if let Some(h) = &st.hearth {
                let dcard = a.cut_top(66.0);
                ui.p.fill_gradient(dcard, 12.0, &[(0.0, c.accent.alpha(0.18)), (1.0, c.accent2.alpha(0.10))], true);
                let mut dq = dcard.inset(11.0, 8.0);
                ui.text(tr("TONIGHT'S DINNER"), dq.cut_top(13.0), 10.0, 600, c.accent);
                ui.text(if h.dinner.is_empty() { tr("Not planned yet") } else { &h.dinner }, dq.cut_top(20.0), 13.5, 600, c.text);
                if !h.dinner_notes.is_empty() {
                    ui.text(&h.dinner_notes, dq, 11.0, 400, c.dim);
                }
                a.cut_top(8.0);
                let max_chores = if large { 5 } else { 2 };
                for (idx, ch) in h.chores.iter().take(max_chores).enumerate() {
                    let mut row = a.cut_top(26.0);
                    let box_r = row.cut_left(18.0).center(16.0, 16.0);
                    if ch.done {
                        ui.p.fill(box_r, 5.0, c.accent);
                        ui.p.icon(g::CHECK, box_r, 9.5, c.on_accent);
                    } else {
                        ui.p.stroke(box_r, 5.0, 1.4, c.dim);
                    }
                    ui.spot(rect(row.x - 18.0, row.y, row.w + 18.0, row.h), &ch.name, 6.0, Act::HearthToggleChore(idx));
                    row.cut_left(6.0);
                    ui.text(&ch.name, row, 12.0, if ch.done { 400 } else { 600 }, if ch.done { c.faint } else { c.text });
                }
                if large {
                    ui.text(&format!("{} · {} {}", tr("Groceries"), h.groceries_left, tr("on list")), a.cut_bottom(20.0), 11.5, 600, c.dim);
                }
            } else {
                ui.text(tr("Connect your Hearth"), a.cut_top(24.0), 12.5, 400, c.dim);
                ui.button(a.cut_bottom(32.0), None, tr("Open settings"), Kind::Primary, Act::Open(What::Settings(Page::Feeds)));
            }
        }
        "weather" => {
            let town = st.cfg.weather.town.as_ref().map_or(tr("Weather"), |t| t.name.as_str());
            if let Some(w) = &st.weather {
                header(ui, &mut a, g::SUN, town, &wind_speed(st, w.wind));
                let mut row = a.cut_top(54.0);
                ui.text(sky_glyph(w.sky, w.day), row.cut_left(44.0), 30.0, 400, c.text);
                ui.text(&degrees(st, w.temp), row.cut_left(92.0), 32.0, 600, c.text);
                ui.text(&format!("{} {}", tr("Feels like"), degrees(st, w.feels)), rect(row.x, row.y + 8.0, row.w, 18.0), 12.0, 400, c.dim);
                if let Some(today) = w.days.first() {
                    ui.text(&format!("{} {} · {} {}", tr("High"), degrees(st, today.2), tr("Low"), degrees(st, today.1)), rect(row.x, row.y + 28.0, row.w, 18.0), 11.5, 400, c.faint);
                }
                if !w.days.is_empty() && !compact {
                    a.cut_top(6.0);
                    let cols = a.cut_top(36.0).columns(w.days.len().min(5), 6.0);
                    for (d, cr) in w.days.iter().take(5).zip(cols) {
                        ui.center(sky_glyph(d.3, true), rect(cr.x, cr.y, cr.w, 18.0), 13.0, 400, c.text);
                        ui.center(&degrees(st, d.2), rect(cr.x, cr.y + 18.0, cr.w, 16.0), 11.5, 600, c.dim);
                    }
                }
                ui.spot(r, town, 18.0, Act::Open(What::Weather)).glow = None;
            } else {
                header(ui, &mut a, g::SUN, tr("Weather"), "");
                ui.text(tr("Choose a town in Settings"), a, 12.5, 400, c.dim);
                ui.spot(r, tr("Weather"), 18.0, Act::Open(What::Settings(Page::Feeds)));
            }
        }
        "sports" => {
            header(ui, &mut a, g::TROPHY, tr("Game day"), "");
            if let Some(gm) = st.game.as_ref().or_else(|| st.games.first()) {
                ui.text(&gm.matchup, a.cut_top(26.0), 17.0, 600, c.text);
                ui.text(&gm.status, a.cut_top(20.0), 12.5, 600, if gm.live { c.accent } else { c.dim });
                if !gm.situation.is_empty() {
                    ui.text(&gm.situation, a.cut_top(18.0), 11.5, 400, c.faint);
                }
            } else {
                ui.text(tr("Follow teams in Settings → Weather and accounts"), a, 12.0, 400, c.dim);
            }
            ui.spot(r, tr("Game day"), 18.0, Act::Open(What::Widget(Island::Sports))).glow = None;
        }
        "screen-time" => {
            let today = Date::of(st.now);
            let total = st.screen.total(today);
            header(ui, &mut a, g::SCREEN, tr("Screen time"), &span(total));
            let top = st.screen.top(today, if large { 6 } else { 3 });
            let max_s = top.first().map_or(1, |x| x.1).max(1) as f32;
            for (id, secs) in top {
                let mut row = a.cut_top(26.0);
                ui.picture(&IconRef::App(id.clone()), row.cut_left(20.0).center(16.0, 16.0));
                row.cut_left(6.0);
                ui.right(&span(secs), row.cut_right(62.0), 11.0, 600, c.dim);
                let name = st.app_name(&id);
                ui.text(&name, rect(row.x, row.y, row.w, 16.0), 11.5, 600, c.text);
                let b = rect(row.x, row.y + 18.0, (row.w - 6.0).max(10.0), 4.0);
                ui.p.fill(b, 2.0, c.track);
                ui.p.fill(rect(b.x, b.y, (b.w * (secs as f32 / max_s)).max(4.0), 4.0), 2.0, c.accent);
            }
            ui.spot(r, tr("Screen time"), 18.0, Act::Open(What::Widget(Island::ScreenTime))).glow = None;
        }
        "bookmarks" => {
            header(ui, &mut a, g::LINK, tr("Quick launchers"), "");
            if st.vault.bookmarks.is_empty() {
                ui.text(tr("Pin favourite URLs and folders in vault.json"), a, 12.0, 400, c.dim);
            } else {
                let cols = if compact { 1 } else { 2 };
                for (row_idx, chunk) in st.vault.bookmarks.chunks(cols).take(if large { 4 } else { 2 }).enumerate() {
                    let strip = a.cut_top(36.0);
                    a.cut_top(6.0);
                    for ((col_idx, (label, url)), cell) in chunk.iter().enumerate().zip(strip.columns(cols, 8.0)) {
                        let idx = row_idx * cols + col_idx;
                        ui.p.fill(cell, 10.0, c.track);
                        let mut q = cell.inset(10.0, 0.0);
                        if st.board_edit {
                            ui.icon_button(q.cut_right(22.0), g::CLOSE, tr("Delete"), Act::BookmarkDelete(idx));
                        }
                        ui.p.icon(g::GLOBE, q.cut_left(16.0), 13.0, c.accent);
                        q.cut_left(6.0);
                        ui.text(label, q, 12.0, 600, c.text);
                        ui.spot(cell, label, 10.0, Act::Url(url.clone()));
                    }
                }
            }
        }

        // ══════════════════════════════════════════════════════════════════════
        // 36–42: DEVELOPER & AI POWER TOOLS
        // ══════════════════════════════════════════════════════════════════════
        "ai-agents" => {
            let count = st.agents.as_ref().map_or(0, Vec::len);
            header(ui, &mut a, g::BOLT, tr("AI Agents"), &format!("{count}"));
            if let Some(list) = &st.agents {
                for ag in list.iter().take(if large { 6 } else { 3 }) {
                    let mut row = a.cut_top(26.0);
                    let dot = if matches!(ag.phase, soul_core::agents::Phase::Question | soul_core::agents::Phase::Approval) { c.warn } else { c.accent };
                    ui.p.circle(row.x + 6.0, row.cy(), 3.5, dot);
                    row.cut_left(16.0);
                    ui.text(&ag.title, row, 12.0, 600, c.text);
                }
            } else {
                ui.text(tr("No active agent sessions"), a, 12.0, 400, c.dim);
            }
            ui.spot(r, tr("AI Agents"), 18.0, Act::Open(What::Agents)).glow = None;
        }
        "ai-limits" => {
            header(ui, &mut a, g::BOLT, tr("AI limits"), "");
            let mut shown = 0;
            for p in st.accounts.iter().take(if large { 4 } else { 2 }) {
                if let Some(w) = p.main(st.cfg.ai.number, utc(st)) {
                    let mut row = a.cut_top(38.0);
                    let frac = (w.used / 100.0).clamp(0.0, 1.0);
                    let mut t = row.cut_top(18.0);
                    ui.right(&limit(&st.cfg.ai, w.used), t.cut_right(64.0), 11.5, 600, load_color(&c, frac));
                    ui.text(&p.name, t, 12.0, 600, c.text);
                    let b = rect(row.x, row.y + 5.0, row.w, 6.0);
                    ui.p.fill(b, 3.0, c.track);
                    ui.p.fill(rect(b.x, b.y, (b.w * frac).max(6.0), b.h), 3.0, load_color(&c, frac));
                    a.cut_top(4.0);
                    shown += 1;
                }
            }
            if shown == 0 {
                ui.text(tr("Connect Claude, Codex or Gemini in Settings"), a, 12.0, 400, c.dim);
            }
            ui.spot(r, tr("AI limits"), 18.0, Act::Open(What::Widget(Island::Ai))).glow = None;
        }
        "github" => {
            let today = Date::of(st.now);
            let today_n = st.github.iter().find(|x| x.0 == today).map_or(0, |x| x.2);
            header(ui, &mut a, g::CODE, "GitHub", &format!("{today_n} {}", tr("today")));
            if st.github.is_empty() {
                ui.text(tr("Add your GitHub username in Settings"), a, 12.0, 400, c.dim);
            } else {
                let cols = if compact { 14 } else { 26 };
                let cell = ((a.w - (cols as f32 - 1.0) * 3.0) / cols as f32).min(11.0);
                let recent: Vec<_> = st.github.iter().rev().take(cols * 7).collect();
                for (i, d) in recent.iter().rev().enumerate() {
                    let col = i / 7;
                    let row = i % 7;
                    let cr = rect(a.x + col as f32 * (cell + 3.0), a.y + row as f32 * (cell + 3.0), cell, cell);
                    ui.p.fill(cr, 2.5, level_color(&c, d.1));
                }
            }
            ui.spot(r, "GitHub", 18.0, Act::Open(What::Widget(Island::Github))).glow = None;
        }
        "dev-ports" => {
            header(ui, &mut a, g::CODE, tr("Dev ports"), &format!("{}", st.dev_ports.len()));
            if st.dev_ports.is_empty() {
                ui.text(tr("No local dev servers listening"), a, 12.0, 400, c.dim);
            } else {
                for dp in st.dev_ports.iter().take(if large { 7 } else { 3 }) {
                    let mut row = a.cut_top(28.0);
                    ui.icon_button(row.cut_right(26.0), g::STOP, tr("End task"), Act::EndProcess(dp.pid));
                    let p_lbl = format!(":{}", dp.port);
                    let pw = ui.p.measure(&p_lbl, 11.5, 600) + 14.0;
                    let pill = row.cut_left(pw).center(pw, 22.0);
                    ui.p.fill(pill, 7.0, c.accent.alpha(0.20));
                    ui.center(&p_lbl, pill, 11.5, 600, c.accent);
                    ui.spot(pill, &format!("http://localhost:{}", dp.port), 7.0, Act::Url(format!("http://localhost:{}", dp.port)));
                    row.cut_left(8.0);
                    ui.text(&dp.process, row, 12.0, 400, c.text);
                }
            }
        }
        "git-repos" => {
            header(ui, &mut a, g::FOLDER, tr("Git repositories"), "");
            if st.repos.is_empty() {
                ui.text(tr("Add repo paths to vault.json to watch branches"), a, 12.0, 400, c.dim);
            } else {
                for repo in st.repos.iter().take(if large { 6 } else { 3 }) {
                    let mut row = a.cut_top(28.0);
                    let dirty_txt = if repo.dirty > 0 { format!("{} {}", repo.dirty, tr("changed")) } else { tr("Clean").into() };
                    ui.right(&dirty_txt, row.cut_right(74.0), 11.0, 600, if repo.dirty > 0 { c.warn } else { c.good });
                    let bw = ui.p.measure(&repo.branch, 10.5, 600) + 12.0;
                    let bp = row.cut_right(bw.min(90.0)).center(bw.min(90.0), 20.0);
                    ui.p.fill(bp, 6.0, c.track);
                    ui.center(&repo.branch, bp, 10.5, 600, c.dim);
                    row.cut_right(6.0);
                    ui.text(&repo.name, row, 12.5, 600, c.text);
                    ui.spot(rect(row.x, row.y, row.w + bw, row.h), &repo.name, 6.0, Act::Reveal(repo.path.clone()));
                }
            }
        }
        "clipboard" => {
            if !st.board_edit {
                ui.spot(r, tr("Clipboard"), 18.0, Act::Open(What::Clips)).glow = None;
            }
            header(ui, &mut a, g::STASH, tr("Clipboard"), &format!("{}", st.stash.items.len()));
            if st.stash.items.is_empty() {
                ui.text(tr("Nothing here yet"), a, 12.0, 400, c.dim);
            } else {
                for item in st.stash.items.iter().take(if large { 6 } else { 3 }) {
                    let mut row = a.cut_top(26.0);
                    let t = super::clips::title(item);
                    ui.icon_button(row.cut_right(26.0), g::COPY, tr("Copy"), Act::StashCopy(item.id));
                    ui.text(&t, row, 12.0, 400, c.text);
                }
            }
        }
        "profiles" => {
            header(ui, &mut a, g::BOLT, tr("Action profiles"), "");
            let items = [(Profile::Default, tr("Default")), (Profile::Work, tr("Work")), (Profile::Gaming, tr("Gaming")), (Profile::Chill, tr("Chill"))];
            for pair in items.chunks(2) {
                let strip = a.cut_top(38.0);
                a.cut_top(6.0);
                for ((prof, lbl), cr) in pair.iter().zip(strip.columns(2, 6.0)) {
                    let on = st.cfg.quick.profile == *prof;
                    ui.p.fill(cr, 10.0, if on { c.accent } else { c.track });
                    ui.center(lbl, cr, 12.0, 600, if on { c.on_accent } else { c.text });
                    ui.spot(cr, lbl, 10.0, Act::SetProfile(*prof)).role = Role::Radio(on);
                }
            }
        }
        // ══════════════════════════════════════════════════════════════════════
        // 43–50: WINDOWS POWER TOOLS & DAILY PAIN-POINT FIXES
        // ══════════════════════════════════════════════════════════════════════
        "drop-shelf" => {
            if !st.board_edit {
                ui.spot(r, tr("Drop Shelf"), 18.0, Act::Open(What::Shelf)).glow = None;
            }
            let count = st.shelf.items.len();
            header(ui, &mut a, g::STASH, tr("Drop Shelf"), &if count == 0 { tr("Empty").into() } else { format!("{count}") });
            if st.shelf.items.is_empty() {
                ui.text(tr("Drop files onto the pill to hold them between apps"), a.cut_top(42.0), 12.0, 400, c.dim);
            } else {
                for item in st.shelf.items.iter().take(if large { 5 } else { 2 }) {
                    let mut row = a.cut_top(24.0);
                    ui.p.icon(if item.is_dir { g::FOLDER } else { g::FILE }, row.cut_left(16.0), 12.0, c.accent);
                    row.cut_left(6.0);
                    ui.text(&item.name, row, 12.0, 500, c.text);
                }
            }
            let foot = a.cut_bottom(30.0);
            if count > 0 {
                let cols = foot.columns(2, 6.0);
                ui.button(cols[0], None, tr("Drag all"), Kind::Primary, Act::ShelfDragAll);
                ui.button(cols[1], None, tr("Zip all"), Kind::Normal, Act::ShelfZip);
            } else {
                ui.button(foot, None, tr("Open"), Kind::Normal, Act::Open(What::Shelf));
            }
        }
        "beam" => {
            if !st.board_edit {
                ui.spot(r, tr("Soul Beam"), 18.0, Act::Open(What::Beam)).glow = None;
            }
            let on = st.beam_url.is_some();
            header(ui, &mut a, g::CAST, tr("Soul Beam"), if on { tr("Live") } else { tr("Off") });
            let sub = if on { format!("PIN {} · {} {}", st.beam_token, st.beam_received.len(), tr("received")) } else { tr("Zero-app local Wi-Fi phone transfer").into() };
            ui.text(&sub, a.cut_top(24.0), 12.0, if on { 600 } else { 400 }, if on { c.good } else { c.dim });
            let cols = a.cut_bottom(30.0).columns(2, 6.0);
            ui.button(cols[0], None, if on { tr("Stop") } else { tr("Start") }, if on { Kind::Normal } else { Kind::Primary }, Act::BeamToggle);
            ui.button(cols[1], None, tr("QR"), Kind::Normal, Act::Open(What::Beam));
        }
        "totp" => {
            if !st.board_edit {
                ui.spot(r, tr("2FA Vault"), 18.0, Act::Open(What::Totp)).glow = None;
            }
            header(ui, &mut a, g::KEY, tr("2FA Vault"), &format!("{}", st.totp_accounts.len()));
            let unix = soul_platform::util::now().max(0) as u64;
            if st.totp_accounts.is_empty() {
                ui.text(tr("No 2FA accounts yet"), a.cut_top(26.0), 12.0, 400, c.dim);
                ui.button(a.cut_bottom(30.0), Some(g::ADD), tr("Open"), Kind::Normal, Act::Open(What::Totp));
            } else {
                for acc in st.totp_accounts.iter().take(if large { 5 } else { 2 }) {
                    let mut row = a.cut_top(30.0);
                    if let Some((code, rem)) = acc.code_at(unix) {
                        let pretty = if code.len() == 6 { format!("{} {}", &code[..3], &code[3..]) } else { code };
                        let copied = st.totp_copied_id.as_deref() == Some(acc.id.as_str());
                        ui.right(
                            if copied { tr("Copied") } else { &pretty },
                            row.cut_right(86.0),
                            13.5,
                            700,
                            if copied {
                                c.good
                            } else if rem <= 5 {
                                c.warn
                            } else {
                                c.accent
                            },
                        );
                        ui.text(&acc.display_name(), row, 12.0, 500, c.text);
                        ui.spot(rect(row.x, row.y, row.w + 86.0, row.h), &acc.display_name(), 8.0, Act::TotpCopy(acc.id.clone()));
                    }
                }
            }
        }
        "tweaks" => {
            if !st.board_edit {
                ui.spot(r, tr("Annoyance Shield"), 18.0, Act::Open(What::Settings(Page::Tweaks))).glow = None;
            }
            let on_n = st.tweaks.iter().filter(|t| t.enabled).count();
            let drift = st.tweaks_drifted.len();
            let badge = if drift > 0 { format!("{drift} {}", tr("drifted")) } else { format!("{on_n}/{}", st.tweaks.len()) };
            header(ui, &mut a, g::SHIELD, tr("Annoyance Shield"), &badge);
            if drift > 0 {
                ui.text(tr("Windows Update changed guarded tweaks"), a.cut_top(24.0), 12.0, 600, c.warn);
                ui.button(a.cut_bottom(30.0), None, tr("Restore all"), Kind::Primary, Act::RestoreDriftedTweaks);
            } else {
                for t in st.tweaks.iter().take(if large { 5 } else { 2 }) {
                    let mut row = a.cut_top(24.0);
                    ui.right(if t.enabled { tr("On") } else { tr("Off") }, row.cut_right(36.0), 11.5, 600, if t.enabled { c.good } else { c.faint });
                    ui.text(tr(t.name), row, 12.0, 400, c.text);
                }
                ui.button(a.cut_bottom(30.0), None, tr("Manage"), Kind::Normal, Act::Open(What::Settings(Page::Tweaks)));
            }
        }
        "updates" => {
            if !st.board_edit {
                ui.spot(r, tr("App updates"), 18.0, Act::Open(What::AppsMgr)).glow = None;
            }
            let n = st.app_updates.len();
            header(ui, &mut a, g::DOWNLOAD, tr("App updates"), &if st.updates_busy { "…".into() } else { format!("{n}") });
            let msg = if st.updates_busy {
                tr("Checking WinGet packages…").into()
            } else if n == 0 {
                tr("All apps up to date").into()
            } else {
                format!("{n} {}", tr("updates available"))
            };
            ui.text(&msg, a.cut_top(26.0), 12.5, 600, if n > 0 { c.accent } else { c.dim });
            let cols = a.cut_bottom(30.0).columns(2, 6.0);
            ui.button(cols[0], None, tr("Check"), Kind::Normal, Act::CheckAppUpdates);
            ui.button(
                cols[1],
                None,
                if n > 0 { tr("Update all") } else { tr("Open") },
                if n > 0 { Kind::Primary } else { Kind::Quiet },
                if n > 0 { Act::UpgradeAllApps } else { Act::Open(What::AppsMgr) },
            );
        }
        "startup" => {
            if !st.board_edit {
                ui.spot(r, tr("Startup apps"), 18.0, Act::Open(What::AppsMgr)).glow = None;
            }
            let enabled_n = st.startup_items.iter().filter(|i| i.enabled).count();
            header(ui, &mut a, g::SPEED, tr("Startup apps"), &format!("{enabled_n}/{}", st.startup_items.len()));
            for (idx, item) in st.startup_items.iter().take(if large { 5 } else { 2 }).enumerate() {
                let mut row = a.cut_top(26.0);
                ui.right(if item.enabled { tr("On") } else { tr("Off") }, row.cut_right(38.0), 11.5, 600, if item.enabled { c.accent } else { c.faint });
                ui.text(&item.name, row, 12.0, 500, c.text);
                ui.spot(rect(row.x, row.y, row.w + 38.0, row.h), &item.name, 7.0, Act::ToggleStartup(idx));
            }
            ui.button(a.cut_bottom(28.0), None, tr("Manage"), Kind::Quiet, Act::Open(What::AppsMgr));
        }
        "snippets" => {
            header(ui, &mut a, g::TEXT, tr("Quick Snippets"), &format!("{}", st.snippets.items.len()));
            let now_s = soul_platform::util::local_now();
            let d = Date::of(now_s);
            let date_str = format!("{:04}-{:02}-{:02}", d.y, d.m, d.d);
            let time_str = format!("{:02}:{:02}", now_s.rem_euclid(86_400) / 3600, now_s.rem_euclid(3600) / 60);
            let iso_str = format!("{date_str}T{time_str}");
            for sn in st.snippets.items.iter().take(if large { 5 } else { 3 }) {
                let mut row = a.cut_top(26.0);
                let expanded = soul_core::snippets::expand(&sn.body, &date_str, &time_str, &iso_str, "");
                let tw = ui.p.measure(&sn.trigger, 11.5, 600) + 12.0;
                let pill = row.cut_left(tw.min(72.0)).center(tw.min(72.0), 20.0);
                ui.p.fill(pill, 6.0, c.track);
                ui.center(&sn.trigger, pill, 11.0, 600, c.accent);
                row.cut_left(8.0);
                ui.text(&sn.title, row, 12.0, 400, c.text);
                ui.spot(rect(pill.x, row.y, pill.w + 8.0 + row.w, row.h), &sn.title, 7.0, Act::PasteSnippet(expanded));
            }
        }
        "window-rescue" => {
            let saved = st.rescue.snapshots.len();
            header(ui, &mut a, g::MONITOR, tr("Window Rescue"), &format!("{saved}"));
            let msg = if st.last_rescue_count > 0 { format!("{} {}", st.last_rescue_count, tr("windows rescued")) } else { tr("Auto-restores after sleep").into() };
            ui.text(&msg, a.cut_top(24.0), 12.0, 400, c.dim);
            let cols = a.cut_bottom(30.0).columns(2, 6.0);
            ui.button(cols[0], None, tr("Snapshot"), Kind::Normal, Act::RescueSnapshot);
            ui.button(cols[1], None, tr("Restore"), Kind::Primary, Act::RescueRestore);
        }
        _ => {
            let spec = widgets::find(id);
            let name = spec.map_or(id, |s| tr(s.name));
            let summary = spec.map_or("", |s| tr(s.summary));
            header(ui, &mut a, g::BOARD, name, "");
            ui.para(summary, a, 12.0, c.dim);
        }
    }
}

#[cfg(test)]
mod tests {
    use soul_core::widgets::CATALOG;
    #[test]
    fn every_catalog_widget_id_has_a_dedicated_renderer() {
        let src = include_str!("catalog.rs");
        for spec in CATALOG {
            let pat = format!("\"{}\" =>", spec.id);
            assert!(src.contains(&pat), "widget '{}' missing bespoke renderer in catalog.rs", spec.id);
        }
    }

    #[test]
    fn scrolled_views_never_gate_spots_behind_sees_check() {
        let board = include_str!("board.rs");
        assert!(!board.contains("ui.p.sees("), "board.rs must not skip spots behind ui.p.sees() across 480px scroll strips");
        let tools = include_str!("tools.rs");
        assert!(!tools.contains("ui.p.sees("), "tools.rs must not skip spots behind ui.p.sees() across 480px scroll strips");
    }
}
