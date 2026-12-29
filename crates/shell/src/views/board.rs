//! Native `Win+W` Glass Widgets Board and searchable 42-widget Gallery.
use super::catalog;
use super::welcome::mark;
use crate::state::*;
use crate::ui::*;
use soul_core::config::{PinnedWidget, WidgetSize};
use soul_core::i18n::tr;
use soul_core::widgets::{self, WidgetCat, WidgetSpec, CATALOG};
use soul_core::{rect, Rect};
use std::rc::Rc;

pub const W: f32 = 980.0;
pub const H: f32 = 660.0;
const PAD: f32 = 20.0;
const COLS: usize = 3;
const GAP: f32 = 12.0;
const ROW_H: f32 = 148.0;
const GALLERY_H: f32 = 244.0;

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
        &[(tr("My board").to_string(), !st.board_gallery, Act::BoardTab(false)), (gal_label, st.board_gallery, Act::BoardTab(true))],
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
            gallery_card(ui, spec, cell, c);
        }
    }
}

fn gallery_card(ui: &mut Ui, spec: &WidgetSpec, r: Rect, c: soul_core::color::Palette) {
    let st = ui.st;
    let pinned = st.cfg.board.widgets.iter().any(|w| w.id == spec.id);
    ui.p.fill(r, 16.0, if pinned { c.accent.alpha(0.11) } else { c.card });
    ui.p.stroke(r.inset(0.5, 0.5), 15.5, 1.0, if pinned { c.accent.alpha(0.45) } else { c.line });
    // Register card-body click FIRST so the Bar and Add/Pinned buttons sit cleanly on top (`rposition`).
    ui.spot(r, tr(spec.name), 16.0, Act::Open(catalog::open_target(spec.id)));
    let mut q = r.inset(12.0, 10.0);
    let mut top = q.cut_top(22.0);
    let cat_txt = tr(spec.cat.label());
    let cw = ui.p.measure(cat_txt, 10.0, 600) + 12.0;
    let pill = top.cut_right(cw).center(cw, 18.0);
    ui.p.fill(pill, 9.0, c.track);
    ui.center(cat_txt, pill, 10.0, 600, c.dim);
    top.cut_right(6.0);
    ui.text(tr(spec.name), top, 13.0, 650, c.text);

    q.cut_top(6.0);

    // Live interactive-style miniature widget preview right inside the gallery card!
    let prev_r = q.cut_top(142.0);
    let prev_bg = if c.dark { soul_core::color::rgb(0x0a0d14).alpha(0.75) } else { c.well.alpha(0.75) };
    ui.p.fill(prev_r, 12.0, prev_bg);
    ui.p.clip(prev_r);
    let spots_before = ui.out.spots.len();
    catalog::draw_widget(ui, spec.id, prev_r, WidgetSize::Compact);
    // Discard preview-internal click targets so clicking anywhere on the preview opens the real widget cleanly.
    ui.out.spots.truncate(spots_before);
    ui.p.unclip();
    ui.p.stroke(prev_r.inset(0.5, 0.5), 11.5, 1.0, c.line.alpha(0.65));

    q.cut_top(6.0);
    ui.text(tr(spec.summary), q.cut_top(16.0), 10.5, 400, c.dim);

    let mut foot = q.cut_bottom(28.0);
    let act = if pinned { Act::BoardUnpin(spec.id.into()) } else { Act::BoardPin(spec.id.into()) };
    let btn_l = if pinned { tr("Pinned") } else { tr("Add") };
    let bw = ui.p.measure(btn_l, 13.0, 600) + 48.0;
    ui.button(foot.cut_right(bw), Some(if pinned { g::CHECK } else { g::ADD }), btn_l, if pinned { Kind::Primary } else { Kind::Normal }, act);
    // Every single one of the curated widgets can be pinned directly onto the floating bar.
    let island = spec.bar_island();
    foot.cut_right(6.0);
    let on_bar = st.cfg.bar.order.contains(&island);
    let bl = tr("Bar");
    let iw = ui.p.measure(bl, 11.5, 600) + 20.0;
    let br = foot.cut_right(iw);
    ui.p.fill(br, 10.0, if on_bar { c.accent.alpha(0.32) } else { c.track });
    if on_bar {
        ui.p.stroke(br.inset(0.5, 0.5), 9.5, 1.0, c.accent.alpha(0.75));
    }
    ui.center(bl, br, 11.5, 600, if on_bar { c.text } else { c.dim });
    ui.spot(
        br,
        &format!("{} · {bl}", tr(spec.name)),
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
        ui.card(r);
        if st.board_edit {
            ui.p.stroke(r.inset(1.0, 1.0), 17.0, 1.5, c.accent.alpha(0.6));
        }
        catalog::draw_widget(ui, &pinned.id, r, pinned.size);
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
        // Empty board packs cleanly to zero height.
        let (empty, eh) = pack(&[], 900.0);
        assert!(empty.is_empty() && eh == 0.0);
    }
}
