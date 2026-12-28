//! Glass panels for Windows Soul's native workflow tools:
//! Floating Drop Shelf, Instant Spacebar File Peek, Soul Beam (LAN AirDrop),
//! Local DPAPI 2FA Vault, and WinGet App Updater + Startup Tamer.
use crate::state::*;
use crate::ui::*;
use soul_core::color::rgb;
use soul_core::i18n::tr;
use soul_core::rect;
use soul_core::shelf::format_bytes;
use soul_platform as os;

const PAD: f32 = 18.0;

// ── Floating Drop Shelf ───────────────────────────────────────────────────────

pub fn shelf_size(ctx: Ctx) -> (f32, f32) {
    (440.0f32.min(ctx.w - 24.0), 470.0f32.min(ctx.h - 90.0))
}

pub fn shelf(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(PAD, PAD);
    let mut head = a.cut_top(34.0);
    ui.icon_button(head.cut_right(32.0), g::CLOSE, tr("Close"), Act::Close);
    if !st.shelf.items.is_empty() {
        let cw = ui.p.measure(tr("Clear"), 13.0, 600) + 28.0;
        ui.button(head.cut_right(cw).center(cw, 26.0), None, tr("Clear"), Kind::Quiet, Act::ShelfClear);
        head.cut_right(4.0);
    }
    ui.p.icon(g::STASH, head.cut_left(20.0), 15.0, c.accent);
    head.cut_left(8.0);
    ui.text(tr("Drop Shelf"), head, 16.5, 600, c.text);
    a.cut_top(4.0);

    let sub = if st.shelf.items.is_empty() {
        tr("Drag files onto the pill or park them from Search & Clipboard").to_string()
    } else {
        format!("{} · {}", count_files(st.shelf.items.len()), format_bytes(st.shelf.total_size()))
    };
    ui.text(&sub, a.cut_top(20.0), 12.0, 400, c.dim);
    a.cut_top(10.0);

    if !st.shelf.items.is_empty() {
        let bar = a.cut_top(34.0);
        let cols = bar.columns(4, 6.0);
        ui.button(cols[0], Some(g::SEND), tr("Drag all"), Kind::Primary, Act::ShelfDragAll);
        ui.button(cols[1], Some(g::FOLDER), tr("Zip all"), Kind::Normal, Act::ShelfZip);
        ui.button(cols[2], Some(g::COPY), tr("Paths"), Kind::Normal, Act::ShelfCopyPaths);
        ui.button(cols[3], Some(g::CAST), tr("Beam"), Kind::Normal, Act::Open(What::Beam));
        a.cut_top(10.0);
        if !st.shelf_zip_status.is_empty() {
            ui.text(&st.shelf_zip_status, a.cut_top(18.0), 11.5, 600, c.good);
            a.cut_top(6.0);
        }
        ui.out.body = Some((a, st.shelf.items.len() as f32 * 56.0 + 4.0));
    } else {
        let drop = a.inset(4.0, 14.0);
        ui.p.fill(drop, 18.0, c.card);
        ui.empty(drop, g::STASH, tr("Drop Shelf is empty"), tr("Drop files onto the pill to hold them between apps"));
    }
}

pub fn shelf_body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    for item in &st.shelf.items {
        let row = a.cut_top(52.0);
        a.cut_top(4.0);
        ui.p.fill(row, 13.0, c.card);
        let mut q = row.inset(10.0, 0.0);
        ui.icon_button(q.cut_right(28.0).center(26.0, 26.0), g::CLOSE, tr("Remove"), Act::ShelfRemove(item.path.clone()));
        q.cut_right(2.0);
        ui.icon_button(q.cut_right(28.0).center(26.0, 26.0), g::SEARCH, tr("Quick preview"), Act::Peek(item.path.clone()));
        q.cut_right(2.0);
        ui.icon_button(q.cut_right(28.0).center(26.0, 26.0), g::FOLDER, tr("Show in folder"), Act::Reveal(item.path.clone()));
        q.cut_right(4.0);
        let drag_area = q;
        ui.p.icon(if item.is_dir { g::FOLDER } else { g::FILE }, q.cut_left(22.0), 16.0, c.accent);
        q.cut_left(8.0);
        ui.text(&item.name, rect(q.x, q.y + 7.0, q.w, 19.0), 13.0, 600, c.text);
        let meta = if item.is_dir { tr("Folder").to_string() } else { format_bytes(item.size) };
        ui.text(&meta, rect(q.x, q.y + 26.0, q.w, 16.0), 11.5, 400, c.dim);
        let s = ui.spot(drag_area, &item.name, 11.0, Act::ShelfDragOne(item.path.clone()));
        s.alt = Act::Open(What::Menu(Menu::File(item.path.clone())));
        s.tip = Some(tr("Click to drag out · Right-click for options").into());
    }
}

fn count_files(n: usize) -> String {
    if n == 1 {
        format!("1 {}", tr("item"))
    } else {
        format!("{n} {}", tr("items"))
    }
}

// ── Instant Spacebar File Preview (QuickLook / Peek) ──────────────────────────

pub fn peek_size(st: &State, ctx: Ctx) -> (f32, f32) {
    let h: f32 = match st.peek.as_ref().map(|p| &p.kind) {
        Some(os::peek::PeekKind::Pdf { .. }) => 620.0,
        Some(os::peek::PeekKind::Image { .. }) => 560.0,
        Some(os::peek::PeekKind::Text { .. }) => 540.0,
        Some(os::peek::PeekKind::Folder { .. } | os::peek::PeekKind::Archive { .. }) => 500.0,
        Some(os::peek::PeekKind::Thumbnail { is_icon: false, .. }) => 470.0,
        Some(os::peek::PeekKind::Thumbnail { is_icon: true, .. }) => 320.0,
        _ => 300.0,
    };
    (680.0f32.min(ctx.w - 32.0), h.min(ctx.h - 90.0))
}

const PEEK_LINE_H: f32 = 16.5;
const PEEK_ROW_H: f32 = 25.0;

pub fn peek(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(PAD, PAD);
    let Some(p) = &st.peek else {
        ui.empty(a, g::FILE, tr("Loading preview…"), "");
        return;
    };
    let mut head = a.cut_top(38.0);
    ui.icon_button(head.cut_right(32.0), g::CLOSE, tr("Close"), Act::Close);
    head.cut_right(6.0);
    let badge = if p.is_dir {
        tr("Folder").to_string()
    } else if p.ext.is_empty() {
        tr("File").to_string()
    } else {
        p.ext.to_ascii_uppercase()
    };
    let bw = ui.p.measure(&badge, 11.0, 700) + 16.0;
    let br = head.cut_right(bw).center(bw, 22.0);
    ui.p.fill(br, 7.0, c.accent.alpha(0.22));
    ui.center(&badge, br, 11.0, 700, c.accent);
    head.cut_right(8.0);
    ui.p.icon(if p.is_dir { g::FOLDER } else { g::FILE }, head.cut_left(22.0), 17.0, c.accent);
    head.cut_left(8.0);
    ui.text(&p.name, rect(head.x, head.y, head.w, 21.0), 15.5, 600, c.text);
    let meta = if p.is_dir { p.path.clone() } else { format!("{} · {}", format_bytes(p.size), p.path) };
    ui.text(&meta, rect(head.x, head.y + 21.0, head.w, 16.0), 11.5, 400, c.dim);
    a.cut_top(12.0);

    let mut foot = a.cut_bottom(34.0);
    a.cut_bottom(12.0);
    let mut btns: Vec<(Option<char>, &str, Kind, Act)> = vec![
        (Some(g::WINDOW), tr("Open"), Kind::Primary, Act::Url(p.path.clone())),
        (Some(g::FOLDER), tr("Show in folder"), Kind::Normal, Act::Reveal(p.path.clone())),
        (Some(g::STASH), tr("Park in shelf"), Kind::Normal, Act::ShelfAdd(vec![p.path.clone()])),
        (Some(g::COPY), tr("Copy the path"), Kind::Quiet, Act::Copy(p.path.clone())),
    ];
    if matches!(p.kind, os::peek::PeekKind::Image { .. }) {
        btns.insert(2, (Some(g::TEXT), tr("Copy text (OCR)"), Kind::Normal, Act::OcrImage(p.path.clone())));
    }
    for (ic, lbl, kind, act) in btns {
        let w = ui.p.measure(lbl, 12.5, 600) + if ic.is_some() { 40.0 } else { 24.0 };
        ui.button(foot.cut_left(w.min(foot.w)), ic, lbl, kind, act);
        foot.cut_left(6.0);
    }

    ui.p.fill(a, 16.0, c.card);
    let body = a.inset(14.0, 12.0);
    match &p.kind {
        os::peek::PeekKind::Image { width, height, .. } => {
            if let Some(bmp) = &st.peek_img {
                let (iw, ih) = (*width as f32, *height as f32);
                let scale = (body.w / iw.max(1.0)).min((body.h - 22.0) / ih.max(1.0)).min(1.0);
                let (dw, dh) = (iw * scale, ih * scale);
                let dst = rect(body.cx() - dw / 2.0, body.y + (body.h - 22.0 - dh) / 2.0, dw, dh);
                ui.p.image(bmp, dst, 12.0, 1.0);
            }
            ui.center(&format!("{width} × {height} px"), rect(body.x, body.bottom() - 18.0, body.w, 18.0), 11.5, 400, c.dim);
        }
        os::peek::PeekKind::Pdf { page, page_count, width, height, .. } => {
            let mut inner = body;
            let mut nav = inner.cut_bottom(32.0);
            inner.cut_bottom(8.0);
            if let Some(bmp) = &st.peek_img {
                let (iw, ih) = (*width as f32, *height as f32);
                let scale = (inner.w / iw.max(1.0)).min(inner.h / ih.max(1.0)).min(1.0);
                let (dw, dh) = (iw * scale, ih * scale);
                let dst = rect(inner.cx() - dw / 2.0, inner.y + (inner.h - dh) / 2.0, dw, dh);
                ui.p.image(bmp, dst, 10.0, 1.0);
            }
            let prev_w = ui.p.measure(tr("Previous"), 12.0, 600) + 36.0;
            let next_w = ui.p.measure(tr("Next"), 12.0, 600) + 36.0;
            let prev_r = nav.cut_left(prev_w.min(nav.w * 0.35));
            let next_r = nav.cut_right(next_w.min(nav.w * 0.35));
            if *page > 0 {
                ui.button(prev_r, Some(g::LEFT), tr("Previous"), Kind::Normal, Act::PeekPage(-1));
            } else {
                ui.center(tr("Previous"), prev_r, 12.0, 500, c.faint);
            }
            if *page + 1 < *page_count {
                ui.button(next_r, Some(g::RIGHT), tr("Next"), Kind::Normal, Act::PeekPage(1));
            } else {
                ui.center(tr("Next"), next_r, 12.0, 500, c.faint);
            }
            ui.center(&format!("{} {} / {}", tr("Page"), page + 1, page_count), nav, 12.0, 600, c.dim);
        }
        os::peek::PeekKind::Text { lines, lang, total_lines, truncated } => {
            let mut inner = body;
            let info = if *truncated { format!("{lang} · {} / {total_lines}+ {}", lines.len(), tr("lines")) } else { format!("{lang} · {total_lines} {}", tr("lines")) };
            ui.text(&info, inner.cut_top(18.0), 11.0, 600, c.faint);
            inner.cut_top(6.0);
            let total_h = (lines.len() as f32 * PEEK_LINE_H + 6.0).max(inner.h);
            ui.out.body = Some((inner, total_h));
        }
        os::peek::PeekKind::Folder { items, total_items } => {
            let mut inner = body;
            let info = if items.len() < *total_items { format!("{} / {total_items} {}", items.len(), tr("items")) } else { format!("{total_items} {}", tr("items")) };
            ui.text(&info, inner.cut_top(20.0), 12.0, 600, c.dim);
            inner.cut_top(6.0);
            if items.is_empty() {
                ui.empty(inner, g::FOLDER, tr("Empty folder"), "");
            } else {
                let total_h = (items.len() as f32 * PEEK_ROW_H + 6.0).max(inner.h);
                ui.out.body = Some((inner, total_h));
            }
        }
        os::peek::PeekKind::Archive { items, total_items, total_uncompressed } => {
            let mut inner = body;
            let info = if items.len() < *total_items {
                format!("{} / {total_items} {} · {} {}", items.len(), tr("items"), format_bytes(*total_uncompressed), tr("uncompressed"))
            } else {
                format!("{total_items} {} · {} {}", tr("items"), format_bytes(*total_uncompressed), tr("uncompressed"))
            };
            ui.text(&info, inner.cut_top(20.0), 12.0, 600, c.dim);
            inner.cut_top(6.0);
            if items.is_empty() {
                ui.empty(inner, g::FOLDER, tr("Empty archive"), "");
            } else {
                let total_h = (items.len() as f32 * PEEK_ROW_H + 6.0).max(inner.h);
                ui.out.body = Some((inner, total_h));
            }
        }
        os::peek::PeekKind::Thumbnail { kind_label, width, height, is_icon, meta, .. } => {
            let mut inner = body;
            let sub = if meta.is_empty() { format!("{kind_label} · {}", format_bytes(p.size)) } else { format!("{kind_label} · {} · {}", format_bytes(p.size), meta.join(" · ")) };
            if *is_icon {
                let mut stack = inner.center(inner.w, 136.0);
                if let Some(bmp) = &st.peek_img {
                    let sz = 68.0f32.min(*width as f32).max(48.0);
                    let icon_r = stack.cut_top(sz).center(sz, sz);
                    ui.p.image(bmp, icon_r, 8.0, 1.0);
                    stack.cut_top(10.0);
                }
                ui.center(kind_label, stack.cut_top(22.0), 14.5, 600, c.text);
                ui.center(&sub, stack.cut_top(18.0), 12.0, 400, c.dim);
                ui.center(tr("Press Open to launch in its default app"), stack.cut_top(18.0), 11.5, 400, c.faint);
            } else {
                let caption = inner.cut_bottom(22.0);
                inner.cut_bottom(8.0);
                if let Some(bmp) = &st.peek_img {
                    let (iw, ih) = (*width as f32, *height as f32);
                    let scale = (inner.w / iw.max(1.0)).min(inner.h / ih.max(1.0)).min(1.0);
                    let (dw, dh) = (iw * scale, ih * scale);
                    let dst = rect(inner.cx() - dw / 2.0, inner.y + (inner.h - dh) / 2.0, dw, dh);
                    ui.p.image(bmp, dst, 12.0, 1.0);
                }
                ui.center(&sub, caption, 12.0, 500, c.dim);
            }
        }
        os::peek::PeekKind::Binary { kind_label } => {
            ui.empty(body, g::FILE, kind_label, &format!("{} · {}", format_bytes(p.size), tr("Press Open to launch in its default app")));
        }
    }
}

pub fn peek_body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let Some(p) = &st.peek else { return };
    let mut a = ui.p.area();
    a.cut_right(8.0);
    match &p.kind {
        os::peek::PeekKind::Text { lines, .. } => {
            for (idx, line) in lines.iter().enumerate() {
                let mut r = a.cut_top(PEEK_LINE_H);
                ui.right(&format!("{}", idx + 1), r.cut_left(34.0), 10.5, 400, c.faint);
                r.cut_left(10.0);
                ui.text(line, r, 12.0, 400, c.text);
            }
        }
        os::peek::PeekKind::Folder { items, .. } | os::peek::PeekKind::Archive { items, .. } => {
            for (name, is_dir, sz) in items {
                let mut r = a.cut_top(PEEK_ROW_H);
                ui.p.icon(if *is_dir { g::FOLDER } else { g::FILE }, r.cut_left(18.0), 13.0, if *is_dir { c.accent } else { c.dim });
                r.cut_left(8.0);
                let sz_s = if *is_dir { tr("Folder").to_string() } else { format_bytes(*sz) };
                ui.right(&sz_s, r.cut_right(72.0), 11.5, 400, c.faint);
                ui.text(name, r, 12.5, 400, c.text);
            }
        }
        _ => {}
    }
}

// ── Soul Beam (Zero-App Local Wi-Fi AirDrop) ──────────────────────────────────

pub fn beam_size(ctx: Ctx) -> (f32, f32) {
    (420.0f32.min(ctx.w - 24.0), 540.0f32.min(ctx.h - 90.0))
}

pub fn beam(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(PAD, PAD);
    let mut head = a.cut_top(34.0);
    ui.icon_button(head.cut_right(32.0), g::CLOSE, tr("Close"), Act::Close);
    ui.p.icon(g::CAST, head.cut_left(20.0), 15.0, c.accent);
    head.cut_left(8.0);
    ui.text(tr("Soul Beam"), head, 16.5, 600, c.text);
    a.cut_top(6.0);

    let active = st.beam_url.is_some();
    let toggle_card = a.cut_top(50.0);
    ui.card(toggle_card);
    let tq = toggle_card.inset(14.0, 0.0);
    ui.text(if active { tr("Listening on local Wi-Fi") } else { tr("Local phone transfer is off") }, rect(tq.x, tq.y + 8.0, tq.w - 58.0, 18.0), 13.0, 600, c.text);
    ui.text(
        if active { tr("Scan QR with your phone camera — no app needed") } else { tr("Starts a private PIN-protected LAN drop zone") },
        rect(tq.x, tq.y + 26.0, tq.w - 58.0, 16.0),
        11.5,
        400,
        c.dim,
    );
    ui.toggle(toggle_card, 14.0, 14.0, active, tr("Soul Beam"), Act::BeamToggle);
    a.cut_top(12.0);

    if let Some(url) = &st.beam_url {
        let qr_box = a.cut_top(210.0);
        ui.card(qr_box);
        if let Some(mat) = soul_core::qr::encode(url) {
            // Crisp white quiet-zone card for reliable mobile camera scanning.
            let card_sz = 186.0;
            let white = rect(qr_box.x + 14.0, qr_box.cy() - card_sz / 2.0, card_sz, card_sz);
            ui.p.fill(white, 12.0, rgb(0xFFFFFF).alpha(0.98));
            let pad = 12.0;
            let cell = (card_sz - pad * 2.0) / mat.size as f32;
            let dark = rgb(0x101318);
            for y in 0..mat.size {
                for x in 0..mat.size {
                    if mat.get(x, y) {
                        ui.p.fill(rect(white.x + pad + x as f32 * cell, white.y + pad + y as f32 * cell, cell + 0.35, cell + 0.35), 0.0, dark);
                    }
                }
            }
            let mut info = rect(white.right() + 14.0, qr_box.y + 18.0, qr_box.right() - white.right() - 26.0, qr_box.h - 36.0);
            ui.text(tr("Session PIN"), info.cut_top(18.0), 11.5, 600, c.dim);
            ui.text(&st.beam_token, info.cut_top(28.0), 20.0, 700, c.accent);
            info.cut_top(8.0);
            ui.text(tr("Address"), info.cut_top(16.0), 11.0, 600, c.dim);
            ui.para(url, info.cut_top(38.0), 11.0, c.text);
            info.cut_top(8.0);
            ui.button(info.cut_top(30.0), Some(g::COPY), tr("Copy link"), Kind::Normal, Act::BeamCopyUrl);
            info.cut_top(6.0);
            ui.button(info.cut_top(30.0), Some(g::FOLDER), tr("Open folder"), Kind::Quiet, Act::BeamOpenFolder);
        }
        a.cut_top(12.0);
    } else if !st.beam_status.is_empty() {
        ui.text(&st.beam_status, a.cut_top(20.0), 12.0, 400, c.dim);
        a.cut_top(8.0);
    }

    let rcv_head = if st.beam_received.is_empty() { tr("Received").to_string() } else { format!("{} ({})", tr("Received"), st.beam_received.len()) };
    ui.text(&rcv_head, a.cut_top(22.0), 12.5, 600, c.dim);
    a.cut_top(4.0);
    if st.beam_received.is_empty() {
        ui.text(tr("Files beamed from your phone also land in Drop Shelf"), a.cut_top(24.0), 12.0, 400, c.faint);
    } else {
        ui.out.body = Some((a, st.beam_received.len() as f32 * 44.0 + 4.0));
    }
}

pub fn beam_body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    for rcv in &st.beam_received {
        let row = a.cut_top(40.0);
        a.cut_top(4.0);
        ui.p.fill(row, 11.0, c.card);
        let mut q = row.inset(10.0, 0.0);
        if let Some(p) = &rcv.path {
            ui.icon_button(q.cut_right(28.0).center(26.0, 26.0), g::SEARCH, tr("Quick preview"), Act::Peek(p.clone()));
            q.cut_right(2.0);
            ui.icon_button(q.cut_right(28.0).center(26.0, 26.0), g::FOLDER, tr("Show in folder"), Act::Reveal(p.clone()));
            q.cut_right(4.0);
            let click_area = q;
            ui.p.icon(g::FILE, q.cut_left(18.0), 13.5, c.accent);
            q.cut_left(8.0);
            ui.text(&rcv.name, q, 12.5, 500, c.text);
            ui.spot(click_area, &rcv.name, 9.0, Act::Peek(p.clone()));
        } else if let Some(t) = &rcv.text {
            ui.icon_button(q.cut_right(28.0).center(26.0, 26.0), g::COPY, tr("Copy"), Act::Copy(t.clone()));
            q.cut_right(4.0);
            let click_area = q;
            ui.p.icon(g::TEXT, q.cut_left(18.0), 13.5, c.accent);
            q.cut_left(8.0);
            ui.text(&rcv.name, q, 12.5, 500, c.text);
            ui.spot(click_area, &rcv.name, 9.0, Act::Copy(t.clone()));
        } else {
            ui.p.icon(g::FILE, q.cut_left(18.0), 13.5, c.accent);
            q.cut_left(8.0);
            ui.text(&rcv.name, q, 12.5, 500, c.text);
        }
    }
}

// ── Local 2FA Vault (DPAPI-Encrypted RFC 6238 TOTP) ───────────────────────────

pub fn totp_size(ctx: Ctx) -> (f32, f32) {
    (430.0f32.min(ctx.w - 24.0), 470.0f32.min(ctx.h - 90.0))
}

pub fn totp(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(PAD, PAD);
    let mut head = a.cut_top(34.0);
    ui.icon_button(head.cut_right(32.0), g::CLOSE, tr("Close"), Act::Close);
    ui.p.icon(g::KEY, head.cut_left(20.0), 15.0, c.accent);
    head.cut_left(8.0);
    ui.text(tr("2FA Vault"), head, 16.5, 600, c.text);
    a.cut_top(4.0);
    ui.text(tr("Encrypted locally with Windows DPAPI · Works with notifications off"), a.cut_top(18.0), 11.5, 400, c.dim);
    a.cut_top(10.0);

    let mut add = a.cut_top(36.0);
    let aw = ui.p.measure(tr("Add"), 12.5, 600) + 26.0;
    ui.button(add.cut_right(aw), None, tr("Add"), Kind::Primary, Act::TotpAdd);
    add.cut_right(8.0);
    ui.field(add, Field::TotpAdd, tr("otpauth:// URI or Name: BASE32SECRET"), Some(g::KEY), 12.5);
    a.cut_top(8.0);
    if !st.totp_error.is_empty() {
        ui.text(&st.totp_error, a.cut_top(18.0), 11.5, 600, c.bad);
        a.cut_top(4.0);
    }

    if st.totp_accounts.is_empty() {
        ui.empty(a, g::KEY, tr("No 2FA accounts yet"), tr("Paste an otpauth:// link or 'GitHub: JBSWY3DPEHPK3PXP' above"));
    } else {
        ui.out.body = Some((a, st.totp_accounts.len() as f32 * 64.0 + 4.0));
    }
}

pub fn totp_body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    let unix = os::util::now().max(0) as u64;
    for acc in &st.totp_accounts {
        let row = a.cut_top(58.0);
        a.cut_top(6.0);
        ui.p.fill(row, 14.0, c.card);
        let Some((code, rem)) = acc.code_at(unix) else { continue };
        let period = acc.period.max(1) as f32;
        let frac = (rem as f32 / period).clamp(0.0, 1.0);
        let bar_col = if rem <= 5 { c.warn } else { c.accent };
        // Subtle live countdown underline along the bottom edge of the card.
        ui.p.fill(rect(row.x + 12.0, row.bottom() - 4.0, (row.w - 24.0) * frac, 2.5), 1.2, bar_col);

        let mut q = row.inset(12.0, 4.0);
        ui.icon_button(q.cut_right(28.0).center(26.0, 26.0), g::DELETE, tr("Delete"), Act::TotpDelete(acc.id.clone()));
        q.cut_right(4.0);
        let copied = st.is_totp_copied(&acc.id);
        let formatted = if code.len() == 6 { format!("{} {}", &code[..3], &code[3..]) } else { code.clone() };
        let cw = 112.0;
        let code_r = q.cut_right(cw);
        ui.right(if copied { tr("Copied") } else { &formatted }, rect(code_r.x, code_r.y + 4.0, code_r.w, 24.0), 17.5, 700, if copied { c.good } else { c.text });
        ui.right(&format!("{rem}s"), rect(code_r.x, code_r.y + 28.0, code_r.w, 16.0), 11.0, 600, bar_col);

        ui.text(&acc.display_name(), rect(q.x, q.y + 6.0, q.w, 20.0), 13.5, 600, c.text);
        ui.text(tr("Click to copy code"), rect(q.x, q.y + 27.0, q.w, 16.0), 11.5, 400, c.dim);
        ui.spot(rect(row.x, row.y, row.w - 38.0, row.h), &acc.display_name(), 14.0, Act::TotpCopy(acc.id.clone()));
    }
}

// ── WinGet App Updater & Startup Tamer ────────────────────────────────────────

pub fn apps_mgr_size(ctx: Ctx) -> (f32, f32) {
    (520.0f32.min(ctx.w - 24.0), 520.0f32.min(ctx.h - 90.0))
}

pub fn apps_mgr(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(PAD, PAD);
    let mut head = a.cut_top(34.0);
    ui.icon_button(head.cut_right(32.0), g::CLOSE, tr("Close"), Act::Close);
    ui.p.icon(g::DOWNLOAD, head.cut_left(20.0), 15.0, c.accent);
    head.cut_left(8.0);
    ui.text(tr("Updates & Startup"), head, 16.5, 600, c.text);
    a.cut_top(10.0);

    let tabs = [
        (format!("{} ({})", tr("App updates"), st.app_updates.len()), !st.apps_mgr_startup_tab, Act::AppsMgrTab(false)),
        (format!("{} ({})", tr("Startup apps"), st.startup_items.len()), st.apps_mgr_startup_tab, Act::AppsMgrTab(true)),
    ];
    ui.segments(a.cut_top(34.0), &tabs);
    a.cut_top(10.0);

    if !st.apps_mgr_startup_tab {
        let mut bar = a.cut_top(32.0);
        let cw = ui.p.measure(tr("Check now"), 13.0, 600) + 48.0;
        ui.button(bar.cut_left(cw), Some(g::RESTART), tr("Check now"), Kind::Normal, Act::CheckAppUpdates);
        bar.cut_left(8.0);
        if !st.app_updates.is_empty() && !st.updates_busy {
            let uw = ui.p.measure(tr("Update all"), 13.0, 600) + 48.0;
            ui.button(bar.cut_left(uw), Some(g::DOWNLOAD), tr("Update all"), Kind::Primary, Act::UpgradeAllApps);
        }
        if !st.updates_status.is_empty() {
            ui.right(&st.updates_status, bar, 11.5, 500, c.dim);
        }
        a.cut_top(10.0);
        if st.updates_busy && st.app_updates.is_empty() {
            ui.empty(a, g::DOWNLOAD, tr("Checking WinGet packages…"), tr("Runs silently in the background"));
        } else if st.app_updates.is_empty() {
            ui.empty(a, g::CHECK, tr("Everything looks up to date"), tr("Click Check now to scan WinGet packages"));
        } else {
            ui.out.body = Some((a, st.app_updates.len() as f32 * 56.0 + 4.0));
        }
    } else if st.startup_items.is_empty() {
        ui.empty(a, g::SPEED, tr("No user startup items"), "");
    } else {
        ui.out.body = Some((a, st.startup_items.len() as f32 * 56.0 + 4.0));
    }
}

pub fn apps_mgr_body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    if !st.apps_mgr_startup_tab {
        for u in &st.app_updates {
            let row = a.cut_top(52.0);
            a.cut_top(4.0);
            ui.p.fill(row, 13.0, c.card);
            let mut q = row.inset(12.0, 0.0);
            let bw = ui.p.measure(tr("Update"), 12.0, 600) + 22.0;
            ui.button(q.cut_right(bw).center(bw, 28.0), None, tr("Update"), Kind::Normal, Act::UpgradeApp(u.id.clone()));
            q.cut_right(8.0);
            ui.text(&u.name, rect(q.x, q.y + 7.0, q.w, 19.0), 13.0, 600, c.text);
            ui.text(&format!("{}  →  {}", u.version, u.available), rect(q.x, q.y + 26.0, q.w, 16.0), 11.5, 400, c.accent);
        }
    } else {
        for (idx, item) in st.startup_items.iter().enumerate() {
            let row = a.cut_top(52.0);
            a.cut_top(4.0);
            ui.p.fill(row, 13.0, c.card);
            let q = row.inset(12.0, 0.0);
            let w = q.w - 58.0;
            ui.text(&item.name, rect(q.x, q.y + 7.0, w, 19.0), 13.0, 600, c.text);
            ui.text(&item.command, rect(q.x, q.y + 26.0, w, 16.0), 11.0, 400, c.faint);
            ui.toggle(row, 12.0, 13.0, item.enabled, &item.name, Act::ToggleStartup(idx));
        }
    }
}
