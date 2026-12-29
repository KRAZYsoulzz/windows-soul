//! The panels that open above the smaller islands.
use super::bar::*;
use crate::state::*;
use crate::ui::*;
use soul_core::config::{Count, Island, Seat};
use soul_core::date::{span, Date, DAY};
use soul_core::i18n::{capital, plural, tr, weekday, weekday_short};
use soul_core::usage::{seats, Plan, Window};
use soul_core::{rect, Rect};
use soul_platform::wins::Win;

const PAD: f32 = 18.0;
const TOP: usize = 6;
/// One window among those of an app.
pub const PREVIEW: (f32, f32) = (230.0, 170.0);

pub fn size(st: &State, ctx: Ctx, w: &What) -> (f32, f32) {
    let max = ctx.h - 90.0;
    match w {
        What::Weather => (400.0, 376.0),
        What::Agents => {
            let list = st.visible_agents();
            let n = list.len();
            let waiting_n = list.iter().filter(|x| x.phase.waits()).count();
            let running_n = list.iter().filter(|x| x.phase == soul_core::agents::Phase::Working).count();
            let done_n = n.saturating_sub(waiting_n + running_n);
            let groups = usize::from(waiting_n > 0) + usize::from(running_n > 0) + usize::from(done_n > 0);
            let body_h = if n == 0 { 140.0 } else { n.min(8) as f32 * 52.0 + groups as f32 * 24.0 + 16.0 };
            (416.0, (PAD * 2.0 + 38.0 + body_h).min(max))
        }
        What::Windows(id) => {
            let n = windows(st, id).len().max(1);
            let cols = n.min(4) as f32;
            (cols * 236.0 + 20.0, (n.div_ceil(4) as f32 * 176.0 + 20.0).min(max))
        }
        What::Widget(i) => match i {
            Island::Memory | Island::Cpu => (340.0, PAD * 2.0 + 30.0 + 92.0 + 34.0 + TOP as f32 * 38.0),
            Island::Gpu => (360.0, PAD * 2.0 + 34.0 + 88.0 + 78.0 + 34.0 + 4.0 * 38.0),
            Island::Network => (368.0, PAD * 2.0 + 30.0 + 150.0 + 70.0 + 52.0 + 40.0),
            Island::Disk => (344.0, (PAD * 2.0 + 34.0 + disk_body_height(st) + 42.0).min(max).min(560.0)),
            Island::Ai => (404.0, (PAD * 2.0 + 34.0 + if plans(st).next().is_none() { 210.0 } else { plans_height(st) - 10.0 }).min(max).min(620.0)),
            Island::Hearth => {
                let h = if st.hearth.is_none() { 230.0 } else { hearth_content_height(st).clamp(320.0, 560.0) };
                (428.0, h.min(max))
            }
            Island::Sports => {
                let n = st.games.len();
                (400.0, (PAD * 2.0 + 36.0 + if n == 0 { 160.0 } else { n.min(4) as f32 * 116.0 }).min(max))
            }
            Island::Github => (400.0, 260.0),
            Island::ScreenTime => (350.0, PAD * 2.0 + 40.0 + 60.0 + 118.0 + 8.0 + 6.0 * 38.0),
            Island::Wallpaper => (440.0, 460.0f32.min(max)),
            Island::Apps => {
                let n = st.tasks.len().saturating_sub(ctx.apps).max(1);
                (n.min(5) as f32 * 84.0 + 24.0, (n.div_ceil(5) as f32 * 86.0 + 24.0).min(max))
            }
            _ => (300.0, 200.0),
        },
        _ => (300.0, 200.0),
    }
}

fn windows<'s>(st: &'s State, id: &str) -> Vec<&'s Win> {
    st.wins.iter().filter(|w| st.owner.get(&w.hwnd).is_some_and(|o| o == id)).collect()
}
fn title(ui: &mut Ui, a: &mut Rect, s: &str, right: &str) {
    let mut h = a.cut_top(24.0);
    a.cut_top(6.0);
    let w = ui.p.measure(right, 12.5, 400) + 4.0;
    ui.right(right, h.cut_right(w), 12.5, 400, ui.c.dim);
    ui.text(s, h, 15.0, 600, ui.c.text);
}

pub fn draw(ui: &mut Ui, w: &What) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(PAD, PAD);
    let i = match w {
        What::Weather => return weather(ui, a),
        What::Agents => return agents_panel(ui, a),
        What::Windows(id) => return app_windows(ui, id),
        What::Carried(h) => {
            if let Some(w) = st.wins.iter().find(|w| w.hwnd == *h) {
                preview(ui, w, ui.p.area(), false);
            }
            return;
        }
        What::Widget(i) => *i,
        _ => return,
    };
    match i {
        Island::Memory => {
            let s = &st.stats;
            let v = if s.mem_total > 0 { s.mem_used as f32 / s.mem_total as f32 } else { 0.0 };
            title(ui, &mut a, tr("Memory"), &format!("{} / {}", bytes(s.mem_used), bytes(s.mem_total)));
            big(ui, &mut a, v, tr("in use"));
            top(ui, a, true);
        }
        Island::Cpu => {
            title(ui, &mut a, tr("Processor"), "");
            let mut r = a.cut_top(80.0);
            a.cut_top(12.0);
            ui.card(r);
            r = r.inset(14.0, 12.0);
            ui.text(&percent(st.stats.cpu), r.cut_left(86.0), 26.0, 600, c.text);
            let mut h: Vec<f32> = st.cpu.iter().copied().collect();
            while h.len() < 60 {
                h.insert(0, 0.0);
            }
            ui.p.chart(r, &h, 2.0, load_color(&c, st.stats.cpu), true);
            top(ui, a, false);
        }
        Island::Gpu => {
            let s = &st.stats;
            let name = if s.gpu_name.is_empty() { tr("Graphics") } else { &s.gpu_name };
            title(ui, &mut a, tr("Graphics"), if s.gpu_name.is_empty() { "" } else { name });
            let mut r = a.cut_top(80.0);
            a.cut_top(10.0);
            ui.card(r);
            r = r.inset(14.0, 12.0);
            ui.text(&percent(s.gpu), r.cut_left(86.0), 26.0, 600, c.text);
            let mut h: Vec<f32> = st.gpu.iter().copied().collect();
            while h.len() < 60 {
                h.insert(0, 0.0);
            }
            ui.p.chart(r, &h, 2.0, load_color(&c, s.gpu), true);
            let vcard = a.cut_top(66.0);
            a.cut_top(10.0);
            ui.card(vcard);
            let mut vq = vcard.inset(14.0, 11.0);
            let vfrac = if s.vram_total > 0 { s.vram_used as f32 / s.vram_total as f32 } else { 0.0 };
            let mut vh = vq.cut_top(20.0);
            ui.right(&format!("{} / {}", bytes(s.vram_used), bytes(s.vram_total)), vh.cut_right(140.0), 12.0, 600, c.text);
            ui.text(tr("Video memory"), vh, 12.5, 600, c.dim);
            let bar = rect(vq.x, vq.bottom() - 10.0, vq.w, 7.0);
            ui.p.fill(bar, 3.5, c.track);
            if vfrac > 0.0 {
                ui.p.fill(rect(bar.x, bar.y, (bar.w * vfrac.min(1.0)).max(7.0), bar.h), 3.5, load_color(&c, vfrac));
            }
            top(ui, a, true);
        }
        Island::Network => {
            title(ui, &mut a, tr("Network"), if st.net.name.is_empty() { tr("Not connected") } else { &st.net.name });
            let r = a.cut_top(138.0);
            a.cut_top(12.0);
            ui.card(r);
            let peak = st.traffic.iter().flat_map(|t| [t.0, t.1]).fold(64.0 * 1024.0, f32::max);
            for (k, col) in [(0, c.accent), (1, c.good)] {
                let mut h: Vec<f32> = st.traffic.iter().map(|t| if k == 0 { t.0 } else { t.1 } / peak).collect();
                while h.len() < 60 {
                    h.insert(0, 0.0);
                }
                ui.p.chart(r.inset(12.0, 16.0), &h, 2.0, col, k == 0);
            }
            ui.right(&speed(peak as f64), rect(r.x, r.y + 5.0, r.w - 10.0, 14.0), 10.5, 400, c.faint);
            let cards = a.cut_top(62.0);
            for (r, (l, v, col)) in cards.columns(2, 10.0).into_iter().zip([(tr("Download"), st.stats.down, c.accent), (tr("Upload"), st.stats.up, c.good)]) {
                ui.card(r);
                ui.p.circle(r.x + 17.0, r.y + 21.0, 4.0, col);
                ui.text(l, rect(r.x + 28.0, r.y + 11.0, r.w - 34.0, 18.0), 12.0, 400, c.dim);
                ui.text(&speed(v), rect(r.x + 14.0, r.y + 31.0, r.w - 20.0, 22.0), 15.0, 600, c.text);
            }
            a.cut_top(8.0);
            // Live gateway/1.1.1.1 latency sparkline (only polled while open).
            let ping_card = a.cut_top(44.0);
            ui.card(ping_card);
            let mut pq = ping_card.inset(12.0, 8.0);
            let cur_ms = st.pings.back().copied();
            let ms_txt = cur_ms.map_or_else(|| "— ms".into(), |m| format!("{m} ms"));
            ui.text(tr("Latency"), pq.cut_left(64.0), 11.5, 600, c.dim);
            let ms_col = match cur_ms {
                Some(m) if m < 45 => c.good,
                Some(m) if m < 110 => c.warn,
                Some(_) => c.bad,
                None => c.faint,
            };
            ui.right(&ms_txt, pq.cut_right(58.0), 12.0, 600, ms_col);
            if !st.pings.is_empty() {
                let peak = st.pings.iter().copied().max().unwrap_or(50).max(50) as f32;
                let mut h: Vec<f32> = st.pings.iter().map(|&m| m as f32 / peak).collect();
                while h.len() < 20 {
                    h.insert(0, 0.0);
                }
                ui.p.chart(pq.inset(6.0, 2.0), &h[h.len() - 20..], 1.6, ms_col, true);
            }
            a.cut_top(8.0);
            let mut info = a.cut_top(32.0);
            let fw = ui.p.measure(tr("Flush DNS"), 12.0, 600) + 22.0;
            ui.button(info.cut_right(fw).center(fw, 28.0), None, tr("Flush DNS"), Kind::Normal, Act::FlushDns);
            info.cut_right(8.0);
            let ip = if st.net.local_ip.is_empty() { "—" } else { &st.net.local_ip };
            let link = if st.net.link_mbps >= 1000 {
                format!("{:.1} Gbps", st.net.link_mbps as f64 / 1000.0)
            } else if st.net.link_mbps > 0 {
                format!("{} Mbps", st.net.link_mbps)
            } else {
                String::new()
            };
            let ip_txt = if link.is_empty() { format!("IP: {ip}") } else { format!("IP: {ip} · {link}") };
            ui.text(&ip_txt, info, 11.5, 400, c.faint);
            if !st.net.local_ip.is_empty() {
                ui.spot(info, tr("Copy IP"), 8.0, Act::Copy(st.net.local_ip.clone()));
            }
        }
        Island::Disk => {
            title(ui, &mut a, tr("Disks"), "");
            a.cut_top(4.0);
            let foot = a.cut_bottom(34.0);
            a.cut_bottom(8.0);
            ui.button(foot, None, tr("Free up space"), Kind::Normal, Act::Url("ms-settings:storagesense".into()));
            ui.out.body = Some((a, disk_body_height(st)));
        }
        Island::Ai => limits(ui, a),
        Island::Hearth => hearth(ui, a),
        Island::Sports => sports(ui, a),
        Island::Github => github(ui, a),
        Island::ScreenTime => screen(ui, a),
        Island::Wallpaper => {
            title(ui, &mut a, tr("Wallpaper"), "");
            a.cut_top(4.0);
            let foot = a.cut_bottom(34.0);
            a.cut_bottom(10.0);
            ui.button(foot, None, tr("Personalisation"), Kind::Normal, Act::Url("ms-settings:personalization-background".into()));
            ui.out.body = Some((a, st.wallpapers.len().div_ceil(3) as f32 * 88.0));
        }
        Island::Apps => {
            let rest = &st.tasks[ui.ctx.apps.min(st.tasks.len())..];
            for (n, t) in rest.iter().enumerate() {
                let r = rect(12.0 + (n % 5) as f32 * 84.0, 12.0 + (n / 5) as f32 * 86.0, 84.0, 86.0).inset(2.0, 2.0);
                let name = st.app_name(&t.id);
                let s = ui.spot(r, &name, 14.0, Act::App(t.id.clone()));
                s.alt = Act::Open(What::Menu(Menu::App(t.id.clone())));
                ui.picture(&IconRef::App(t.id.clone()), rect(r.cx() - 18.0, r.y + 12.0, 36.0, 36.0));
                ui.center(&name, rect(r.x + 4.0, r.bottom() - 26.0, r.w - 8.0, 18.0), 11.5, 400, c.text);
                if !t.windows.is_empty() {
                    let col = if st.alert(t) { c.warn } else { c.accent };
                    ui.p.fill(rect(r.cx() - 3.0, r.y + 51.0, 6.0, 3.0), 1.5, col);
                }
            }
        }
        _ => {}
    }
}

fn big(ui: &mut Ui, a: &mut Rect, v: f32, what: &str) {
    let c = ui.c;
    let r = a.cut_top(80.0);
    a.cut_top(12.0);
    ui.card(r);
    let mut q = r.inset(16.0, 0.0);
    let ring = q.cut_left(56.0);
    ui.p.ring(ring.cx(), ring.cy(), 24.0, 6.0, v, load_color(&c, v), c.track);
    q.cut_left(16.0);
    ui.text(&percent(v), rect(q.x, q.cy() - 25.0, q.w, 32.0), 26.0, 600, c.text);
    ui.text(what, rect(q.x, q.cy() + 7.0, q.w, 18.0), 12.5, 400, c.dim);
}

/// Small loads with a digit after the point, or everything would be 0%.
fn share(v: f32) -> String {
    let p = v * 100.0;
    let s = if p < 9.95 { format!("{p:.1}%") } else { format!("{p:.0}%") };
    if soul_core::i18n::polish() {
        s.replace('.', ",")
    } else {
        s
    }
}
fn top(ui: &mut Ui, mut a: Rect, memory: bool) {
    let (st, c) = (ui.st, ui.c);
    ui.text(if memory { tr("Takes the most memory") } else { tr("Works the hardest") }, a.cut_top(28.0), 12.5, 600, c.dim);
    a.cut_top(6.0);
    let max_rows = ((a.h / 38.0).floor() as usize).clamp(1, TOP);
    for p in st.top.iter().take(max_rows) {
        let mut r = a.cut_top(38.0);
        let hit = r.inset(-4.0, 2.0);
        let name = st.app_name(&p.exe);
        let win = st.wins.iter().find(|w| w.exe.eq_ignore_ascii_case(&p.exe)).map(|w| w.hwnd);
        let act = win.map_or_else(|| Act::Reveal(p.exe.clone()), Act::Window);
        let s = ui.spot(hit, &name, 10.0, act);
        s.alt = Act::Open(What::Menu(Menu::Process(p.exe.clone())));
        ui.picture(&IconRef::App(p.exe.clone()), r.cut_left(26.0).center(24.0, 24.0));
        r.cut_left(10.0);
        ui.right(&if memory { bytes(p.memory) } else { share(p.cpu) }, r.cut_right(74.0), 12.5, 600, c.text);
        ui.text(&name, r, 13.0, 400, c.text);
    }
}

fn weather(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let Some(w) = &st.weather else { return };
    let town = st.cfg.weather.town.as_ref().map_or("", |t| t.name.as_str());
    let mut h = a.cut_top(64.0);
    ui.p.text(sky_glyph(w.sky, w.day), h.cut_left(60.0), Ui::style(42.0, 400, c.text, soul_compose::Align::Left));
    h.cut_left(8.0);
    ui.text(&degrees(st, w.temp), h.cut_left(84.0), 38.0, 600, c.text);
    ui.right(town, rect(h.x, h.y + 10.0, h.w, 22.0), 15.0, 600, c.text);
    ui.right(sky_name(w.sky), rect(h.x, h.y + 32.0, h.w, 18.0), 12.5, 400, c.dim);
    a.cut_top(8.0);
    let row = a.cut_top(24.0).columns(3, 4.0);
    for (r, (l, v)) in row.into_iter().zip([(tr("Feels like"), degrees(st, w.feels)), (tr("Wind"), wind_speed(st, w.wind)), (tr("Humidity"), format!("{:.0}%", w.humidity))]) {
        let lw = ui.p.measure(l, 12.0, 400) + 5.0;
        ui.text(l, r, 12.0, 400, c.faint);
        ui.text(&v, rect(r.x + lw, r.y, r.w - lw, r.h), 12.0, 600, c.dim);
    }
    a.cut_top(10.0);
    let hours = a.cut_top(92.0);
    ui.card(hours);
    for (r, (h, t, s, rain)) in hours.inset(8.0, 8.0).columns(7, 0.0).into_iter().zip(w.hours.iter().step_by(2)) {
        ui.center(&st.clock(*h as i64 * 60), rect(r.x, r.y, r.w, 16.0), 10.8, 400, c.faint);
        ui.p.text(sky_glyph(*s, (6..21).contains(h)), rect(r.x, r.y + 18.0, r.w, 24.0), Ui::style(17.0, 400, c.text, soul_compose::Align::Center));
        ui.center(&degrees(st, *t), rect(r.x, r.y + 43.0, r.w, 18.0), 13.0, 600, c.text);
        ui.center(&if *rain >= 10.0 { format!("{rain:.0}%") } else { String::new() }, rect(r.x, r.y + 61.0, r.w, 14.0), 10.5, 400, c.accent);
    }
    a.cut_top(10.0);
    let (lo, hi) = w.days.iter().take(5).fold((f32::MAX, f32::MIN), |m, d| (m.0.min(d.1), m.1.max(d.2)));
    for (n, (d, l, h, s)) in w.days.iter().take(5).enumerate() {
        let mut r = a.cut_top(27.0);
        let name = if n == 0 { tr("Today").to_string() } else { capital(weekday(d.weekday())) };
        ui.text(&name, r.cut_left(108.0), 13.0, 400, c.text);
        ui.p.text(sky_glyph(*s, true), r.cut_left(34.0), Ui::style(15.0, 400, c.text, soul_compose::Align::Center));
        ui.right(&degrees(st, *l), r.cut_left(38.0), 12.5, 400, c.dim);
        ui.right(&degrees(st, *h), r.cut_right(36.0), 12.5, 600, c.text);
        let b = rect(r.x + 10.0, r.cy() - 2.5, r.w - 14.0, 5.0);
        let k = (hi - lo).max(1.0);
        ui.p.fill(b, 2.5, c.track);
        ui.p.fill_gradient(rect(b.x + b.w * (l - lo) / k, b.y, (b.w * (h - l) / k).max(5.0), 5.0), 2.5, &[(0.0, c.accent), (1.0, c.warn)], true);
    }
}
fn sky_name(s: soul_core::feeds::Sky) -> &'static str {
    use soul_core::feeds::Sky::*;
    match s {
        Clear => tr("Clear"),
        Partly => tr("Partly cloudy"),
        Cloudy => tr("Cloudy"),
        Fog => tr("Fog"),
        Rain => tr("Rain"),
        Snow => tr("Snow"),
        Storm => tr("Storm"),
    }
}

/// What a limit is on, in words.
pub fn window_name(w: &Window) -> String {
    match w.length / DAY {
        _ if !w.label.is_empty() => &w.label,
        _ if w.length == 0 => tr("Limit"),
        0 | 1 => tr("Session"),
        2..=10 => tr("Week"),
        _ => tr("Month"),
    }
    .to_string()
}
/// The accounts of the panel.
fn plans(st: &State) -> impl Iterator<Item = &Plan> {
    st.accounts.iter().zip(seats(&st.cfg.ai, &st.accounts)).filter(|x| x.1 != Seat::Hidden).map(|x| x.0)
}
const HEAD: f32 = 30.0;
const LIMIT: f32 = 44.0;
const LINE: f32 = 20.0;
/// The worst that is about to happen to an account.
fn trouble(p: &Plan, now: i64) -> Option<String> {
    let soon = p.windows.iter().filter(|w| w.used < 99.5).filter_map(|w| Some((w.runs_out(now)?, w)));
    soon.min_by_key(|s| s.0).map(|(s, w)| format!("{}: {} {}", window_name(w), tr("at this pace runs out in"), span(s)))
}
fn plan_height(p: &Plan, now: i64) -> f32 {
    let lines = trouble(p, now).is_some() as u8 + (p.spare > 0) as u8;
    26.0 + HEAD + p.windows.len() as f32 * LIMIT + lines as f32 * LINE + 10.0
}
fn plans_height(st: &State) -> f32 {
    plans(st).map(|p| plan_height(p, utc(st))).sum()
}

fn limits(ui: &mut Ui, mut a: Rect) {
    let st = ui.st;
    let gear = rect(a.right() - 26.0, a.y - 3.0, 30.0, 30.0);
    let what = if st.cfg.ai.count == Count::Left { tr("what is left") } else { tr("what is used") };
    let w = ui.p.measure(tr("AI limits"), 15.0, 600) + 9.0;
    ui.text(what, rect(a.x + w, a.y + 1.0, a.w - w - 30.0, 24.0), 12.5, 400, ui.c.faint);
    title(ui, &mut a, tr("AI limits"), "");
    ui.icon_button(gear, g::SETTINGS, tr("Settings"), Act::Open(What::Settings(Page::Ai)));
    a.cut_top(4.0);
    if plans(st).next().is_none() {
        let foot = a.cut_bottom(36.0);
        ui.empty(a, g::BOLT, tr("No numbers yet"), tr("Choose where they should come from"));
        ui.button(foot, None, tr("Choose sources"), Kind::Normal, Act::Open(What::Settings(Page::Ai)));
        return;
    }
    ui.out.body = Some((a, plans_height(st)));
}
fn plan(ui: &mut Ui, r: Rect, p: &Plan) {
    let (st, c, now) = (ui.st, ui.c, utc(ui.st));
    ui.card(r);
    let mut q = r.inset(15.0, 13.0);
    let mut h = q.cut_top(HEAD).inset(0.0, 1.0);
    h.h = 22.0;
    // The program of that service lends its icon, if it is here.
    let app = st.apps.iter().find(|a| a.name.eq_ignore_ascii_case(&p.maker)).or_else(|| st.apps.iter().find(|a| a.name.starts_with(&p.maker)));
    let icon = h.cut_left(22.0);
    match app {
        Some(a) => ui.picture(&IconRef::App(a.id.clone()), icon),
        None => letter(ui.p, &c, &p.maker, icon),
    }
    h.cut_left(9.0);
    if now - p.seen > 1800 {
        let old = format!("{} {}", tr("Last seen"), span(now - p.seen));
        let w = ui.p.measure(&old, 11.5, 400) + 4.0;
        ui.right(&old, h.cut_right(w), 11.5, 400, c.faint);
    }
    let w = ui.p.measure(&p.name, 14.0, 600).min(h.w) + 7.0;
    ui.text(&p.name, h.cut_left(w), 14.0, 600, c.text);
    if p.name != p.maker {
        ui.text(&p.maker, h, 12.0, 400, c.faint);
    }
    for w in &p.windows {
        let mut l = q.cut_top(LIMIT);
        let w = w.current(now);
        let v = w.used / 100.0;
        let shown = st.cfg.ai.shown(v);
        let mut t = l.cut_top(20.0);
        ui.right(&percent(shown), t.cut_right(42.0), 13.0, 600, if v > 0.8 { load_color(&c, v) } else { c.text });
        let left = w.resets_at - now;
        let when = match left {
            _ if w.resets_at == 0 => String::new(),
            1.. => format!("{} {}", tr("resets in"), span(left)),
            _ => tr("just reset").into(),
        };
        let long = ui.p.measure(&when, 12.0, 400) + 6.0;
        ui.right(&when, t.cut_right(long), 12.0, 400, c.faint);
        ui.text(&window_name(&w), t, 13.0, 400, c.dim);
        let bar = rect(l.x, l.y + 5.0, l.w, 7.0);
        ui.p.fill(bar, 3.5, load_track(&c, v));
        if shown > 0.0 {
            ui.p.fill(rect(bar.x, bar.y, (bar.w * shown.min(1.0)).max(7.0), 7.0), 3.5, load_color(&c, v));
        }
        // Where an even pace would be by now.
        if let Some(g) = w.gone(now) {
            let x = bar.x + bar.w * st.cfg.ai.shown(g);
            ui.p.fill(rect(x.clamp(bar.x + 1.0, bar.right() - 3.0), bar.y - 2.0, 2.0, 11.0), 1.0, c.text.alpha(0.55));
        }
    }
    if let Some(t) = trouble(p, now) {
        ui.text(&t, q.cut_top(LINE), 12.0, 400, c.warn);
    }
    if p.spare > 0 {
        ui.text(
            &plural(p.spare as u64, "reset left to use", "resets left to use", ["reset do wykorzystania", "resety do wykorzystania", "resetów do wykorzystania"]),
            q.cut_top(LINE),
            12.0,
            400,
            c.dim,
        );
    }
}

fn github(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let user = &st.cfg.feeds.github;
    title(ui, &mut a, "GitHub", user);
    if user.is_empty() || st.github.is_empty() {
        ui.empty(rect(a.x, a.y, a.w, a.h - 46.0), g::CODE, if user.is_empty() { tr("Whose contributions?") } else { tr("Nothing to show yet") }, tr("Enter a user name in settings"));
        ui.button(a.cut_bottom(36.0), None, tr("Open settings"), Kind::Normal, Act::Open(What::Settings(Page::Feeds)));
        return;
    }
    let today = st.today();
    let sum = |n: i64| st.github.iter().filter(|d| d.0 > today.add(-n) && d.0 <= today).map(|d| d.2 as u64).sum::<u64>();
    let row = a.cut_top(56.0).columns(3, 8.0);
    for (r, (l, v)) in row.into_iter().zip([(tr("Today"), sum(1)), (tr("Week"), sum(7)), (tr("Streak"), streak(st, today))]) {
        ui.card(r);
        ui.text(&v.to_string(), rect(r.x + 13.0, r.y + 7.0, r.w - 20.0, 24.0), 18.0, 600, c.text);
        ui.text(l, rect(r.x + 13.0, r.y + 31.0, r.w - 20.0, 16.0), 11.5, 400, c.dim);
    }
    a.cut_top(12.0);
    let weeks = 24;
    let first = today.week_start(st.cfg.general.week_starts_monday).add(-(weeks - 1) * 7);
    let cell = (a.w + 3.0) / weeks as f32;
    for d in &st.github {
        let n = d.0.days() - first.days();
        if n >= 0 && d.0 <= today {
            ui.p.fill(rect(a.x + (n / 7) as f32 * cell, a.y + (n % 7) as f32 * cell, cell - 3.0, cell - 3.0), 3.4, level_color(&c, d.1));
        }
    }
    let area = rect(a.x, a.y, a.w, 7.0 * cell);
    ui.spot(area, tr("Open profile"), 6.0, Act::Url(format!("https://github.com/{user}"))).glow = None;
}
fn streak(st: &State, today: Date) -> u64 {
    let n = |d: Date| st.github.iter().find(|x| x.0 == d).map_or(0, |x| x.2);
    // Today does not break the streak until it is over.
    let start = if n(today) > 0 { 0 } else { 1 };
    (start..400i64).take_while(|i| n(today.add(-i)) > 0).count() as u64
}

fn screen(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let today = st.today();
    let day = today.add(st.screen_day);
    let mut h = a.cut_top(34.0);
    a.cut_top(6.0);
    if st.screen_day < 0 {
        ui.icon_button(h.cut_right(30.0).center(28.0, 28.0), g::RIGHT, tr("Next day"), Act::ScreenDay(st.screen_day + 1));
    } else {
        h.cut_right(30.0);
    }
    ui.icon_button(h.cut_right(30.0).center(28.0, 28.0), g::LEFT, tr("Previous day"), Act::ScreenDay(st.screen_day - 1));
    let name = match st.screen_day {
        0 => tr("Today").to_string(),
        -1 => tr("Yesterday").to_string(),
        _ => soul_core::i18n::long_date(day),
    };
    ui.text(tr("Screen time"), h, 15.0, 600, c.text);
    let mut t = a.cut_top(60.0);
    ui.text(&span(st.screen.total(day)), rect(t.x, t.y, t.w, 34.0), 28.0, 600, c.text);
    ui.text(&name, rect(t.x, t.y + 35.0, t.w, 18.0), 12.5, 400, c.dim);
    t = a.cut_top(118.0);
    a.cut_top(8.0);
    let first = day.week_start(st.cfg.general.week_starts_monday);
    let week: Vec<_> = (0..7).map(|i| first.add(i)).collect();
    let max = week.iter().map(|d| st.screen.total(*d)).max().unwrap_or(0).max(3600) as f32;
    for (d, r) in week.into_iter().zip(t.columns(7, 8.0)) {
        let v = st.screen.total(d) as f32 / max;
        let bar = rect(r.x + 4.0, r.y, r.w - 8.0, r.h - 24.0);
        ui.p.fill(bar, 8.0, c.card);
        let q = rect(bar.x, bar.bottom() - (bar.h * v).max(if v > 0.0 { 8.0 } else { 0.0 }), bar.w, (bar.h * v).max(8.0));
        if v > 0.0 {
            ui.p.fill(q, 8.0, if d == day { c.accent } else { c.accent.alpha(0.38) });
        }
        ui.center(
            weekday_short(d.weekday()).trim_end_matches('.'),
            rect(r.x - 4.0, r.bottom() - 19.0, r.w + 8.0, 16.0),
            11.0,
            if d == day { 600 } else { 400 },
            if d == day { c.text } else { c.faint },
        );
        if d <= today {
            ui.spot(r, &format!("{}: {}", weekday(d.weekday()), span(st.screen.total(d))), 9.0, Act::ScreenDay(d.days() - today.days())).role = Role::Radio(d == day);
        }
    }
    let top = st.screen.top(day, 6);
    if top.is_empty() {
        ui.text(tr("Nothing recorded that day"), a.cut_top(38.0), 13.0, 400, c.faint);
    }
    for (id, s) in top {
        let mut r = a.cut_top(38.0);
        ui.picture(&IconRef::App(id.clone()), r.cut_left(26.0).center(24.0, 24.0));
        r.cut_left(10.0);
        ui.right(&span(s), r.cut_right(74.0), 12.5, 600, c.text);
        ui.text(&st.app_name(&id), r, 13.0, 400, c.text);
    }
}

/// All windows of one app, as live pictures.
fn app_windows(ui: &mut Ui, id: &str) {
    let (st, c) = (ui.st, ui.c);
    let list = windows(st, id);
    for (n, w) in list.iter().enumerate() {
        let r = rect(13.0 + (n % 4) as f32 * 236.0, 13.0 + (n / 4) as f32 * 176.0, PREVIEW.0, PREVIEW.1);
        let on = w.hwnd == st.active;
        if on {
            ui.p.fill(r, 15.0, c.accent.alpha(0.18));
        }
        ui.spot(r, &w.title, 15.0, Act::Window(w.hwnd)).role = Role::Radio(on);
        preview(ui, w, r, true);
    }
}
/// The name of a window and what it looks like now. `closes`: with a button for that.
fn preview(ui: &mut Ui, w: &Win, r: Rect, closes: bool) {
    let mut h = rect(r.x + 10.0, r.y + 4.0, r.w - 14.0, 28.0);
    let x = h.cut_right(26.0);
    if closes {
        ui.icon_button(x.center(24.0, 24.0), g::CLOSE, &format!("{} {}", tr("Close"), w.title), Act::CloseWindow(w.hwnd));
        let pin = h.cut_right(24.0).center(22.0, 22.0);
        ui.p.icon(if w.topmost { g::UNPIN } else { g::PIN }, pin, 11.5, if w.topmost { ui.c.accent } else { ui.c.faint });
        ui.spot(pin, tr("Always on top"), 11.0, Act::ToggleTopmost(w.hwnd)).role = Role::Toggle(w.topmost);
    }
    ui.text(&w.title, h, 12.0, 400, ui.c.text);
    let shot = rect(r.x + 8.0, r.y + 34.0, r.w - 16.0, r.h - 42.0);
    ui.p.fill(shot, 9.0, ui.c.card);
    if let Some(id) = ui.st.owner.get(&w.hwnd) {
        ui.picture(&IconRef::App(id.clone()), shot.center(40.0, 40.0));
    }
    ui.out.thumbs.push((w.hwnd, shot));
}

/// Multi-agent mission control panel for Antigravity & T3 Code sessions.
fn agents_panel(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let mut head = a.cut_top(30.0);
    ui.icon_button(head.cut_right(30.0).center(28.0, 28.0), g::SETTINGS, tr("Settings"), Act::Open(What::Settings(Page::Alerts)));
    let list = st.visible_agents();
    let has_done = list.iter().any(|ag| matches!(ag.phase, soul_core::agents::Phase::Done | soul_core::agents::Phase::Failed));
    if has_done {
        head.cut_right(6.0);
        let cw = ui.p.measure("Clear done", 11.5, 600) + 18.0;
        let cr = head.cut_right(cw).center(cw, 24.0);
        ui.p.fill(cr, 12.0, c.card);
        ui.center("Clear done", cr, 11.5, 600, c.dim);
        ui.spot(cr, "Clear done", 12.0, Act::ClearDoneAgents);
    }
    ui.text(tr("AI Agents"), head, 15.0, 600, c.text);
    a.cut_top(8.0);
    if list.is_empty() {
        ui.empty(a, g::BOLT, tr("No active agents"), "Recent chats appear here automatically");
        return;
    }
    let waiting_n = list.iter().filter(|x| x.phase.waits()).count();
    let running_n = list.iter().filter(|x| x.phase == soul_core::agents::Phase::Working).count();
    let done_n = list.len().saturating_sub(waiting_n + running_n);
    let groups = usize::from(waiting_n > 0) + usize::from(running_n > 0) + usize::from(done_n > 0);
    ui.out.body = Some((a, list.len() as f32 * 52.0 + groups as f32 * 24.0 + 4.0));
}

fn agents_body(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let list = st.visible_agents();
    let sections: [(&str, bool, soul_core::color::Color, Vec<&soul_core::agents::Agent>); 3] = [
        ("Needs you", true, c.warn, list.iter().copied().filter(|x| x.phase.waits()).collect()),
        ("Running", false, c.accent, list.iter().copied().filter(|x| x.phase == soul_core::agents::Phase::Working).collect()),
        ("Recent", false, c.dim, list.iter().copied().filter(|x| !x.phase.waits() && x.phase != soul_core::agents::Phase::Working).collect()),
    ];
    for (label, _hi, col, rows) in sections {
        if rows.is_empty() {
            continue;
        }
        let hdr = a.cut_top(22.0);
        ui.text(label, hdr.inset(4.0, 2.0), 11.0, 650, col);
        for ag in rows {
            let r = a.cut_top(52.0).inset(0.0, 3.0);
            ui.card(r);
            let mut q = r.inset(12.0, 6.0);
            let close_r = q.cut_right(26.0).center(24.0, 24.0);
            let voice_r = if ag.id.starts_with("agy:") {
                q.cut_right(2.0);
                Some(q.cut_right(26.0).center(24.0, 24.0))
            } else {
                None
            };
            let right_edge = voice_r.map_or(close_r.x, |v| v.x);
            let open_r = rect(r.x, r.y, (right_edge - r.x - 4.0).max(0.0), r.h);
            ui.spot(open_r, &ag.title, 14.0, Act::Agent(ag.id.clone()));
            if let Some(vr) = voice_r {
                ui.icon_button(vr, g::MIC, &format!("Voice · {}", ag.title), Act::AgentVoice(ag.id.clone()));
            }
            ui.icon_button(close_r, g::CLOSE, &format!("{} {}", tr("Close"), ag.title), Act::DismissAgent(ag.id.clone()));
            let icon_r = q.cut_left(28.0).center(26.0, 26.0);
            if ag.id.starts_with("agy:") {
                if let Some(app) = st.antigravity() {
                    ui.picture(&IconRef::App(app.id.clone()), icon_r);
                } else {
                    super::welcome::mark(ui, icon_r);
                }
            } else if let Some(app) = st.t3() {
                ui.picture(&IconRef::App(app.id.clone()), icon_r);
            } else {
                ui.p.icon(g::CODE, icon_r, 15.0, c.dim);
            }
            q.cut_left(10.0);
            let dot_col = match ag.phase {
                soul_core::agents::Phase::Question | soul_core::agents::Phase::Approval => c.warn,
                soul_core::agents::Phase::Working => c.accent,
                soul_core::agents::Phase::Done => c.good,
                soul_core::agents::Phase::Failed => c.bad,
                soul_core::agents::Phase::Idle => c.faint,
            };
            let dot = q.cut_right(14.0);
            ui.p.circle(dot.cx(), dot.cy(), 4.0, dot_col);
            ui.text(&ag.title, rect(q.x, q.y, q.w, 19.0), 13.0, 600, c.text);
            let sub = if ag.project.is_empty() { doing(ag.phase).to_string() } else { format!("{} · {}", doing(ag.phase), ag.project) };
            ui.text(&sub, rect(q.x, q.y + 19.0, q.w, 16.0), 11.5, 400, if ag.phase.waits() { c.warn } else { c.dim });
        }
    }
}

fn disk_body_height(st: &State) -> f32 {
    let drives = st.stats.disks.len() as f32 * 72.0;
    let rem = if st.removable.is_empty() { 0.0 } else { 6.0 + 22.0 + st.removable.len() as f32 * 40.0 };
    drives + rem + 8.0 + 52.0 + 4.0
}

fn disk_body(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    for d in &st.stats.disks {
        let r = a.cut_top(72.0).inset(0.0, 4.0);
        ui.card(r);
        let mut q = r.inset(14.0, 11.0);
        let name = if d.label.is_empty() { format!("{} {}:", tr("Disk"), d.letter) } else { format!("{} ({}:)", d.label, d.letter) };
        let mut t = q.cut_top(20.0);
        ui.right(&format!("{} {}", bytes(d.free), tr("free")), t.cut_right(110.0), 12.0, 400, c.dim);
        ui.text(&name, t, 13.0, 600, c.text);
        let b = rect(q.x, q.bottom() - 10.0, q.w, 7.0);
        let v = 1.0 - d.free as f32 / d.total.max(1) as f32;
        ui.p.fill(b, 3.5, c.track);
        ui.p.fill(rect(b.x, b.y, (b.w * v).max(7.0), b.h), 3.5, load_color(&c, v));
        ui.spot(r, &name, 16.0, Act::Url(format!("{}:\\", d.letter)));
    }
    if !st.removable.is_empty() {
        a.cut_top(6.0);
        ui.text(tr("Removable drives"), a.cut_top(22.0), 12.0, 600, c.dim);
        for u in &st.removable {
            let row = a.cut_top(40.0).inset(0.0, 2.0);
            ui.card(row);
            let mut rq = row.inset(12.0, 0.0);
            let bw = ui.p.measure(tr("Eject"), 13.0, 600) + 52.0;
            ui.button(rq.cut_right(bw).center(bw, 26.0), Some(g::EJECT), tr("Eject"), Kind::Normal, Act::EjectDrive(u.letter));
            let lbl = if u.label.is_empty() { format!("USB ({}:)", u.letter) } else { format!("{} ({}:)", u.label, u.letter) };
            ui.text(&lbl, rq, 12.5, 600, c.text);
        }
    }
    a.cut_top(8.0);
    let bin = a.cut_top(52.0);
    ui.card(bin);
    let mut bq = bin.inset(12.0, 8.0);
    if st.recycle_bin.items > 0 {
        let bw = ui.p.measure(tr("Empty"), 12.0, 600) + 26.0;
        ui.button(bq.cut_right(bw).center(bw, 28.0), None, tr("Empty"), Kind::Normal, Act::EmptyRecycleBin);
        bq.cut_right(8.0);
    }
    ui.p.icon(g::DELETE, bq.cut_left(20.0), 15.0, if st.recycle_bin.items > 0 { c.accent } else { c.dim });
    bq.cut_left(8.0);
    ui.text(tr("Recycle Bin"), bq.cut_top(18.0), 12.5, 600, c.text);
    let bsub = if st.recycle_bin.items > 0 { format!("{} {} · {}", st.recycle_bin.items, tr("items"), bytes(st.recycle_bin.bytes)) } else { tr("Already clean").into() };
    ui.text(&bsub, bq, 11.5, 400, c.dim);
}

/// Multi-league Game Day scoreboard popover.
fn sports(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let mut head = a.cut_top(28.0);
    ui.icon_button(head.cut_right(30.0).center(28.0, 28.0), g::SETTINGS, tr("Settings"), Act::Open(What::Settings(Page::Feeds)));
    ui.text(tr("Game day"), head, 15.0, 600, c.text);
    a.cut_top(8.0);
    if st.games.is_empty() {
        let foot = a.cut_bottom(36.0);
        ui.empty(a, g::TROPHY, tr("No games right now"), tr("Add teams like nfl:DAL, nba:DAL, mlb:TEX in settings"));
        ui.button(foot, None, tr("Open settings"), Kind::Normal, Act::Open(What::Settings(Page::Feeds)));
        return;
    }
    for g in st.games.iter().take(4) {
        let r = a.cut_top(110.0).inset(0.0, 4.0);
        ui.card(r);
        ui.spot(r, &g.matchup, 16.0, Act::Url(g.url.clone()));
        let mut q = r.inset(14.0, 10.0);
        let mut top = q.cut_top(18.0);
        if g.live {
            let dot = top.cut_left(12.0);
            ui.p.circle(dot.x + 4.0, dot.cy(), 3.6, c.good);
        }
        if !g.broadcast.is_empty() {
            ui.right(&g.broadcast, top.cut_right(84.0), 11.0, 600, c.faint);
        }
        ui.text(&format!("{} · {}", g.league, g.status), top, 11.5, 600, if g.live { c.accent } else { c.dim });
        q.cut_top(6.0);
        let mid = q.cut_top(30.0);
        if !g.away.is_empty() && !g.home.is_empty() {
            let cols = mid.columns(2, 12.0);
            let draw_side = |ui: &mut Ui, b: Rect, team: &str, rec: &str, score: &str, show_score: bool| {
                let mut b = b;
                if show_score {
                    ui.right(score, b.cut_right(44.0), 20.0, 600, c.text);
                }
                ui.text(team, rect(b.x, b.y, b.w, 18.0), 15.0, 600, c.text);
                if !rec.is_empty() {
                    ui.text(rec, rect(b.x, b.y + 17.0, b.w, 13.0), 10.5, 400, c.faint);
                }
            };
            draw_side(ui, cols[0], &g.away, &g.away_record, &g.away_score, g.live || g.final_game);
            draw_side(ui, cols[1], &g.home, &g.home_record, &g.home_score, g.live || g.final_game);
        } else {
            ui.text(&g.matchup, mid, 16.0, 600, c.text);
        }
        q.cut_top(6.0);
        let sub = if !g.situation.is_empty() {
            &g.situation
        } else if !g.venue.is_empty() {
            &g.venue
        } else {
            ""
        };
        if !sub.is_empty() {
            ui.text(sub, q, 11.5, 400, c.dim);
        }
    }
}

fn hearth_body_height(st: &State) -> f32 {
    let Some(h) = &st.hearth else { return 0.0 };
    let mut y = 86.0; // Dinner card
    y += 28.0 + (h.chores.len().max(1) as f32 * 30.0) + 12.0;
    if !h.events.is_empty() {
        y += 26.0 + (h.events.len().min(5) as f32 * 26.0) + 10.0;
    }
    y += 28.0 + 38.0 + 12.0; // Groceries quick-add
    y += 26.0 + (h.messages.len().min(4) as f32 * 28.0) + 38.0 + 10.0; // Family chat + reply
    y
}
fn hearth_content_height(st: &State) -> f32 {
    PAD * 2.0 + 38.0 + hearth_body_height(st)
}

fn hearth(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let Some(h) = &st.hearth else {
        title(ui, &mut a, "Hearth", "");
        let foot = a.cut_bottom(36.0);
        ui.empty(a, g::HOME, tr("Connect your Hearth"), tr("Enter your household details in Settings to sync dinner, chores, groceries and chat"));
        ui.button(foot, None, tr("Open settings"), Kind::Primary, Act::Open(What::Settings(Page::Feeds)));
        return;
    };
    let heading = if h.household.is_empty() { "Hearth" } else { &h.household };
    let mut head = a.cut_top(30.0);
    a.cut_top(8.0);
    ui.icon_button(head.cut_right(30.0).center(28.0, 28.0), g::SETTINGS, tr("Settings"), Act::Open(What::Settings(Page::Feeds)));
    if !st.hearth_sync_ready {
        head.cut_right(4.0);
        let cw = ui.p.measure(tr("Connect"), 12.0, 600) + 22.0;
        ui.button(head.cut_right(cw).center(cw, 26.0), None, tr("Connect"), Kind::Primary, Act::Open(What::Settings(Page::Feeds)));
    } else if !h.url.is_empty() {
        head.cut_right(4.0);
        let bw = ui.p.measure(tr("Open"), 12.0, 600) + 22.0;
        ui.button(head.cut_right(bw).center(bw, 26.0), None, tr("Open"), Kind::Quiet, Act::Url(h.url.clone()));
    }
    if st.hearth_sync_ready && st.hearth_status.is_empty() {
        let dot = head.cut_left(14.0);
        ui.p.circle(dot.x + 5.0, dot.cy(), 3.6, c.good);
    }
    ui.text(heading, head, 15.0, 600, c.text);
    ui.out.body = Some((a, hearth_body_height(st)));
}

fn hearth_body(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let Some(h) = &st.hearth else { return };

    // Tonight's dinner card with warm accent gradient wash.
    let dinner_r = a.cut_top(76.0);
    a.cut_top(10.0);
    ui.p.fill_gradient(dinner_r, 16.0, &[(0.0, c.accent.alpha(0.18)), (1.0, c.card)], true);
    let mut dq = dinner_r.inset(14.0, 10.0);
    ui.text(tr("TONIGHT'S DINNER"), dq.cut_top(15.0), 10.5, 600, c.accent);
    let meal = if h.dinner.is_empty() { tr("Not planned yet") } else { &h.dinner };
    ui.text(meal, dq.cut_top(21.0), 14.5, 600, c.text);
    if !h.dinner_notes.is_empty() {
        ui.text(&h.dinner_notes, dq, 11.5, 400, c.dim);
    }

    // Today's chores (interactive with optimistic sync + offline rollback).
    let left = h.chores.iter().filter(|x| !x.done).count();
    let mut ch = a.cut_top(24.0);
    ui.right(&format!("{left} {}", tr("left")), ch.cut_right(72.0), 11.5, 600, if left > 0 { c.accent } else { c.good });
    ui.text(tr("Today's chores"), ch, 12.5, 600, c.dim);
    a.cut_top(4.0);
    if h.chores.is_empty() {
        ui.text(tr("Chore-free day!"), a.cut_top(28.0), 12.5, 400, c.faint);
    } else {
        for (idx, ch_item) in h.chores.iter().enumerate() {
            let mut r = a.cut_top(30.0);
            ui.spot(r, &ch_item.name, 9.0, Act::HearthToggleChore(idx)).role = Role::Toggle(ch_item.done);
            let box_r = r.cut_left(22.0).center(17.0, 17.0);
            if ch_item.done {
                ui.p.fill(box_r, 5.0, c.accent);
                ui.p.icon(g::CHECK, box_r, 10.0, c.on_accent);
            } else {
                ui.p.stroke(box_r, 5.0, 1.5, c.faint);
            }
            r.cut_left(8.0);
            if !ch_item.assignee.is_empty() {
                ui.right(&ch_item.assignee, r.cut_right(76.0), 11.5, 400, c.faint);
            }
            ui.text(&ch_item.name, r, 12.5, if ch_item.done { 400 } else { 600 }, if ch_item.done { c.faint } else { c.text });
        }
    }
    a.cut_top(10.0);

    // Today's schedule.
    if !h.events.is_empty() {
        ui.text(tr("Schedule"), a.cut_top(22.0), 12.5, 600, c.dim);
        a.cut_top(4.0);
        for ev in h.events.iter().take(5) {
            let mut r = a.cut_top(26.0);
            ui.p.fill(rect(r.x, r.y + 5.0, 3.0, r.h - 10.0), 1.5, c.accent);
            r.cut_left(10.0);
            if !ev.time.is_empty() {
                ui.right(&ev.time, r.cut_right(72.0), 11.5, 600, c.accent);
            }
            ui.text(&ev.title, r, 12.5, 400, c.text);
        }
        a.cut_top(10.0);
    }

    // Groceries quick-add.
    let mut gh = a.cut_top(22.0);
    ui.right(&format!("{} {}", h.groceries_left, tr("on list")), gh.cut_right(84.0), 11.5, 600, c.dim);
    ui.text(tr("Groceries"), gh, 12.5, 600, c.dim);
    a.cut_top(4.0);
    let mut grow = a.cut_top(34.0);
    let add_b = grow.cut_right(36.0);
    grow.cut_right(6.0);
    ui.field(grow, Field::HearthGrocery, tr("Add grocery item…"), Some(g::ADD), 12.5);
    ui.button(add_b, Some(g::ADD), "", Kind::Normal, Act::Submit(Field::HearthGrocery));
    a.cut_top(12.0);

    // Live family messages + quick reply.
    ui.text(tr("Family board"), a.cut_top(22.0), 12.5, 600, c.dim);
    a.cut_top(4.0);
    for m in h.messages.iter().take(4) {
        let mut r = a.cut_top(26.0);
        let aw = ui.p.measure(&m.author, 11.5, 600) + 8.0;
        ui.text(&m.author, r.cut_left(aw.min(92.0)), 11.5, 600, c.accent);
        ui.text(&m.body, r, 12.0, 400, c.text);
    }
    a.cut_top(4.0);
    let mut mrow = a.cut_top(34.0);
    let send_b = mrow.cut_right(36.0);
    mrow.cut_right(6.0);
    ui.field(mrow, Field::HearthMsg, tr("Post to Hearth…"), Some(g::NOTE), 12.5);
    ui.button(send_b, Some(g::SEND), "", Kind::Primary, Act::Submit(Field::HearthMsg));
}

pub fn body(ui: &mut Ui, w: &What) {
    let st = ui.st;
    let mut a = ui.p.area();
    if *w == What::Agents {
        agents_body(ui, a);
        return;
    }
    if *w == What::Widget(Island::Disk) {
        disk_body(ui, a);
        return;
    }
    if *w == What::Widget(Island::Hearth) {
        hearth_body(ui, a);
        return;
    }
    if *w == What::Widget(Island::Ai) {
        let all: Vec<_> = plans(st).cloned().collect();
        for p in &all {
            let r = a.cut_top(plan_height(p, utc(st)));
            plan(ui, rect(r.x, r.y, r.w, r.h - 10.0), p);
        }
        return;
    }
    if *w != What::Widget(Island::Wallpaper) {
        return;
    }
    for row in st.wallpapers.chunks(3) {
        for (p, r) in row.iter().zip(a.cut_top(88.0).columns(3, 8.0)) {
            let r = rect(r.x, r.y, r.w, r.h - 8.0);
            match st.icon(&format!("wall:{p}")) {
                Some(b) => ui.p.image(&b, r, 12.0, 1.0),
                None => ui.p.fill(r, 12.0, ui.c.card),
            }
            let name = soul_platform::util::file_stem(p);
            ui.spot(r, &name, 12.0, Act::Wallpaper(p.clone()));
        }
    }
}
