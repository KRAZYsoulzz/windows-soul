//! Floating Messenger Chat Head inline-reply popover.
use crate::state::{Act, Field};
use crate::ui::*;
use soul_core::color::{rgb, Color};
use soul_core::i18n::tr;
use soul_core::{rect, Rect};

pub const SIZE: (f32, f32) = (340.0, 400.0);

pub fn size(_ctx: Ctx) -> (f32, f32) {
    SIZE
}

pub fn avatar_key(thread_id: &str) -> String {
    format!("chat:{thread_id}")
}

/// Draw a circular avatar photo if cached, or a colored monogram circle otherwise.
pub fn draw_avatar(ui: &mut Ui, id: &str, name: &str, r: Rect, accent: Color) {
    let key = avatar_key(id);
    if let Some(bmp) = ui.st.icon(&key) {
        ui.p.image(&bmp, r, r.w / 2.0, 1.0);
        return;
    }
    let hash = name.bytes().fold(2166136261u32, |h, b| (h ^ b as u32).wrapping_mul(16777619));
    let palette = [rgb(0x2d7ff9), rgb(0x18a578), rgb(0xd95d39), rgb(0x8e44ad), rgb(0x0097b2), accent];
    let bg = palette[(hash as usize) % palette.len()];
    ui.p.fill(r, r.w / 2.0, bg);
    let init = name.trim().chars().next().map_or('?', |c| c.to_ascii_uppercase()).to_string();
    ui.center(&init, r, r.h * 0.44, 700, rgb(0xffffff));
}

pub fn draw(ui: &mut Ui, thread_id: &str) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(14.0, 12.0);
    let Some(t) = st.chat_threads.iter().find(|x| x.id == thread_id) else {
        ui.empty(a, g::BELL, "Messenger", "No active conversation");
        return;
    };

    // Header: avatar, sender name, jump to tab, close bubble.
    let mut head = a.cut_top(38.0);
    let close_r = head.cut_right(28.0).center(26.0, 26.0);
    head.cut_right(4.0);
    let open_r = head.cut_right(28.0).center(26.0, 26.0);
    head.cut_right(8.0);
    ui.icon_button(close_r, g::CLOSE, tr("Close"), Act::ChatDismiss(t.id.clone()));
    ui.icon_button(open_r, g::SCREEN, "Open in browser", Act::ChatFocus);
    let av_r = head.cut_left(34.0).center(34.0, 34.0);
    draw_avatar(ui, &t.id, &t.name, av_r, c.accent);
    head.cut_left(10.0);
    ui.text(&t.name, rect(head.x, head.y + 1.0, head.w, 19.0), 13.5, 650, c.text);
    let sub = if t.unread > 0 { format!("{} unread · Messenger", t.unread) } else { "Messenger".into() };
    ui.text(&sub, rect(head.x, head.y + 20.0, head.w, 15.0), 11.0, 400, if t.unread > 0 { c.accent } else { c.dim });

    a.cut_top(8.0);
    ui.p.fill(a.cut_top(1.0), 0.0, c.line);
    a.cut_top(8.0);

    // Inline reply input bar pinned at the bottom.
    let mut foot = a.cut_bottom(38.0);
    let send_r = foot.cut_right(36.0).center(34.0, 34.0);
    foot.cut_right(6.0);
    ui.field(foot, Field::ChatReply, "Reply…", None, 12.5);
    let has_text = !st.draft(Field::ChatReply).trim().is_empty();
    ui.p.fill(send_r, send_r.h / 2.0, if has_text { c.accent } else { c.track });
    ui.p.icon(g::SEND, send_r, 14.0, if has_text { c.on_accent } else { c.faint });
    ui.spot(send_r, "Send", 12.0, Act::ChatSend(t.id.clone()));

    if let Some((err_id, err_msg)) = &st.chat_error {
        if err_id == &t.id {
            a.cut_bottom(4.0);
            ui.text(err_msg, a.cut_bottom(18.0), 11.0, 500, c.bad);
        }
    }
    a.cut_bottom(8.0);

    // Draw empty state directly in the unclipped main area so icon & subtitle never clip.
    if t.messages.is_empty() {
        ui.center("No messages yet", rect(a.x, a.cy() - 14.0, a.w, 20.0), 13.5, 600, c.text);
        ui.center("Reply below to send immediately", rect(a.x, a.cy() + 6.0, a.w, 16.0), 11.5, 400, c.dim);
        return;
    }

    let est_h = body_height(t, a.w);
    ui.out.body = Some((a, est_h));
}

fn body_height(t: &soul_platform::chat::ChatThread, w: f32) -> f32 {
    let max_chars = ((w - 72.0) / 6.8).max(16.0) as usize;
    let mut h = 8.0;
    for m in &t.messages {
        let lines = ((m.text.chars().count().max(1) + max_chars - 1) / max_chars).max(1) as f32;
        h += 14.0 + lines * 16.5 + 8.0;
    }
    h.max(40.0)
}

pub fn body(ui: &mut Ui, thread_id: &str) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    let Some(t) = st.chat_threads.iter().find(|x| x.id == thread_id) else { return };
    if t.messages.is_empty() {
        return;
    }
    let max_w = (a.w * 0.78).max(120.0);
    for m in &t.messages {
        let raw_w = ui.p.measure(&m.text, 12.5, 400);
        let bw = (raw_w + 22.0).clamp(44.0, max_w);
        let inner_w = (bw - 22.0).max(24.0);
        let lines = (raw_w / inner_w).ceil().max(1.0);
        let bh = (lines * 16.5 + 14.0).max(30.0);
        let row = a.cut_top(bh + 6.0);
        let br = if m.from_me {
            rect(row.right() - bw, row.y, bw, bh)
        } else {
            rect(row.x, row.y, bw, bh)
        };
        let (bg, fg) = if m.from_me { (c.accent, c.on_accent) } else { (c.card, c.text) };
        ui.p.fill(br, 14.0, bg);
        ui.text(&m.text, br.inset(11.0, 7.0), 12.5, 400, fg);
    }
}
