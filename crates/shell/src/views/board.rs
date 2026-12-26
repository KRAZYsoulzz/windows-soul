//! Native `Win+W` Glass Widgets Board and searchable 42-widget Gallery.
use super::bar::{greeting, load_color, music_color, percent, sky_glyph, speed};
use super::welcome::mark;
use crate::state::*;
use crate::ui::*;
use soul_core::config::{Island, PinnedWidget, WidgetSize};
use soul_core::date::{countdown, minutes, span};
use soul_core::i18n::{capital, long_date, tr};
use soul_core::widgets::{self, WidgetCat, WidgetSpec, CATALOG};
use soul_core::{rect, Rect};
use std::rc::Rc;

pub const W: f32 = 980.0;
pub const H: f32 = 660.0;
const PAD: f32 = 20.0;
const COLS: usize = 3;
const GAP: f32 = 12.0;
const ROW_H: f32 = 148.0;
const GALLERY_H: f32 = 114.0;

pub fn size(ctx: Ctx) -> (f32, f32) {
    (W.min(ctx.w - 32.0), H.min(ctx.h - 90.0))
}

/// Grid footprint in `(cols, rows)` for each widget size.
pub fn footprint(s: WidgetSize) -> (usize, usize) {
    match s {
        WidgetSize::Compact => (1, 1),
        WidgetSize::Wide => (2, 1),
        WidgetSize::Large => (2, 2),
    }
}

/// Deterministic bin-packing on a 3-column bento grid: returns `(x, y, w, h)` in body space
/// plus total content height.
pub fn pack(items: &[PinnedWidget], width: f32) -> (Vec<Rect>, f32) {
    let col_w = (width - GAP * (COLS as f32 - 1.0)) / COLS as f32;
    let mut grid: Vec<[bool; COLS]> = vec![];
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let (cw, ch) = footprint(item.size);
        let mut placed = None;
        'search: for row in 0..256 {
            while grid.len() < row + ch {
                grid.push([false; COLS]);
            }
            for col in 0..=(COLS - cw) {
                let mut free = true;
                for dy in 0..ch {
                    for dx in 0..cw {
                        if grid[row + dy][col + dx] {
                            free = false;
                            break;
                        }
                    }
                }
                if free {
                    for dy in 0..ch {
                        for dx in 0..cw {
                            grid[row + dy][col + dx] = true;
                        }
                    }
                    placed = Some((col, row));
                    break 'search;
                }
            }
        }
        let (col, row) = placed.unwrap_or((0, grid.len()));
        let x = col as f32 * (col_w + GAP);
        let y = row as f32 * (ROW_H + GAP);
        let w = cw as f32 * col_w + (cw - 1) as f32 * GAP;
        let h = ch as f32 * ROW_H + (ch - 1) as f32 * GAP;
        out.push(rect(x, y, w, h));
    }
    let total_h = out.iter().map(|r| r.bottom()).fold(0.0, f32::max);
    (out, total_h)
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(PAD, PAD);

    // Top bar: brand mark + title on left, segmented tabs + Customize + Close on right.
    let mut head = a.cut_top(40.0);
    a.cut_top(12.0);
    mark(ui, head.cut_left(26.0).center(24.0, 24.0));
    head.cut_left(10.0);
    ui.icon_button(head.cut_right(34.0).center(32.0, 32.0), g::CLOSE, tr("Close"), Act::Close);
    head.cut_right(8.0);
    if !st.board_gallery {
        let label = if st.board_edit { tr("Done") } else { tr("Customize") };
        let bw = ui.p.measure(label, 13.0, 600) + 52.0;
        ui.button(head.cut_right(bw).center(bw, 32.0), Some(g::EDIT), label, if st.board_edit { Kind::Primary } else { Kind::Normal }, Act::BoardEdit);
        head.cut_right(8.0);
    }
    let gal_label = format!("{} ({})", tr("Gallery"), CATALOG.len());
    let tab_w = (ui.p.measure(tr("My board"), 12.5, 600).max(ui.p.measure(&gal_label, 12.5, 600)) + 28.0) * 2.0;
    ui.segments(
        head.cut_right(tab_w.min(280.0)).center(tab_w.min(280.0), 34.0),
        &[
            (tr("My board").to_string(), !st.board_gallery, Act::BoardTab(false)),
            (gal_label, st.board_gallery, Act::BoardTab(true)),
        ],
    );
    head.cut_right(12.0);
    ui.text(tr("Widgets"), head, 19.0, 600, c.text);

    if st.board_gallery {
        // Search box + category pill bar.
        let mut bar = a.cut_top(38.0);
        a.cut_top(10.0);
        ui.field(bar.cut_left((bar.w * 0.36).clamp(200.0, 310.0)), Field::BoardSearch, tr("Search widgets…"), Some(g::SEARCH), 13.0);
        bar.cut_left(10.0);
        let mut x = bar.x;
        for &cat in WidgetCat::ALL {
            let label = tr(cat.label());
            let w = ui.p.measure(label, 12.0, 600) + 20.0;
            if x + w > bar.right() + 2.0 {
                break;
            }
            let r = rect(x, bar.cy() - 14.0, w, 28.0);
            let on = st.board_cat == cat;
            ui.p.fill(r, 14.0, if on { c.accent } else { c.card });
            ui.center(label, r, 12.0, 600, if on { c.on_accent } else { c.dim });
            ui.spot(r, label, 14.0, Act::BoardCat(cat)).role = Role::Radio(on);
            x += w + 6.0;
        }
        let found = widgets::filter(st.board_cat, st.draft(Field::BoardSearch));
        if found.is_empty() {
            ui.empty(a, g::SEARCH, tr("Nothing found"), st.draft(Field::BoardSearch));
        } else {
            let rows = found.len().div_ceil(COLS);
            ui.out.body = Some((a, rows as f32 * (GALLERY_H + GAP) + 8.0));
        }
    } else if st.cfg.board.widgets.is_empty() {
        ui.empty(rect(a.x, a.y, a.w, a.h - 44.0), g::BOARD, tr("Your board is empty"), tr("Pick widgets from the gallery to build your command center"));
        ui.button(rect(a.cx() - 90.0, a.cy() + 30.0, 180.0, 34.0), Some(g::ADD), tr("Open gallery"), Kind::Primary, Act::BoardTab(true));
    } else {
        let (_, h) = pack(&st.cfg.board.widgets, a.w);
        ui.out.body = Some((a, h + 12.0));
    }
}

pub fn body(ui: &mut Ui) {
    let st = ui.st;
    let a = ui.p.area();
    if st.board_gallery {
        draw_gallery(ui, a);
    } else {
        draw_board(ui, a);
    }
}

fn draw_gallery(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let found = widgets::filter(st.board_cat, st.draft(Field::BoardSearch));
    for row in found.chunks(COLS) {
        let strip = a.cut_top(GALLERY_H);
        a.cut_top(GAP);
        for (spec, cell) in row.iter().zip(strip.columns(COLS, GAP)) {
            if !ui.p.sees(cell) {
                continue;
            }
            gallery_card(ui, spec, cell, c);
        }
    }
}

fn gallery_card(ui: &mut Ui, spec: &WidgetSpec, r: Rect, c: soul_core::color::Palette) {
    let st = ui.st;
    let pinned = st.cfg.board.widgets.iter().any(|w| w.id == spec.id);
    ui.p.fill(r, 16.0, if pinned { c.accent.alpha(0.11) } else { c.card });
    ui.p.stroke(r.inset(0.5, 0.5), 15.5, 1.0, if pinned { c.accent.alpha(0.45) } else { c.line });
    let mut q = r.inset(14.0, 12.0);
    let mut top = q.cut_top(22.0);
    let cat_txt = tr(spec.cat.label());
    let cw = ui.p.measure(cat_txt, 10.5, 600) + 12.0;
    let pill = top.cut_right(cw).center(cw, 18.0);
    ui.p.fill(pill, 9.0, c.track);
    ui.center(cat_txt, pill, 10.5, 600, c.dim);
    top.cut_right(6.0);
    ui.text(tr(spec.name), top, 13.5, 600, c.text);

    q.cut_top(3.0);
    ui.para(tr(spec.summary), q.cut_top(34.0), 11.5, c.dim);

    let mut foot = q.cut_bottom(28.0);
    let act = if pinned { Act::BoardUnpin(spec.id.into()) } else { Act::BoardPin(spec.id.into()) };
    let btn_l = if pinned { tr("Pinned") } else { tr("Add") };
    let bw = ui.p.measure(btn_l, 13.0, 600) + 48.0;
    ui.button(foot.cut_right(bw), Some(if pinned { g::CHECK } else { g::ADD }), btn_l, if pinned { Kind::Primary } else { Kind::Normal }, act);
    if let Some(island) = spec.island {
        foot.cut_right(6.0);
        let on_bar = st.cfg.bar.order.contains(&island);
        let bl = tr("Bar");
        let iw = ui.p.measure(bl, 11.5, 600) + 20.0;
        let br = foot.cut_right(iw);
        ui.p.fill(br, 10.0, if on_bar { c.accent2.alpha(0.24) } else { c.track });
        ui.center(bl, br, 11.5, 600, if on_bar { c.text } else { c.dim });
        ui.spot(
            br,
            bl,
            10.0,
            Act::Set(Rc::new(move |cfg| {
                if cfg.bar.order.contains(&island) {
                    if !island.fixed() {
                        cfg.bar.order.retain(|x| *x != island);
                    }
                } else {
                    cfg.bar.order.push(island);
                }
            })),
        )
        .role = Role::Toggle(on_bar);
    }
    let sz_txt = match spec.default_size {
        WidgetSize::Compact => "1×1",
        WidgetSize::Wide => "2×1",
        WidgetSize::Large => "2×2",
    };
    ui.text(sz_txt, foot, 11.0, 600, c.faint);
}

fn draw_board(ui: &mut Ui, a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let (rects, _) = pack(&st.cfg.board.widgets, a.w);
    for (pinned, r) in st.cfg.board.widgets.iter().zip(rects) {
        let r = rect(a.x + r.x, a.y + r.y, r.w, r.h);
        if !ui.p.sees(r) {
            continue;
        }
        ui.card(r);
        if st.board_edit {
            ui.p.stroke(r.inset(1.0, 1.0), 17.0, 1.5, c.accent.alpha(0.6));
        }
        draw_widget(ui, &pinned.id, r, pinned.size);
        if st.board_edit {
            let mut bar = rect(r.right() - 134.0, r.y + 8.0, 126.0, 24.0);
            ui.p.fill(bar, 12.0, c.well.alpha(0.92));
            ui.p.stroke(bar, 12.0, 1.0, c.line);
            ui.icon_button(bar.cut_right(26.0), g::CLOSE, tr("Remove"), Act::BoardUnpin(pinned.id.clone()));
            let sz = match pinned.size {
                WidgetSize::Compact => "1×1",
                WidgetSize::Wide => "2×1",
                WidgetSize::Large => "2×2",
            };
            let sbtn = bar.cut_right(38.0);
            ui.center(sz, sbtn, 10.5, 600, c.accent);
            ui.spot(sbtn, tr("Resize"), 8.0, Act::BoardResize(pinned.id.clone()));
            ui.icon_button(bar.cut_right(26.0), g::RIGHT, tr("Move right"), Act::BoardMove(pinned.id.clone(), 1));
            ui.icon_button(bar.cut_right(26.0), g::BACK, tr("Move left"), Act::BoardMove(pinned.id.clone(), -1));
        }
    }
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

fn draw_widget(ui: &mut Ui, id: &str, r: Rect, size: WidgetSize) {
    let (st, c) = (ui.st, ui.c);
    let mut a = r.inset(14.0, 12.0);
    match id {
        "clock" => {
            ui.text(&greeting(st), a.cut_top(18.0), 12.0, 600, c.accent);
            a.cut_top(4.0);
            ui.text(&st.clock(minutes(st.now)), a.cut_top(42.0), 34.0, 600, c.text);
            ui.text(&capital(&long_date(st.today())), a.cut_top(20.0), 12.5, 400, c.dim);
            if let Some(t) = &st.timer {
                a.cut_top(6.0);
                let left = countdown(t.left().as_secs_f32().ceil() as i64);
                ui.text(&format!("{} · {left}", if t.focus { tr("Focus") } else { tr("Timer") }), a.cut_bottom(18.0), 11.5, 600, c.accent);
            }
        }
        "weather" => {
            let town = st.cfg.weather.town.as_ref().map_or(tr("Weather"), |t| t.name.as_str());
            if let Some(w) = &st.weather {
                header(ui, &mut a, g::SUN, town, &super::bar::wind_speed(st, w.wind));
                let mut row = a.cut_top(54.0);
                ui.text(sky_glyph(w.sky, w.day), row.cut_left(44.0), 30.0, 400, c.text);
                ui.text(&super::bar::degrees(st, w.temp), row.cut_left(92.0), 32.0, 600, c.text);
                ui.text(&format!("{} {}", tr("Feels like"), super::bar::degrees(st, w.feels)), rect(row.x, row.y + 8.0, row.w, 18.0), 12.0, 400, c.dim);
                if let Some(today) = w.days.first() {
                    ui.text(
                        &format!("{} {} · {} {}", tr("High"), super::bar::degrees(st, today.2), tr("Low"), super::bar::degrees(st, today.1)),
                        rect(row.x, row.y + 28.0, row.w, 18.0),
                        11.5,
                        400,
                        c.faint,
                    );
                }
                if !w.days.is_empty() && size != WidgetSize::Compact {
                    a.cut_top(6.0);
                    let cols = a.cut_top(36.0).columns(w.days.len().min(5), 6.0);
                    for (d, cr) in w.days.iter().take(5).zip(cols) {
                        ui.center(sky_glyph(d.3, true), cr.cut_top_copy(18.0), 13.0, 400, c.text);
                        ui.center(&super::bar::degrees(st, d.2), rect(cr.x, cr.y + 18.0, cr.w, 16.0), 11.5, 600, c.dim);
                    }
                }
                ui.spot(r, town, 18.0, Act::Open(What::Weather)).glow = None;
            } else {
                header(ui, &mut a, g::SUN, tr("Weather"), "");
                ui.text(tr("Choose a town in Settings"), a, 12.5, 400, c.dim);
                ui.spot(r, tr("Weather"), 18.0, Act::Open(What::Settings(Page::Feeds)));
            }
        }
        "cpu" => {
            let v = st.stats.cpu;
            header(ui, &mut a, g::CPU, tr("Processor"), &percent(v));
            let mut h: Vec<f32> = st.cpu.iter().copied().collect();
            while h.len() < 30 {
                h.insert(0, 0.0);
            }
            ui.p.chart(a.cut_top(60.0), &h[h.len() - 30..], 2.0, load_color(&c, v), true);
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
            for d in st.stats.disks.iter().take(if size == WidgetSize::Large { 5 } else { 2 }) {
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
            header(ui, &mut a, g::WIFI[4], tr("Network"), if st.net.name.is_empty() { tr("Not connected") } else { &st.net.name });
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
                (g::BRUSH, if dark { tr("Dark") } else { tr("Light") }, dark, Act::Set(Rc::new(move |cfg| cfg.look.theme = if dark { soul_core::config::Theme::Light } else { soul_core::config::Theme::Dark }))),
            ];
            let count = if size == WidgetSize::Compact { 2 } else { 3 };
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
                    ui.button(a.cut_top(28.0), Some(g::SUN), if d.hdr_enabled { "HDR On" } else { "HDR Off" }, if d.hdr_enabled { Kind::Primary } else { Kind::Normal }, Act::SetHdr(d.adapter_low, d.adapter_high, d.target_id, !d.hdr_enabled));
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
                for d in st.removable.iter().take(2) {
                    let mut row = a.cut_top(34.0);
                    let name = if d.label.is_empty() { format!("USB ({}:)", d.letter) } else { format!("{} ({}:)", d.label, d.letter) };
                    ui.button(row.cut_right(74.0), Some(g::EJECT), tr("Eject"), Kind::Normal, Act::EjectDrive(d.letter));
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
                let w = ((strip.w - 40.0) / n as f32).clamp(64.0, 120.0);
                let cell = strip.cut_left(w - 6.0);
                let on = i == st.desktops.current;
                ui.p.fill(cell, 10.0, if on { c.accent } else { c.track });
                ui.center(&name, cell, 11.5, 600, if on { c.on_accent } else { c.text });
                ui.spot(cell, &name, 10.0, Act::DesktopGo(i));
                strip.cut_left(6.0);
            }
            if st.desktops.count > 1 {
                ui.icon_button(strip.cut_right(30.0), g::CLOSE, tr("Close"), Act::DesktopClose);
            }
            ui.icon_button(strip.cut_right(32.0), g::ADD, tr("New desktop"), Act::DesktopNew);
            a.cut_top(10.0);
            let cols = a.cut_top(30.0).columns(2, 8.0);
            ui.button(cols[0], Some(g::BACK), tr("Previous"), Kind::Normal, Act::DesktopPrev);
            ui.button(cols[1], Some(g::RIGHT), tr("Next"), Kind::Normal, Act::DesktopNext);
        }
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
                let max_chores = if size == WidgetSize::Large { 5 } else { 2 };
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
                if size == WidgetSize::Large {
                    a.cut_top(6.0);
                    ui.text(&format!("{} · {} {}", tr("Groceries"), h.groceries_left, tr("on list")), a.cut_bottom(20.0), 11.5, 600, c.dim);
                }
            } else {
                ui.text(tr("Connect your Hearth"), a.cut_top(24.0), 12.5, 400, c.dim);
                ui.button(a.cut_bottom(32.0), None, tr("Open settings"), Kind::Primary, Act::Open(What::Settings(Page::Feeds)));
            }
        }
        "ai-limits" => {
            header(ui, &mut a, g::BOLT, tr("AI limits"), "");
            let mut shown = 0;
            for p in st.accounts.iter().take(if size == WidgetSize::Large { 4 } else { 2 }) {
                if let Some(w) = p.main(st.cfg.ai.number, super::bar::utc(st)) {
                    let mut row = a.cut_top(38.0);
                    let frac = (w.used / 100.0).clamp(0.0, 1.0);
                    let mut t = row.cut_top(18.0);
                    ui.right(&super::bar::limit(&st.cfg.ai, w.used), t.cut_right(64.0), 11.5, 600, load_color(&c, frac));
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
        "todo" => {
            let left = st.todos.iter().filter(|t| !t.done).count();
            header(ui, &mut a, g::TODO, tr("To do"), &format!("{left} {}", tr("left")));
            if st.todos.is_empty() {
                ui.text(tr("All done"), a, 12.5, 400, c.dim);
            } else {
                for (i, t) in st.todos.iter().take(if size == WidgetSize::Large { 7 } else { 3 }).enumerate() {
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
        "color-studio" => {
            header(ui, &mut a, g::PICKER, tr("Color studio"), "");
            let mut row = a.cut_top(38.0);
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
            }
            a.cut_top(8.0);
            ui.button(a.cut_bottom(30.0), Some(g::PICKER), tr("Colour picker"), Kind::Normal, Act::ColorPicker);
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
        "ai-agents" => {
            let count = st.agents.as_ref().map_or(0, Vec::len);
            header(ui, &mut a, g::BOLT, tr("AI Agents"), &format!("{count}"));
            if let Some(list) = &st.agents {
                for ag in list.iter().take(3) {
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
        "uptime" => {
            header(ui, &mut a, g::SPEED, tr("System uptime"), "");
            let up = span(soul_platform::stats::uptime_secs() as i64);
            ui.text(&up, a.cut_top(34.0), 22.0, 600, c.text);
            ui.text(&format!("{} {}", soul_platform::stats::cpu_cores(), tr("cores")), a.cut_top(20.0), 12.0, 400, c.dim);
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
        "scratchpad" => {
            header(ui, &mut a, g::NOTE, tr("Scratchpad"), "");
            if let Some(n) = st.vault.notes.first() {
                ui.para(&n.body, a, 12.5, c.text);
            } else {
                ui.text(tr("Type 'note ...' in Start to pin a sticky note"), a, 12.0, 400, c.dim);
            }
        }
        _ => {
            // Remaining catalog widgets — full bespoke views built out in the 42-Widget Catalog phase.
            let spec = widgets::find(id);
            let name = spec.map_or(id, |s| tr(s.name));
            let summary = spec.map_or("", |s| tr(s.summary));
            header(ui, &mut a, g::BOARD, name, "");
            ui.para(summary, a, 12.0, c.dim);
        }
    }
}

trait RectExt {
    fn cut_top_copy(self, h: f32) -> Rect;
}
impl RectExt for Rect {
    fn cut_top_copy(self, h: f32) -> Rect {
        rect(self.x, self.y, self.w, h.min(self.h))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bento_packing_has_no_overlaps() {
        let items = vec![
            PinnedWidget { id: "a".into(), size: WidgetSize::Compact },
            PinnedWidget { id: "b".into(), size: WidgetSize::Wide },
            PinnedWidget { id: "c".into(), size: WidgetSize::Large },
            PinnedWidget { id: "d".into(), size: WidgetSize::Compact },
            PinnedWidget { id: "e".into(), size: WidgetSize::Compact },
        ];
        let (rects, h) = pack(&items, 900.0);
        assert_eq!(rects.len(), items.len());
        assert!(h > ROW_H * 2.0);
        for i in 0..rects.len() {
            for j in (i + 1)..rects.len() {
                let (a, b) = (rects[i], rects[j]);
                let overlap = a.x < b.right() && a.right() > b.x && a.y < b.bottom() && a.bottom() > b.y;
                assert!(!overlap, "cards {i} and {j} overlapped: {a:?} vs {b:?}");
            }
        }
    }
}
