//! All 35 hand-curated, natively integrated Windows Soul widgets rendered inside the `Win+W`
//! Glass Widgets Board (supporting `Compact` 1×1, `Wide` 2×1, and `Large` 2×2 layouts).
use super::bar::{degrees, greeting, level_color, limit, load_color, music_color, percent, sky_glyph, speed, utc, wind_speed};
use crate::state::*;
use crate::ui::*;
use soul_core::config::{Island, PinnedWidget, Units, WidgetSize};
use soul_core::custom_widgets::{CustomWidgetDef, LayoutTemplate, StatusTone};
use soul_core::date::{countdown, minutes, span, Date};
use soul_core::i18n::{capital, long_date, tr};
use soul_core::widgets;
use soul_core::{rect, Rect};
use soul_platform::ambient::Soundscape;
use soul_platform::power::Mode;
use std::rc::Rc;

/// Map an optional custom widget icon name to a Segoe Fluent glyph.
pub fn custom_glyph(name: &str) -> char {
    match name {
        "globe" | "web" | "rss" | "feed" => g::GLOBE,
        "code" | "git" | "ci" => g::CODE,
        "bolt" | "zap" | "alert" => g::BOLT,
        "bell" | "notify" => g::BELL,
        "clock" | "time" => g::CLOCK,
        "sun" | "weather" => g::SUN,
        "shield" | "lock" => g::SHIELD,
        "file" | "json" => g::FILE,
        "terminal" | "cmd" | "command" => g::WINDOW,
        "check" | "status" => g::CHECK,
        "home" => g::HOME,
        "cpu" => g::CPU,
        "disk" => g::DISK,
        "trophy" => g::TROPHY,
        _ => g::BOARD,
    }
}

/// Which full panel or live popover opens when clicking a widget card (in Gallery, Board, or Bar).
pub fn open_target(id: &str) -> What {
    let (base, inst) = widgets::parse_card_id(id);
    if inst.is_some() {
        return What::Card(id.to_string());
    }
    match base {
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
        "updates" => What::AppsMgr,
        "tweaks" => What::Settings(Page::Tweaks),
        "media" | "todo" | "calendar" => What::Home,
        _ => What::Card(id.to_string()),
    }
}

/// Floating glass popover dimensions when a `What::Card` widget opens from the bar or gallery.
pub fn card_size(id: &str) -> (f32, f32) {
    let (base, _) = widgets::parse_card_id(id);
    match base {
        "quick-toggles" | "scratchpad" | "dev-ports" | "snippets" | "color-studio" => (420.0, 240.0),
        s if s.starts_with(soul_core::custom_widgets::CUSTOM_PREFIX) => (400.0, 224.0),
        _ => (380.0, 196.0),
    }
}

/// Render a standalone floating glass card for any widget (`What::Card`).
pub fn draw_card_panel(ui: &mut Ui, id: &str) {
    let r = ui.p.area();
    let (base, inst) = widgets::parse_card_id(id);
    let pinned = if let Some(inst_id) = inst {
        ui.st.cfg.board.widgets.iter().find(|w| w.instance_id == inst_id).cloned().unwrap_or_else(|| PinnedWidget::new(base, inst_id, WidgetSize::Wide))
    } else {
        ui.st.cfg.board.widgets.iter().find(|w| w.id == base).cloned().unwrap_or_else(|| PinnedWidget::new(base, base, WidgetSize::Wide))
    };
    draw_widget(ui, &pinned, r, WidgetSize::Wide);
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

pub fn draw_widget(ui: &mut Ui, pinned: &PinnedWidget, r: Rect, size: WidgetSize) {
    let (st, c) = (ui.st, ui.c);
    let id = pinned.id.as_str();
    let settings = &pinned.settings;
    let custom_label = settings.get("label").map(String::as_str).filter(|s| !s.trim().is_empty());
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
            let drive_filter = settings.get("drive").map(|s| s.trim().trim_end_matches(':').to_ascii_uppercase()).filter(|s| !s.is_empty());
            if !st.board_edit {
                ui.spot(r, tr("Disks"), 18.0, Act::Open(What::Widget(Island::Disk))).glow = None;
            }
            header(ui, &mut a, g::DISK, custom_label.unwrap_or(tr("Disks")), drive_filter.as_deref().unwrap_or(""));
            let mut foot = a.cut_bottom(26.0);
            a.cut_bottom(4.0);

            let max_disks = if large {
                if st.removable.is_empty() {
                    5
                } else {
                    3
                }
            } else if compact {
                1
            } else {
                2
            };
            let row_h = if large { 34.0 } else { 30.0 };
            for d in st.stats.disks.iter().filter(|d| drive_filter.as_ref().is_none_or(|f| d.letter.to_ascii_uppercase().to_string() == *f)).take(max_disks) {
                let mut row = a.cut_top(row_h);
                let mut t = row.cut_top(16.0);
                ui.right(&format!("{} {}", bytes(d.free), tr("free")), t.cut_right(86.0), 11.0, 400, c.dim);
                let label = if d.label.is_empty() { format!("{}:", d.letter) } else { format!("{} ({}:)", d.label, d.letter) };
                ui.text(&label, t, 11.5, 600, c.text);
                let b = rect(row.x, row.y + 4.0, row.w, 5.0);
                let frac = 1.0 - d.free as f32 / d.total.max(1) as f32;
                ui.p.fill(b, 2.5, c.track);
                ui.p.fill(rect(b.x, b.y, (b.w * frac).max(5.0), b.h), 2.5, load_color(&c, frac));
                a.cut_top(2.0);
            }

            if large && !st.removable.is_empty() {
                a.cut_top(4.0);
                for u in st.removable.iter().take(2) {
                    if a.h < 28.0 {
                        break;
                    }
                    let mut row = a.cut_top(28.0);
                    let bw = ui.p.measure(tr("Eject"), 11.5, 600) + 38.0;
                    ui.button(row.cut_right(bw).center(bw, 24.0), Some(g::EJECT), tr("Eject"), Kind::Normal, Act::EjectDrive(u.letter));
                    let lbl = if u.label.is_empty() { format!("USB ({}:)", u.letter) } else { format!("{} ({}:)", u.label, u.letter) };
                    ui.text(&lbl, row, 11.5, 600, c.text);
                    a.cut_top(4.0);
                }
            }

            // Bottom action strip: inline USB eject pill(s) on compact/wide + Recycle Bin status & Empty action.
            if !large && !st.removable.is_empty() {
                for u in st.removable.iter().take(if compact { 1 } else { 2 }) {
                    let lbl = format!("{}:", u.letter);
                    let bw = ui.p.measure(&lbl, 11.0, 600) + 30.0;
                    if foot.w < bw + 60.0 {
                        break;
                    }
                    let pill = foot.cut_right(bw).center(bw, 24.0);
                    ui.p.fill(pill, 8.0, c.track);
                    let mut pq = pill.inset(6.0, 0.0);
                    ui.p.icon(g::EJECT, pq.cut_left(13.0), 11.0, c.accent);
                    pq.cut_left(3.0);
                    ui.text(&lbl, pq, 11.0, 600, c.text);
                    ui.spot(pill, &format!("{} ({}:)", tr("Eject"), u.letter), 8.0, Act::EjectDrive(u.letter));
                    foot.cut_right(6.0);
                }
            }
            if st.recycle_bin.items > 0 {
                let bw = ui.p.measure(tr("Empty"), 11.5, 600) + 20.0;
                if foot.w >= bw + 28.0 {
                    ui.button(foot.cut_right(bw).center(bw, 24.0), None, tr("Empty"), Kind::Normal, Act::EmptyRecycleBin);
                    foot.cut_right(6.0);
                }
            }
            ui.p.icon(g::DELETE, foot.cut_left(16.0), 12.5, if st.recycle_bin.items > 0 { c.accent } else { c.dim });
            foot.cut_left(5.0);
            let bin_lbl = if st.recycle_bin.items > 0 {
                if compact {
                    format!("{} {}", st.recycle_bin.items, tr("items"))
                } else {
                    format!("{} · {} {} · {}", tr("Recycle Bin"), st.recycle_bin.items, tr("items"), bytes(st.recycle_bin.bytes))
                }
            } else if compact {
                tr("Already clean").into()
            } else {
                format!("{} · {}", tr("Recycle Bin"), tr("Already clean"))
            };
            ui.text(&bin_lbl, foot, 11.0, 500, c.dim);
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
            if !st.board_edit {
                ui.spot(r, tr("Power"), 18.0, Act::Open(What::Quick(Quick::Power))).glow = None;
            }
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

        // ══════════════════════════════════════════════════════════════════════
        // 7–11: WINDOWS NATIVE CONTROL
        // ══════════════════════════════════════════════════════════════════════
        "quick-toggles" => {
            header(ui, &mut a, g::BOLT, tr("Quick toggles"), "");
            let focus = st.timer.as_ref().is_some_and(|t| t.focus);
            let awake = st.keep_awake.is_some();
            let nl = st.night_light == Some(true);
            let dark = c.dark;
            let items: [(char, &str, bool, Act); 6] = [
                (g::BELL, tr("Quiet"), st.dnd_active(), Act::ToggleDnd),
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
            if !st.board_edit {
                ui.spot(r, tr("Display & HDR"), 18.0, Act::Open(What::Quick(Quick::Display))).glow = None;
            }
            let nl = st.night_light == Some(true);
            header(ui, &mut a, g::MONITOR, tr("Display & HDR"), if nl { tr("Night light") } else { "" });
            if !st.displays.is_empty() {
                let sel = st.display_idx.min(st.displays.len() - 1);
                let d = &st.displays[sel];
                let mut top = a.cut_top(22.0);
                if st.displays.len() > 1 {
                    if !compact {
                        let meta = format!("{}×{} · {} Hz", d.width, d.height, d.hz);
                        let mw = ui.p.measure(&meta, 11.0, 400) + 4.0;
                        ui.right(&meta, top.cut_right(mw), 11.0, 400, c.dim);
                        top.cut_right(6.0);
                    }
                    for (idx, mon) in st.displays.iter().take(4).enumerate() {
                        let lbl = if compact {
                            format!("{}", idx + 1)
                        } else {
                            let short: String = mon.name.chars().take(12).collect();
                            format!("{}: {short}", idx + 1)
                        };
                        let w = (ui.p.measure(&lbl, 11.0, 600) + 14.0).min(top.w);
                        if w < 22.0 {
                            break;
                        }
                        let pill = top.cut_left(w).center(w, 20.0);
                        let on = idx == sel;
                        ui.p.fill(pill, 7.0, if on { c.accent } else { c.track });
                        ui.center(&lbl, pill, 11.0, 600, if on { c.on_accent } else { c.text });
                        ui.spot(pill, &mon.name, 7.0, Act::SelectDisplay(idx)).role = Role::Radio(on);
                        top.cut_left(5.0);
                    }
                } else {
                    ui.text(&format!("{} · {}×{} · {} Hz", d.name, d.width, d.height, d.hz), top, 12.0, 600, c.text);
                }

                a.cut_top(6.0);
                let mut strip = a.cut_top(28.0);
                let max_rates = if compact { 3 } else { 4 };
                for &hz in d.rates.iter().rev().take(max_rates).collect::<Vec<_>>().into_iter().rev() {
                    let lbl = format!("{hz} Hz");
                    let w = ui.p.measure(&lbl, 11.5, 600) + 16.0;
                    if strip.w < w {
                        break;
                    }
                    let pill = strip.cut_left(w);
                    let on = hz == d.hz;
                    ui.p.fill(pill, 8.0, if on { c.accent } else { c.track });
                    ui.center(&lbl, pill, 11.5, 600, if on { c.on_accent } else { c.text });
                    ui.spot(pill, &lbl, 8.0, Act::SetRefreshRate(d.device.clone(), hz)).role = Role::Radio(on);
                    strip.cut_left(6.0);
                }

                a.cut_top(6.0);
                let mut ctl = a.cut_top(28.0);
                let nl_lbl = if compact { tr("Night") } else { tr("Night light") };
                let nl_w = (ui.p.measure(nl_lbl, 11.0, 600) + 32.0).min(ctl.w);
                let nl_pill = ctl.cut_left(nl_w);
                ui.p.fill(nl_pill, 8.0, if nl { c.accent } else { c.track });
                let mut nq = nl_pill.inset(8.0, 0.0);
                ui.p.icon(g::NIGHT, nq.cut_left(14.0), 12.0, if nl { c.on_accent } else { c.dim });
                nq.cut_left(4.0);
                ui.text(nl_lbl, nq, 11.0, 600, if nl { c.on_accent } else { c.text });
                ui.spot(nl_pill, tr("Night light"), 8.0, Act::ToggleNightLight).role = Role::Toggle(nl);
                ctl.cut_left(6.0);

                if d.hdr_supported {
                    let hdr_lbl = if d.hdr_enabled { "HDR On" } else { "HDR Off" };
                    let hdr_w = ui.p.measure(hdr_lbl, 11.0, 600) + 28.0;
                    if ctl.w >= hdr_w {
                        let hdr_pill = ctl.cut_left(hdr_w);
                        ui.p.fill(hdr_pill, 8.0, if d.hdr_enabled { c.accent } else { c.track });
                        let mut hq = hdr_pill.inset(7.0, 0.0);
                        ui.p.icon(g::SUN, hq.cut_left(13.0), 11.5, if d.hdr_enabled { c.on_accent } else { c.dim });
                        hq.cut_left(4.0);
                        ui.text(hdr_lbl, hq, 11.0, 600, if d.hdr_enabled { c.on_accent } else { c.text });
                        ui.spot(hdr_pill, hdr_lbl, 8.0, Act::SetHdr(d.adapter_low, d.adapter_high, d.target_id, !d.hdr_enabled)).role = Role::Toggle(d.hdr_enabled);
                        ctl.cut_left(6.0);
                    }
                }

                if !d.inputs.is_empty() {
                    let mut ins = if large && a.h >= 34.0 {
                        a.cut_top(8.0);
                        let mut row = a.cut_top(28.0);
                        ui.text(tr("Input"), row.cut_left(44.0), 11.5, 600, c.dim);
                        row
                    } else {
                        ctl
                    };
                    for inp in d.inputs.iter().take(if large {
                        4
                    } else if compact {
                        2
                    } else {
                        3
                    }) {
                        let w = ui.p.measure(&inp.name, 11.0, 600) + 16.0;
                        if ins.w < w {
                            break;
                        }
                        let pill = ins.cut_left(w);
                        let on = d.current_input == Some(inp.code);
                        ui.p.fill(pill, 8.0, if on { c.accent } else { c.track });
                        ui.center(&inp.name, pill, 11.0, 600, if on { c.on_accent } else { c.text });
                        ui.spot(pill, &inp.name, 8.0, Act::SetMonitorInput(d.monitor, inp.code)).role = Role::Radio(on);
                        ins.cut_left(5.0);
                    }
                }
            } else {
                let cols = a.cut_top(32.0).columns(2, 6.0);
                ui.button(cols[0], Some(g::NIGHT), tr("Night light"), if nl { Kind::Primary } else { Kind::Normal }, Act::ToggleNightLight);
                ui.button(cols[1], Some(g::MONITOR), tr("Display"), Kind::Normal, Act::Open(What::Quick(Quick::Display)));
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

        // ══════════════════════════════════════════════════════════════════════
        // 12–18: PRODUCTIVITY & TIME
        // ══════════════════════════════════════════════════════════════════════
        "clock" => {
            let tz_secs = settings.get("tz_offset").and_then(|s| parse_tz_offset_secs(s));
            let ts = match tz_secs {
                Some(off) => utc(st) + off,
                None => st.now,
            };
            let h24 = match settings.get("format").map(|s| s.trim().to_ascii_lowercase()).as_deref() {
                Some("24h" | "24") => true,
                Some("12h" | "12") => false,
                _ => st.h24(),
            };
            let top_lbl = match (custom_label, settings.get("tz_offset").filter(|s| !s.trim().is_empty())) {
                (Some(lbl), Some(tz)) => format!("{lbl} · UTC{tz}"),
                (Some(lbl), None) => lbl.to_string(),
                (None, Some(tz)) => format!("UTC{tz}"),
                (None, None) => greeting(st),
            };
            ui.text(&top_lbl, a.cut_top(18.0), 12.0, 600, c.accent);
            a.cut_top(4.0);
            ui.text(&soul_core::date::clock(minutes(ts), h24), a.cut_top(42.0), 34.0, 600, c.text);
            ui.text(&capital(&long_date(Date::of(ts))), a.cut_top(20.0), 12.5, 400, c.dim);
            if tz_secs.is_none() {
                if let Some(t) = &st.timer {
                    let left = countdown(t.left().as_secs_f32().ceil() as i64);
                    ui.text(&format!("{} · {left}", if t.focus { tr("Focus") } else { tr("Timer") }), a.cut_bottom(18.0), 11.5, 600, c.accent);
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
        "todo" => {
            if !st.board_edit {
                ui.spot(r, tr("To do"), 18.0, Act::Open(What::Home)).glow = None;
            }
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
            if !st.board_edit {
                ui.spot(r, tr("Today's agenda"), 18.0, Act::Open(What::Home)).glow = None;
            }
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

        // ══════════════════════════════════════════════════════════════════════
        // 19–23: MEDIA, AUDIO & VISUAL CRAFT
        // ══════════════════════════════════════════════════════════════════════
        "media" => {
            if !st.board_edit {
                ui.spot(r, tr("Now playing"), 18.0, Act::Open(What::Home)).glow = None;
            }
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
            ui.slider(a.cut_top(28.0), if st.sound.muted { 0.0 } else { st.sound.volume }, Some(super::bar::volume_glyph(st)), tr("Volume"), Slide::Volume);
            a.cut_top(4.0);
            let count = st.sound.devices.len().clamp(1, if compact { 2 } else { 3 });
            let devs = a.cut_top(24.0);
            for (d, cell) in st.sound.devices.iter().take(count).zip(devs.columns(count, 6.0)) {
                let on = d.id == st.sound.device;
                ui.p.fill(cell, 8.0, if on { c.accent.alpha(0.24) } else { c.track });
                ui.center(&d.name, cell.inset(6.0, 0.0), 11.0, if on { 600 } else { 400 }, c.text);
                ui.spot(cell, &d.name, 8.0, Act::Output(d.id.clone()));
            }
            a.cut_top(4.0);
            if st.sound.sessions.is_empty() {
                if a.h >= 18.0 {
                    ui.text(tr("Nothing is playing"), a.cut_top(20.0), 11.5, 400, c.faint);
                }
            } else if large {
                for s in st.sound.sessions.iter().take(4) {
                    if a.h < 40.0 {
                        break;
                    }
                    let mut row = a.cut_top(40.0);
                    let name = if s.exe.is_empty() { tr("System sounds").to_string() } else { st.app_name(&s.exe) };
                    let icon_r = row.cut_left(26.0).center(24.0, 24.0);
                    if s.muted {
                        ui.p.icon(g::MUTE, icon_r, 14.0, c.dim);
                    } else if s.exe.is_empty() {
                        ui.p.icon(g::SPEAKER, icon_r, 14.0, c.dim);
                    } else {
                        ui.picture(&IconRef::App(s.exe.clone()), icon_r);
                    }
                    ui.spot(icon_r, &format!("{} {name}", if s.muted { tr("Unmute") } else { tr("Mute") }), 7.0, Act::MuteApp(s.exe.clone(), !s.muted)).role = Role::Toggle(s.muted);
                    row.cut_left(8.0);
                    let mut top = row.cut_top(18.0);
                    ui.right(&if s.muted { tr("Muted").to_string() } else { percent(s.volume) }, top.cut_right(40.0), 11.0, 400, c.dim);
                    if s.pid != 0 && st.sound.devices.len() > 1 {
                        let dev_label: String = if s.output.is_empty() {
                            tr("Default").to_string()
                        } else {
                            st.sound
                                .devices
                                .iter()
                                .find(|d| d.id == s.output)
                                .map(|d| d.name.split('(').next().unwrap_or(&d.name).trim().chars().take(14).collect())
                                .unwrap_or_else(|| tr("Custom").to_string())
                        };
                        let dw = (ui.p.measure(&dev_label, 10.0, 600) + 14.0).min(110.0);
                        let pill = top.cut_right(dw).center(dw, 17.0);
                        ui.p.fill(pill, 6.0, if s.output.is_empty() { c.track } else { c.accent.alpha(0.24) });
                        ui.center(&dev_label, pill, 10.0, 600, if s.output.is_empty() { c.dim } else { c.accent });
                        ui.spot(pill, &format!("{name} · {}", tr("Output device")), 6.0, Act::Open(What::Menu(Menu::SessionDevice(s.pid, name.clone()))));
                        top.cut_right(6.0);
                    }
                    ui.text(&name, top, 11.5, 600, c.text);
                    let line = row.cut_top(16.0);
                    let v = if s.muted { 0.0 } else { s.volume };
                    let b = rect(line.x, line.cy() - 2.5, line.w, 5.0);
                    ui.p.fill(b, 2.5, c.track);
                    ui.p.fill(rect(b.x, b.y, (b.w * v).max(5.0), 5.0), 2.5, c.accent);
                    ui.p.circle(b.x + 5.0 + (b.w - 10.0).max(0.0) * v, b.cy(), 5.5, c.accent.mix(c.text, 0.35));
                    let sp = ui.spot(line, &name, 0.0, Act::Slide(Slide::App(s.exe.clone())));
                    sp.role = Role::Slider;
                    sp.glow = None;
                    sp.value = v;
                    a.cut_top(4.0);
                }
            } else if let Some(s) = st.sound.sessions.first() {
                let mut row = a.cut_top(32.0);
                let name = if s.exe.is_empty() { tr("System sounds").to_string() } else { st.app_name(&s.exe) };
                let icon_r = row.cut_left(24.0).center(22.0, 22.0);
                if s.muted {
                    ui.p.icon(g::MUTE, icon_r, 13.5, c.dim);
                } else if s.exe.is_empty() {
                    ui.p.icon(g::SPEAKER, icon_r, 13.5, c.dim);
                } else {
                    ui.picture(&IconRef::App(s.exe.clone()), icon_r);
                }
                ui.spot(icon_r, &format!("{} {name}", if s.muted { tr("Unmute") } else { tr("Mute") }), 7.0, Act::MuteApp(s.exe.clone(), !s.muted)).role = Role::Toggle(s.muted);
                row.cut_left(6.0);
                let v = if s.muted { 0.0 } else { s.volume };
                if compact {
                    let mut top = row.cut_top(15.0);
                    if s.pid != 0 && st.sound.devices.len() > 1 {
                        let dev_label: String = if s.output.is_empty() {
                            tr("Default").to_string()
                        } else {
                            st.sound
                                .devices
                                .iter()
                                .find(|d| d.id == s.output)
                                .map(|d| d.name.split('(').next().unwrap_or(&d.name).trim().chars().take(10).collect())
                                .unwrap_or_else(|| tr("Custom").to_string())
                        };
                        let dw = (ui.p.measure(&dev_label, 9.5, 600) + 12.0).min(76.0);
                        let pill = top.cut_right(dw).center(dw, 15.0);
                        ui.p.fill(pill, 5.0, if s.output.is_empty() { c.track } else { c.accent.alpha(0.24) });
                        ui.center(&dev_label, pill, 9.5, 600, if s.output.is_empty() { c.dim } else { c.accent });
                        ui.spot(pill, &format!("{name} · {}", tr("Output device")), 5.0, Act::Open(What::Menu(Menu::SessionDevice(s.pid, name.clone()))));
                        top.cut_right(4.0);
                    }
                    ui.text(&name, top, 11.0, 600, c.text);
                    let line = row.cut_top(15.0);
                    let b = rect(line.x, line.cy() - 2.5, line.w, 5.0);
                    ui.p.fill(b, 2.5, c.track);
                    ui.p.fill(rect(b.x, b.y, (b.w * v).max(5.0), 5.0), 2.5, c.accent);
                    ui.p.circle(b.x + 5.0 + (b.w - 10.0).max(0.0) * v, b.cy(), 5.0, c.accent.mix(c.text, 0.35));
                    let sp = ui.spot(line, &name, 0.0, Act::Slide(Slide::App(s.exe.clone())));
                    sp.role = Role::Slider;
                    sp.glow = None;
                    sp.value = v;
                } else {
                    ui.text(&name, row.cut_left(110.0), 11.5, 600, c.text);
                    row.cut_left(8.0);
                    if s.pid != 0 && st.sound.devices.len() > 1 {
                        let dev_label: String = if s.output.is_empty() {
                            tr("Default").to_string()
                        } else {
                            st.sound
                                .devices
                                .iter()
                                .find(|d| d.id == s.output)
                                .map(|d| d.name.split('(').next().unwrap_or(&d.name).trim().chars().take(12).collect())
                                .unwrap_or_else(|| tr("Custom").to_string())
                        };
                        let dw = (ui.p.measure(&dev_label, 10.5, 600) + 14.0).min(104.0);
                        let pill = row.cut_right(dw).center(dw, 20.0);
                        ui.p.fill(pill, 6.0, if s.output.is_empty() { c.track } else { c.accent.alpha(0.24) });
                        ui.center(&dev_label, pill, 10.5, 600, if s.output.is_empty() { c.dim } else { c.accent });
                        ui.spot(pill, &format!("{name} · {}", tr("Output device")), 6.0, Act::Open(What::Menu(Menu::SessionDevice(s.pid, name.clone()))));
                        row.cut_right(6.0);
                    }
                    ui.right(&if s.muted { tr("Muted").to_string() } else { percent(s.volume) }, row.cut_right(38.0), 11.0, 400, c.dim);
                    row.cut_right(8.0);
                    let b = rect(row.x, row.cy() - 2.5, row.w, 5.0);
                    ui.p.fill(b, 2.5, c.track);
                    ui.p.fill(rect(b.x, b.y, (b.w * v).max(5.0), 5.0), 2.5, c.accent);
                    ui.p.circle(b.x + 5.0 + (b.w - 10.0).max(0.0) * v, b.cy(), 5.5, c.accent.mix(c.text, 0.35));
                    let sp = ui.spot(row, &name, 0.0, Act::Slide(Slide::App(s.exe.clone())));
                    sp.role = Role::Slider;
                    sp.glow = None;
                    sp.value = v;
                }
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
            if !st.board_edit {
                ui.spot(r, "Hearth", 18.0, Act::Open(What::Widget(Island::Hearth))).glow = None;
            }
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
            let has_custom_loc =
                settings.get("city").is_some_and(|s| !s.trim().is_empty()) || (settings.get("lat").is_some_and(|s| !s.trim().is_empty()) && settings.get("lon").is_some_and(|s| !s.trim().is_empty()));
            let units_override = match settings.get("units").map(|s| s.trim().to_ascii_lowercase()).as_deref() {
                Some("f" | "fahrenheit") => Some(Units::Fahrenheit),
                Some("c" | "celsius") => Some(Units::Celsius),
                _ => None,
            };
            let fmt_deg = |t: f32| match units_override {
                Some(Units::Fahrenheit) => format!("{}°", (t * 1.8 + 32.0).round() as i32),
                Some(Units::Celsius) => format!("{}°", t.round() as i32),
                None => degrees(st, t),
            };
            let fmt_wind = |kmh: f32| match units_override {
                Some(Units::Fahrenheit) => format!("{:.0} mph", kmh * 0.621_371),
                Some(Units::Celsius) => format!("{:.0} km/h", kmh),
                None => wind_speed(st, kmh),
            };
            let town = custom_label
                .or_else(|| settings.get("city").map(String::as_str).filter(|s| !s.trim().is_empty()))
                .or_else(|| st.cfg.weather.town.as_ref().map(|t| t.name.as_str()))
                .unwrap_or(tr("Weather"));
            let w_opt = if has_custom_loc { st.instance_weather.get(&pinned.instance_id) } else { st.weather.as_ref() };
            if let Some(w) = w_opt {
                header(ui, &mut a, g::SUN, town, &fmt_wind(w.wind));
                let mut row = a.cut_top(54.0);
                ui.text(sky_glyph(w.sky, w.day), row.cut_left(44.0), 30.0, 400, c.text);
                ui.text(&fmt_deg(w.temp), row.cut_left(92.0), 32.0, 600, c.text);
                ui.text(&format!("{} {}", tr("Feels like"), fmt_deg(w.feels)), rect(row.x, row.y + 8.0, row.w, 18.0), 12.0, 400, c.dim);
                if let Some(today) = w.days.first() {
                    ui.text(&format!("{} {} · {} {}", tr("High"), fmt_deg(today.2), tr("Low"), fmt_deg(today.1)), rect(row.x, row.y + 28.0, row.w, 18.0), 11.5, 400, c.faint);
                }
                if !w.days.is_empty() && !compact {
                    a.cut_top(6.0);
                    let cols = a.cut_top(36.0).columns(w.days.len().min(5), 6.0);
                    for (d, cr) in w.days.iter().take(5).zip(cols) {
                        ui.center(sky_glyph(d.3, true), rect(cr.x, cr.y, cr.w, 18.0), 13.0, 400, c.text);
                        ui.center(&fmt_deg(d.2), rect(cr.x, cr.y + 18.0, cr.w, 16.0), 11.5, 600, c.dim);
                    }
                }
                if !st.board_edit {
                    ui.spot(r, town, 18.0, Act::Open(What::Weather)).glow = None;
                }
            } else {
                header(ui, &mut a, g::SUN, town, "");
                ui.text(if has_custom_loc { tr("Loading weather…") } else { tr("Choose a town in Settings") }, a, 12.5, 400, c.dim);
                if !st.board_edit && !has_custom_loc {
                    ui.spot(r, tr("Weather"), 18.0, Act::Open(What::Settings(Page::Feeds)));
                }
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

        // ══════════════════════════════════════════════════════════════════════
        // 29–35: DEVELOPER & AI POWER TOOLS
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
        // ══════════════════════════════════════════════════════════════════════
        // POWER TOOLS & DAILY PAIN-POINT FIXES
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
                        let copied = st.is_totp_copied(&acc.id);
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
                ui.spot(r, tr("Updates & Startup"), 18.0, Act::Open(What::AppsMgr)).glow = None;
            }
            let n = st.app_updates.len();
            let startup_on = st.startup_items.iter().filter(|i| i.enabled).count();
            header(ui, &mut a, g::DOWNLOAD, tr("Updates & Startup"), &if st.updates_busy { "…".into() } else { format!("{n}") });
            let msg = if st.updates_busy {
                tr("Checking WinGet packages…").into()
            } else if n == 0 {
                format!("{} · {startup_on} {}", tr("All apps up to date"), tr("Startup apps").to_lowercase())
            } else {
                format!("{n} {} · {startup_on} {}", tr("updates available"), tr("Startup apps").to_lowercase())
            };
            ui.text(&msg, a.cut_top(26.0), 12.0, 600, if n > 0 { c.accent } else { c.dim });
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
        "snippets" => {
            header(ui, &mut a, g::TEXT, tr("Quick Snippets"), &format!("{}", st.snippets.items.len()));
            let now_s = soul_platform::util::local_now();
            let d = Date::of(now_s);
            let date_str = format!("{:04}-{:02}-{:02}", d.y, d.m, d.d);
            let time_str = format!("{:02}:{:02}", now_s.rem_euclid(86_400) / 3600, now_s.rem_euclid(3600) / 60);
            let iso_str = format!("{date_str}T{time_str}");
            let clip_str = st
                .stash
                .items
                .first()
                .and_then(|i| match &i.kind {
                    soul_core::stash::StashKind::Text(t) => Some(t.as_str()),
                    _ => None,
                })
                .unwrap_or("");
            if st.snippets.items.is_empty() {
                ui.text(tr("Add a snippet"), a.cut_top(24.0), 12.0, 400, c.dim);
                ui.button(a.cut_bottom(30.0), None, tr("Manage"), Kind::Normal, Act::Open(What::Settings(Page::Tweaks)));
            } else {
                ui.button(a.cut_bottom(26.0), None, tr("Manage"), Kind::Normal, Act::Open(What::Settings(Page::Tweaks)));
                a.cut_bottom(4.0);
                let max_rows = ((a.h / 26.0).floor() as usize).clamp(1, if large { 6 } else { 3 });
                for sn in st.snippets.items.iter().take(max_rows) {
                    let mut row = a.cut_top(26.0);
                    let expanded = soul_core::snippets::expand(&sn.body, &date_str, &time_str, &iso_str, clip_str);
                    let tw = ui.p.measure(&sn.trigger, 11.5, 600) + 12.0;
                    let pill = row.cut_left(tw.min(72.0)).center(tw.min(72.0), 20.0);
                    ui.p.fill(pill, 6.0, c.track);
                    ui.center(&sn.trigger, pill, 11.0, 600, c.accent);
                    row.cut_left(8.0);
                    ui.text(&sn.title, row, 12.0, 400, c.text);
                    ui.spot(rect(pill.x, row.y, pill.w + 8.0 + row.w, row.h), &sn.title, 7.0, Act::PasteSnippet(expanded));
                }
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
        _ if id.starts_with(soul_core::custom_widgets::CUSTOM_PREFIX) => {
            if let Some(def) = st.custom_widgets.iter().find(|d| d.id == id) {
                draw_custom_widget(ui, def, pinned, r, a, size);
            } else {
                header(ui, &mut a, g::BOARD, custom_label.unwrap_or(id), "");
                ui.para(tr("Custom widget file not found in widgets folder"), a, 12.0, c.dim);
            }
        }
        _ => {
            let spec = widgets::find(id);
            let name = custom_label.unwrap_or_else(|| spec.map_or(id, |s| tr(s.name)));
            let summary = spec.map_or("", |s| tr(s.summary));
            header(ui, &mut a, g::BOARD, name, "");
            ui.para(summary, a, 12.0, c.dim);
        }
    }
}

fn parse_tz_offset_secs(s: &str) -> Option<i64> {
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return None;
    }
    let hours: f64 = trimmed.parse().ok()?;
    if !hours.is_finite() || !(-14.0..=14.0).contains(&hours) {
        return None;
    }
    Some((hours * 3600.0).round() as i64)
}

fn tone_color(c: &soul_core::color::Palette, tone: StatusTone) -> soul_core::color::Color {
    match tone {
        StatusTone::Good => c.good,
        StatusTone::Warn => c.warn,
        StatusTone::Bad => c.bad,
        StatusTone::Neutral => c.accent,
    }
}

fn draw_custom_widget(ui: &mut Ui, def: &CustomWidgetDef, pinned: &PinnedWidget, r: Rect, mut a: Rect, size: WidgetSize) {
    let (st, c) = (ui.st, ui.c);
    let data = st.custom_data.get(&pinned.instance_id).or_else(|| st.custom_data.get(&def.id));
    let glyph = custom_glyph(&def.icon);
    let title = pinned.settings.get("label").filter(|s| !s.trim().is_empty()).map(String::as_str).or_else(|| data.map(|d| d.title.as_str()).filter(|s| !s.is_empty())).unwrap_or(def.name.as_str());
    let accent = soul_core::color::Color::parse(&def.layout.accent).unwrap_or(c.accent);
    let large = size == WidgetSize::Large;
    let compact = size == WidgetSize::Compact;

    let right_badge = data.map(|d| if d.error.is_some() { tr("Error").to_string() } else { d.status_text.clone() }).unwrap_or_default();
    let show_right = matches!(def.layout.template, LayoutTemplate::Progress | LayoutTemplate::List);
    header(ui, &mut a, glyph, title, if show_right { &right_badge } else { "" });

    let Some(data) = data else {
        ui.text(tr("Loading…"), a.cut_top(22.0), 12.0, 400, c.dim);
        return;
    };

    if data.blocked_command {
        ui.para(tr("Command widgets are disabled by default"), a.cut_top(36.0), 11.5, c.warn);
        if !st.board_edit {
            ui.button(a.cut_bottom(28.0), Some(g::SETTINGS), tr("Open settings"), Kind::Normal, Act::Open(What::Settings(Page::General)));
        }
        return;
    }

    if let Some(err) = &data.error {
        ui.para(err, a, 11.5, c.bad);
        return;
    }

    if !st.board_edit && !data.link.is_empty() && def.layout.template != LayoutTemplate::List {
        ui.spot(r, title, 18.0, Act::Url(data.link.clone())).glow = None;
    }

    match def.layout.template {
        LayoutTemplate::Metric => {
            let val = if data.value.is_empty() {
                "—".to_string()
            } else if data.unit.is_empty() {
                data.value.clone()
            } else {
                format!("{} {}", data.value, data.unit)
            };
            ui.text(&val, a.cut_top(if compact { 36.0 } else { 42.0 }), if compact { 24.0 } else { 30.0 }, 600, accent);
            if !data.subtitle.is_empty() {
                ui.text(&data.subtitle, a.cut_top(20.0), 12.0, 400, c.dim);
            }
            if large && !data.items.is_empty() {
                a.cut_top(8.0);
                for item in data.items.iter().take(4) {
                    ui.text(&item.title, a.cut_top(22.0), 11.5, 400, c.text);
                }
            }
        }
        LayoutTemplate::Progress => {
            let frac = data.progress.unwrap_or(0.0).clamp(0.0, 1.0);
            let val = if data.value.is_empty() {
                percent(frac)
            } else if data.unit.is_empty() {
                data.value.clone()
            } else {
                format!("{} {}", data.value, data.unit)
            };
            ui.text(&val, a.cut_top(30.0), 22.0, 600, c.text);
            if !data.subtitle.is_empty() {
                ui.text(&data.subtitle, a.cut_top(18.0), 11.5, 400, c.dim);
            }
            a.cut_top(8.0);
            let bar = a.cut_top(8.0);
            ui.p.fill(bar, 4.0, c.track);
            if frac > 0.0 {
                ui.p.fill(rect(bar.x, bar.y, (bar.w * frac).max(8.0), bar.h), 4.0, accent);
            }
        }
        LayoutTemplate::Status => {
            let dot_col = tone_color(&c, data.tone);
            let mut row = a.cut_top(32.0);
            let badge = row.cut_left(16.0);
            ui.p.circle(badge.cx(), badge.cy(), 5.0, dot_col);
            row.cut_left(6.0);
            let status_txt = if !data.value.is_empty() {
                &data.value
            } else if !data.status_text.is_empty() {
                &data.status_text
            } else {
                "—"
            };
            ui.text(status_txt, row, if compact { 15.0 } else { 18.0 }, 600, c.text);
            if !data.subtitle.is_empty() {
                a.cut_top(4.0);
                ui.para(&data.subtitle, a, 12.0, c.dim);
            }
        }
        LayoutTemplate::List => {
            let limit = if large {
                7
            } else if compact {
                2
            } else {
                3
            };
            if data.items.is_empty() {
                let fallback = if !data.value.is_empty() { &data.value } else { tr("Nothing here yet") };
                ui.para(fallback, a, 12.0, c.dim);
            } else {
                for item in data.items.iter().take(limit) {
                    let row = a.cut_top(26.0);
                    let mut r_in = row;
                    if !item.subtitle.is_empty() && !compact {
                        let sub: String = item.subtitle.chars().take(18).collect();
                        let sw = (ui.p.measure(&sub, 10.5, 400) + 6.0).min(row.w * 0.38);
                        ui.right(&sub, r_in.cut_right(sw), 10.5, 400, c.faint);
                        r_in.cut_right(6.0);
                    }
                    ui.text(&item.title, r_in, 12.0, 500, c.text);
                    if !st.board_edit && !item.url.is_empty() {
                        ui.spot(row, &item.title, 6.0, Act::Url(item.url.clone()));
                    }
                }
            }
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
        let widgets = include_str!("widgets.rs");
        assert!(!widgets.contains("ui.p.sees("), "widgets.rs must not skip spots behind ui.p.sees() across 480px scroll strips");
    }
}
