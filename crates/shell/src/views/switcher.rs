//! Alt+Tab: Oriel-style dark card strip with crisp white active frame, live previews, and filter bar.
use crate::state::*;
use crate::ui::*;
use soul_core::i18n::tr;
use soul_core::rect;

const PAD: f32 = 16.0;
const TOP: f32 = 22.0;
const FOOT: f32 = 44.0;
const CHROME: f32 = TOP + FOOT;
const BAR: f32 = 34.0;

/// Columns and tile size for `n` windows on this screen.
/// Prefers a single horizontal strip up to 5 windows (Oriel-style) before wrapping.
fn grid(n: usize, ctx: Ctx) -> (usize, f32, f32) {
    let n = n.max(1);
    let room = (ctx.w * 0.90 - 2.0 * PAD, ctx.h * 0.78 - 2.0 * PAD - BAR);
    let max_cols = n.min(12);
    let tile = |cols: usize| (room.0 / cols as f32).min(300.0).min((room.1 / n.div_ceil(cols) as f32 - CHROME).max(32.0) * 1.6);
    if n <= 5 && tile(n) >= 170.0 {
        let w = tile(n);
        return (n, w, w / 1.6 + CHROME);
    }
    let most = (1..=max_cols).map(tile).fold(0.0, f32::max);
    let shape = |cols: usize| {
        let rows = n.div_ceil(cols);
        let wide = cols as f32 * most / (rows as f32 * (most / 1.6 + CHROME));
        (wide / 2.6).ln().abs() + 0.25 * (cols * rows - n) as f32
    };
    let cols = (1..=max_cols).filter(|c| tile(*c) > most - 0.5).min_by(|a, b| shape(*a).total_cmp(&shape(*b))).unwrap_or(1);
    (cols, most, most / 1.6 + CHROME)
}

pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    let n = st.switch.len();
    if n == 0 {
        return (480.0, 140.0 + BAR);
    }
    let (cols, w, h) = grid(n, ctx);
    ((cols as f32 * w + 2.0 * PAD).max(480.0), n.div_ceil(cols) as f32 * h + 2.0 * PAD + BAR)
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let full = ui.p.area();
    // Theme-native Oriel glass tray: adapts cleanly to Dark, Light, Material presets & accent.
    let sel_fill = c.accent.alpha(if c.dark { 0.14 } else { 0.12 });
    let sel_border = if c.dark { c.accent.mix(c.text, 0.55) } else { c.accent };

    let mut a = full.inset(PAD, PAD);
    let mut bar = a.cut_bottom(BAR);
    a.cut_bottom(6.0);

    if st.switch.is_empty() {
        ui.empty(a, g::WINDOW, tr("No windows"), if st.draft(Field::Filter).is_empty() { "" } else { tr("Nothing matches") });
    } else {
        let (cols, w, h) = grid(st.switch.len(), ui.ctx);
        let left = a.cx() - cols as f32 * w / 2.0;
        for (i, hwnd) in st.switch.iter().enumerate() {
            let Some(win) = st.wins.iter().find(|x| x.hwnd == *hwnd) else { continue };
            let id = st.owner.get(hwnd).cloned().unwrap_or_default();
            let app_name = st.app_name(&id);
            let r = rect(left + (i % cols) as f32 * w, a.y + (i / cols) as f32 * h, w, h).inset(6.0, 4.0);
            let on = i == st.selected;
            if on {
                ui.p.fill(r, 14.0, sel_fill);
                ui.p.stroke(r.inset(1.0, 1.0), 13.0, 2.0, sel_border);
            } else {
                ui.p.fill(r, 14.0, c.card);
            }
            let s = ui.spot(r, &win.title, 14.0, Act::Window(*hwnd));
            s.role = Role::Radio(on);
            s.glow = None;

            // Top micro-strip inside card: number badge + pin indicator left, close × right.
            let top = rect(r.x + 8.0, r.y + 4.0, r.w - 16.0, TOP - 4.0);
            if i < 9 {
                let badge = rect(top.x, top.cy() - 9.0, 18.0, 18.0);
                ui.p.fill(badge, 5.0, if on { c.accent } else { c.track });
                ui.center(&(i + 1).to_string(), badge, 10.5, 600, if on { c.on_accent } else { c.dim });
            }
            if win.topmost {
                let pin_r = rect(top.x + 22.0, top.cy() - 9.0, 18.0, 18.0);
                ui.p.icon(g::PIN, pin_r, 10.5, c.accent);
            }
            let close_r = rect(top.right() - 20.0, top.cy() - 10.0, 20.0, 20.0);
            if on {
                ui.p.circle(close_r.cx(), close_r.cy(), 9.0, c.track);
            }
            ui.spot(close_r, tr("Close"), 10.0, Act::CloseWindow(*hwnd));
            ui.p.icon(g::CLOSE, close_r, 9.0, if on { c.text } else { c.dim });

            // Live window preview (draw centered icon underneath as fallback if DWM has no cached surface).
            let shot = rect(r.x + 8.0, r.y + TOP + 2.0, r.w - 16.0, r.h - TOP - FOOT - 4.0);
            ui.p.fill(shot, 9.0, c.well);
            let icon_box = shot.center(46.0, 46.0);
            ui.p.circle(icon_box.cx(), icon_box.cy(), 27.0, c.track.alpha(0.5));
            ui.picture(&IconRef::App(id.clone()), icon_box);
            ui.out.thumbs.push((*hwnd, shot));

            // Footer below preview: app icon + bold title + dimmed app name.
            let mut foot = rect(r.x + 10.0, r.bottom() - FOOT + 4.0, r.w - 20.0, FOOT - 8.0);
            ui.picture(&IconRef::App(id), foot.cut_left(24.0).center(22.0, 22.0));
            foot.cut_left(9.0);
            ui.text(&win.title, rect(foot.x, foot.y + 1.0, foot.w, 18.0), 12.5, 600, if on { c.text } else { c.dim });
            let sub = if win.minimized { format!("{app_name} · {}", tr("minimized")) } else { app_name };
            ui.text(&sub, rect(foot.x, foot.y + 19.0, foot.w, 16.0), 11.0, 400, c.faint);
        }
    }

    // Bottom bar: search prompt on left, keyboard legend on right.
    bar.cut_top(4.0);
    let hints: &[(&str, &str)] = &[("~", tr("same app")), ("P", tr("pin")), ("M", tr("minimize")), ("Del", tr("close")), ("Esc", tr("cancel"))];
    let mut hx = bar.right();
    for (key, lbl) in hints.iter().rev() {
        let lw = ui.p.measure(lbl, 11.0, 400) + 6.0;
        let kw = ui.p.measure(key, 10.5, 600) + 12.0;
        hx -= lw;
        ui.text(lbl, rect(hx + 3.0, bar.y, lw, bar.h), 11.0, 400, c.faint);
        hx -= kw + 2.0;
        let cap = rect(hx, bar.cy() - 10.0, kw, 20.0);
        ui.p.fill(cap, 5.0, c.track);
        ui.center(key, cap, 10.5, 600, c.dim);
        hx -= 9.0;
    }
    let mut left_bar = rect(bar.x, bar.y, (hx - bar.x - 12.0).max(120.0), bar.h);
    ui.p.icon(g::SEARCH, left_bar.cut_left(22.0), 12.5, c.faint);
    left_bar.cut_left(4.0);
    if let Some(app_id) = &st.switch_app {
        let tag = format!("{}: {}", tr("App"), st.app_name(app_id));
        let tw = ui.p.measure(&tag, 11.0, 600) + 14.0;
        let pill = rect(left_bar.x, left_bar.cy() - 10.0, tw, 20.0);
        ui.p.fill(pill, 6.0, c.accent.alpha(0.22));
        ui.center(&tag, pill, 11.0, 600, c.accent);
        left_bar.cut_left(tw + 8.0);
    }
    if st.draft(Field::Filter).is_empty() {
        ui.text(tr("Type to find a window"), left_bar, 12.0, 400, c.faint);
    } else {
        ui.edit(left_bar, Field::Filter, "", 12.5);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn any_number_of_windows_fits_the_screen() {
        for (w, h) in [(1920.0, 1080.0), (1366.0, 768.0), (1080.0, 1920.0), (2560.0, 1440.0)] {
            let ctx = Ctx { apps: 0, monitor: 0, w, h };
            for n in 1..60 {
                let (cols, tw, th) = grid(n, ctx);
                assert!(cols as f32 * tw + 2.0 * PAD <= w && n.div_ceil(cols) as f32 * th + 2.0 * PAD + BAR <= h * 0.85, "{n} on {w}x{h}");
                assert!(tw > 40.0, "{n} on {w}x{h}: {tw}");
            }
        }
    }

    #[test]
    fn single_row_for_small_sets() {
        let ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 };
        let cols = |n| grid(n, ctx).0;
        assert_eq!((cols(1), cols(2), cols(3), cols(4), cols(5)), (1, 2, 3, 4, 5));
    }
}
