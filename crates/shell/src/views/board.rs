//! Native `Win+W` Glass Widgets Board, searchable Gallery (built-in + custom TOML widgets),
//! per-instance settings popover, and pointer drag-to-reorder.
use super::catalog;
use super::welcome::mark;
use crate::state::*;
use crate::ui::*;
use soul_core::config::{Island, PinnedWidget, WidgetSize};
use soul_core::custom_widgets::{self, SourceKind};
use soul_core::i18n::tr;
use soul_core::widgets::{self, RuntimeWidget, WidgetCat, CATALOG};
use soul_core::{rect, Rect};
use std::rc::Rc;

pub const W: f32 = 980.0;
pub const H: f32 = 660.0;
const PAD: f32 = 20.0;
pub const COLS: usize = 3;
pub const GAP: f32 = 12.0;
pub const ROW_H: f32 = 148.0;
const GALLERY_H: f32 = 244.0;

pub const SETTING_FIELDS: [Field; 6] = [Field::WidgetSetting0, Field::WidgetSetting1, Field::WidgetSetting2, Field::WidgetSetting3, Field::WidgetSetting4, Field::WidgetSetting5];

pub fn size(ctx: Ctx) -> (f32, f32) {
    (W.min(ctx.w - 32.0), H.min(ctx.h - 90.0))
}

/// Deterministic bin-packing on a 3-column bento grid: returns `(x, y, w, h)` in body space
/// plus total content height.
pub fn pack(items: &[PinnedWidget], width: f32) -> (Vec<Rect>, f32) {
    custom_widgets::pack_rects(items, width, COLS, GAP, ROW_H)
}

/// Ordered per-instance setting field definitions `(key, label, hint)` for any board widget.
pub fn setting_specs(st: &State, pinned: &PinnedWidget) -> Vec<(String, String, String)> {
    match pinned.id.as_str() {
        "clock" => vec![
            ("label".into(), tr("Label").into(), "e.g. Tokyo, UTC".into()),
            ("tz_offset".into(), tr("UTC offset (hours)").into(), "e.g. +9, -5, +5.5".into()),
            ("format".into(), tr("Clock format").into(), "auto, 24h, or 12h".into()),
        ],
        "weather" => vec![
            ("label".into(), tr("Label").into(), "Optional card title".into()),
            ("city".into(), tr("City").into(), "e.g. Tokyo, London".into()),
            ("units".into(), tr("Units").into(), "default, celsius, or fahrenheit".into()),
            ("lat".into(), tr("Latitude (optional)").into(), "e.g. 35.68".into()),
            ("lon".into(), tr("Longitude (optional)").into(), "e.g. 139.76".into()),
        ],
        "disks" => vec![("label".into(), tr("Label").into(), "Optional card title".into()), ("drive".into(), tr("Drive letter").into(), "e.g. C or D (empty = all)".into())],
        id if id.starts_with(custom_widgets::CUSTOM_PREFIX) => {
            let mut out = vec![("label".into(), tr("Label").into(), "Optional card title".into())];
            if let Some(def) = st.custom_widgets.iter().find(|d| d.id == id) {
                for f in def.settings.iter().take(4) {
                    let lbl = if f.label.is_empty() { f.key.clone() } else { f.label.clone() };
                    let hint = if f.hint.is_empty() { f.default.clone() } else { f.hint.clone() };
                    out.push((f.key.clone(), lbl, hint));
                }
                if out.len() < 6 && matches!(def.source.kind, SourceKind::HttpsJson | SourceKind::Webhook | SourceKind::Rss) && !out.iter().any(|(k, _, _)| k == "url") {
                    out.push(("url".into(), tr("Source URL override").into(), def.source.url.clone()));
                }
            }
            out.truncate(6);
            out
        }
        _ => vec![("label".into(), tr("Label").into(), "Optional card title".into())],
    }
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
    if !st.board_gallery && st.board_settings_instance.is_none() {
        let label = if st.board_edit { tr("Done") } else { tr("Customize") };
        let bw = ui.p.measure(label, 13.0, 600) + 52.0;
        ui.button(head.cut_right(bw).center(bw, 32.0), Some(g::EDIT), label, if st.board_edit { Kind::Primary } else { Kind::Normal }, Act::BoardEdit);
        head.cut_right(8.0);
    }
    let total_catalog = CATALOG.len() + st.custom_widgets.len();
    let gal_label = format!("{} ({})", tr("Gallery"), total_catalog);
    let tab_w = (ui.p.measure(tr("My board"), 12.5, 600).max(ui.p.measure(&gal_label, 12.5, 600)) + 28.0) * 2.0;
    ui.segments(
        head.cut_right(tab_w.min(280.0)).center(tab_w.min(280.0), 34.0),
        &[(tr("My board").to_string(), !st.board_gallery, Act::BoardTab(false)), (gal_label, st.board_gallery, Act::BoardTab(true))],
    );
    head.cut_right(12.0);
    ui.text(tr("Widgets"), head, 19.0, 600, c.text);

    // Per-instance settings popover takes focus over the board body when active.
    if let Some(inst_id) = &st.board_settings_instance {
        if let Some(pinned) = st.cfg.board.widgets.iter().find(|w| w.instance_id == *inst_id) {
            draw_settings_popover(ui, a, pinned);
            return;
        }
    }

    if st.board_gallery {
        // Search box + category pill bar + custom widget actions.
        let mut bar = a.cut_top(38.0);
        a.cut_top(8.0);
        let new_lbl = tr("New widget");
        let new_w = ui.p.measure(new_lbl, 11.5, 600) + 34.0;
        ui.button(bar.cut_right(new_w).center(new_w, 30.0), Some(g::ADD), new_lbl, Kind::Normal, Act::CreateSampleWidget);
        bar.cut_right(6.0);
        ui.icon_button(bar.cut_right(30.0).center(30.0, 30.0), g::FOLDER, tr("Widgets folder"), Act::OpenWidgetsDir);
        bar.cut_right(8.0);
        ui.field(bar.cut_left((bar.w * 0.30).clamp(160.0, 240.0)), Field::BoardSearch, tr("Search widgets…"), Some(g::SEARCH), 13.0);
        bar.cut_left(8.0);
        let mut x = bar.x;
        for &cat in WidgetCat::ALL {
            let label = tr(cat.label());
            let w = ui.p.measure(label, 11.5, 600) + 16.0;
            if x + w > bar.right() + 2.0 {
                break;
            }
            let r = rect(x, bar.cy() - 14.0, w, 28.0);
            let on = st.board_cat == cat;
            ui.p.fill(r, 14.0, if on { c.accent } else { c.card });
            ui.center(label, r, 11.5, 600, if on { c.on_accent } else { c.dim });
            ui.spot(r, label, 14.0, Act::BoardCat(cat)).role = Role::Radio(on);
            x += w + 5.0;
        }
        if !st.custom_widget_errors.is_empty() {
            let mut banner = a.cut_top(30.0);
            a.cut_top(6.0);
            ui.p.fill(banner, 10.0, c.warn.alpha(0.16));
            ui.p.stroke(banner.inset(0.5, 0.5), 9.5, 1.0, c.warn.alpha(0.5));
            let first = &st.custom_widget_errors[0];
            let fname = first.file.file_name().and_then(|s| s.to_str()).unwrap_or("widget.toml");
            let msg = format!("{} ({fname}): {}", tr("Invalid custom widget"), first.message);
            ui.button(banner.cut_right(96.0).inset(4.0, 3.0), None, tr("Diagnostics"), Kind::Quiet, Act::Open(What::Settings(Page::Diagnostics)));
            ui.text(&msg, banner.inset(10.0, 0.0), 11.5, 500, c.warn);
        }
        let found = widgets::filter_runtime(&st.custom_widgets, st.board_cat, st.draft(Field::BoardSearch));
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

fn draw_settings_popover(ui: &mut Ui, a: Rect, pinned: &PinnedWidget) {
    let (st, c) = (ui.st, ui.c);
    let specs = setting_specs(st, pinned);
    let pop_w = 500.0f32.min(a.w);
    let pop_h = (152.0 + specs.len() as f32 * 64.0).min(a.h);
    let pop = a.center(pop_w, pop_h);
    ui.p.fill(pop, 20.0, c.well.alpha(0.96));
    ui.p.stroke(pop.inset(0.5, 0.5), 19.5, 1.2, c.accent.alpha(0.55));

    let mut q = pop.inset(20.0, 16.0);
    let mut top = q.cut_top(30.0);
    ui.icon_button(top.cut_right(28.0), g::CLOSE, tr("Close"), Act::BoardSettingsClose);
    let name = widgets::find_runtime(&st.custom_widgets, &pinned.id).map_or_else(|| pinned.id.clone(), |w| soul_core::i18n::tr_str(&w.name).into());
    ui.text(&format!("{} · {}", tr("Widget settings"), name), top, 15.5, 600, c.text);
    ui.text(&format!("Instance: {}", pinned.instance_id), q.cut_top(18.0), 11.0, 400, c.faint);
    q.cut_top(10.0);

    for (idx, (_, label, hint)) in specs.iter().enumerate() {
        if let Some(&field) = SETTING_FIELDS.get(idx) {
            ui.text(label, q.cut_top(18.0), 12.0, 600, c.dim);
            q.cut_top(4.0);
            ui.field(q.cut_top(34.0), field, hint, None, 13.0);
            q.cut_top(8.0);
        }
    }

    let mut foot = q.cut_bottom(34.0);
    let save_w = ui.p.measure(tr("Save"), 13.0, 600) + 36.0;
    ui.button(foot.cut_right(save_w), Some(g::CHECK), tr("Save"), Kind::Primary, Act::BoardSettingsSave);
    foot.cut_right(8.0);
    let cancel_w = ui.p.measure(tr("Cancel"), 13.0, 600) + 28.0;
    ui.button(foot.cut_right(cancel_w), None, tr("Cancel"), Kind::Normal, Act::BoardSettingsClose);

    let card_key = format!("{}#{}", pinned.id, pinned.instance_id);
    let on_bar = st.cfg.bar.order.contains(&Island::Card(card_key));
    let bar_lbl = if on_bar { tr("Unpin from bar") } else { tr("Pin instance to bar") };
    let bw = ui.p.measure(bar_lbl, 12.0, 600) + 34.0;
    ui.button(foot.cut_left(bw.min(foot.w - 8.0)), Some(g::PIN), bar_lbl, Kind::Quiet, Act::BoardSettingsPinBar(pinned.instance_id.clone()));
}

pub fn body(ui: &mut Ui) {
    let st = ui.st;
    if st.board_settings_instance.is_some() {
        return;
    }
    let a = ui.p.area();
    if st.board_gallery {
        draw_gallery(ui, a);
    } else {
        draw_board(ui, a);
    }
}

fn draw_gallery(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let found = widgets::filter_runtime(&st.custom_widgets, st.board_cat, st.draft(Field::BoardSearch));
    for row in found.chunks(COLS) {
        let strip = a.cut_top(GALLERY_H);
        a.cut_top(GAP);
        for (spec, cell) in row.iter().zip(strip.columns(COLS, GAP)) {
            gallery_card(ui, spec, cell, c);
        }
    }
}

fn gallery_card(ui: &mut Ui, spec: &RuntimeWidget, r: Rect, c: soul_core::color::Palette) {
    let st = ui.st;
    let count = st.cfg.board.widgets.iter().filter(|w| w.id == spec.id).count();
    let pinned = count > 0;
    ui.p.fill(r, 16.0, if pinned { c.accent.alpha(0.11) } else { c.card });
    ui.p.stroke(r.inset(0.5, 0.5), 15.5, 1.0, if pinned { c.accent.alpha(0.45) } else { c.line });
    // Register card-body click FIRST so the Bar and Add buttons sit cleanly on top (`rposition`).
    ui.spot(r, soul_core::i18n::tr_str(&spec.name), 16.0, Act::Open(catalog::open_target(&spec.id)));
    let mut q = r.inset(12.0, 10.0);
    let mut top = q.cut_top(22.0);
    let cat_txt = tr(spec.cat.label());
    let cw = ui.p.measure(cat_txt, 10.0, 600) + 12.0;
    let pill = top.cut_right(cw).center(cw, 18.0);
    ui.p.fill(pill, 9.0, c.track);
    ui.center(cat_txt, pill, 10.0, 600, c.dim);
    top.cut_right(6.0);
    ui.text(soul_core::i18n::tr_str(&spec.name), top, 13.0, 650, c.text);

    q.cut_top(6.0);

    // Live interactive-style miniature widget preview right inside the gallery card!
    let prev_r = q.cut_top(142.0);
    let prev_bg = if c.dark { soul_core::color::rgb(0x0a0d14).alpha(0.75) } else { c.well.alpha(0.75) };
    ui.p.fill(prev_r, 12.0, prev_bg);
    ui.p.clip(prev_r);
    let spots_before = ui.out.spots.len();
    let preview = st.cfg.board.widgets.iter().find(|w| w.id == spec.id).cloned().unwrap_or_else(|| PinnedWidget::new(spec.id.clone(), spec.id.clone(), WidgetSize::Compact));
    catalog::draw_widget(ui, &preview, prev_r, WidgetSize::Compact);
    // Discard preview-internal click targets so clicking anywhere on the preview opens the real widget cleanly.
    ui.out.spots.truncate(spots_before);
    ui.p.unclip();
    ui.p.stroke(prev_r.inset(0.5, 0.5), 11.5, 1.0, c.line.alpha(0.65));

    q.cut_top(6.0);
    ui.text(soul_core::i18n::tr_str(&spec.summary), q.cut_top(16.0), 10.5, 400, c.dim);

    let mut foot = q.cut_bottom(28.0);
    let btn_l = if pinned { format!("{} ({count})", tr("Add")) } else { tr("Add").to_string() };
    let bw = ui.p.measure(&btn_l, 12.5, 600) + 42.0;
    ui.button(foot.cut_right(bw), Some(g::ADD), &btn_l, if pinned { Kind::Primary } else { Kind::Normal }, Act::BoardPin(spec.id.clone()));
    // Every built-in and custom widget can be pinned directly onto the floating bar.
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
        &format!("{} · {bl}", soul_core::i18n::tr_str(&spec.name)),
        10.0,
        Act::Set(Rc::new(move |cfg| {
            if cfg.bar.order.contains(&island) {
                if !island.fixed() {
                    cfg.bar.order.retain(|x| *x != island);
                }
            } else {
                cfg.bar.order.push(island.clone());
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
    let preview_order;
    let items: &[PinnedWidget] = if let Some((drag_id, target_idx)) = &st.board_drag {
        preview_order = custom_widgets::preview_reorder(&st.cfg.board.widgets, drag_id, *target_idx);
        &preview_order
    } else {
        &st.cfg.board.widgets
    };
    let (rects, _) = pack(items, a.w);
    let dragging_id = st.board_drag.as_ref().map(|(id, _)| id.as_str());

    for (pinned, r) in items.iter().zip(rects) {
        let r = rect(a.x + r.x, a.y + r.y, r.w, r.h);
        let is_dragged = dragging_id == Some(pinned.instance_id.as_str());
        ui.card(r);
        if is_dragged {
            ui.p.fill(r, 18.0, c.accent.alpha(0.18));
            ui.p.stroke(r.inset(1.0, 1.0), 17.0, 2.2, c.accent);
        } else if st.board_edit {
            ui.p.stroke(r.inset(1.0, 1.0), 17.0, 1.5, c.accent.alpha(0.6));
        }
        if st.board_edit {
            // Register drag surface FIRST so toolbar buttons sit on top (`rposition` hit-test).
            let s = ui.spot(r, &pinned.instance_id, 18.0, Act::None);
            s.drag = Some(pinned.instance_id.clone());
            s.glow = None;
        }
        catalog::draw_widget(ui, pinned, r, pinned.size);
        if st.board_edit {
            let mut bar = rect(r.right() - 160.0, r.y + 8.0, 152.0, 24.0);
            ui.p.fill(bar, 12.0, c.well.alpha(0.92));
            ui.p.stroke(bar, 12.0, 1.0, c.line);
            ui.icon_button(bar.cut_right(26.0), g::CLOSE, tr("Remove"), Act::BoardUnpin(pinned.instance_id.clone()));
            let sz = match pinned.size {
                WidgetSize::Compact => "1×1",
                WidgetSize::Wide => "2×1",
                WidgetSize::Large => "2×2",
            };
            let sbtn = bar.cut_right(38.0);
            ui.center(sz, sbtn, 10.5, 600, c.accent);
            ui.spot(sbtn, tr("Resize"), 8.0, Act::BoardResize(pinned.instance_id.clone()));
            ui.icon_button(bar.cut_right(26.0), g::SETTINGS, tr("Widget settings"), Act::BoardSettings(pinned.instance_id.clone()));
            ui.icon_button(bar.cut_right(26.0), g::RIGHT, tr("Move right"), Act::BoardMove(pinned.instance_id.clone(), 1));
            ui.icon_button(bar.cut_right(26.0), g::BACK, tr("Move left"), Act::BoardMove(pinned.instance_id.clone(), -1));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bento_packing_has_no_overlaps() {
        let items = vec![
            PinnedWidget::new("a", "a-1", WidgetSize::Compact),
            PinnedWidget::new("b", "b-1", WidgetSize::Wide),
            PinnedWidget::new("c", "c-1", WidgetSize::Large),
            PinnedWidget::new("d", "d-1", WidgetSize::Compact),
            PinnedWidget::new("e", "e-1", WidgetSize::Compact),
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
