//! Start and search are one panel: typing turns the first into the second.
use crate::state::*;
use crate::ui::*;
use soul_core::i18n::tr;
use soul_core::{rect, Rect};

const PAD: f32 = 18.0;
const COLS: usize = 6;
const TILE: f32 = 92.0;
pub const ROWS: usize = 7;
const ROW: f32 = 50.0;
/// The card next to the results: its picture, names and button, and a line for everything else that can be done.
const CARD: f32 = 198.0;
const LINE: f32 = 34.0;

/// What is pinned in Start: the user's choice, or else the taskbar's pins.
pub fn pinned(st: &State) -> Vec<String> {
    match &st.cfg.bar.start_pins {
        Some(p) => p.clone(),
        None => st.pins().to_vec(),
    }
}
/// The apps listed below the pins.
fn listed(st: &State) -> &[soul_platform::apps::App] {
    if st.cfg.search.all_apps {
        &st.apps
    } else {
        &[]
    }
}
fn searching(st: &State) -> bool {
    !st.draft(Field::Search).trim().is_empty()
}

/// Height of the inline expanded folder card when a Start folder is open.
fn folder_panel_height(st: &State) -> f32 {
    let Some(fid) = st.start_folder.as_deref() else { return 0.0 };
    let Some(f) = st.cfg.bar.start_folders.iter().find(|f| f.id == fid) else { return 0.0 };
    let rows = f.apps.len().div_ceil(COLS).max(1) as f32;
    12.0 + 46.0 + rows * TILE + 12.0
}

pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    if searching(st) {
        let list = (st.results.len().min(ROWS) as f32 * ROW).max(CARD + 3.0 * LINE);
        // Enough for any of them, so that it stays as it is while going through the list.
        let list = st.results.iter().take(ROWS).map(|h| CARD + h.more.len() as f32 * LINE).fold(list, f32::max);
        return (800.0f32.min(ctx.w - 24.0), PAD + 48.0 + 12.0 + list + 12.0 + 20.0 + PAD);
    }
    let pins = pinned(st).len().div_ceil(COLS).clamp(1, 3) as f32;
    let folder_h = folder_panel_height(st);
    let recent = if st.cfg.search.recent { st.recent.len().min(6).div_ceil(2) as f32 } else { 0.0 };
    // Pins, recent files and the beginning of all apps, so that it is clear there is more below.
    let apps = if listed(st).is_empty() { 0.0 } else { 34.0 + 2.4 * TILE };
    let list = 30.0 + pins * TILE + folder_h + if recent > 0.0 { 34.0 + recent * 48.0 } else { 0.0 } + apps;
    (640.0, (PAD + 48.0 + 12.0 + list + 10.0 + 40.0 + PAD).min(ctx.h - 24.0))
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(PAD, PAD);
    let top = a.cut_top(48.0);
    ui.field(top, Field::Search, tr("Search apps, files and the web"), Some(g::SEARCH), 15.0);
    a.cut_top(12.0);
    if searching(st) {
        return results(ui, a);
    }
    let mut foot = a.cut_bottom(40.0);
    a.cut_bottom(10.0);
    let list = 30.0
        + pinned(st).len().div_ceil(COLS).max(1) as f32 * TILE
        + folder_panel_height(st)
        + if recent(st) > 0 { 34.0 + recent(st).div_ceil(2) as f32 * 48.0 } else { 0.0 }
        + if listed(st).is_empty() { 0.0 } else { 34.0 + listed(st).len().div_ceil(COLS) as f32 * TILE };
    ui.out.body = Some((a, list));

    let me = foot.cut_left(260.0);
    let pic = rect(me.x, me.cy() - 15.0, 30.0, 30.0);
    ui.p.fill(pic, 15.0, c.accent);
    let name = if st.user.is_empty() { &st.cfg.general.name } else { &st.user };
    let initial: String = name.chars().next().unwrap_or('S').to_uppercase().collect();
    ui.center(&initial, pic, 13.5, 600, c.on_accent);
    ui.text(name, rect(pic.right() + 10.0, me.y, me.w - 40.0, me.h), 13.0, 600, c.text);
    ui.spot(me.inset(-4.0, 1.0), tr("Account settings"), 16.0, Act::Url("ms-settings:yourinfo".into()));
    for (gl, l, act) in [
        // Behind a menu, so that no single click turns the computer off.
        (g::POWER, tr("Power"), Act::Open(What::Menu(Menu::Power))),
        (g::LOCK, tr("Lock"), Act::Session(Session::Lock)),
        (g::SETTINGS, tr("Windows settings"), Act::Url("ms-settings:".into())),
    ] {
        let b = foot.cut_right(40.0);
        ui.icon_button(b.center(36.0, 36.0), gl, l, act).tip = Some(l.into());
    }
}
fn recent(st: &State) -> usize {
    if st.cfg.search.recent {
        st.recent.len().min(6)
    } else {
        0
    }
}

fn tile(ui: &mut Ui, r: Rect, id: &str, drag: Option<String>) {
    let name = ui.st.app_name(id);
    let q = r.inset(4.0, 3.0);
    let s = ui.spot(q, &name, 16.0, Act::Launch(id.into()));
    s.alt = Act::Open(What::Menu(Menu::StartApp(id.into())));
    s.drag = drag;
    let key = ui.st.cfg.bar.icons.get(id).map_or(id, |s| s.as_str());
    ui.picture(&IconRef::App(key.into()), rect(q.cx() - 20.0, q.y + 12.0, 40.0, 40.0));
    ui.center(&name, rect(q.x + 5.0, q.bottom() - 28.0, q.w - 10.0, 20.0), 12.0, 400, ui.c.text);
}

fn folder_tile(ui: &mut Ui, r: Rect, folder: &soul_core::config::StartFolder, entry: &str, open: bool) {
    let c = ui.c;
    let q = r.inset(4.0, 3.0);
    let s = ui.spot(q, &folder.name, 16.0, Act::StartFolderOpen(folder.id.clone()));
    s.alt = Act::Open(What::Menu(Menu::StartFolder(folder.id.clone())));
    s.drag = Some(format!("pin:{entry}"));
    let box_r = rect(q.cx() - 22.0, q.y + 10.0, 44.0, 44.0);
    ui.p.fill(box_r, 12.0, if open { c.accent.alpha(0.22) } else { c.track });
    ui.p.stroke(box_r, 12.0, 1.0, if open { c.accent } else { c.line });
    // 2×2 mini-icon preview of up to 4 apps inside the folder.
    for (idx, app_id) in folder.apps.iter().take(4).enumerate() {
        let col = (idx % 2) as f32;
        let row = (idx / 2) as f32;
        let mini = rect(box_r.x + 4.5 + col * 18.0, box_r.y + 4.5 + row * 18.0, 17.0, 17.0);
        let key = ui.st.cfg.bar.icons.get(app_id).map_or(app_id.as_str(), |s| s.as_str());
        ui.picture(&IconRef::App(key.into()), mini);
    }
    ui.center(&folder.name, rect(q.x + 5.0, q.bottom() - 28.0, q.w - 10.0, 20.0), 12.0, 500, if open { c.accent } else { c.text });
}

pub fn body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    ui.text(tr("Pinned"), a.cut_top(30.0).inset(6.0, 0.0), 13.0, 600, c.dim);
    let pins = pinned(st);
    let drag_target = st.start_drag.as_ref().and_then(|d| d.target.clone());
    if pins.is_empty() {
        ui.text(tr("Right-click an app to pin it here"), a.cut_top(TILE).inset(6.0, 0.0), 13.0, 400, c.faint);
    }
    for (row_idx, row) in pins.chunks(COLS).enumerate() {
        for (col_idx, (entry, r)) in row.iter().zip(a.cut_top(TILE).columns(COLS, 0.0)).enumerate() {
            let idx = row_idx * COLS + col_idx;
            if let Some(fid) = soul_core::start_pins::folder_id(entry) {
                if let Some(folder) = st.cfg.bar.start_folders.iter().find(|f| f.id == fid) {
                    let open = st.start_folder.as_deref() == Some(fid);
                    folder_tile(ui, r, folder, entry, open);
                }
            } else {
                tile(ui, r, entry, Some(format!("pin:{entry}")));
            }
            match &drag_target {
                Some(StartDrop::Group(target)) if target == entry => {
                    ui.p.stroke(r.inset(4.0, 3.0), 16.0, 2.0, c.accent);
                }
                Some(StartDrop::Reorder(to)) | Some(StartDrop::Extract(Some(to))) if *to == idx => {
                    ui.p.fill(rect(r.x + 1.0, r.y + 10.0, 3.0, r.h - 20.0), 1.5, c.accent);
                }
                _ => {}
            }
        }
    }
    // Inline expanded Start folder panel with editable name and draggable member apps.
    if let Some(fid) = st.start_folder.as_deref() {
        if let Some(folder) = st.cfg.bar.start_folders.iter().find(|f| f.id == fid) {
            a.cut_top(6.0);
            let h = folder_panel_height(st) - 12.0;
            let card = a.cut_top(h).inset(4.0, 0.0);
            ui.card(card);
            let mut inner = card.inset(10.0, 8.0);
            let mut hdr = inner.cut_top(36.0);
            let close_r = hdr.cut_right(36.0);
            ui.icon_button(close_r.center(32.0, 32.0), g::CLOSE, tr("Close"), Act::StartFolderClose);
            hdr.cut_right(6.0);
            ui.field(hdr, Field::FolderName, tr("Folder name"), Some(g::FOLDER), 13.5);
            inner.cut_top(4.0);
            for row in folder.apps.chunks(COLS) {
                for (app_id, r) in row.iter().zip(inner.cut_top(TILE).columns(COLS, 0.0)) {
                    tile(ui, r, app_id, Some(format!("in:{fid}:{app_id}")));
                }
            }
            a.cut_top(6.0);
        }
    }
    if recent(st) > 0 {
        ui.text(tr("Recent"), a.cut_top(34.0).inset(6.0, 0.0), 13.0, 600, c.dim);
        for row in st.recent[..recent(st)].chunks(2) {
            for ((name, path), mut r) in row.iter().zip(a.cut_top(48.0).columns(2, 6.0)) {
                r = r.inset(2.0, 2.0);
                ui.spot(r, name, 12.0, Act::Url(path.clone())).alt = Act::Open(What::Menu(Menu::File(path.clone())));
                r.cut_left(8.0);
                ui.picture(&IconRef::File(path.clone()), r.cut_left(28.0).center(26.0, 26.0));
                r.cut_left(10.0);
                ui.text(name, r, 12.5, 400, c.text);
            }
        }
    }
    // The list takes a moment after the start.
    if !listed(st).is_empty() {
        ui.text(tr("All apps"), a.cut_top(34.0).inset(6.0, 0.0), 13.0, 600, c.dim);
    }
    for row in listed(st).chunks(COLS) {
        for (app, r) in row.iter().zip(a.cut_top(TILE).columns(COLS, 0.0)) {
            tile(ui, r, &app.id, None);
        }
    }
}

fn results(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let mut foot = a.cut_bottom(20.0);
    for (key, what) in [("Enter", tr("Open")), ("Ctrl + Enter", tr("As administrator")), ("↑ ↓", tr("Choose")), ("Esc", tr("Close"))] {
        let w = ui.p.measure(key, 11.0, 600) + 12.0;
        let k = foot.cut_left(w);
        ui.p.fill(k, 6.0, c.track);
        ui.center(key, k, 11.0, 600, c.dim);
        foot.cut_left(7.0);
        let w = ui.p.measure(what, 11.5, 400) + 18.0;
        ui.text(what, foot.cut_left(w), 11.5, 400, c.faint);
    }
    a.cut_bottom(12.0);
    let mut side = a.cut_right(a.w * 0.4);
    a.cut_right(14.0);
    if st.results.is_empty() {
        ui.empty(a, g::SEARCH, tr("Nothing found"), st.draft(Field::Search));
        return;
    }
    for (i, h) in st.results.iter().take(ROWS).enumerate() {
        let r = a.cut_top(ROW);
        let q = r.inset(0.0, 1.5);
        if i == st.selected {
            ui.out.ring = Some((q, 13.0));
        }
        let s = ui.spot(q, &format!("{}. {}", h.title, h.kind), 13.0, Act::Result(i));
        s.role = Role::Radio(i == st.selected);
        s.alt = match (&h.act, &h.icon) {
            (Act::Launch(id), _) => Act::Open(What::Menu(Menu::StartApp(id.clone()))),
            (_, IconRef::File(p)) => Act::Open(What::Menu(Menu::File(p.clone()))),
            _ => Act::None,
        };
        let mut r = q.inset(10.0, 0.0);
        ui.picture(&h.icon, r.cut_left(30.0).center(28.0, 28.0));
        r.cut_left(12.0);
        let w = ui.p.measure(h.kind, 11.5, 400) + 4.0;
        ui.right(h.kind, r.cut_right(w), 11.5, 400, c.faint);
        r.cut_right(8.0);
        if h.sub.is_empty() {
            ui.text(&h.title, r, 13.5, 600, c.text);
        } else {
            ui.text(&h.title, rect(r.x, r.y + 5.0, r.w, 20.0), 13.5, 600, c.text);
            ui.text(&h.sub, rect(r.x, r.y + 24.0, r.w, 17.0), 11.5, 400, c.dim);
        }
    }
    let Some(h) = st.results.get(st.selected) else { return };
    ui.card(side);
    side = side.inset(14.0, 16.0);
    let file = matches!(h.icon, IconRef::File(_));
    let pic = side.cut_top(if file || h.swatch.is_some() { 76.0 } else { 62.0 });
    if let Some(col) = h.swatch {
        let sw = pic.center(116.0, 68.0);
        ui.p.fill(sw, 14.0, col);
        ui.p.stroke(sw, 14.0, 1.0, c.line);
    } else {
        match &h.icon {
            IconRef::File(p) => ui.picture(&IconRef::File(format!("preview:{p}")), pic.center(110.0, 72.0)),
            i => ui.picture(i, pic.center(58.0, 58.0)),
        }
    }
    side.cut_top(10.0);
    ui.center(&h.title, side.cut_top(24.0), 16.0, 600, c.text);
    ui.center(if h.sub.is_empty() { h.kind } else { &h.sub }, side.cut_top(20.0), 12.0, 400, c.dim);
    side.cut_top(12.0);
    ui.button(side.cut_top(36.0), None, tr("Open"), Kind::Primary, Act::Result(st.selected));
    for (gl, l, act) in &h.more {
        if side.h < LINE {
            break;
        }
        side.cut_top(2.0);
        let mut r = side.cut_top(32.0);
        let bad = *gl == g::DELETE;
        ui.spot(r, l, 10.0, act.clone());
        r.cut_left(10.0);
        ui.p.icon(*gl, r.cut_left(18.0), 14.0, if bad { c.bad } else { c.dim });
        r.cut_left(10.0);
        ui.text(l, r, 13.0, 400, if bad { c.bad } else { c.text });
    }
}
