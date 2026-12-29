//! The mouse and the keyboard.
use crate::acts::At;
use crate::app::{App, Tick};
use crate::overlay::{Cargo, Panel, Side, Slot};
use crate::state::*;
use crate::surface::{Place, Poke};
use crate::ui::Role;
use crate::uia::Ask;
use crate::views::topic;
use crate::win::{self, Button, Ev};
use soul_core::config::Island;
use soul_core::edit::{Move, TextBox};
use soul_core::i18n::tr;
use soul_core::layout::{drop_index, move_item};
use soul_core::{rect, Rect};
use soul_platform::{audio, clipboard, keys, util, wins};
use std::sync::atomic::Ordering::Relaxed;
use std::time::{Duration, Instant};
use windows::Win32::UI::Input::KeyboardAndMouse::*;

/// What the held mouse button is doing. Screens are given by their input window.
pub enum Grab {
    None,
    /// Pressed on a place; it counts when released on the same one.
    Press {
        win: isize,
        slot: Slot,
        place: Place,
        label: String,
        button: Button,
        x: f32,
        y: f32,
        drag: Option<String>,
        take: Option<u64>,
    },
    /// The slider, its box at grab-time scale, the grab-time scale, and whether it is one of the thick ones.
    Slide(Slide, Rect, f32, bool),
    Text(Field, Slot),
    /// An app being moved along the bar.
    App(String, isize),
    Island(Island),
    /// A pinned tile or folder item being dragged inside Start.
    StartPin(String),
    /// A window hanging on the pointer by its picture.
    Window,
}

/// Pointer travel that turns a click into a drag.
const APP_DRAG: f32 = 5.0;
const ISLAND_DRAG: f32 = 9.0;
const TAKE_DRAG: f32 = 6.0;
/// A click on a preview may be a hurried one.
const WINDOW_DRAG: f32 = 14.0;
/// How far one notch of the wheel scrolls.
const NOTCH: f32 = 92.0;

impl App {
    fn index(&self, win: isize) -> Option<usize> {
        self.screens.iter().position(|s| s.input == win)
    }

    pub fn input(&mut self, e: Ev) {
        match e {
            Ev::Move(h, x, y) => self.moved(h, x, y),
            Ev::Leave(h) => {
                // Automatic checks only pretend to have a pointer, so Windows says it is not here.
                if matches!(self.grab, Grab::None) && !self.run.hands_off {
                    if let Some(n) = self.index(h) {
                        self.point(n, None);
                    }
                }
            }
            Ev::Press(h, b, x, y) => self.press(h, b, x, y),
            Ev::Release(h, b, x, y) => self.release(h, b, x, y),
            // Letting go ourselves also reports this, perhaps after the next press.
            Ev::Lost if !win::captured() => self.let_go(),
            Ev::Wheel(h, d, x, y) => self.wheel(h, d, x, y),
            Ev::Key(k) => self.key_down(k),
            Ev::Char(c) => self.typed(c),
            _ => {}
        }
    }

    // The mouse.

    /// The pointer moved on screen `n`; if the bar is away, see whether it is being called.
    fn at_the_edge(&mut self, n: usize) {
        // What is full screen has the edge to itself: a video has buttons there, and in a game the
        // pointer goes anywhere without being seen.
        if self.screens[n].side == Side::Here || self.waiting(Tick::Reveal) || self.covered.contains(&self.screens[n].m.id) {
            return;
        }
        let pos = if self.st.cfg.bar.edge.vertical() { self.screens[n].point(0, self.last.1 - self.screens[n].m.y).1 } else { self.screens[n].point(self.last.0 - self.screens[n].m.x, 0).0 };
        self.screens[n].touched(&self.st, self.motion, pos);
        self.after(Tick::Reveal, 30);
    }
    fn moved(&mut self, h: isize, x: i32, y: i32) {
        let Some(n) = self.index(h) else { return };
        self.last = (self.screens[n].m.x + x, self.screens[n].m.y + y);
        if matches!(self.grab, Grab::Window) {
            return self.haul();
        }
        self.at_the_edge(n);
        let (x, y) = self.screens[n].point(x, y);
        match &self.grab {
            Grab::None => {
                self.point(n, Some((x, y)));
                self.point_clip();
            }
            Grab::Press { slot, place, x: px, y: py, take: Some(id), button: Button::Left, .. } => {
                if (x - px).hypot(y - py) > TAKE_DRAG {
                    let (id, slot, place, scale) = (*id, *slot, *place, self.screens[n].scale);
                    self.grab = Grab::None;
                    self.squeeze(n, slot, false);
                    self.feel(n, slot, place, None);
                    self.point(n, None);
                    self.take_out(id, scale);
                }
            }
            Grab::Press { slot, place, x: px, y: py, drag, button, .. } => {
                let far = (x - px).hypot(y - py);
                if *button != Button::Left {
                    return;
                }
                let axis_pos = if self.st.cfg.bar.edge.vertical() { y } else { x };
                match (slot, drag.clone()) {
                    (Slot::Bar(Island::Apps), Some(key)) if far > APP_DRAG => {
                        let place = *place;
                        self.hide_tip();
                        self.feel(n, Slot::Bar(Island::Apps), place, None);
                        self.grab = Grab::App(key, h);
                        self.drag_app(n, axis_pos);
                    }
                    (Slot::Bar(Island::Pill), Some(key)) if far > APP_DRAG && self.panel() == Some(&What::Start) => {
                        let place = *place;
                        self.hide_tip();
                        self.feel(n, Slot::Bar(Island::Pill), place, None);
                        self.grab = Grab::StartPin(key.clone());
                        self.drag_start_pin(n, &key, x, y);
                    }
                    (Slot::Bar(i), None) if far > ISLAND_DRAG && *i != Island::Pill && self.shown.panel.is_none() => {
                        let i = *i;
                        let place = *place;
                        self.hide_tip();
                        self.squeeze(n, Slot::Bar(i), false);
                        self.feel(n, Slot::Bar(i), place, None);
                        self.grab = Grab::Island(i);
                        self.drag_island(n, i, axis_pos);
                    }
                    (Slot::Pop, None) if far > WINDOW_DRAG && matches!(self.panel(), Some(What::Windows(_))) => {
                        let (place, px, py) = (*place, *px, *py);
                        let Some((Act::Window(win), r)) = self.screens[n].spot(Slot::Pop, place).map(|(s, r)| (s.act.clone(), r)) else { return };
                        let home = self.screens[n].nest(&self.st).unwrap_or_default();
                        self.feel(n, Slot::Pop, place, None);
                        self.close(false);
                        self.point(n, None);
                        // An earlier press does not count.
                        util::pressed(VK_ESCAPE);
                        self.grab = Grab::Window;
                        self.shown.cargo = Some(Cargo { win, at: self.last, grip: (px - r.x, py - r.y), home, to: None });
                        self.haul();
                    }
                    _ => {}
                }
            }
            Grab::Slide(s, r, grab_scale, thick) => {
                let (s, r, grab_scale, thick) = (s.clone(), *r, *grab_scale, *thick);
                // Keep pointer math in the grab-time coordinate space so live BarScale changes never snap back.
                let fixed_x = x * (self.screens[n].scale / grab_scale);
                self.slide(&s, r, thick, fixed_x);
            }
            Grab::Text(f, slot) => {
                let (f, slot) = (*f, *slot);
                self.place_caret(n, slot, f, x, true);
            }
            Grab::App(..) => {
                let pos = if self.st.cfg.bar.edge.vertical() { y } else { x };
                self.drag_app(n, pos);
            }
            Grab::Island(i) => {
                let i = *i;
                let pos = if self.st.cfg.bar.edge.vertical() { y } else { x };
                self.drag_island(n, i, pos);
            }
            Grab::StartPin(key) => {
                let key = key.clone();
                self.drag_start_pin(n, &key, x, y);
            }
            Grab::Window => {}
        }
    }

    /// The window on the pointer follows it, and where it would go is marked.
    pub fn haul(&mut self) {
        let Some(mut c) = self.shown.cargo else { return };
        // The keyboard belongs to another program, so nobody tells us about its keys.
        self.later(Tick::Haul, 60);
        if util::pressed(VK_ESCAPE) || !wins::exists(c.win) {
            win::capture(None);
            return self.let_go();
        }
        c.at = self.last;
        let (x, y) = c.at;
        let glass = |s: &crate::overlay::Overlay| {
            let (x, y) = s.point(x - s.m.x, y - s.m.y);
            s.hit(&self.st, x, y).is_some()
        };
        let back = c.home.contains(x as f32, y as f32) || self.screens.iter().any(glass);
        c.to = if back { None } else { wins::landing(c.win, x, y) };
        self.shown.cargo = Some(c);
        if self.dirty == 0 {
            // Nothing else has changed, so there is no need to look at everything.
            self.aside();
            for s in &mut self.screens {
                if s.haul(&self.st, self.motion, Some(&c), 0).is_err() {
                    self.dirty |= topic::VIEW;
                }
            }
        }
    }
    fn drop_window(&mut self) {
        self.dirty |= topic::VIEW;
        let Some((win, to)) = self.shown.cargo.take().and_then(|c| Some((c.win, c.to?))) else { return };
        if wins::move_to(win, &to) {
            if !self.run.hands_off {
                wins::front(win);
            }
            self.after(Tick::Windows, 200);
        } else {
            self.say(tr("This window stays where it is"), tr("It runs as administrator, so Windows does not let others move it."));
        }
    }

    /// The pointer is at a point of screen `n`, or has left it.
    pub fn point(&mut self, n: usize, at: Option<(f32, f32)>) {
        let win = self.screens[n].input;
        let hit = at.and_then(|(x, y)| self.screens[n].hit(&self.st, x, y)).map(|(s, p)| (win, s, p));
        self.pointer = at.map(|(x, y)| (win, x, y));
        let over_apps = matches!(hit, Some((_, Slot::Bar(Island::Apps), _)));
        let axis_of = |(x, y): (f32, f32)| if self.st.cfg.bar.edge.vertical() { y } else { x };
        if hit == self.hover {
            if let (true, Some(pt)) = (over_apps, at) {
                self.screens[n].lens_to(&self.st, axis_of(pt));
            }
            return;
        }
        let was = std::mem::replace(&mut self.hover, hit);
        // Another surface than before: that one loses its highlight.
        if let Some((w, slot, _)) = was.filter(|w| hit.is_none_or(|h| (h.0, h.1) != (w.0, w.1))) {
            if let Some(k) = self.index(w) {
                let _ = self.screens[k].with(&self.st, self.motion, slot, |cx, s| s.page.hover(cx, None));
                if let Slot::Bar(i) = slot {
                    self.screens[k].lift(&self.st, i, false, self.motion);
                }
                if slot == Slot::Bar(Island::Apps) {
                    self.screens[k].magnify(&self.st, None, self.motion);
                }
            }
        }
        if let Some((_, slot, place)) = hit {
            let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| s.page.hover(cx, place));
            if let (Slot::Bar(i), true) = (slot, was.is_none_or(|w| (w.0, w.1) != (win, slot))) {
                self.screens[n].lift(&self.st, i, true, self.motion);
            }
            if over_apps && !matches!(was, Some((w, Slot::Bar(Island::Apps), _)) if w == win) {
                self.screens[n].magnify(&self.st, at.map(axis_of), self.motion);
            }
        }
        let spot = hit.and_then(|(_, s, p)| self.screens[n].spot(s, p?)).map(|(s, r)| (s.clone(), r));
        win::text_cursor(spot.as_ref().is_some_and(|(s, _)| s.role == Role::Field));
        // Dispatch NIN_POPUPOPEN / NIN_POPUPCLOSE for v4+ tray icons.
        match spot.as_ref().and_then(|(s, r)| match s.act {
            Act::Tray(idx) => self.st.tray.get(idx).map(|icon| (icon.clone(), *r)),
            _ => None,
        }) {
            Some((icon, r)) => {
                let screen = &self.screens[n];
                let (lx, ly) = at.unwrap_or_else(|| r.center_point());
                let px = screen.m.x + (lx * screen.scale).round() as i32;
                let py = screen.m.y + (ly * screen.scale).round() as i32;
                soul_platform::tray::update_icon_rect(&icon, Self::screen_rect(screen, r));
                if !self.tray_hover.as_ref().is_some_and(|(old, _, _)| old.same_identity(&icon)) {
                    if let Some((old, ox, oy)) = self.tray_hover.take() {
                        soul_platform::tray::hover(&old, false, ox, oy);
                    }
                    if soul_platform::tray::hover(&icon, true, px, py) {
                        self.tray_hover = Some((icon, px, py));
                    }
                }
            }
            None => {
                if let Some((old, ox, oy)) = self.tray_hover.take() {
                    soul_platform::tray::hover(&old, false, ox, oy);
                }
            }
        }
        // Pointing chooses in the switcher.
        if let (Some(What::Switcher), Some(Act::Window(w))) = (self.panel(), spot.as_ref().map(|(s, _)| &s.act)) {
            if let Some(i) = self.st.switch.iter().position(|x| x == w).filter(|i| *i != self.st.selected) {
                self.st.selected = i;
                self.dirty |= topic::VIEW;
            }
        }
        self.previews(hit, spot.map(|(s, _)| (s.act, s.tip)));
    }

    /// What panel opens when resting on this bar spot.
    fn hover_panel(&self, monitor: isize, slot: Option<Slot>, act: Option<&Act>) -> Option<What> {
        if !matches!(slot, Some(Slot::Bar(_))) {
            return None;
        }
        match act? {
            Act::App(id) => self.st.tasks_for(monitor).into_iter().find(|t| t.id == *id).filter(|t| !t.windows.is_empty()).map(|t| What::Windows(t.id)),
            Act::Open(What::Shot) => Some(What::Shot),
            Act::Toggle(w)
                if self.st.cfg.bar.hover_open
                    && matches!(w, What::Home | What::Weather | What::Quick(_) | What::Widget(_) | What::Card(_) | What::Agents | What::Beam | What::Shelf | What::Totp | What::Clips) =>
            {
                Some(w.clone())
            }
            _ => None,
        }
    }

    /// Tooltips, and opening pills / window previews when pointing at them.
    fn previews(&mut self, hit: Option<(isize, Slot, Option<Place>)>, spot: Option<(Act, Option<String>)>) {
        self.hide_tip();
        // Whoever has just called the bar is still looking for something, not pointing at it.
        let calling = self.revealed.is_some() && self.screens.iter().any(|s| self.at_edge(s));
        let rest = if calling { 300 } else { 160 };
        let mon = hit.and_then(|h| self.index(h.0)).map(|k| self.screens[k].m.id).unwrap_or(self.st.primary_monitor);
        let target = self.hover_panel(mon, hit.map(|h| h.1), spot.as_ref().map(|s| &s.0));
        if self.soft {
            let over_it = matches!(hit, Some((_, s, _)) if s == Slot::Pop || matches!(s, Slot::Bar(i) if self.shown.panel.as_ref().is_some_and(|p| crate::overlay::owns_panel(&p.what, i))));
            // Diagonal hover safe-corridor: while gliding from an island into its open popover,
            // briefly brushing a neighbouring bar island must not snap the popover away.
            let in_safe_corridor = if let (Some((w, px, py)), Some(anchor), Some(panel)) = (self.pointer, self.soft_anchor, &self.shown.panel) {
                self.index(w)
                    .and_then(|n| {
                        let s = &self.screens[n];
                        let pop_r = s.surface(Slot::Pop).or_else(|| crate::overlay::grows_from(&panel.what).and_then(|i| s.surface(Slot::Bar(i)))).map(|f| f.rect)?;
                        Some(soul_core::layout::in_corridor(anchor, (px, py), pop_r))
                    })
                    .unwrap_or(false)
            } else {
                false
            };
            match (&target, self.panel()) {
                _ if self.shown.menu.is_some() => self.cancel(Tick::Unhover),
                (Some(a), Some(b)) if a == b => self.cancel(Tick::Unhover),
                // Inside the safe diagonal corridor: give the user extra grace to reach the popup.
                (Some(_), Some(_)) if in_safe_corridor => {
                    self.cancel(Tick::Unhover);
                    self.after(Tick::Tip, 280);
                }
                // Sliding intentionally from one island/app to the next switches briskly.
                (Some(_), Some(_)) => {
                    self.cancel(Tick::Unhover);
                    self.after(Tick::Tip, 95);
                }
                _ if over_it || in_safe_corridor => self.cancel(Tick::Unhover),
                _ => self.after(Tick::Unhover, 260),
            }
            if target.is_none() && spot.as_ref().is_some_and(|s| s.1.is_some()) {
                self.after(Tick::Tip, rest);
            }
        } else if (self.shown.panel.is_none() && target.is_some()) || (target.is_none() && spot.as_ref().is_some_and(|s| s.1.is_some())) {
            self.after(Tick::Tip, rest);
        }
    }
    fn hide_tip(&mut self) {
        self.cancel(Tick::Tip);
        if self.shown.tip.take().is_some() {
            self.dirty |= topic::VIEW;
        }
    }
    /// The pointer has rested on something long enough.
    pub fn show_tip(&mut self) {
        let Some((win, slot, Some(place))) = self.hover else { return };
        let Some(n) = self.index(win) else { return };
        if !matches!(self.grab, Grab::None) || self.shown.menu.is_some() {
            return;
        }
        let Some((s, r)) = self.screens[n].spot(slot, place).map(|(s, r)| (s.clone(), r)) else { return };
        let mon = self.screens[n].m.id;
        if let Some(what) = self.hover_panel(mon, Some(slot), Some(&s.act)) {
            if self.soft || self.shown.panel.is_none() {
                self.open_soft(what, mon, r);
            }
            return;
        }
        if let Some(t) = s.tip.filter(|t| !t.is_empty()) {
            let in_open = slot == Slot::Pop || matches!(slot, Slot::Bar(i) if self.shown.panel.as_ref().is_some_and(|p| crate::overlay::owns_panel(&p.what, i)));
            if self.soft && !in_open {
                self.close(false);
            }
            self.shown.tip = Some(Panel { what: What::Tip(t), monitor: mon, from: r });
            self.dirty |= topic::VIEW;
        }
    }

    fn press(&mut self, h: isize, button: Button, x: i32, y: i32) {
        let Some(n) = self.index(h) else { return };
        if matches!(self.grab, Grab::Window) {
            // Any other button means "never mind".
            win::capture(None);
            return self.let_go();
        }
        let (x, y) = self.screens[n].point(x, y);
        self.point(n, Some((x, y)));
        self.hide_tip();
        self.show_focus(None);
        let hit = self.screens[n].hit(&self.st, x, y);
        if self.shown.menu.is_some() && !matches!(hit, Some((Slot::Menu, _))) {
            self.close_menu();
            // The menu was in the way of whatever is under it: this click only closed it.
            return;
        }
        let Some((slot, place)) = hit else { return };
        let Some((spot, r)) = place.and_then(|p| self.screens[n].spot(slot, p)).map(|(s, r)| (s.clone(), r)) else {
            // On an empty part of the bar the right button still means the bar's menu.
            if self.is_island(n, slot) && button == Button::Right {
                self.open_menu(What::Menu(Menu::Bar), self.screens[n].m.id, x, y);
            } else {
                self.set_field(self.home_field());
            }
            return;
        };
        let place = place.unwrap();
        // Using a panel that opened by itself makes it stay, and gives it the keyboard.
        if self.soft && button == Button::Left && matches!(spot.act, Act::Field(_)) {
            self.keep_open(h);
        }
        win::capture(Some(h));
        match (&spot.act, button) {
            (Act::Slide(s), Button::Left) => {
                let thick = spot.r.h > 26.0;
                let grab_scale = self.screens[n].scale;
                self.grab = Grab::Slide(s.clone(), r, grab_scale, thick);
                self.slide(s, r, thick, x);
            }
            (Act::Field(f), Button::Left) => {
                self.set_field(Some(*f));
                self.place_caret(n, slot, *f, x, win::held(VK_SHIFT));
                self.grab = Grab::Text(*f, slot);
            }
            _ => {
                if button == Button::Left && matches!(slot, Slot::Bar(_)) {
                    self.squeeze(n, slot, true);
                }
                self.feel(n, slot, place, Some((x, y)));
                self.grab = Grab::Press { win: h, slot, place, label: spot.label.clone(), button, x, y, drag: spot.drag.clone(), take: spot.take };
            }
        }
    }
    /// What was pressed gives way and lights up at that point; `None` when it is let go.
    fn feel(&mut self, n: usize, slot: Slot, place: Place, at: Option<(f32, f32)>) {
        let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| {
            s.page.press(cx, place, at.map(|(x, y)| (x - s.rect.x, y - s.rect.y)))?;
            match s.page.spot(place).and_then(|p| p.pic.as_ref()) {
                Some(key) => s.page.poke(cx, key, if at.is_some() { Poke::Down } else { Poke::Up }),
                None => Ok(()),
            }
        });
    }
    /// A panel that has grown out of an island takes its place, but is not the bar.
    fn is_island(&self, n: usize, slot: Slot) -> bool {
        matches!(slot, Slot::Bar(_)) && matches!(self.screens[n].surface(slot).map(|s| &s.what), Some(What::Island(_)))
    }
    /// The glass gives way a little under the finger.
    fn squeeze(&mut self, n: usize, slot: Slot, down: bool) {
        let on = if down { self.motion.feedback() } else { self.motion.bounce() };
        let island = matches!(self.screens[n].surface(slot).map(|s| &s.what), Some(What::Island(i)) if *i != Island::Apps);
        // Letting go always counts, whatever the island has become since.
        if !down || island && !self.motion.reduced {
            let _ = self.screens[n].with(&self.st, self.motion, slot, |_, s| s.glass.press(down, on));
        }
    }

    fn release(&mut self, h: isize, button: Button, x: i32, y: i32) {
        let Some(n) = self.index(h) else { return };
        if matches!(self.grab, Grab::Window) {
            self.moved(h, x, y);
        }
        let (x, y) = self.screens[n].point(x, y);
        let monitor = self.screens[n].m.id;
        let grab = std::mem::replace(&mut self.grab, Grab::None);
        win::capture(None);
        match grab {
            Grab::Press { win, slot, place, label, button: b, .. } if win == h && b == button => {
                self.squeeze(n, slot, false);
                self.feel(n, slot, place, None);
                let hit = self.screens[n].hit(&self.st, x, y);
                let Some((spot, from)) = self.screens[n].spot(slot, place).map(|(s, r)| (s.clone(), r)) else { return };
                // The page may have changed in the meantime; then this is a different button.
                if hit != Some((slot, Some(place))) || spot.label != label {
                    return;
                }
                let at = At { monitor, slot, from, x, y };
                match button {
                    Button::Left => self.act(spot.act, at),
                    Button::Right => {
                        // The menu is about this one, so the card next to the results should be too.
                        if let Act::Result(i) = spot.act {
                            self.st.selected = i;
                            self.dirty |= topic::SEARCH;
                        }
                        let act = match (&spot.alt, slot) {
                            (Act::None, _) if self.is_island(n, slot) => Act::Open(What::Menu(Menu::Bar)),
                            (Act::TrayMenu(i), _) if win::held(VK_SHIFT) => match self.st.tray.get(*i) {
                                Some(icon) => Act::Open(What::Menu(Menu::Tray(icon.stable_id(), soul_platform::tray::owner_pid(icon)))),
                                None => spot.alt,
                            },
                            _ => spot.alt,
                        };
                        self.act(act, at);
                    }
                    Button::Middle => match (&spot.act, slot) {
                        (Act::App(id), _) => self.act(Act::NewWindow(id.clone()), at),
                        (Act::Window(w), _) => self.act(Act::CloseWindow(*w), at),
                        (_, Slot::Bar(Island::Pill)) if self.st.track.is_some() => self.act(Act::Media(soul_platform::media::Cmd::Toggle), at),
                        (_, Slot::Bar(Island::Status)) => self.act(Act::Mute, at),
                        _ => {}
                    },
                }
            }
            Grab::Press { slot, place, .. } => {
                self.squeeze(n, slot, false);
                self.feel(n, slot, place, None);
            }
            Grab::Slide(s, ..) => self.slide_end(&s),
            Grab::App(id, _) => self.drop_app(n, &id),
            Grab::StartPin(key) => self.drop_start_pin(&key),
            Grab::Island(..) => {
                self.shown.held = None;
                self.dirty |= topic::VIEW;
            }
            Grab::Window => self.drop_window(),
            _ => {}
        }
        // What was pressed may have taken the bar off this screen.
        if let Some(n) = self.screens.iter().position(|s| s.m.id == monitor) {
            self.point(n, Some((x, y)));
        }
    }
    /// The button was released where we could not see it.
    pub fn let_go(&mut self) {
        match std::mem::replace(&mut self.grab, Grab::None) {
            Grab::None => {}
            Grab::Press { win, slot, place, .. } => {
                if let Some(n) = self.index(win) {
                    self.squeeze(n, slot, false);
                    self.feel(n, slot, place, None);
                }
            }
            Grab::Slide(s, ..) => self.slide_end(&s),
            Grab::App(id, win) => {
                if let Some(n) = self.index(win) {
                    self.drop_app(n, &id);
                }
            }
            Grab::StartPin(..) => {
                self.st.start_drag = None;
                self.dirty |= topic::VIEW;
            }
            Grab::Island(..) => {
                self.shown.held = None;
                self.dirty |= topic::VIEW;
            }
            Grab::Window => {
                self.shown.cargo = None;
                self.dirty |= topic::VIEW;
            }
            Grab::Text(..) => {}
        }
    }

    fn slide(&mut self, s: &Slide, r: Rect, thick: bool, x: f32) {
        let v = if thick { (x - r.x - r.h / 2.0) / (r.w - r.h) } else { (x - r.x) / r.w };
        self.slide_to(s, v.clamp(0.0, 1.0));
    }
    pub fn slide_to(&mut self, s: &Slide, v: f32) {
        match s {
            Slide::Volume => {
                if self.st.sound.muted && v > 0.0 {
                    let _ = self.to.audio.send(audio::Cmd::ToggleMute);
                }
                (self.st.sound.volume, self.st.sound.muted) = (v, false);
                let _ = self.to.audio.send(audio::Cmd::Volume(v));
                self.dirty |= topic::SOUND;
            }
            Slide::MicVolume => {
                (self.st.sound.mic_volume, self.st.sound.mic_muted) = (v, v <= 0.001);
                let _ = self.to.audio.send(audio::Cmd::MicVolume(v));
                self.dirty |= topic::SOUND | topic::PRIVACY;
            }
            Slide::AmbientVolume => {
                self.st.ambient_vol = v;
                soul_platform::ambient::set_volume(v);
                self.dirty |= topic::SOUND | topic::VIEW;
            }
            Slide::App(exe) => {
                for x in self.st.sound.sessions.iter_mut().filter(|x| x.exe == *exe) {
                    x.volume = v;
                }
                let _ = self.to.audio.send(audio::Cmd::Session(exe.clone(), v));
                self.dirty |= topic::SOUND;
            }
            Slide::Brightness(m) => {
                for x in self.st.screens.iter_mut().filter(|x| x.monitor == *m) {
                    x.level = v;
                }
                let _ = self.to.light.send(soul_platform::power::Cmd::Set(*m, v));
                self.dirty |= topic::SOUND;
            }
            Slide::Seek => {
                if let Some(t) = &mut self.st.track {
                    (t.position, t.at) = (t.duration * v as f64, Instant::now());
                    self.dirty |= topic::MEDIA;
                }
            }
            Slide::Tint => self.set(|c| c.look.tint = 0.3 + 0.65 * v),
            Slide::GlowStrength => self.set(|c| c.look.glow_strength = (0.15 + 0.85 * v).clamp(0.15, 1.0)),
            Slide::BarScale => self.set(|c| c.bar.scale = (0.70 + 0.65 * v).clamp(0.70, 1.35)),
        }
    }
    fn slide_end(&mut self, s: &Slide) {
        // A song is moved once, when the finger lifts.
        if let (Slide::Seek, Some(t)) = (s, &self.st.track) {
            let _ = self.to.media.send(soul_platform::media::Cmd::Seek(t.position));
        }
        if matches!(s, Slide::BarScale) {
            // Update the reserved AppBar strip once the drag ends (visual scaling already happened live).
            self.reserve();
        }
    }

    fn drag_app(&mut self, n: usize, pos: f32) {
        let Grab::App(id, _) = &self.grab else { return };
        let id = id.clone();
        let scale = self.screens[n].scale;
        let vertical = self.st.cfg.bar.edge.vertical();
        let _ = self.screens[n].with(&self.st, self.motion, Slot::Bar(Island::Apps), |_, s| {
            s.page.held = Some(id.clone());
            let local = if vertical { pos - s.rect.y } else { pos - s.rect.x };
            s.page.carry(&id, local, scale, vertical)
        });
        // The others make room.
        let Some(s) = self.screens[n].surface(Slot::Bar(Island::Apps)) else { return };
        let centres: Vec<(String, f32)> = s.page.out.spots.iter().filter_map(|p| Some((p.drag.clone()?, if vertical { p.r.cy() + s.rect.y } else { p.r.cx() + s.rect.x }))).collect();
        let Some(from) = centres.iter().position(|c| c.0 == id) else { return };
        let to = drop_index(&centres.iter().map(|c| c.1).collect::<Vec<_>>(), from, pos);
        if to != from {
            let place = |st: &State, k: &str| st.order.iter().position(|o| o == k);
            if let (Some(a), Some(b)) = (place(&self.st, &id), place(&self.st, &centres[to].0)) {
                move_item(&mut self.st.order, a, b);
                self.windows();
            }
        }
    }
    fn drop_app(&mut self, n: usize, _id: &str) {
        let _ = self.screens[n].with(&self.st, self.motion, Slot::Bar(Island::Apps), |_, s| s.page.held = None);
        self.dirty |= topic::APPS;
        let pins: Vec<String> = self.st.order.iter().filter(|o| self.st.pins().contains(o)).cloned().collect();
        if pins != self.st.pins() {
            self.set(|c| c.bar.pins = Some(pins));
        }
    }
    fn drag_island(&mut self, n: usize, i: Island, pos: f32) {
        self.shown.held = Some((i, pos));
        self.dirty |= topic::VIEW;
        let vertical = self.st.cfg.bar.edge.vertical();
        // The first island after the pointer along the bar axis comes after it.
        let next = self.screens[n]
            .bar
            .iter()
            .filter(|b| b.0 != i && (if vertical { b.1.rect.cy() } else { b.1.rect.cx() }) > pos)
            .min_by(|a, b| if vertical { a.1.rect.y.total_cmp(&b.1.rect.y) } else { a.1.rect.x.total_cmp(&b.1.rect.x) })
            .map(|b| b.0);
        let mut order = self.st.cfg.bar.order.clone();
        order.retain(|o| *o != i);
        let at = next.and_then(|k| order.iter().position(|o| *o == k)).unwrap_or(order.len());
        order.insert(at, i);
        if order != self.st.cfg.bar.order {
            self.set(|c| c.bar.order = order);
        }
    }

    fn drag_start_pin(&mut self, n: usize, key: &str, x: f32, y: f32) {
        let Some(s) = self.screens[n].surface(Slot::Bar(Island::Pill)) else { return };
        let spots = s.page.body_drag_spots();
        let (lx, ly) = (x - s.rect.x, y - s.rect.y);
        let top_spots: Vec<(&str, Rect)> = spots.iter().filter_map(|(k, r)| Some((k.strip_prefix("pin:")?, *r))).collect();
        let folder_spots: Vec<(&str, Rect)> = spots.iter().filter_map(|(k, r)| Some((k.strip_prefix("in:")?, *r))).collect();

        let target = if let Some(drag_entry) = key.strip_prefix("pin:") {
            let drag_is_folder = soul_core::start_pins::folder_id(drag_entry).is_some();
            let mut found = None;
            for (idx, (entry, r)) in top_spots.iter().enumerate() {
                if r.contains(lx, ly) {
                    let mid_band = lx >= r.x + r.w * 0.22 && lx <= r.right() - r.w * 0.22;
                    if !drag_is_folder && *entry != drag_entry && mid_band {
                        found = Some(StartDrop::Group((*entry).to_string()));
                    } else {
                        let to = if lx > r.cx() { (idx + 1).min(top_spots.len().saturating_sub(1)) } else { idx };
                        found = Some(StartDrop::Reorder(to));
                    }
                    break;
                }
            }
            found
        } else if let Some(rest) = key.strip_prefix("in:") {
            let (fid, _) = rest.split_once(':').unwrap_or(("", ""));
            let own_folder_entry = soul_core::start_pins::folder_entry(fid);
            let mut found = None;
            for (idx, (entry, r)) in top_spots.iter().enumerate() {
                if r.contains(lx, ly) {
                    let mid_band = lx >= r.x + r.w * 0.22 && lx <= r.right() - r.w * 0.22;
                    if *entry != own_folder_entry && mid_band {
                        found = Some(StartDrop::Group((*entry).to_string()));
                    } else {
                        found = Some(StartDrop::Extract(Some(idx)));
                    }
                    break;
                }
            }
            if found.is_none() {
                // If dragged outside all tiles of the open folder, offer extraction back to the main grid.
                let over_own_folder = folder_spots.iter().any(|(_, r)| r.contains(lx, ly));
                if !over_own_folder {
                    found = Some(StartDrop::Extract(None));
                }
            }
            found
        } else {
            None
        };

        let next = Some(StartDrag { key: key.to_string(), target });
        if self.st.start_drag != next {
            self.st.start_drag = next;
            self.dirty |= topic::VIEW;
        }
    }

    fn drop_start_pin(&mut self, key: &str) {
        let drag = self.st.start_drag.take();
        self.dirty |= topic::VIEW;
        let Some(target) = drag.and_then(|d| d.target) else { return };
        let mut pins = crate::views::start::pinned(&self.st);
        let mut folders = self.st.cfg.bar.start_folders.clone();
        let mut opened_folder: Option<String> = None;
        let mut changed = false;

        if let Some(drag_entry) = key.strip_prefix("pin:") {
            match target {
                StartDrop::Reorder(to) => {
                    changed = soul_core::start_pins::reorder(&mut pins, drag_entry, to);
                }
                StartDrop::Group(target_entry) => {
                    if let Some(fid) = soul_core::start_pins::group_into_folder(&mut pins, &mut folders, drag_entry, &target_entry, tr("Folder")) {
                        opened_folder = Some(fid);
                        changed = true;
                    }
                }
                StartDrop::Extract(_) => {}
            }
        } else if let Some(rest) = key.strip_prefix("in:") {
            if let Some((fid, app_id)) = rest.split_once(':') {
                match target {
                    StartDrop::Group(target_entry) => {
                        if let Some(new_fid) = soul_core::start_pins::group_into_folder(&mut pins, &mut folders, app_id, &target_entry, tr("Folder")) {
                            opened_folder = Some(new_fid);
                            changed = true;
                        }
                    }
                    StartDrop::Extract(at) => {
                        changed = soul_core::start_pins::extract_from_folder(&mut pins, &mut folders, fid, app_id, at);
                        if changed && self.st.start_folder.as_deref() == Some(fid) && !folders.iter().any(|f| f.id == fid) {
                            self.st.start_folder = None;
                        }
                    }
                    StartDrop::Reorder(_) => {}
                }
            }
        }

        if changed {
            if let Some(fid) = opened_folder {
                if let Some(name) = folders.iter().find(|f| f.id == fid).map(|f| f.name.clone()) {
                    self.st.start_folder = Some(fid);
                    self.st.drafts.insert(Field::FolderName, TextBox::new(&name));
                }
            }
            self.set(|c| {
                c.bar.start_pins = Some(pins);
                c.bar.start_folders = folders;
            });
        }
    }

    fn wheel(&mut self, h: isize, delta: i32, x: i32, y: i32) {
        let Some(n) = self.index(h) else { return };
        let (x, y) = self.screens[n].point(x, y);
        let Some((slot, _)) = self.screens[n].hit(&self.st, x, y) else { return };
        let bar = matches!(self.screens[n].surface(slot).map(|s| &s.what), Some(What::Island(Island::Pill | Island::Status)));
        if bar {
            // Fine wheels send many small steps.
            self.turned += delta;
            let steps = self.turned / 60;
            if steps != 0 {
                self.turned -= steps * 60;
                self.volume(steps);
            }
            return;
        }
        let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| {
            let what = s.what.clone();
            s.page.scroll(cx, &what, -delta as f32 / 120.0 * NOTCH)
        });
        self.hover = None;
        self.point(n, Some((x, y)));
        self.point_clip();
    }
    /// Louder or quieter, and show how much.
    pub fn volume(&mut self, steps: i32) {
        let _ = self.to.audio.send(audio::Cmd::Step(steps));
        self.st.sound.volume = (self.st.sound.volume + steps as f32 / 100.0).clamp(0.0, 1.0);
        if steps > 0 {
            self.st.sound.muted = false;
        }
        self.volume_shown();
    }
    fn volume_shown(&mut self) {
        self.st.volume_until = Some(Instant::now() + Duration::from_millis(1500));
        self.dirty |= topic::SOUND | topic::PILL;
    }

    // Text.

    /// The field that has the caret when nothing else does.
    fn home_field(&self) -> Option<Field> {
        match self.panel()? {
            What::Start => Some(Field::Search),
            What::Clips => Some(Field::Clips),
            What::Chat(_) => Some(Field::ChatReply),
            What::Board if self.st.board_gallery => Some(Field::BoardSearch),
            _ => None,
        }
    }
    pub fn set_field(&mut self, f: Option<Field>) {
        if self.st.field == f {
            return;
        }
        self.commit_field();
        self.st.field = f;
        if let Some(f) = f {
            self.st.drafts.entry(f).or_default();
        }
        self.dirty |= topic::EDIT;
    }
    fn place_caret(&mut self, n: usize, slot: Slot, f: Field, x: f32, select: bool) {
        let Some((left, size)) = self.screens[n].surface(slot).and_then(|s| s.page.edit(f).map(|(r, q)| (r.x + s.rect.x, q))) else { return };
        let sh = self.gfx.shared.clone();
        let Some(t) = self.st.drafts.get_mut(&f) else { return };
        let shown = if matches!(f, Field::WifiPassword | Field::HearthKey | Field::HearthPasscode) { "•".repeat(t.len()) } else { t.text.clone() };
        t.place(sh.char_at(&shown, size, 400, x - left), select);
        self.dirty |= topic::EDIT;
    }
    /// Typing into a field; `true` when it changed the text.
    fn edit_key(&mut self, f: Field, k: VIRTUAL_KEY, ctrl: bool, shift: bool) -> bool {
        let host = self.link_host();
        let t = self.st.drafts.entry(f).or_default();
        let before = t.text.clone();
        match k {
            VK_LEFT => t.go(if ctrl { Move::WordLeft } else { Move::Left }, shift),
            VK_RIGHT => t.go(if ctrl { Move::WordRight } else { Move::Right }, shift),
            VK_HOME => t.go(Move::Start, shift),
            VK_END => t.go(Move::End, shift),
            VK_BACK => t.delete(if ctrl { Move::WordLeft } else { Move::Left }),
            VK_DELETE => t.delete(if ctrl { Move::WordRight } else { Move::Right }),
            VK_A if ctrl => t.select_all(),
            VK_C | VK_X | VK_INSERT if ctrl => {
                let s = t.selected();
                // A secret field is never copied out.
                if !s.is_empty() && !matches!(f, Field::WifiPassword | Field::HearthKey | Field::HearthPasscode) {
                    clipboard::write(host, &clipboard::Clip::Text(s));
                    if k == VK_X {
                        t.insert("");
                    }
                }
            }
            VK_V if ctrl => {
                if let Some(clipboard::Clip::Text(s)) = clipboard::read(host) {
                    t.insert(&s);
                }
            }
            _ => return false,
        }
        self.dirty |= topic::EDIT;
        self.st.drafts[&f].text != before
    }
    pub fn typed(&mut self, c: char) {
        if c.is_control() || win::held(VK_CONTROL) && !win::held(VK_MENU) {
            return;
        }
        if self.shown.menu.is_some() {
            return;
        }
        if self.st.field.is_none() {
            self.set_field(self.home_field());
        }
        let Some(f) = self.st.field else { return };
        self.show_focus(None);
        self.st.drafts.entry(f).or_default().insert(c.encode_utf8(&mut [0; 4]));
        self.dirty |= topic::EDIT;
        self.edited(f);
    }
    /// The text of a field is different now.
    pub fn edited(&mut self, f: Field) {
        match f {
            Field::Search => {
                (self.st.results, self.st.selected) = (crate::search::results(&self.st, self.st.draft(f)), 0);
                self.later(Tick::Files, 120);
                self.dirty |= topic::SEARCH;
            }
            Field::Town => self.later(Tick::Towns, 350),
            Field::Filter => self.filter_switcher(),
            Field::Clips => self.first_clip(),
            Field::BoardSearch => self.dirty |= topic::VIEW,
            _ => {}
        }
    }

    // The keyboard.

    fn key_down(&mut self, k: u16) {
        let k = VIRTUAL_KEY(k);
        let (ctrl, shift) = (win::held(VK_CONTROL), win::held(VK_SHIFT));
        if self.shown.panel.is_none() && self.shown.menu.is_none() {
            return;
        }
        let menu = self.shown.menu.is_some();
        let searching = self.panel() == Some(&What::Start) && !self.st.draft(Field::Search).trim().is_empty();
        match k {
            VK_ESCAPE if menu => return self.close_menu(),
            VK_ESCAPE => {
                match self.st.field {
                    Some(f) if !self.st.draft(f).is_empty() && matches!(f, Field::Search | Field::Filter | Field::Clips | Field::BoardSearch) => {
                        self.st.drafts.insert(f, TextBox::default());
                        self.dirty |= topic::EDIT;
                        self.edited(f);
                    }
                    Some(Field::WifiPassword) => {
                        self.set_field(None);
                        self.forget_password();
                        self.dirty |= topic::VIEW;
                    }
                    _ => self.close(true),
                }
                return;
            }
            _ if self.clips_key(k, ctrl) => return,
            VK_TAB => return self.step(if shift { -1 } else { 1 }),
            VK_UP | VK_DOWN if menu => return self.step(if k == VK_UP { -1 } else { 1 }),
            VK_UP | VK_DOWN if searching && self.focus.is_none() => {
                let n = self.st.results.len().min(crate::views::start::ROWS);
                if n > 0 {
                    self.st.selected = (self.st.selected + if k == VK_UP { n - 1 } else { 1 }) % n;
                    self.dirty |= topic::SEARCH;
                }
                return;
            }
            VK_RETURN if self.focus.is_none() => {
                if searching {
                    let hit = self.st.results.get(self.st.selected).cloned();
                    if let Some(h) = hit {
                        let admin = h.more.iter().find(|m| ctrl && matches!(m.2, Act::Admin(_))).map(|m| m.2.clone());
                        self.act(admin.unwrap_or(h.act), self.keyboard());
                    }
                } else if let Some(f) = self.st.field {
                    self.submit(f);
                } else if let Some(What::Welcome(n)) = self.panel() {
                    let next = if *n < 2 { Act::Open(What::Welcome(n + 1)) } else { Act::Close };
                    self.act(next, self.keyboard());
                }
                return;
            }
            VK_RETURN | VK_SPACE if self.focus.is_some() => return self.press_focus(false),
            VK_SPACE if self.panel() == Some(&What::Peek) => return self.close(true),
            VK_LEFT | VK_RIGHT if self.panel() == Some(&What::Peek) && self.focus.is_none() && matches!(self.st.peek.as_ref().map(|p| &p.kind), Some(soul_platform::peek::PeekKind::Pdf { .. })) => {
                self.act(Act::PeekPage(if k == VK_LEFT { -1 } else { 1 }), self.keyboard());
                return;
            }
            VK_APPS | VK_F10 if (k == VK_APPS || shift) && !menu => return self.press_focus(true),
            _ => {}
        }
        if let (Some(f), None) = (self.st.field, self.focus) {
            if self.edit_key(f, k, ctrl, shift) {
                self.edited(f);
            }
            if !matches!(k, VK_UP | VK_DOWN) {
                return;
            }
        }
        match k {
            VK_LEFT | VK_RIGHT if self.nudge(if k == VK_LEFT { -0.05 } else { 0.05 }) => {}
            VK_LEFT => self.go(-1.0, 0.0),
            VK_RIGHT => self.go(1.0, 0.0),
            VK_UP => self.go(0.0, -1.0),
            VK_DOWN => self.go(0.0, 1.0),
            _ => {}
        }
    }
    /// An action started from the keyboard happens on the open panel.
    pub fn keyboard(&self) -> At {
        let monitor = self.shown.panel.as_ref().map_or(self.st.monitor, |p| p.monitor);
        let r = self.screens.iter().find(|s| s.m.id == monitor).and_then(|s| s.island(Island::Pill)).unwrap_or_default();
        At { monitor, slot: Slot::Pop, from: r, x: r.cx(), y: r.y }
    }
    /// The surface that has the keyboard.
    pub fn front(&self) -> Option<(usize, Slot)> {
        let p = self.shown.menu.as_ref().or(self.shown.panel.as_ref())?;
        let n = self.screens.iter().position(|s| s.m.id == p.monitor)?;
        let slot = [Slot::Menu, Slot::Sheet, Slot::Pop].into_iter().find(|s| self.screens[n].surface(*s).is_some());
        Some((n, slot.or_else(|| crate::overlay::grows_from(&p.what).map(Slot::Bar))?))
    }
    /// Move the focus along the reading order.
    fn step(&mut self, by: isize) {
        let Some((n, slot)) = self.front() else { return };
        let Some(s) = self.screens[n].surface(slot) else { return };
        let all = s.page.order();
        if all.is_empty() {
            return;
        }
        let now = self.focus.filter(|f| f.1 == slot).and_then(|f| all.iter().position(|p| *p == f.2));
        let next = match now {
            Some(i) => (i as isize + by).rem_euclid(all.len() as isize) as usize,
            None if by < 0 => all.len() - 1,
            // From a field to what comes after it.
            None => {
                let field = self.st.field.and_then(|f| all.iter().position(|p| matches!(s.page.spot(*p).map(|s| &s.act), Some(Act::Field(g)) if *g == f)));
                field.map_or(0, |i| (i + 1) % all.len())
            }
        };
        self.focus_on(n, slot, all[next]);
    }
    /// Move the focus to the nearest place in a direction.
    fn go(&mut self, dx: f32, dy: f32) {
        let Some((n, slot)) = self.front() else { return };
        let Some(s) = self.screens[n].surface(slot) else { return };
        let all: Vec<(Place, Rect)> = s.page.order().into_iter().filter_map(|p| Some((p, s.page.place(p)?))).collect();
        let here = match self.focus.filter(|f| f.1 == slot).and_then(|f| s.page.place(f.2)) {
            Some(r) => r,
            None => match self.st.field.and_then(|f| s.page.edit(f)) {
                Some((r, _)) => r,
                None => return self.step(1),
            },
        };
        let best = all
            .into_iter()
            .filter_map(|(p, r)| {
                let (ox, oy) = (r.cx() - here.cx(), r.cy() - here.cy());
                let (along, across) = if dx != 0.0 { (ox * dx, (oy.abs() - (r.h + here.h) / 2.0).max(0.0)) } else { (oy * dy, (ox.abs() - (r.w + here.w) / 2.0).max(0.0)) };
                let edge = if dx != 0.0 { along - (r.w + here.w) / 2.0 } else { along - (r.h + here.h) / 2.0 };
                (edge > -4.0 && along > 1.0).then(|| (p, edge.max(0.0) + across * 3.0 + if dx != 0.0 { oy.abs() } else { ox.abs() } * 0.2))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((p, _)) = best {
            self.focus_on(n, slot, p);
        }
    }
    fn focus_on(&mut self, n: usize, slot: Slot, p: Place) {
        let act = self.screens[n].spot(slot, p).map(|s| s.0.act.clone());
        if let Some(Act::Field(f)) = act {
            // A field shows its own caret.
            self.show_focus(None);
            self.set_field(Some(f));
            return;
        }
        if self.st.field.is_some() && self.st.field != self.home_field() {
            self.set_field(None);
        }
        self.show_focus(Some((self.screens[n].input, slot, p)));
    }
    pub fn show_focus(&mut self, f: Option<(isize, Slot, Place)>) {
        if f.is_none() && self.focus.is_none() {
            return;
        }
        if let Some((w, slot, _)) = self.focus.filter(|o| f.is_none_or(|n| (n.0, n.1) != (o.0, o.1))) {
            if let Some(n) = self.index(w) {
                let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| s.page.focus(cx, &s.what.clone(), None));
            }
        }
        self.focus = f;
        if let Some((w, slot, p)) = f {
            if let Some(n) = self.index(w) {
                let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| s.page.focus(cx, &s.what.clone(), Some(p)));
                self.focus_name = self.screens[n].spot(slot, p).map(|s| s.0.label.clone()).unwrap_or_default();
            }
        }
        crate::uia::focused(self);
    }
    fn press_focus(&mut self, menu: bool) {
        let Some((w, slot, p)) = self.focus else { return };
        let Some(n) = self.index(w) else { return };
        let Some((s, r)) = self.screens[n].spot(slot, p).map(|(s, r)| (s.clone(), r)) else { return };
        // Shift+F10 opens the normal menu, never the Shift+right click action (End task).
        let act = if menu { s.alt } else { s.act };
        let (x, y) = if matches!(act, Act::Tray(_) | Act::TrayMenu(_)) { r.center_point() } else { (r.x, r.bottom()) };
        self.act(act, At { monitor: self.screens[n].m.id, slot, from: r, x, y });
    }
    /// Arrow keys on a slider change it.
    fn nudge(&mut self, by: f32) -> bool {
        let Some((w, slot, p)) = self.focus else { return false };
        let Some(n) = self.index(w) else { return false };
        let Some((Act::Slide(s), v)) = self.screens[n].spot(slot, p).map(|(s, _)| (s.act.clone(), s.value)) else { return false };
        self.slide_to(&s, (v + by).clamp(0.0, 1.0));
        self.slide_end(&s);
        true
    }
    /// After repainting: places have new numbers or are gone, and pages may be new.
    pub fn check_focus(&mut self) {
        // A list changed under its chrome: a place kept by number would be another control.
        let swapped: Vec<(isize, Slot)> = self.screens.iter_mut().flat_map(|s| s.swapped().into_iter().map(move |slot| (s.input, slot))).collect();
        if let Some((w, slot, p)) = self.focus.filter(|f| swapped.contains(&(f.0, f.1))) {
            // The tab that was pressed is still there, and the keyboard goes on from it.
            let name = self.index(w).and_then(|n| self.screens[n].spot(slot, p)).map(|s| s.0.label.as_str());
            if name != Some(self.focus_name.as_str()) {
                self.show_focus(None);
            }
        }
        if self.hover.is_some_and(|h| swapped.contains(&(h.0, h.1))) {
            self.hover = None;
        }
        if std::mem::take(&mut self.focus_tray) && self.panel() == Some(&What::Quick(Quick::Main)) && self.shown.menu.is_none() {
            if let Some((n, slot)) = self.front() {
                let p = self.screens[n].surface(slot).and_then(|s| first_tray(s.page.order().into_iter().filter_map(|p| Some((p, &s.page.spot(p)?.act)))));
                if let Some(p) = p {
                    self.focus_on(n, slot, p);
                }
            }
        } else if let Some((w, slot, p)) = self.focus {
            let there = self.index(w).is_some_and(|n| self.screens[n].spot(slot, p).is_some());
            self.show_focus(there.then_some((w, slot, p)));
        }
        if let (Some((w, x, y)), Grab::None) = (self.pointer, &self.grab) {
            if let Some(n) = self.index(w) {
                let over = self.hover;
                let hit = self.screens[n].hit(&self.st, x, y).map(|(s, p)| (w, s, p));
                if hit == over {
                    if let Some((_, slot, place)) = over {
                        let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| s.page.hover(cx, place));
                    }
                } else {
                    self.point(n, Some((x, y)));
                }
            }
        }
        if self.st.field.is_some() {
            if let Some((n, slot)) = self.front() {
                let s = &self.screens[n];
                if let Some(r) = s.surface(slot).and_then(|f| Some(f.page.caret()?.offset(f.rect.x, f.rect.y))) {
                    let r = crate::surface::px(r, s.scale);
                    win::caret(s.input, r.x as i32, r.y as i32, r.h as i32);
                }
            }
        }
    }

    // Keys pressed anywhere, from the hook.

    pub fn key(&mut self, k: keys::Key) {
        use keys::Key;
        let toggle = |a: &mut App, w: What| {
            if a.panel() == Some(&w) && !a.soft {
                a.close(true)
            } else {
                a.open(w, Some(a.here()), None)
            }
        };
        match k {
            Key::Win => {
                if self.shown.panel.is_some() && !self.soft && self.panel() != Some(&What::Start) {
                    self.close(true)
                } else {
                    toggle(self, What::Start)
                }
            }
            Key::Search => toggle(self, What::Start),
            Key::Clips => toggle(self, What::Clips),
            Key::Widgets => toggle(self, What::Board),
            Key::Notifications => {
                self.st.tab = Tab::Notes;
                if self.panel() == Some(&What::Home) && !self.soft {
                    self.close(true);
                } else {
                    self.open(What::Home, Some(self.here()), None);
                }
            }
            Key::WinX => {
                let m = self.here();
                let (x, y) = self.screen(m).map_or((80.0, 80.0), |s| {
                    let apps = s.island(Island::Apps).or_else(|| s.island(Island::Pill));
                    match apps {
                        Some(r) => (r.x + 12.0, r.cy()),
                        None => (s.ctx.w * 0.5, s.ctx.h - 60.0),
                    }
                });
                self.open_menu(What::Menu(Menu::WinX), m, x, y);
            }
            Key::ColorPicker => self.act(Act::ColorPicker, self.keyboard()),
            Key::PlainPaste => self.act(Act::PlainPaste, self.keyboard()),
            Key::Shelf => toggle(self, What::Shelf),
            Key::SpacePeek => {
                if self.panel() == Some(&What::Peek) {
                    self.close(true);
                } else {
                    crate::jobs::peek_explorer(&self.link);
                }
            }
            Key::MicMute => {
                let next = !self.st.sound.mic_muted;
                self.act(Act::MicMute, self.keyboard());
                self.say(if next { tr("Microphone muted") } else { tr("Microphone active") }, "");
            }
            Key::Snap(sk) => {
                use keys::SnapKey;
                use soul_core::layout::SnapZone;
                let hwnd = wins::foreground();
                if hwnd != 0 && !self.screens.iter().any(|s| s.input == hwnd || s.show == hwnd) {
                    match sk {
                        SnapKey::Left => {
                            let _ = wins::snap_window(hwnd, SnapZone::LeftHalf);
                        }
                        SnapKey::Right => {
                            let _ = wins::snap_window(hwnd, SnapZone::RightHalf);
                        }
                        SnapKey::Up => {
                            let _ = wins::snap_window(hwnd, SnapZone::TopHalf);
                        }
                        SnapKey::Down => {
                            let _ = wins::snap_window(hwnd, SnapZone::BottomHalf);
                        }
                        SnapKey::Maximize => {
                            let _ = wins::snap_window(hwnd, SnapZone::Maximize);
                        }
                        SnapKey::Center => {
                            let _ = wins::snap_window(hwnd, SnapZone::CenterFocus);
                        }
                        SnapKey::Topmost => {
                            self.act(Act::ToggleTopmost(hwnd), self.keyboard());
                            return;
                        }
                        SnapKey::PrevMonitor => {
                            let _ = wins::move_monitor(hwnd, -1);
                        }
                        SnapKey::NextMonitor => {
                            let _ = wins::move_monitor(hwnd, 1);
                        }
                    }
                    self.after(Tick::Windows, 120);
                }
            }
            Key::Quick => toggle(self, What::Quick(Quick::Main)),
            Key::Tray => {
                self.open(What::Quick(Quick::Main), Some(self.here()), None);
                // The icons only have places once Quick settings has been painted.
                self.focus_tray = true;
            }
            Key::App(n, new) => {
                if let Some(id) = self.st.tasks.get(n).map(|t| t.id.clone()) {
                    self.act(if new { Act::NewWindow(id) } else { Act::App(id) }, self.keyboard());
                }
            }
            Key::VolumeUp => self.volume(2),
            Key::VolumeDown => self.volume(-2),
            Key::Mute => {
                let _ = self.to.audio.send(audio::Cmd::ToggleMute);
                self.st.sound.muted ^= true;
                self.volume_shown();
            }
            Key::Switch(back) => {
                if self.st.switch.is_empty() {
                    self.windows();
                    self.switch_all = self.st.wins.iter().map(|w| w.hwnd).collect();
                    self.st.switch = self.switch_all.clone();
                    self.st.switch_app = None;
                    self.st.selected = 0;
                    self.st.drafts.remove(&Field::Filter);
                    // A quick press switches at once, without showing anything.
                    self.after(Tick::Switcher, 90);
                }
                self.choose(if back { -1 } else { 1 });
            }
            Key::SwitchKey(k) => self.switch_key(VIRTUAL_KEY(k)),
            Key::SwitchDone => {
                let to = self.st.switch.get(self.st.selected).copied();
                self.end_switch();
                if let Some(h) = to {
                    wins::activate(h);
                }
            }
        }
    }
    fn choose(&mut self, by: isize) {
        let n = self.st.switch.len();
        if n > 0 {
            self.st.selected = (self.st.selected as isize + by).rem_euclid(n as isize) as usize;
            self.dirty |= topic::VIEW;
        }
    }
    pub fn open_switcher(&mut self) {
        if keys::SWITCHING.load(Relaxed) && !self.switch_all.is_empty() {
            self.open(What::Switcher, Some(self.here()), None);
        }
    }
    pub fn end_switch(&mut self) {
        self.cancel(Tick::Switcher);
        keys::SWITCHING.store(false, Relaxed);
        self.st.switch.clear();
        self.st.switch_app = None;
        self.switch_all.clear();
        if self.panel() == Some(&What::Switcher) {
            self.close(false);
        }
    }
    fn switch_key(&mut self, k: VIRTUAL_KEY) {
        let filter = !self.st.draft(Field::Filter).is_empty();
        match k {
            VK_ESCAPE => return self.end_switch(),
            VK_LEFT => return self.choose(-1),
            VK_RIGHT => return self.choose(1),
            VK_UP | VK_DOWN => return self.go_switcher(if k == VK_UP { -1.0 } else { 1.0 }),
            VK_OEM_3 => {
                // `~` toggles same-app window filtering in Oriel Alt+Tab.
                if self.st.switch_app.is_some() {
                    self.st.switch_app = None;
                } else if let Some(h) = self.st.switch.get(self.st.selected) {
                    self.st.switch_app = self.st.owner.get(h).cloned();
                }
                self.filter_switcher();
                return;
            }
            VK_M if !filter => {
                if let Some(h) = self.st.switch.get(self.st.selected).copied() {
                    wins::minimize(h);
                    if let Some(w) = self.st.wins.iter_mut().find(|w| w.hwnd == h) {
                        w.minimized = true;
                    }
                    self.dirty |= topic::VIEW;
                }
                return;
            }
            VK_P if !filter => {
                if let Some(h) = self.st.switch.get(self.st.selected).copied() {
                    let on = !wins::is_topmost(h);
                    if wins::set_topmost(h, on) {
                        if let Some(w) = self.st.wins.iter_mut().find(|w| w.hwnd == h) {
                            w.topmost = on;
                        }
                        self.dirty |= topic::APPS | topic::VIEW;
                    }
                }
                return;
            }
            VK_DELETE => {
                if let Some(h) = self.st.switch.get(self.st.selected).copied() {
                    wins::close(h);
                    self.st.switch.retain(|x| *x != h);
                    self.switch_all.retain(|x| *x != h);
                    self.st.selected = self.st.selected.min(self.st.switch.len().saturating_sub(1));
                    self.dirty |= topic::VIEW;
                }
                return;
            }
            VK_RETURN => return self.key(keys::Key::SwitchDone),
            VIRTUAL_KEY(0x31..=0x39) if !filter => {
                let i = (k.0 - VK_1.0) as usize;
                if i < self.st.switch.len() {
                    self.st.selected = i;
                    self.key(keys::Key::SwitchDone);
                }
                return;
            }
            VK_BACK => self.st.drafts.entry(Field::Filter).or_default().delete(Move::Left),
            _ => {
                let c = unsafe { char::from_u32(MapVirtualKeyW(k.0 as u32, MAPVK_VK_TO_CHAR) & 0xffff) };
                let Some(c) = c.filter(|c| c.is_alphanumeric() || *c == ' ') else { return };
                self.st.drafts.entry(Field::Filter).or_default().insert(&c.to_lowercase().to_string());
            }
        }
        self.filter_switcher();
    }
    /// One row up or down in the Oriel Alt+Tab grid.
    fn go_switcher(&mut self, dy: f32) {
        let Some((n, slot)) = self.front() else { return };
        let Some(s) = self.screens[n].surface(slot) else { return };
        let cards: Vec<(usize, Rect)> = s.page.out.spots.iter().filter(|sp| matches!(sp.act, Act::Window(_))).enumerate().map(|(i, sp)| (i, sp.r)).collect();
        let Some((_, here)) = cards.get(self.st.selected).copied() else { return };
        let best = cards.iter().filter(|(_, r)| (r.y - here.y) * dy > 1.0).min_by(|a, b| {
            let d = |r: &Rect| (r.y - here.y).abs() * 10.0 + (r.cx() - here.cx()).abs();
            d(&a.1).total_cmp(&d(&b.1))
        });
        if let Some((i, _)) = best {
            self.st.selected = *i;
            self.dirty |= topic::VIEW;
        }
    }
    fn filter_switcher(&mut self) {
        let q = self.st.draft(Field::Filter).trim().to_string();
        let st = &self.st;
        let fits = |h: &isize| {
            if let Some(only) = &st.switch_app {
                if st.owner.get(h) != Some(only) {
                    return false;
                }
            }
            let Some(w) = st.wins.iter().find(|w| w.hwnd == *h) else { return false };
            let app = st.owner.get(h).map(|o| st.app_name(o)).unwrap_or_default();
            q.is_empty() || soul_core::search::score(&q, &app).max(soul_core::search::score(&q, &w.title)).is_some()
        };
        let v: Vec<isize> = self.switch_all.iter().filter(|h| fits(h)).copied().collect();
        self.st.switch = v;
        self.st.selected = 0;
        self.dirty |= topic::VIEW | topic::EDIT;
        if self.waiting(Tick::Switcher) {
            self.later(Tick::Switcher, 0);
        }
    }

    /// Put a panel that opened by itself under the user's control.
    fn keep_open(&mut self, h: isize) {
        self.soft = false;
        self.cancel(Tick::Unhover);
        if !self.run.hands_off {
            win::focus(h);
        }
    }

    // Dragging from other programs.

    pub fn dragged(&mut self, h: isize, at: Option<(i32, i32)>) {
        let Some(n) = self.index(h) else { return };
        match at {
            Some((x, y)) => {
                self.at_the_edge(n);
                let (x, y) = self.screens[n].point(x, y);
                let on_pill = matches!(self.screens[n].hit(&self.st, x, y), Some((Slot::Bar(Island::Pill), _)));
                if on_pill && self.shown.panel.is_none() {
                    if let (m, Some(r)) = (self.screens[n].m.id, self.screens[n].island(Island::Pill)) {
                        self.open_soft(What::Shelf, m, r);
                    }
                }
                self.cancel(Tick::Unhover);
            }
            None => self.after(Tick::Unhover, 350),
        }
    }
    pub fn dropped(&mut self, _h: isize, files: Vec<String>, text: Option<String>) {
        use soul_core::stash::StashKind;
        if !files.is_empty() {
            let added = self.st.shelf.add_paths(&files, util::now());
            self.keep(StashKind::Files(files));
            if added > 0 {
                self.unsaved.shelf = true;
                self.after(Tick::Save, 500);
                self.sync_beam_shared();
            }
            self.dirty |= topic::LISTS | topic::VIEW | topic::PILL;
        } else if let Some(t) = text.filter(|t| !t.trim().is_empty()) {
            self.keep(StashKind::Text(t));
        }
        self.after(Tick::Unhover, 1600);
    }
    /// Asked for by a screen reader.
    pub fn asked(&mut self, h: isize, id: usize, what: Ask) {
        let Some((slot, place)) = crate::uia::decode(id) else { return };
        let Some(n) = self.index(h) else { return };
        let Some((s, r)) = self.screens[n].spot(slot, place).map(|(s, r)| (s.clone(), r)) else { return };
        match (what, &s.act) {
            (Ask::Focus, _) => self.focus_on(n, slot, place),
            (Ask::Value(v), Act::Slide(x)) => {
                self.slide_to(x, v);
                self.slide_end(x);
            }
            (Ask::Text(t), Act::Field(f)) => {
                self.set_field(Some(*f));
                self.st.drafts.insert(*f, TextBox::new(&t));
                self.dirty |= topic::EDIT;
                self.edited(*f);
            }
            _ => self.act(s.act, At { monitor: self.screens[n].m.id, slot, from: r, x: r.x, y: r.bottom() }),
        }
    }

    /// Beside the pointer, far enough for its shadow not to change the colour being picked.
    pub fn cursor_tip(&mut self, text: String, x: i32, y: i32) {
        let id = util::monitor_at(x, y);
        let Some(s) = self.screens.iter().find(|s| s.m.id == id) else { return };
        let (ux, uy) = s.point(x - s.m.x, y - s.m.y);
        let side = if ux + 180.0 > s.ctx.w { -90.0 } else { 90.0 };
        self.shown.picker = Some(Panel { what: What::Tip(text), monitor: id, from: rect(ux + side - 20.0, uy + 10.0, 40.0, 20.0) });
        self.dirty |= topic::VIEW;
    }
}

fn first_tray<'a>(mut spots: impl Iterator<Item = (Place, &'a Act)>) -> Option<Place> {
    spots.find_map(|(p, a)| matches!(a, Act::Tray(_)).then_some(p))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn win_b_skips_controls_and_hidden_icons() {
        let controls = [(Place::Chrome(0), &Act::Wifi(true))];
        assert_eq!(first_tray(controls.into_iter()), None);
        let icons = [(Place::Chrome(1), &Act::Tray(3)), (Place::Chrome(2), &Act::Tray(6))];
        assert_eq!(first_tray(controls.into_iter().chain(icons)), Some(Place::Chrome(1)));
    }
}
