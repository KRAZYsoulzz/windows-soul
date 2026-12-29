//! Where the islands of one screen go.
use crate::state::State;
use crate::ui::Ctx;
use crate::views::bar;
use soul_compose::painter::Shared;
use soul_core::config::{Edge, Island};
use soul_core::layout::{fit_apps, grow, row, Item, Placed};
use soul_core::{rect, Rect};
use std::cmp::Ordering;

pub const GAP: f32 = 8.0;
pub const MARGIN: f32 = 8.0;
/// The strip kept free for the horizontal bar.
pub const STRIP: f32 = bar::PILL_H + MARGIN * 2.0 - 4.0;
/// The strip kept free for the bar on `edge`.
pub fn strip(edge: Edge) -> f32 {
    if edge.vertical() {
        bar::V_W + MARGIN * 2.0 - 4.0
    } else {
        STRIP
    }
}

/// Places in units of the interface, on a screen of `w`×`h` such units. Fills in `ctx.apps`.
/// `grown`: an island that has turned into a panel of that size; the others make room for it.
pub fn islands(st: &State, sh: &Shared, ctx: &mut Ctx, grown: Option<(Island, (f32, f32))>) -> Vec<(Island, Rect)> {
    let mut order_buf = st.cfg.bar.order.clone();
    // Auto-show individual Messenger Chat Head bubbles right beside the pill whenever threads are synced.
    if !st.visible_chat_threads().is_empty() && !order_buf.contains(&Island::Card("chat")) {
        let at = order_buf.iter().position(|i| *i == Island::Pill).map_or(order_buf.len(), |p| (p + 1).min(order_buf.len()));
        order_buf.insert(at, Island::Card("chat"));
    }
    let order = &order_buf;
    let mid = order.iter().position(|i| *i == Island::Pill).unwrap_or(0);
    let edge = st.cfg.bar.edge;
    let n = st.tasks_for(ctx.monitor).len();

    if edge.vertical() {
        let mut items: Vec<_> = order.iter().map(|i| Item { kind: *i, w: if *i == Island::Apps { 0.0 } else { bar::size(st, sh, *ctx, *i).1 } }).collect();
        // The apps take what the others leave along the vertical column.
        loop {
            let others: f32 = items.iter().filter(|i| i.kind != Island::Apps).map(|i| i.w + GAP).sum();
            let (least, room) = (10.0 + bar::SLOT, ctx.h - MARGIN * 2.0 - others);
            ctx.apps = fit_apps(n, bar::SLOT, least, room);
            if ctx.apps >= n.min(4) && room >= least {
                break;
            }
            let far = |i: &Item<Island>| order.iter().position(|o| *o == i.kind).unwrap_or(mid).abs_diff(mid);
            let Some(out) = items.iter().filter(|i| !i.kind.fixed()).max_by_key(|i| far(i)).map(|i| i.kind) else { break };
            items.retain(|i| i.kind != out);
        }
        for i in items.iter_mut().filter(|i| i.kind == Island::Apps) {
            i.w = bar::size(st, sh, *ctx, Island::Apps).1;
        }
        let mut placed = row(&items, ctx.h, GAP);
        if let Some((i, s)) = grown {
            let at = order.iter().position(|o| *o == i).unwrap_or(mid);
            let hold = match at.cmp(&mid) {
                Ordering::Less => 1.0,
                Ordering::Equal => 0.5,
                Ordering::Greater => 0.0,
            };
            placed = grow(&placed, i, s.1, hold, ctx.h, GAP, MARGIN);
        }
        let left = edge == Edge::Left;
        let place = |p: Placed<Island>| {
            let w = match grown {
                Some((i, s)) if i == p.kind => s.0.min((ctx.w - MARGIN * 2.0).max(bar::V_W)),
                _ => bar::size(st, sh, *ctx, p.kind).0,
            };
            let h = p.w.min((ctx.h - MARGIN * 2.0).max(1.0));
            let x = if left { MARGIN } else { (ctx.w - MARGIN - w).max(MARGIN) };
            let y = p.x.clamp(MARGIN, (ctx.h - MARGIN - h).max(MARGIN));
            (p.kind, rect(x, y, w, h))
        };
        return placed.into_iter().map(place).collect();
    }

    let mut items: Vec<_> = order.iter().map(|i| Item { kind: *i, w: if *i == Island::Apps { 0.0 } else { bar::size(st, sh, *ctx, *i).0 } }).collect();
    // The apps take what the others leave.
    loop {
        let others: f32 = items.iter().filter(|i| i.kind != Island::Apps).map(|i| i.w + GAP).sum();
        let (least, room) = (10.0 + bar::SLOT, ctx.w - MARGIN * 2.0 - others);
        ctx.apps = fit_apps(n, bar::SLOT, least, room);
        if ctx.apps >= n.min(4) && room >= least {
            break;
        }
        // Too tight: apps matter more than the widgets, and those furthest from the pill go first.
        let far = |i: &Item<Island>| order.iter().position(|o| *o == i.kind).unwrap_or(mid).abs_diff(mid);
        let Some(out) = items.iter().filter(|i| !i.kind.fixed()).max_by_key(|i| far(i)).map(|i| i.kind) else { break };
        items.retain(|i| i.kind != out);
    }
    for i in items.iter_mut().filter(|i| i.kind == Island::Apps) {
        i.w = bar::size(st, sh, *ctx, Island::Apps).0;
    }
    let mut placed = row(&items, ctx.w, GAP);
    if let Some((i, s)) = grown {
        // A panel stays over its island, and one from the side opens away from the pill.
        let at = order.iter().position(|o| *o == i).unwrap_or(mid);
        let hold = match at.cmp(&mid) {
            Ordering::Less => 1.0,
            Ordering::Equal => 0.5,
            Ordering::Greater => 0.0,
        };
        placed = grow(&placed, i, s.0, hold, ctx.w, GAP, MARGIN);
    }
    let bottom = edge == Edge::Bottom;
    let line = if bottom { ctx.h - MARGIN - bar::PILL_H / 2.0 } else { MARGIN + bar::PILL_H / 2.0 };
    let place = |p: Placed<Island>| {
        let rest = if p.kind == Island::Pill { bar::PILL_H } else { bar::H };
        let h = match grown {
            Some((i, s)) if i == p.kind => s.1,
            _ if p.kind == Island::Pill => bar::size(st, sh, *ctx, Island::Pill).1,
            _ => bar::H,
        };
        // Panels grow away from the edge.
        (p.kind, rect(p.x, if bottom { line + rest / 2.0 - h } else { line - rest / 2.0 }, p.w, h))
    };
    placed.into_iter().map(place).collect()
}

/// A panel of size `s` that floats next to `from`, away from the edge.
pub fn above(st: &State, ctx: Ctx, from: Rect, s: (f32, f32), gap: f32) -> Rect {
    let w = s.0.min((ctx.w - MARGIN * 2.0).max(1.0));
    let h = s.1.min((ctx.h - MARGIN * 2.0).max(1.0));
    match st.cfg.bar.edge {
        Edge::Bottom | Edge::Top => {
            let x = (from.cx() - w / 2.0).clamp(MARGIN, (ctx.w - w - MARGIN).max(MARGIN));
            let bottom = ctx.h - MARGIN - bar::PILL_H;
            let y = if st.cfg.bar.edge == Edge::Bottom { from.y.min(bottom + 3.0) - gap - h } else { from.bottom().max(MARGIN + bar::PILL_H - 3.0) + gap };
            rect(x, y.clamp(MARGIN, (ctx.h - h - MARGIN).max(MARGIN)), w, h)
        }
        Edge::Left => {
            let x = from.right().max(MARGIN + bar::V_W - 3.0) + gap;
            let y = from.cy() - h / 2.0;
            rect(x.clamp(MARGIN, (ctx.w - w - MARGIN).max(MARGIN)), y.clamp(MARGIN, (ctx.h - h - MARGIN).max(MARGIN)), w, h)
        }
        Edge::Right => {
            let right = ctx.w - MARGIN - bar::V_W;
            let x = from.x.min(right + 3.0) - gap - w;
            let y = from.cy() - h / 2.0;
            rect(x.clamp(MARGIN, (ctx.w - w - MARGIN).max(MARGIN)), y.clamp(MARGIN, (ctx.h - h - MARGIN).max(MARGIN)), w, h)
        }
    }
}
/// A menu at a point: beside the pointer, or next to the bar, never off the screen.
pub fn at(st: &State, ctx: Ctx, x: f32, y: f32, s: (f32, f32)) -> Rect {
    let w = s.0.min((ctx.w - MARGIN * 2.0).max(1.0));
    let h = s.1.min((ctx.h - MARGIN * 2.0).max(1.0));
    let st_strip = strip(st.cfg.bar.edge);
    match st.cfg.bar.edge {
        Edge::Bottom if y > ctx.h - st_strip => return above(st, ctx, rect(x, ctx.h - st_strip, 0.0, 0.0), (w, h), 4.0),
        Edge::Top if y < st_strip => return above(st, ctx, rect(x, st_strip, 0.0, 0.0), (w, h), 4.0),
        Edge::Left if x < st_strip => return above(st, ctx, rect(st_strip, y, 0.0, 0.0), (w, h), 4.0),
        Edge::Right if x > ctx.w - st_strip => return above(st, ctx, rect(ctx.w - st_strip, y, 0.0, 0.0), (w, h), 4.0),
        _ => {}
    }
    let left = if x + w > ctx.w - MARGIN { x - w } else { x };
    let top = if y + h > ctx.h - MARGIN { y - h } else { y };
    rect(left.clamp(MARGIN, (ctx.w - w - MARGIN).max(MARGIN)), top.clamp(MARGIN, (ctx.h - h - MARGIN).max(MARGIN)), w, h)
}
pub fn middle(ctx: Ctx, s: (f32, f32)) -> Rect {
    rect(((ctx.w - s.0) / 2.0).round(), ((ctx.h - s.1) / 2.0 - 12.0).max(MARGIN).round(), s.0, s.1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use soul_compose::Gfx;
    fn screen(w: f32, h: f32) -> (Ctx, State) {
        let look = soul_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, polish: false };
        (Ctx { apps: 0, monitor: 0, w, h }, State::new(Default::default(), look))
    }
    fn shared() -> Shared {
        Gfx::fonts().unwrap()
    }
    #[test]
    fn neighbours_make_room_for_an_open_panel() {
        let sh = shared();
        for (w, h) in [(1920.0, 1080.0), (2560.0, 1440.0), (1366.0, 768.0), (1080.0, 1920.0)] {
            for grown in [None, Some((Island::Pill, (456.0, 700.0))), Some((Island::Status, (384.0, 500.0)))] {
                let (mut ctx, st) = screen(w, h);
                let v = islands(&st, &sh, &mut ctx, grown);
                assert!(v.iter().any(|i| i.0 == Island::Pill));
                if let Some((i, s)) = grown {
                    let r = v.iter().find(|x| x.0 == i).unwrap().1;
                    assert_eq!((r.w, r.h), s);
                }
                for (i, r) in &v {
                    assert!(r.x >= 0.0 && r.right() <= w && r.y >= 0.0 && r.bottom() <= h, "{i:?} {r:?} on {w}x{h}");
                }
            }
        }
    }
    #[test]
    fn a_full_bar_gives_up_widgets_before_apps() {
        let sh = shared();
        let mut st = screen(0.0, 0.0).1;
        st.cfg.bar.order = Island::ALL.to_vec();
        for w in [1920.0, 1366.0, 1080.0, 800.0] {
            let mut ctx = screen(w, 900.0).0;
            let v = islands(&st, &sh, &mut ctx, None);
            for must in [Island::Pill, Island::Status, Island::Apps] {
                assert!(v.iter().any(|i| i.0 == must), "{must:?} on {w}");
            }
            let (first, last) = (v[0].1, v[v.len() - 1].1);
            assert!(first.x >= MARGIN && (first.x - (w - last.right())).abs() <= 1.0, "{first:?} {last:?} on {w}");
        }
    }
    #[test]
    fn panels_and_menus_stay_on_the_screen() {
        let (ctx, st) = screen(1366.0, 768.0);
        for x in [0.0, 700.0, 1366.0] {
            let r = above(&st, ctx, rect(x, 720.0, 40.0, 40.0), (400.0, 600.0), 10.0);
            assert!(r.x >= MARGIN && r.right() <= ctx.w - MARGIN && r.y >= MARGIN && r.bottom() < 720.0);
            let r = at(&st, ctx, x, 767.0, (200.0, 300.0));
            assert!(r.x >= MARGIN && r.right() <= ctx.w - MARGIN && r.bottom() <= ctx.h);
        }
    }
    #[test]
    fn vertical_edges_stack_islands_and_open_panels_inward() {
        let sh = shared();
        for edge in [Edge::Left, Edge::Right] {
            let (mut ctx, mut st) = screen(1920.0, 1080.0);
            st.cfg.bar.edge = edge;
            let v = islands(&st, &sh, &mut ctx, None);
            assert!(v.iter().any(|i| i.0 == Island::Pill));
            assert!(v.iter().any(|i| i.0 == Island::Status));
            // Stacked vertically along the chosen edge without overlapping.
            for pair in v.windows(2) {
                assert!(pair[0].1.bottom() <= pair[1].1.y + 0.5, "{edge:?} overlap: {:?} {:?}", pair[0], pair[1]);
            }
            for (i, r) in &v {
                assert!(r.x >= 0.0 && r.right() <= ctx.w && r.y >= 0.0 && r.bottom() <= ctx.h, "{edge:?} {i:?} {r:?}");
                if edge == Edge::Left {
                    assert!(r.x <= MARGIN + 2.0, "expected left edge: {r:?}");
                } else {
                    assert!(r.right() >= ctx.w - MARGIN - 2.0, "expected right edge: {r:?}");
                }
            }
            let anchor = v[0].1;
            let pop = above(&st, ctx, anchor, (420.0, 520.0), 10.0);
            assert!(pop.x >= MARGIN && pop.right() <= ctx.w - MARGIN && pop.y >= MARGIN && pop.bottom() <= ctx.h - MARGIN, "{edge:?} pop {pop:?}");
            if edge == Edge::Left {
                assert!(pop.x >= anchor.right(), "left edge panel should open right: {pop:?} vs {anchor:?}");
            } else {
                assert!(pop.right() <= anchor.x, "right edge panel should open left: {pop:?} vs {anchor:?}");
            }
            let edge_x = if edge == Edge::Left { 4.0 } else { ctx.w - 4.0 };
            let menu = at(&st, ctx, edge_x, 540.0, (220.0, 260.0));
            assert!(menu.x >= MARGIN && menu.right() <= ctx.w - MARGIN && menu.y >= MARGIN && menu.bottom() <= ctx.h - MARGIN, "{edge:?} menu {menu:?}");
        }
    }
}
