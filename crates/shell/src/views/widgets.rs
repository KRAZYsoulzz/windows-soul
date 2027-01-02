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
                if st.widget_settings.as_deref() == Some("sports") {
                    return (456.0, (PAD * 2.0 + 42.0 + sports_settings_height(st)).min(max).min(560.0));
                }
                let list = sports_games_list(st);
                let n = list.len();
                let body_h = if n == 0 {
                    150.0
                } else {
                    sports_body_height(st, list)
                };
                (456.0, (PAD * 2.0 + 68.0 + body_h).min(max).min(620.0))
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
            let v = st.stats.cpu;
            let col = load_color(&c, v);
            title(ui, &mut a, tr("Processor"), &format!("{} {}", soul_platform::stats::cpu_cores(), tr("cores")));
            let mut r = a.cut_top(84.0);
            a.cut_top(12.0);
            ui.p.fill(r, 16.0, c.card);
            ui.p.fill_gradient(r, 16.0, &[(0.0, col.alpha(if c.dark { 0.18 } else { 0.09 })), (1.0, soul_core::color::rgb(0x000000).alpha(0.0))], true);
            ui.p.stroke(r, 16.0, 1.0, c.line.alpha(0.6));
            r = r.inset(14.0, 10.0);
            let dial = r.cut_left(74.0);
            ui.p.ring(dial.cx(), dial.cy(), 26.0, 9.0, v, col.alpha(0.22), c.track);
            ui.p.ring(dial.cx(), dial.cy(), 26.0, 5.5, v, col, c.track);
            ui.center(&percent(v), dial, 14.5, 700, c.text);
            r.cut_left(10.0);
            let mut h: Vec<f32> = st.cpu.iter().copied().collect();
            while h.len() < 60 {
                h.insert(0, 0.0);
            }
            ui.p.chart(r, &h, 2.0, col, true);
            top(ui, a, false);
        }
        Island::Gpu => {
            let s = &st.stats;
            let gcol = load_color(&c, s.gpu);
            let name = if s.gpu_name.is_empty() { tr("Graphics") } else { &s.gpu_name };
            title(ui, &mut a, tr("Graphics"), if s.gpu_name.is_empty() { "" } else { name });
            let mut r = a.cut_top(84.0);
            a.cut_top(10.0);
            ui.p.fill(r, 16.0, c.card);
            ui.p.fill_gradient(r, 16.0, &[(0.0, gcol.alpha(if c.dark { 0.18 } else { 0.09 })), (1.0, soul_core::color::rgb(0x000000).alpha(0.0))], true);
            ui.p.stroke(r, 16.0, 1.0, c.line.alpha(0.6));
            r = r.inset(14.0, 10.0);
            let dial = r.cut_left(74.0);
            ui.p.ring(dial.cx(), dial.cy(), 26.0, 9.0, s.gpu, gcol.alpha(0.22), c.track);
            ui.p.ring(dial.cx(), dial.cy(), 26.0, 5.5, s.gpu, gcol, c.track);
            ui.center(&percent(s.gpu), dial, 14.5, 700, c.text);
            r.cut_left(10.0);
            let mut h: Vec<f32> = st.gpu.iter().copied().collect();
            while h.len() < 60 {
                h.insert(0, 0.0);
            }
            ui.p.chart(r, &h, 2.0, gcol, true);
            let vcard = a.cut_top(66.0);
            a.cut_top(10.0);
            ui.card(vcard);
            let mut vq = vcard.inset(14.0, 11.0);
            let vfrac = if s.vram_total > 0 { s.vram_used as f32 / s.vram_total as f32 } else { 0.0 };
            let vcol = load_color(&c, vfrac);
            let mut vh = vq.cut_top(20.0);
            ui.right(&format!("{} / {}", bytes(s.vram_used), bytes(s.vram_total)), vh.cut_right(140.0), 12.0, 600, c.text);
            ui.text(tr("Video memory"), vh, 12.5, 600, c.dim);
            let bar = rect(vq.x, vq.bottom() - 10.0, vq.w, 8.0);
            ui.p.fill(bar, 4.0, c.track);
            if vfrac > 0.0 {
                ui.p.fill_gradient(rect(bar.x, bar.y, (bar.w * vfrac.min(1.0)).max(8.0), bar.h), 4.0, &[(0.0, c.accent), (1.0, vcol)], true);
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
    if st.widget_settings.as_deref() == Some("weather") {
        let mut head = a.cut_top(28.0);
        ui.icon_button(head.cut_left(28.0).center(26.0, 26.0), g::BACK, tr("Back"), Act::WidgetSettings(None));
        head.cut_left(6.0);
        ui.text("Weather · Settings", head, 14.5, 650, c.text);
        a.cut_top(10.0);
        let units = a.cut_top(32.0);
        let f_on = st.cfg.weather.units == soul_core::config::Units::Fahrenheit;
        ui.segments(
            units,
            &[
                ("°F".into(), f_on, Act::Set(std::rc::Rc::new(|cfg| cfg.weather.units = soul_core::config::Units::Fahrenheit))),
                ("°C".into(), !f_on, Act::Set(std::rc::Rc::new(|cfg| cfg.weather.units = soul_core::config::Units::Celsius))),
            ],
        );
        a.cut_top(12.0);
        let w_on = st.cfg.weather.show_wind;
        let wr = a.cut_top(36.0);
        ui.card(wr);
        let mut wq = wr.inset(12.0, 0.0);
        ui.right(if w_on { tr("On") } else { tr("Off") }, wq.cut_right(36.0), 12.0, 650, if w_on { c.accent } else { c.dim });
        ui.text("Show wind on bar", wq, 12.5, 500, c.text);
        ui.spot(wr, "Show wind on bar", 12.0, Act::Set(std::rc::Rc::new(|cfg| cfg.weather.show_wind ^= true))).role = Role::Toggle(w_on);
        a.cut_top(12.0);
        ui.button(a.cut_top(34.0), Some(g::SETTINGS), "Change city in Settings", Kind::Normal, Act::Open(What::Settings(Page::Feeds)));
        return;
    }
    let Some(w) = &st.weather else { return };
    let town = st.cfg.weather.town.as_ref().map_or("", |t| t.name.as_str());
    let sky_col = if !w.day {
        soul_core::color::rgb(0x312e81)
    } else {
        match w.sky {
            soul_core::feeds::Sky::Clear => soul_core::color::rgb(0x0284c7),
            soul_core::feeds::Sky::Partly => soul_core::color::rgb(0x0ea5e9),
            soul_core::feeds::Sky::Cloudy | soul_core::feeds::Sky::Fog => soul_core::color::rgb(0x475569),
            soul_core::feeds::Sky::Rain | soul_core::feeds::Sky::Storm => soul_core::color::rgb(0x1e3a8a),
            soul_core::feeds::Sky::Snow => soul_core::color::rgb(0x38bdf8),
        }
    };
    let hero = a.cut_top(72.0);
    ui.p.fill(hero, 16.0, c.card);
    ui.p.fill_gradient(hero, 16.0, &[(0.0, sky_col.alpha(if c.dark { 0.42 } else { 0.22 })), (1.0, soul_core::color::rgb(0x000000).alpha(0.0))], true);
    ui.p.stroke(hero, 16.0, 1.0, soul_core::color::rgb(0xffffff).alpha(0.12));
    let mut h = hero.inset(12.0, 6.0);
    ui.icon_button(h.cut_right(26.0).center(24.0, 24.0), g::SETTINGS, tr("Settings"), Act::WidgetSettings(Some("weather".into())));
    h.cut_right(4.0);
    ui.p.text(sky_glyph(w.sky, w.day), h.cut_left(54.0), Ui::style(38.0, 400, c.text, soul_compose::Align::Left));
    h.cut_left(6.0);
    ui.text(&degrees(st, w.temp), h.cut_left(80.0), 36.0, 700, c.text);
    ui.right(town, rect(h.x, h.y + 8.0, h.w, 20.0), 14.0, 650, c.text);
    ui.right(sky_name(w.sky), rect(h.x, h.y + 29.0, h.w, 16.0), 12.0, 500, c.dim);
    a.cut_top(8.0);
    let row = a.cut_top(24.0).columns(3, 4.0);
    for (r, (l, v)) in row.into_iter().zip([(tr("Feels like"), degrees(st, w.feels)), (tr("Wind"), wind_speed(st, w.wind)), (tr("Humidity"), format!("{:.0}%", w.humidity))]) {
        let lw = ui.p.measure(l, 12.0, 400) + 5.0;
        ui.text(l, r, 12.0, 400, c.faint);
        ui.text(&v, rect(r.x + lw, r.y, r.w - lw, r.h), 12.0, 600, c.dim);
    }
    a.cut_top(8.0);
    let hours = a.cut_top(90.0);
    ui.card(hours);
    for (r, (h, t, s, rain)) in hours.inset(8.0, 7.0).columns(7, 0.0).into_iter().zip(w.hours.iter().step_by(2)) {
        ui.center(&st.clock(*h as i64 * 60), rect(r.x, r.y, r.w, 16.0), 10.8, 400, c.faint);
        ui.p.text(sky_glyph(*s, (6..21).contains(h)), rect(r.x, r.y + 18.0, r.w, 24.0), Ui::style(17.0, 400, c.text, soul_compose::Align::Center));
        ui.center(&degrees(st, *t), rect(r.x, r.y + 42.0, r.w, 18.0), 13.0, 650, c.text);
        ui.center(&if *rain >= 10.0 { format!("{rain:.0}%") } else { String::new() }, rect(r.x, r.y + 60.0, r.w, 14.0), 10.5, 500, c.accent);
    }
    a.cut_top(8.0);
    let (lo, hi) = w.days.iter().take(5).fold((f32::MAX, f32::MIN), |m, d| (m.0.min(d.1), m.1.max(d.2)));
    for (n, (d, l, h, s)) in w.days.iter().take(5).enumerate() {
        let mut r = a.cut_top(26.0);
        let name = if n == 0 { tr("Today").to_string() } else { capital(weekday(d.weekday())) };
        ui.text(&name, r.cut_left(108.0), 13.0, 500, c.text);
        ui.p.text(sky_glyph(*s, true), r.cut_left(34.0), Ui::style(15.0, 400, c.text, soul_compose::Align::Center));
        ui.right(&degrees(st, *l), r.cut_left(38.0), 12.5, 400, c.dim);
        ui.right(&degrees(st, *h), r.cut_right(36.0), 12.5, 650, c.text);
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
    if st.widget_settings.as_deref() == Some("github") {
        let mut head = a.cut_top(28.0);
        ui.icon_button(head.cut_left(28.0).center(26.0, 26.0), g::BACK, tr("Back"), Act::WidgetSettings(None));
        head.cut_left(6.0);
        ui.text("GitHub · Settings", head, 14.5, 650, c.text);
        a.cut_top(10.0);
        ui.text("GitHub username", a.cut_top(18.0), 12.0, 600, c.dim);
        a.cut_top(6.0);
        ui.field(a.cut_top(34.0), Field::Github, tr("User name"), None, 13.0);
        a.cut_top(10.0);
        ui.button(a.cut_top(32.0), None, tr("Done"), Kind::Primary, Act::WidgetSettings(None));
        return;
    }
    let user = &st.cfg.feeds.github;
    let mut head = a.cut_top(26.0);
    a.cut_top(6.0);
    ui.icon_button(head.cut_right(26.0).center(24.0, 24.0), g::SETTINGS, tr("Settings"), Act::WidgetSettings(Some("github".into())));
    if !user.is_empty() {
        head.cut_right(4.0);
        let uw = ui.p.measure(user, 12.0, 500) + 6.0;
        ui.right(user, head.cut_right(uw), 12.0, 500, c.dim);
    }
    ui.text("GitHub", head, 15.0, 650, c.text);
    if user.is_empty() || st.github.is_empty() {
        ui.empty(rect(a.x, a.y, a.w, a.h - 46.0), g::CODE, if user.is_empty() { tr("Whose contributions?") } else { tr("Nothing to show yet") }, tr("Enter a user name in settings"));
        ui.button(a.cut_bottom(36.0), None, tr("Settings"), Kind::Primary, Act::WidgetSettings(Some("github".into())));
        return;
    }
    let today = st.today();
    let sum = |n: i64| st.github.iter().filter(|d| d.0 > today.add(-n) && d.0 <= today).map(|d| d.2 as u64).sum::<u64>();
    let row = a.cut_top(56.0).columns(3, 8.0);
    for (i, (r, (l, v))) in row.into_iter().zip([(tr("Today"), sum(1)), (tr("Week"), sum(7)), (tr("Streak"), streak(st, today))]).enumerate() {
        ui.p.fill(r, 14.0, c.card);
        if i == 2 && v > 0 {
            ui.p.fill_gradient(r, 14.0, &[(0.0, c.good.alpha(0.20)), (1.0, soul_core::color::rgb(0x000000).alpha(0.0))], false);
        }
        ui.text(&v.to_string(), rect(r.x + 13.0, r.y + 7.0, r.w - 20.0, 24.0), 18.0, 700, if i == 2 && v > 0 { c.good } else { c.text });
        ui.text(l, rect(r.x + 13.0, r.y + 31.0, r.w - 20.0, 16.0), 11.5, 500, c.dim);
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
fn team_color(hex: &str, league: &str, abbr: &str, fallback: soul_core::color::Color) -> soul_core::color::Color {
    let trimmed = hex.trim().trim_start_matches('#');
    if trimmed.len() == 6 {
        if let Some(c) = soul_core::color::Color::parse(&format!("#{trimmed}")) {
            return c;
        }
    }
    match (league.to_ascii_uppercase().as_str(), abbr.to_ascii_uppercase().as_str()) {
        ("NHL", "DAL") => soul_core::color::rgb(0x20864c),
        ("NBA", "DAL") => soul_core::color::rgb(0x00538c),
        ("NFL", "DAL") => soul_core::color::rgb(0x003594),
        ("NFL", "JAX") => soul_core::color::rgb(0x006778),
        ("NFL", "PHI") => soul_core::color::rgb(0x004c54),
        ("NFL", "KC") => soul_core::color::rgb(0xe31837),
        ("MLB", "TEX") => soul_core::color::rgb(0x003278),
        _ => fallback,
    }
}

fn draw_spatial_3d_arena(
    ui: &mut Ui,
    r: Rect,
    g: &soul_core::feeds::SportsGame,
    away_col: soul_core::color::Color,
    home_col: soul_core::color::Color,
    away_share: f32,
) {
    // True 3D perspective projector:
    // u in 0..=1 (left -> right across field), v in 0..=1 (far sideline -> near sideline), z = height off turf.
    let top_inset = 26.0;
    let top_y = r.y + 18.0; // headroom for soaring 3D pass arcs!
    let bot_y = r.bottom() - 10.0;
    let pt = |u: f32, v: f32, z: f32| -> (f32, f32) {
        let inset = top_inset * (1.0 - v);
        let left = r.x + inset;
        let right = r.right() - inset;
        let x = left + (right - left) * u;
        let y = top_y + (bot_y - top_y) * v - z;
        (x, y)
    };
    let white = soul_core::color::rgb(0xffffff);
    let black = soul_core::color::rgb(0x000000);

    // Soft floating drop shadow directly under the 3D spatial slab.
    ui.p.ellipse(r.cx(), bot_y + 4.0, r.w * 0.46, 7.0, black.alpha(0.45));

    // 3D physical glass slab front edge (5px thickness bevel).
    let slab_h = 5.5;
    let bl = pt(0.0, 1.0, 0.0);
    let br = pt(1.0, 1.0, 0.0);
    ui.p.poly_gradient(
        &[bl, br, (br.0, br.1 + slab_h), (bl.0, bl.1 + slab_h)],
        &[(0.0, away_col.alpha(0.65)), (0.5, soul_core::color::rgb(0x18261f).alpha(0.92)), (1.0, home_col.alpha(0.65))],
        bl,
        br,
    );

    // Base tilted arena surface trapezoid.
    let tl = pt(0.0, 0.0, 0.0);
    let tr = pt(1.0, 0.0, 0.0);
    let quad = [tl, tr, br, bl];

    match g.league.as_str() {
        "NFL" => {
            // Deep stadium turf gradient (darker near far sideline for atmospheric depth).
            ui.p.poly_gradient(
                &quad,
                &[(0.0, soul_core::color::rgb(0x0b2b18)), (0.55, soul_core::color::rgb(0x134224)), (1.0, soul_core::color::rgb(0x19532e))],
                (r.cx(), top_y),
                (r.cx(), bot_y),
            );
            // Alternating mowed grass stripes in true perspective (10x 10-yard bands).
            let ez = 0.085;
            let yard_u = |yd: f32| -> f32 { ez + (1.0 - ez * 2.0) * (yd.clamp(0.0, 100.0) / 100.0) };
            for i in 0..10 {
                if i % 2 == 1 {
                    let u0 = yard_u(i as f32 * 10.0);
                    let u1 = yard_u((i + 1) as f32 * 10.0);
                    ui.p.poly(&[pt(u0, 0.0, 0.0), pt(u1, 0.0, 0.0), pt(u1, 1.0, 0.0), pt(u0, 1.0, 0.0)], white.alpha(0.045));
                }
            }
            // Tilted painted team end zones (left = Away, right = Home).
            ui.p.poly(&[pt(0.0, 0.0, 0.0), pt(ez, 0.0, 0.0), pt(ez, 1.0, 0.0), pt(0.0, 1.0, 0.0)], away_col.alpha(0.72));
            ui.p.poly(&[pt(1.0 - ez, 0.0, 0.0), pt(1.0, 0.0, 0.0), pt(1.0, 1.0, 0.0), pt(1.0 - ez, 1.0, 0.0)], home_col.alpha(0.72));

            // Converging 10-yard perspective lines + hash marks.
            for i in 0..=10 {
                let u = yard_u(i as f32 * 10.0);
                let col = if i == 0 || i == 10 {
                    white.alpha(0.55)
                } else if i == 5 {
                    white.alpha(0.40)
                } else {
                    white.alpha(0.18)
                };
                ui.p.line(pt(u, 0.0, 0.0), pt(u, 1.0, 0.0), if i == 0 || i == 10 { 1.4 } else { 1.0 }, col);
                if i > 0 && i < 10 {
                    // Subtle midfield hash ticks.
                    ui.p.line(pt(u, 0.34, 0.0), pt(u, 0.40, 0.0), 1.0, white.alpha(0.24));
                    ui.p.line(pt(u, 0.60, 0.0), pt(u, 0.66, 0.0), 1.0, white.alpha(0.24));
                }
            }
            // Subtle stenciled yardline numbers along the near sideline (20 30 40 50 40 30 20).
            for &(yd, lbl) in &[(20.0, "20"), (30.0, "30"), (40.0, "40"), (50.0, "50"), (60.0, "40"), (70.0, "30"), (80.0, "20")] {
                let p = pt(yard_u(yd), 0.86, 0.0);
                ui.center(lbl, rect(p.0 - 10.0, p.1 - 6.0, 20.0, 12.0), 8.0, 700, white.alpha(0.32));
            }
            // Midfield perspective emblem ring.
            let mid = pt(0.5, 0.5, 0.0);
            ui.p.stroke_ellipse(mid.0, mid.1, 12.0, 5.5, 1.0, white.alpha(0.22));

            // Glowing blue Line of Scrimmage & laser yellow 1st-Down line!
            if let Some(los) = g.los_yard {
                let u = yard_u(los);
                let los_col = soul_core::color::rgb(0x38bdf8);
                ui.p.line(pt(u, 0.02, 0.0), pt(u, 0.98, 0.0), 3.6, los_col.alpha(0.28));
                ui.p.line(pt(u, 0.02, 0.0), pt(u, 0.98, 0.0), 1.5, los_col.alpha(0.92));
            }
            if let Some(fd) = g.first_down_yard {
                let u = yard_u(fd);
                let fd_col = soul_core::color::rgb(0xfacc15);
                ui.p.line(pt(u, 0.02, 0.0), pt(u, 0.98, 0.0), 3.6, fd_col.alpha(0.28));
                ui.p.line(pt(u, 0.02, 0.0), pt(u, 0.98, 0.0), 1.6, fd_col.alpha(0.95));
            }

            // ESPN Gamecast / X Sports-style clean horizontal spine (v = 0.50): ZERO random zig-zags!
            let off_col = if g.drive_team.eq_ignore_ascii_case(&g.away) { away_col } else { home_col };
            let bright_col = soul_core::color::rgb(0xffffff).mix(off_col, 0.40);
            let n_plays = g.drive_plays.len();
            for (idx, p) in g.drive_plays.iter().enumerate() {
                let latest = idx + 1 == n_plays;
                let alpha = if p.incomplete {
                    0.35
                } else if latest {
                    0.98
                } else {
                    0.28 + 0.35 * (idx as f32 / n_plays.max(1) as f32)
                };
                let u0 = yard_u(p.start_yard);
                let u1 = yard_u(p.end_yard);
                let v = 0.50;
                let g0 = pt(u0, v, 0.0);
                let g1 = pt(u1, v, 0.0);
                let dist = (p.end_yard - p.start_yard).abs();
                let play_col = if p.kick || p.scoring {
                    soul_core::color::rgb(0xfacc15)
                } else if p.pass {
                    if latest { soul_core::color::rgb(0x38bdf8) } else { bright_col }
                } else if latest {
                    bright_col
                } else {
                    off_col
                };

                if p.kick || p.pass {
                    // Soft cast shadow straight along the grass below the airborne trajectory!
                    ui.p.line((g0.0, g0.1 + 1.5), (g1.0, g1.1 + 1.5), if latest { 2.4 } else { 1.4 }, black.alpha(0.40 * alpha));
                    // High soaring 3D parabolic arc (extra high golden arc for Field Goals / Kicks!).
                    let lift = if p.kick {
                        (26.0 + dist * 0.45).clamp(26.0, 38.0)
                    } else {
                        (14.0 + dist * 0.50).clamp(15.0, 32.0)
                    };
                    let a0 = pt(u0, v, 1.5);
                    let a1 = pt(u1, v, 1.5);
                    let apex = ((a0.0 + a1.0) * 0.5, (a0.1 + a1.1) * 0.5 - lift);
                    if latest {
                        ui.p.quad_curve(a0, apex, a1, 5.5, play_col.alpha(0.24));
                    }
                    ui.p.quad_curve(a0, apex, a1, if latest { 2.4 } else { 1.5 }, play_col.alpha(alpha));
                    ui.p.circle(a0.0, a0.1, 2.0, white.alpha(0.65 * alpha));
                    ui.p.circle(a1.0, a1.1, if latest { 3.4 } else { 2.0 }, play_col.alpha(alpha));
                } else if dist >= 0.5 {
                    // Clean horizontal ground-hugging rush vector + crisp arrowhead along v = 0.50!
                    ui.p.line((g0.0, g0.1 + 2.0), (g1.0, g1.1 + 2.0), if latest { 3.4 } else { 2.0 }, black.alpha(0.38 * alpha));
                    if latest {
                        ui.p.line(g0, g1, 6.0, play_col.alpha(0.25));
                    }
                    ui.p.line(g0, g1, if latest { 2.8 } else { 1.8 }, play_col.alpha(alpha));
                    ui.p.circle(g0.0, g0.1, 2.2, play_col.alpha(alpha));
                    let dir = if g1.0 >= g0.0 { 1.0 } else { -1.0 };
                    if (g1.0 - g0.0).abs() > 5.0 {
                        ui.p.line((g1.0 - dir * 5.5, g1.1 - 3.2), g1, if latest { 2.2 } else { 1.5 }, play_col.alpha(alpha));
                        ui.p.line((g1.0 - dir * 5.5, g1.1 + 3.2), g1, if latest { 2.2 } else { 1.5 }, play_col.alpha(alpha));
                    }
                }
            }

            // Floating 3D ball beacon + turf shadow at current/final yard line!
            let ball_u = g.los_yard.map(yard_u).unwrap_or_else(|| yard_u((away_share * 100.0).clamp(8.0, 92.0)));
            let shadow = pt(ball_u, 0.5, 0.0);
            let ball = pt(ball_u, 0.5, 6.0);
            ui.p.ellipse(shadow.0, shadow.1 + 1.0, 6.0, 2.5, black.alpha(0.55));
            let halo = if g.live { soul_core::color::rgb(0xfacc15) } else { white };
            ui.p.circle(ball.0, ball.1, 7.0, halo.alpha(0.28));
            ui.p.ellipse(ball.0, ball.1, 4.8, 3.1, soul_core::color::rgb(0xb45309));
            ui.p.line((ball.0 - 2.0, ball.1), (ball.0 + 2.0, ball.1), 1.0, white.alpha(0.9));
        }
        "NBA" => {
            // 3D tilted maple hardwood court with perspective plank lines.
            ui.p.poly_gradient(
                &quad,
                &[(0.0, soul_core::color::rgb(0x4a2f18)), (0.52, soul_core::color::rgb(0x6e4724)), (1.0, soul_core::color::rgb(0x885b2e))],
                (r.cx(), top_y),
                (r.cx(), bot_y),
            );
            for i in 1..6 {
                let v = i as f32 / 6.0;
                ui.p.line(pt(0.0, v, 0.0), pt(1.0, v, 0.0), 0.7, black.alpha(0.14));
            }
            // Painted team lanes/keys with crisp white borders & free-throw semicircles.
            ui.p.poly(&[pt(0.0, 0.25, 0.0), pt(0.18, 0.25, 0.0), pt(0.18, 0.75, 0.0), pt(0.0, 0.75, 0.0)], away_col.alpha(0.70));
            ui.p.poly(&[pt(0.82, 0.25, 0.0), pt(1.0, 0.25, 0.0), pt(1.0, 0.75, 0.0), pt(0.82, 0.75, 0.0)], home_col.alpha(0.70));
            for (u0, u1) in [(0.0, 0.18), (0.82, 1.0)] {
                ui.p.line(pt(u0, 0.25, 0.0), pt(u1, 0.25, 0.0), 1.0, white.alpha(0.55));
                ui.p.line(pt(u0, 0.75, 0.0), pt(u1, 0.75, 0.0), 1.0, white.alpha(0.55));
            }
            ui.p.line(pt(0.18, 0.25, 0.0), pt(0.18, 0.75, 0.0), 1.0, white.alpha(0.55));
            ui.p.line(pt(0.82, 0.25, 0.0), pt(0.82, 0.75, 0.0), 1.0, white.alpha(0.55));
            // Free-throw circles & sweeping 3-point arcs.
            let ft_l = pt(0.18, 0.5, 0.0);
            let ft_r = pt(0.82, 0.5, 0.0);
            ui.p.stroke_ellipse(ft_l.0, ft_l.1, 8.5, 5.5, 0.9, white.alpha(0.45));
            ui.p.stroke_ellipse(ft_r.0, ft_r.1, 8.5, 5.5, 0.9, white.alpha(0.45));
            ui.p.quad_curve(pt(0.0, 0.10, 0.0), pt(0.32, 0.50, 0.0), pt(0.0, 0.90, 0.0), 1.1, white.alpha(0.48));
            ui.p.quad_curve(pt(1.0, 0.10, 0.0), pt(0.68, 0.50, 0.0), pt(1.0, 0.90, 0.0), 1.1, white.alpha(0.48));
            // Half-court line & two-tone jump circle.
            ui.p.line(pt(0.5, 0.0, 0.0), pt(0.5, 1.0, 0.0), 1.4, white.alpha(0.55));
            let mid = pt(0.5, 0.5, 0.0);
            ui.p.ellipse(mid.0, mid.1, 15.0, 7.0, home_col.alpha(0.42));
            ui.p.stroke_ellipse(mid.0, mid.1, 15.0, 7.0, 1.2, white.alpha(0.62));
            ui.p.stroke_ellipse(mid.0, mid.1, 5.5, 2.6, 1.0, white.alpha(0.55));
            // 3D lifted backboards & rims on both baselines.
            for u in [0.035, 0.965] {
                let base = pt(u, 0.5, 0.0);
                let rim = pt(if u < 0.5 { u + 0.025 } else { u - 0.025 }, 0.5, 11.0);
                let board_t = pt(u, 0.38, 15.0);
                let board_b = pt(u, 0.62, 15.0);
                ui.p.line(base, pt(u, 0.5, 15.0), 1.4, white.alpha(0.55));
                ui.p.line(board_t, board_b, 2.2, white.alpha(0.88));
                ui.p.stroke_ellipse(rim.0, rim.1, 3.8, 1.9, 1.2, soul_core::color::rgb(0xf97316));
            }
            // Live soaring basketball arc + textured orange beacon!
            let ball_u = away_share.clamp(0.14, 0.86);
            let target_u = if ball_u > 0.5 { 0.935 } else { 0.065 };
            let sh = pt(ball_u, 0.5, 0.0);
            let b = pt(ball_u, 0.5, 7.0);
            let rim_p = pt(target_u, 0.5, 11.0);
            let apex = ((b.0 + rim_p.0) * 0.5, (b.1 + rim_p.1) * 0.5 - 18.0);
            ui.p.quad_curve(b, apex, rim_p, 1.4, soul_core::color::rgb(0xf97316).alpha(if g.live { 0.65 } else { 0.25 }));
            ui.p.ellipse(sh.0, sh.1 + 1.0, 5.5, 2.4, black.alpha(0.5));
            let halo = if g.live { soul_core::color::rgb(0xfb923c) } else { white };
            ui.p.circle(b.0, b.1, 6.8, halo.alpha(0.24));
            ui.p.circle(b.0, b.1, 4.4, soul_core::color::rgb(0xf97316));
            ui.p.line((b.0 - 3.6, b.1), (b.0 + 3.6, b.1), 0.9, black.alpha(0.55));
            ui.p.line((b.0, b.1 - 3.6), (b.0, b.1 + 3.6), 0.9, black.alpha(0.55));
        }
        "NHL" => {
            // 3D tilted frosted stadium ice with glossy glare sheen.
            ui.p.poly_gradient(
                &quad,
                &[(0.0, soul_core::color::rgb(0x132b3d)), (0.52, soul_core::color::rgb(0x1f435d)), (1.0, soul_core::color::rgb(0x2a5775))],
                (r.cx(), top_y),
                (r.cx(), bot_y),
            );
            ui.p.poly(&[pt(0.18, 0.0, 0.0), pt(0.36, 0.0, 0.0), pt(0.26, 1.0, 0.0), pt(0.08, 1.0, 0.0)], white.alpha(0.055));
            // Subtle team-colored end-zone wash.
            ui.p.poly(&[pt(0.0, 0.0, 0.0), pt(0.08, 0.0, 0.0), pt(0.08, 1.0, 0.0), pt(0.0, 1.0, 0.0)], away_col.alpha(0.24));
            ui.p.poly(&[pt(0.92, 0.0, 0.0), pt(1.0, 0.0, 0.0), pt(1.0, 1.0, 0.0), pt(0.92, 1.0, 0.0)], home_col.alpha(0.24));
            // Goal lines & painted blue goal creases.
            ui.p.line(pt(0.085, 0.0, 0.0), pt(0.085, 1.0, 0.0), 1.2, soul_core::color::rgb(0xef4444).alpha(0.68));
            ui.p.line(pt(0.915, 0.0, 0.0), pt(0.915, 1.0, 0.0), 1.2, soul_core::color::rgb(0xef4444).alpha(0.68));
            let cl = pt(0.105, 0.5, 0.0);
            let cr = pt(0.895, 0.5, 0.0);
            ui.p.ellipse(cl.0, cl.1, 7.0, 5.2, soul_core::color::rgb(0x38bdf8).alpha(0.38));
            ui.p.stroke_ellipse(cl.0, cl.1, 7.0, 5.2, 1.0, soul_core::color::rgb(0xef4444).alpha(0.75));
            ui.p.ellipse(cr.0, cr.1, 7.0, 5.2, soul_core::color::rgb(0x38bdf8).alpha(0.38));
            ui.p.stroke_ellipse(cr.0, cr.1, 7.0, 5.2, 1.0, soul_core::color::rgb(0xef4444).alpha(0.75));
            // Blue lines & bold center red line.
            ui.p.line(pt(0.34, 0.0, 0.0), pt(0.34, 1.0, 0.0), 2.2, soul_core::color::rgb(0x3b82f6).alpha(0.80));
            ui.p.line(pt(0.66, 0.0, 0.0), pt(0.66, 1.0, 0.0), 2.2, soul_core::color::rgb(0x3b82f6).alpha(0.80));
            ui.p.line(pt(0.50, 0.0, 0.0), pt(0.50, 1.0, 0.0), 2.2, soul_core::color::rgb(0xef4444).alpha(0.82));
            // Center faceoff circle + 4 end-zone faceoff circles with red dots.
            let mid = pt(0.5, 0.5, 0.0);
            ui.p.stroke_ellipse(mid.0, mid.1, 14.0, 6.5, 1.3, soul_core::color::rgb(0x3b82f6).alpha(0.72));
            ui.p.circle(mid.0, mid.1, 2.0, soul_core::color::rgb(0x3b82f6));
            for &(fu, fv) in &[(0.20, 0.28), (0.20, 0.72), (0.80, 0.28), (0.80, 0.72)] {
                let fp = pt(fu, fv, 0.0);
                ui.p.stroke_ellipse(fp.0, fp.1, 9.0, 4.2, 1.0, soul_core::color::rgb(0xef4444).alpha(0.62));
                ui.p.circle(fp.0, fp.1, 1.5, soul_core::color::rgb(0xef4444).alpha(0.85));
            }
            // 3D lifted goal nets behind each goal line.
            for (front_u, back_u) in [(0.085, 0.052), (0.915, 0.948)] {
                let nt = [pt(front_u, 0.40, 6.5), pt(back_u, 0.42, 5.5), pt(back_u, 0.58, 5.5), pt(front_u, 0.60, 6.5)];
                ui.p.poly(&nt, white.alpha(0.20));
                ui.p.line(pt(front_u, 0.40, 0.0), pt(front_u, 0.40, 6.5), 1.4, soul_core::color::rgb(0xef4444));
                ui.p.line(pt(front_u, 0.60, 0.0), pt(front_u, 0.60, 6.5), 1.4, soul_core::color::rgb(0xef4444));
                ui.p.line(pt(front_u, 0.40, 6.5), pt(front_u, 0.60, 6.5), 1.4, soul_core::color::rgb(0xef4444));
            }
            // Live puck trail + glossy black puck beacon!
            let puck_u = away_share.clamp(0.14, 0.86);
            let target_u = if puck_u > 0.5 { 0.91 } else { 0.09 };
            let p = pt(puck_u, 0.5, 1.0);
            let tgt = pt(target_u, 0.5, 1.0);
            ui.p.line(p, tgt, 1.8, soul_core::color::rgb(0x38bdf8).alpha(if g.live { 0.55 } else { 0.20 }));
            let halo = if g.live { soul_core::color::rgb(0x38bdf8) } else { white };
            ui.p.circle(p.0, p.1, 6.5, halo.alpha(0.24));
            ui.p.ellipse(p.0, p.1 + 0.5, 4.8, 2.5, black.alpha(0.95));
            ui.p.stroke_ellipse(p.0, p.1 - 0.5, 4.2, 2.0, 0.8, white.alpha(0.45));
        }
        "MLB" => {
            // 3D tilted lush baseball stadium outfield + alternating mowed stripes.
            ui.p.poly_gradient(
                &quad,
                &[(0.0, soul_core::color::rgb(0x0c331b)), (0.55, soul_core::color::rgb(0x164d29)), (1.0, soul_core::color::rgb(0x1e6034))],
                (r.cx(), top_y),
                (r.cx(), bot_y),
            );
            for i in 0..8 {
                if i % 2 == 1 {
                    let u0 = i as f32 / 8.0;
                    let u1 = (i + 1) as f32 / 8.0;
                    ui.p.poly(&[pt(u0, 0.0, 0.0), pt(u1, 0.0, 0.0), pt(u1, 1.0, 0.0), pt(u0, 1.0, 0.0)], white.alpha(0.04));
                }
            }
            // Outfield dirt warning track & team-colored fence rim.
            ui.p.quad_curve(pt(0.05, 0.80, 0.0), pt(0.50, -0.02, 0.0), pt(0.95, 0.80, 0.0), 6.0, soul_core::color::rgb(0x7c4d2e).alpha(0.55));
            ui.p.quad_curve(pt(0.05, 0.80, 0.0), pt(0.50, -0.02, 0.0), pt(0.95, 0.80, 0.0), 1.8, home_col.alpha(0.75));
            // Perspective clay infield dirt diamond & green inner infield grass.
            let dirt = [pt(0.50, 0.90, 0.0), pt(0.70, 0.56, 0.0), pt(0.50, 0.24, 0.0), pt(0.30, 0.56, 0.0)];
            ui.p.poly_gradient(
                &dirt,
                &[(0.0, soul_core::color::rgb(0x8d5530)), (1.0, soul_core::color::rgb(0xb06f42))],
                pt(0.50, 0.24, 0.0),
                pt(0.50, 0.90, 0.0),
            );
            let inner = [pt(0.50, 0.80, 0.0), pt(0.63, 0.56, 0.0), pt(0.50, 0.34, 0.0), pt(0.37, 0.56, 0.0)];
            ui.p.poly(&inner, soul_core::color::rgb(0x18552d));
            // Crisp chalk foul lines from home plate to corners.
            let home_p = pt(0.50, 0.86, 0.0);
            ui.p.line(home_p, pt(0.06, 0.42, 0.0), 1.2, white.alpha(0.62));
            ui.p.line(home_p, pt(0.94, 0.42, 0.0), 1.2, white.alpha(0.62));
            // White bases (1B, 2B, 3B, Home) + raised pitcher's mound & rubber!
            for &(bu, bv) in &[(0.66, 0.56), (0.50, 0.30), (0.34, 0.56), (0.50, 0.86)] {
                let bp = pt(bu, bv, 0.2);
                ui.p.poly(&[(bp.0, bp.1 - 2.8), (bp.0 + 3.4, bp.1), (bp.0, bp.1 + 2.8), (bp.0 - 3.4, bp.1)], white.alpha(0.95));
            }
            let mound = pt(0.50, 0.58, 0.8);
            ui.p.ellipse(mound.0, mound.1, 7.5, 3.8, soul_core::color::rgb(0x9a603a));
            ui.p.line((mound.0 - 2.5, mound.1), (mound.0 + 2.5, mound.1), 1.3, white.alpha(0.9));
            // Live soaring pitch/hit arc + stitched white baseball beacon!
            let hit_u = away_share.clamp(0.18, 0.82);
            let ball_target = pt(hit_u, 0.18, 1.0);
            let apex = ((home_p.0 + ball_target.0) * 0.5, (home_p.1 + ball_target.1) * 0.5 - 24.0);
            ui.p.quad_curve(home_p, apex, ball_target, 1.6, soul_core::color::rgb(0xfacc15).alpha(if g.live { 0.72 } else { 0.28 }));
            ui.p.circle(ball_target.0, ball_target.1, 6.0, white.alpha(0.24));
            ui.p.circle(ball_target.0, ball_target.1, 3.8, white.alpha(0.95));
            ui.p.line((ball_target.0 - 2.0, ball_target.1 - 1.5), (ball_target.0 + 1.5, ball_target.1 + 2.0), 0.9, soul_core::color::rgb(0xdc2626));
        }
        _ => {
            // Tilted spatial momentum pitch for other leagues.
            let split = away_share.clamp(0.10, 0.90);
            ui.p.poly(&[pt(0.0, 0.0, 0.0), pt(split, 0.0, 0.0), pt(split, 1.0, 0.0), pt(0.0, 1.0, 0.0)], away_col.alpha(0.60));
            ui.p.poly(&[pt(split, 0.0, 0.0), pt(1.0, 0.0, 0.0), pt(1.0, 1.0, 0.0), pt(split, 1.0, 0.0)], home_col.alpha(0.60));
        }
    }

    // Crisp specular glass rim around the tilted 3D stadium field!
    ui.p.line(tl, tr, 1.1, white.alpha(0.32));
    ui.p.line(tr, br, 1.1, white.alpha(0.22));
    ui.p.line(br, bl, 1.3, white.alpha(0.45));
    ui.p.line(bl, tl, 1.1, white.alpha(0.22));
}

fn sports_games_list(st: &State) -> &[soul_core::feeds::SportsGame] {
    if st.sports_league.is_empty() {
        &st.games
    } else {
        &st.league_games
    }
}

fn sports_game_key(g: &soul_core::feeds::SportsGame) -> String {
    if !g.event_id.is_empty() {
        g.event_id.clone()
    } else {
        g.matchup.clone()
    }
}

fn sports_is_expanded(st: &State, g: &soul_core::feeds::SportsGame, total: usize) -> bool {
    let key = sports_game_key(g);
    match &st.sports_expanded {
        Some(sel) => sel == &key,
        None => total == 1,
    }
}

fn sports_card_height(g: &soul_core::feeds::SportsGame, expanded: bool) -> f32 {
    if !expanded {
        return 58.0;
    }
    let has_lines = !g.away_lines.is_empty() && g.away_lines.len() == g.home_lines.len();
    if has_lines { 296.0 } else { 236.0 }
}

fn sports_body_height(st: &State, list: &[soul_core::feeds::SportsGame]) -> f32 {
    let total = list.len();
    list.iter().map(|g| sports_card_height(g, sports_is_expanded(st, g, total))).sum::<f32>() + 6.0
}

const SPORTS_LEAGUES: [(&str, &str, &[&str]); 4] = [
    (
        "nfl",
        "NFL",
        &[
            "ARI", "ATL", "BAL", "BUF", "CAR", "CHI", "CIN", "CLE", "DAL", "DEN", "DET", "GB", "HOU", "IND", "JAX", "KC",
            "LV", "LAC", "LAR", "MIA", "MIN", "NE", "NO", "NYG", "NYJ", "PHI", "PIT", "SF", "SEA", "TB", "TEN", "WSH",
        ],
    ),
    (
        "nba",
        "NBA",
        &[
            "ATL", "BOS", "BKN", "CHA", "CHI", "CLE", "DAL", "DEN", "DET", "GS", "HOU", "IND", "LAC", "LAL", "MEM", "MIA",
            "MIL", "MIN", "NO", "NY", "OKC", "ORL", "PHI", "PHX", "POR", "SAC", "SA", "TOR", "UTAH", "WSH",
        ],
    ),
    (
        "mlb",
        "MLB",
        &[
            "ARI", "ATL", "BAL", "BOS", "CHC", "CWS", "CIN", "CLE", "COL", "DET", "HOU", "KC", "LAA", "LAD", "MIA", "MIL",
            "MIN", "NYM", "NYY", "ATH", "PHI", "PIT", "SD", "SF", "SEA", "STL", "TB", "TEX", "TOR", "WSH",
        ],
    ),
    (
        "nhl",
        "NHL",
        &[
            "ANA", "BOS", "BUF", "CGY", "CAR", "CHI", "COL", "CBJ", "DAL", "DET", "EDM", "FLA", "LA", "MIN", "MTL", "NSH",
            "NJ", "NYI", "NYR", "OTT", "PHI", "PIT", "SJ", "SEA", "STL", "TB", "TOR", "UTA", "VAN", "VGK", "WSH", "WPG",
        ],
    ),
];

fn sports_settings_height(st: &State) -> f32 {
    let mut h = 10.0;
    for (code, _, teams) in SPORTS_LEAGUES {
        h += 44.0;
        if st.sports_picker_league.as_deref() == Some(code) {
            let rows = teams.len().div_ceil(8) as f32;
            h += rows * 30.0 + 10.0;
        }
    }
    h
}

fn sports_settings_body(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let favs = soul_core::feeds::parse_sports_teams(&st.cfg.feeds.sports_teams);
    for (code, title, teams) in SPORTS_LEAGUES {
        let open = st.sports_picker_league.as_deref() == Some(code);
        let rows = teams.len().div_ceil(8) as f32;
        let card_h = if open { 42.0 + rows * 30.0 + 8.0 } else { 42.0 };
        let r = a.cut_top(card_h).inset(0.0, 3.0);
        ui.card(r);
        let mut q = r.inset(12.0, 8.0);
        let mut hdr_r = q.cut_top(22.0);
        let count = favs.iter().filter(|(lg, _)| lg == code).count();
        let chevron = if open { "▾" } else { "▸" };
        ui.right(chevron, hdr_r.cut_right(18.0), 12.0, 700, c.dim);
        if count > 0 {
            let badge = format!("{count} ★");
            let bw = ui.p.measure(&badge, 10.5, 700) + 12.0;
            let br = hdr_r.cut_right(bw).center(bw, 18.0);
            ui.p.fill(br, 9.0, c.accent.alpha(0.24));
            ui.center(&badge, br, 10.5, 700, c.text);
            hdr_r.cut_right(6.0);
        }
        ui.text(title, hdr_r, 13.0, 700, c.text);
        ui.spot(rect(r.x, r.y, r.w, 38.0), &format!("Toggle {title} teams"), 12.0, Act::SportsPickerLeague(code.into()));
        if open {
            q.cut_top(6.0);
            for chunk in teams.chunks(8) {
                let strip = q.cut_top(26.0);
                q.cut_top(4.0);
                for (abbr, cell) in chunk.iter().zip(strip.columns(8, 5.0)) {
                    let on = favs.iter().any(|(lg, t)| lg == code && t.eq_ignore_ascii_case(abbr));
                    ui.p.fill(cell, 7.0, if on { c.accent.alpha(0.30) } else { c.track });
                    if on {
                        ui.p.stroke(cell.inset(0.5, 0.5), 6.5, 1.2, c.accent);
                    }
                    ui.center(abbr, cell, 10.5, if on { 700 } else { 500 }, if on { c.text } else { c.dim });
                    ui.spot(cell, &format!("{title} {abbr}"), 7.0, Act::ToggleSportsTeam(format!("{code}:{abbr}"))).role = Role::Toggle(on);
                }
            }
        }
    }
}

fn sports(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    if st.widget_settings.as_deref() == Some("sports") {
        let mut head = a.cut_top(28.0);
        ui.icon_button(head.cut_left(28.0).center(26.0, 26.0), g::BACK, tr("Back"), Act::WidgetSettings(None));
        head.cut_left(6.0);
        ui.text("Game day · Teams", head, 14.5, 650, c.text);
        a.cut_top(8.0);
        ui.out.body = Some((a, sports_settings_height(st)));
        return;
    }
    let mut head = a.cut_top(28.0);
    ui.icon_button(head.cut_right(30.0).center(28.0, 28.0), g::SETTINGS, tr("Settings"), Act::WidgetSettings(Some("sports".into())));
    ui.text(tr("Game day"), head, 15.0, 600, c.text);
    a.cut_top(6.0);

    // Full-league switcher tabs: ★ Favs | NFL | NBA | MLB | NHL
    let tabs = [("", "★ Favs"), ("nfl", "NFL"), ("nba", "NBA"), ("mlb", "MLB"), ("nhl", "NHL")];
    let tab_bar = a.cut_top(28.0);
    let gap = 6.0;
    let tw = ((tab_bar.w - gap * (tabs.len() as f32 - 1.0)) / tabs.len() as f32).floor();
    for (i, (code, label)) in tabs.iter().enumerate() {
        let tr_r = rect(tab_bar.x + i as f32 * (tw + gap), tab_bar.y, tw, 26.0);
        let active = st.sports_league == *code;
        ui.p.fill(tr_r, 13.0, if active { c.accent } else { c.card });
        ui.center(label, tr_r, 11.5, 650, if active { c.on_accent } else { c.dim });
        ui.spot(tr_r, label, 13.0, Act::SportsLeague((*code).into()));
    }
    a.cut_top(6.0);

    let list = sports_games_list(st);
    if list.is_empty() {
        let foot = a.cut_bottom(36.0);
        if st.sports_league.is_empty() {
            ui.empty(a, g::TROPHY, tr("No games right now"), tr("Add teams like nfl:DAL, nba:DAL, mlb:TEX in settings"));
            ui.button(foot, None, tr("Open settings"), Kind::Normal, Act::Open(What::Settings(Page::Feeds)));
        } else {
            ui.empty(a, g::TROPHY, "Loading scoreboard…", "Fetching live & recent games from ESPN");
        }
        return;
    }
    ui.out.body = Some((a, sports_body_height(st, list)));
}

fn sports_body(ui: &mut Ui, mut a: Rect) {
    if ui.st.widget_settings.as_deref() == Some("sports") {
        sports_settings_body(ui, a);
        return;
    }
    let (st, c) = (ui.st, ui.c);
    let list = sports_games_list(st);
    let total = list.len();
    for g in list {
        let expanded = sports_is_expanded(st, g, total);
        let key = sports_game_key(g);
        let away_col = team_color(&g.away_color, &g.league, &g.away, c.accent);
        let home_col = team_color(&g.home_color, &g.league, &g.home, c.accent);
        let away_key = format!("sport:{}:{}", g.league, g.away);
        let home_key = format!("sport:{}:{}", g.league, g.home);
        let a_num: i32 = g.away_score.parse().unwrap_or(0);
        let h_num: i32 = g.home_score.parse().unwrap_or(0);
        let show_score = g.live || g.final_game;
        let away_win = show_score && a_num > h_num;
        let home_win = show_score && h_num > a_num;

        if !expanded {
            // Sleek compact game pill — click to expand into the 3D Spatial Stadium Card!
            let r = a.cut_top(58.0).inset(0.0, 3.0);
            let bg = if c.dark { soul_core::color::rgb(0x0c0f16).alpha(0.84) } else { c.card };
            ui.p.fill(r, 15.0, bg);
            ui.p.fill(rect(r.x + 1.0, r.y + 10.0, 3.0, r.h - 20.0), 1.5, away_col);
            ui.p.fill(rect(r.right() - 4.0, r.y + 10.0, 3.0, r.h - 20.0), 1.5, home_col);
            ui.p.stroke(r, 15.0, 1.0, soul_core::color::rgb(0xffffff).alpha(0.10));
            ui.spot(r, &g.matchup, 15.0, Act::SportsExpand(key));

            let mut q = r.inset(12.0, 7.0);
            let ll = q.cut_left(30.0).center(30.0, 30.0);
            ui.p.fill(ll, 15.0, away_col.alpha(0.22));
            if let Some(bmp) = ui.st.icon(&away_key) {
                ui.p.image(&bmp, ll.inset(3.0, 3.0), 0.0, 1.0);
            } else {
                ui.center(&g.away, ll, 9.5, 700, c.text);
            }
            let rl = q.cut_right(30.0).center(30.0, 30.0);
            ui.p.fill(rl, 15.0, home_col.alpha(0.22));
            if let Some(bmp) = ui.st.icon(&home_key) {
                ui.p.image(&bmp, rl.inset(3.0, 3.0), 0.0, 1.0);
            } else {
                ui.center(&g.home, rl, 9.5, 700, c.text);
            }
            let mid = q.inset(10.0, 0.0);
            if show_score {
                ui.text(&g.away, rect(mid.x, mid.y + 2.0, 52.0, 18.0), 13.0, 700, if home_win { c.dim } else { c.text });
                ui.text(&g.away_record, rect(mid.x, mid.y + 19.0, 52.0, 13.0), 9.5, 500, c.faint);
                ui.right(&g.home, rect(mid.right() - 52.0, mid.y + 2.0, 52.0, 18.0), 13.0, 700, if away_win { c.dim } else { c.text });
                ui.right(&g.home_record, rect(mid.right() - 52.0, mid.y + 19.0, 52.0, 13.0), 9.5, 500, c.faint);
                let score = format!("{}  –  {}", g.away_score, g.home_score);
                ui.center(&score, rect(mid.cx() - 56.0, mid.y, 112.0, 21.0), 16.0, 700, c.text);
                let st_col = if g.live { c.bad } else { c.dim };
                ui.center(&g.status, rect(mid.cx() - 72.0, mid.y + 21.0, 144.0, 14.0), 9.5, 650, st_col);
            } else {
                ui.text(&g.away, rect(mid.x, mid.y + 8.0, 64.0, 18.0), 13.0, 700, c.text);
                ui.right(&g.home, rect(mid.right() - 64.0, mid.y + 8.0, 64.0, 18.0), 13.0, 700, c.text);
                ui.center(&g.status, rect(mid.cx() - 72.0, mid.y + 8.0, 144.0, 18.0), 10.5, 600, c.dim);
            }
            continue;
        }

        // Expanded Spatial 3D Stadium Card!
        let has_lines = !g.away_lines.is_empty() && g.away_lines.len() == g.home_lines.len();
        let card_h = if has_lines { 296.0 } else { 236.0 };
        let r = a.cut_top(card_h).inset(0.0, 4.0);
        let midnight = if c.dark { soul_core::color::rgb(0x0c0f16).alpha(0.88) } else { c.card };
        let chip_bg = if c.dark { soul_core::color::rgb(0x000000).alpha(0.36) } else { c.text.alpha(0.09) };

        ui.p.fill(r, 18.0, midnight);
        ui.p.fill_gradient(
            r,
            18.0,
            &[
                (0.0, away_col.alpha(if c.dark { 0.34 } else { 0.20 })),
                (0.46, midnight.alpha(0.08)),
                (0.54, midnight.alpha(0.08)),
                (1.0, home_col.alpha(if c.dark { 0.34 } else { 0.20 })),
            ],
            true,
        );

        ui.p.clip(r);
        if let Some(bmp) = ui.st.icon(&away_key) {
            ui.p.image(&bmp, rect(r.x - 26.0, r.y + 8.0, 118.0, 118.0), 0.0, 0.10);
        }
        if let Some(bmp) = ui.st.icon(&home_key) {
            ui.p.image(&bmp, rect(r.right() - 92.0, r.y + 8.0, 118.0, 118.0), 0.0, 0.10);
        }
        ui.p.unclip();

        ui.p.stroke(r, 18.0, 1.0, soul_core::color::rgb(0xffffff).alpha(0.14));

        let mut q = r.inset(16.0, 12.0);

        // Top broadcast strip: LEAGUE + LIVE/FINAL on left, Box Score button + network chip on right!
        let mut top = q.cut_top(22.0);
        let box_lbl = "Box Score ↗";
        let box_w = ui.p.measure(box_lbl, 10.0, 700) + 16.0;
        let box_r = top.cut_right(box_w).center(box_w, 20.0);
        ui.p.fill(box_r, 10.0, c.accent.alpha(0.24));
        ui.p.stroke(box_r, 10.0, 1.0, c.accent.alpha(0.55));
        ui.center(box_lbl, box_r, 10.0, 700, c.text);
        ui.spot(box_r, "Open ESPN Box Score", 10.0, Act::Url(g.url.clone()));

        if !g.broadcast.is_empty() {
            top.cut_right(6.0);
            let bw = ui.p.measure(&g.broadcast, 10.0, 700) + 14.0;
            let br = top.cut_right(bw).center(bw, 18.0);
            ui.p.fill(br, 9.0, chip_bg);
            ui.center(&g.broadcast, br, 10.0, 700, c.dim);
        }

        // Clicking header area (outside Box Score button) collapses when browsing multiple games.
        if total > 1 {
            ui.spot(top, "Collapse", 10.0, Act::SportsExpand(key));
        }
        let lw = ui.p.measure(&g.league, 9.5, 700) + 12.0;
        let lr = top.cut_left(lw).center(lw, 18.0);
        ui.p.fill(lr, 9.0, chip_bg);
        ui.center(&g.league, lr, 9.5, 700, c.text);
        top.cut_left(7.0);
        if g.live {
            let sw = ui.p.measure(&g.status, 10.0, 700) + 22.0;
            let sr = top.cut_left(sw).center(sw, 18.0);
            ui.p.fill(sr, 9.0, c.bad.alpha(0.24));
            ui.p.circle(sr.x + 8.0, sr.cy(), 3.2, c.bad);
            ui.text(&g.status, rect(sr.x + 15.0, sr.y, sr.w - 18.0, sr.h), 10.0, 700, c.bad);
        } else {
            ui.text(&g.status.to_uppercase(), top, 10.5, 700, c.dim);
        }

        q.cut_top(6.0);

        // Hero scoreboard (click either team logo to ★ follow/unfollow!).
        let mut mid = q.cut_top(50.0);
        let favs = soul_core::feeds::parse_sports_teams(&st.cfg.feeds.sports_teams);
        let league_lc = g.league.to_ascii_lowercase();
        let away_fav = favs.iter().any(|(l, t)| l == &league_lc && t.eq_ignore_ascii_case(&g.away));
        let home_fav = favs.iter().any(|(l, t)| l == &league_lc && t.eq_ignore_ascii_case(&g.home));
        let draw_logo = |ui: &mut Ui, key: &str, abbr: &str, col: soul_core::color::Color, br: Rect, winner: bool, fav: bool| {
            ui.p.fill(br, br.w / 2.0, col.alpha(if winner { 0.34 } else { 0.18 }));
            ui.p.stroke(br, br.w / 2.0, if winner { 1.5 } else { 1.0 }, col.alpha(if winner { 0.85 } else { 0.40 }));
            if let Some(bmp) = ui.st.icon(key) {
                ui.p.image(&bmp, br.inset(5.0, 5.0), 0.0, 1.0);
            } else {
                ui.center(abbr, br, 11.0, 700, c.text);
            }
            if fav {
                let badge = rect(br.right() - 12.0, br.y - 2.0, 14.0, 14.0);
                ui.p.fill(badge, 7.0, soul_core::color::rgb(0xfacc15));
                ui.center("★", badge, 9.0, 700, soul_core::color::rgb(0x101014));
            }
            let tip = if fav { format!("Unfollow {abbr}") } else { format!("Follow {abbr}") };
            ui.spot(br, &tip, br.w / 2.0, Act::ToggleSportsTeam(format!("{league_lc}:{abbr}")));
        };

        let left_logo = mid.cut_left(44.0).center(44.0, 44.0);
        draw_logo(ui, &away_key, &g.away, away_col, left_logo, away_win, away_fav);
        let right_logo = mid.cut_right(44.0).center(44.0, 44.0);
        draw_logo(ui, &home_key, &g.home, home_col, right_logo, home_win, home_fav);

        let center = mid.inset(10.0, 0.0);
        if show_score {
            let score_w = 118.0;
            let sb = rect(center.cx() - score_w / 2.0, center.y, score_w, center.h);
            ui.right(&g.away_score, rect(sb.x, sb.y - 2.0, 46.0, 38.0), 29.0, 700, if home_win { c.dim } else { c.text });
            ui.center("–", rect(sb.cx() - 10.0, sb.y + 4.0, 20.0, 28.0), 18.0, 500, c.faint);
            ui.text(&g.home_score, rect(sb.right() - 46.0, sb.y - 2.0, 46.0, 38.0), 29.0, 700, if away_win { c.dim } else { c.text });
            if away_win {
                ui.p.fill(rect(sb.x + 14.0, sb.y + 39.0, 28.0, 3.0), 1.5, away_col);
            } else if home_win {
                ui.p.fill(rect(sb.right() - 42.0, sb.y + 39.0, 28.0, 3.0), 1.5, home_col);
            }
            let aw = (sb.x - center.x - 6.0).max(36.0);
            ui.text(&g.away, rect(center.x, center.y + 7.0, aw, 19.0), 15.0, 700, if home_win { c.dim } else { c.text });
            if !g.away_record.is_empty() {
                ui.text(&g.away_record, rect(center.x, center.y + 26.0, aw, 14.0), 10.5, 500, c.faint);
            }
            let hx = sb.right() + 6.0;
            let hw = (center.right() - hx).max(36.0);
            ui.right(&g.home, rect(hx, center.y + 7.0, hw, 19.0), 15.0, 700, if away_win { c.dim } else { c.text });
            if !g.home_record.is_empty() {
                ui.right(&g.home_record, rect(hx, center.y + 26.0, hw, 14.0), 10.5, 500, c.faint);
            }
        } else {
            ui.text(&g.away, rect(center.x, center.y + 7.0, 92.0, 19.0), 15.0, 700, c.text);
            ui.text(&g.away_record, rect(center.x, center.y + 26.0, 92.0, 14.0), 10.5, 500, c.faint);
            ui.center("AT", rect(center.cx() - 18.0, center.y, 36.0, center.h), 12.0, 700, c.faint);
            ui.right(&g.home, rect(center.right() - 92.0, center.y + 7.0, 92.0, 19.0), 15.0, 700, c.text);
            ui.right(&g.home_record, rect(center.right() - 92.0, center.y + 26.0, 92.0, 14.0), 10.5, 500, c.faint);
        }

        // Spatial 3D Perspective Stadium Field!
        q.cut_top(4.0);
        let away_share = if let Some(hp) = g.home_win_prob {
            1.0 - hp
        } else if show_score {
            let total = (a_num + h_num).max(1) as f32;
            a_num as f32 / total
        } else {
            0.5
        };
        let arena_r = q.cut_top(92.0);
        draw_spatial_3d_arena(ui, arena_r, g, away_col, home_col, away_share);

        // Quarter Momentum Flow.
        if has_lines {
            q.cut_top(6.0);
            let mom_r = q.cut_top(54.0);
            ui.p.fill(mom_r, 10.0, chip_bg);
            let b = mom_r.inset(10.0, 5.0);
            let n = g.away_lines.len().min(5);
            let team_w = 34.0;
            let col_w = ((b.w - team_w) / n as f32).floor();
            let max_pts = g
                .away_lines
                .iter()
                .chain(g.home_lines.iter())
                .filter_map(|s| s.parse::<f32>().ok())
                .fold(7.0f32, f32::max);

            ui.p.circle(b.x + 3.0, b.y + 19.0, 2.8, away_col);
            ui.text(&g.away, rect(b.x + 9.0, b.y + 12.0, team_w - 9.0, 14.0), 9.5, 700, c.dim);
            ui.p.circle(b.x + 3.0, b.y + 36.0, 2.8, home_col);
            ui.text(&g.home, rect(b.x + 9.0, b.y + 29.0, team_w - 9.0, 14.0), 9.5, 700, c.dim);

            for i in 0..n {
                let cx = b.x + team_w + i as f32 * col_w;
                let qlbl = if g.league == "MLB" {
                    format!("I{}", i + 1)
                } else if g.league == "NHL" && i < 3 {
                    format!("P{}", i + 1)
                } else if i < 4 {
                    format!("Q{}", i + 1)
                } else {
                    "OT".into()
                };
                ui.center(&qlbl, rect(cx, b.y - 1.0, col_w, 12.0), 9.0, 700, c.faint);

                let av: f32 = g.away_lines[i].parse().unwrap_or(0.0);
                let hv: f32 = g.home_lines[i].parse().unwrap_or(0.0);
                let bar_max = (col_w - 30.0).max(12.0);
                let abw = if av > 0.0 { (bar_max * (av / max_pts)).max(4.0) } else { 0.0 };
                let hbw = if hv > 0.0 { (bar_max * (hv / max_pts)).max(4.0) } else { 0.0 };

                ui.text(&g.away_lines[i], rect(cx + 4.0, b.y + 12.0, 18.0, 14.0), 10.0, 650, if av > hv { c.text } else { c.dim });
                if abw > 0.0 {
                    ui.p.fill(rect(cx + 22.0, b.y + 16.0, abw, 6.0), 3.0, away_col.alpha(if av >= hv { 0.95 } else { 0.55 }));
                }
                ui.text(&g.home_lines[i], rect(cx + 4.0, b.y + 29.0, 18.0, 14.0), 10.0, 650, if hv > av { c.text } else { c.dim });
                if hbw > 0.0 {
                    ui.p.fill(rect(cx + 22.0, b.y + 33.0, hbw, 6.0), 3.0, home_col.alpha(if hv >= av { 0.95 } else { 0.55 }));
                }
            }
        }

        // Drive summary + venue footer.
        q.cut_top(6.0);
        let foot = rect(q.x, q.y, q.w, 18.0);
        let left_txt = if !g.situation.is_empty() {
            g.situation.as_str()
        } else if !g.drive_summary.is_empty() {
            g.drive_summary.as_str()
        } else {
            g.venue.as_str()
        };
        let show_venue_right = !g.venue.is_empty() && left_txt != g.venue;
        if show_venue_right {
            let vw = (ui.p.measure(&g.venue, 10.5, 500) + 8.0).min(130.0);
            ui.right(&g.venue, rect(foot.right() - vw, foot.y, vw, foot.h), 10.5, 500, c.faint);
            ui.text(left_txt, rect(foot.x, foot.y, (foot.w - vw - 8.0).max(60.0), foot.h), 10.5, 600, if g.live { c.text } else { c.dim });
        } else if !left_txt.is_empty() {
            ui.text(left_txt, foot, 11.0, 500, if g.live { c.text } else { c.dim });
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
    if *w == What::Widget(Island::Sports) {
        sports_body(ui, a);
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
