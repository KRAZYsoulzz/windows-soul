//! Doing what was asked for.
use crate::app::{App, Tick};
use crate::jobs;
use crate::overlay::{owns_panel, Slot};
use crate::state::*;
use crate::surface::{Poke, STEP};
use crate::views::topic;
use soul_core::edit::TextBox;
use soul_core::i18n::tr;
use soul_core::removal::Remove;
use soul_core::stash::StashKind;
use soul_core::store::{OwnEvent, Todo};
use soul_core::{quickadd, Rect};
use soul_platform::{apps, audio, clipboard, media, net, notify, power, taskbar, tray, util, wallpaper, wins};
use std::time::{Duration, Instant};

/// Where an action was started.
#[derive(Clone)]
pub struct At {
    pub monitor: isize,
    pub slot: Slot,
    pub from: Rect,
    pub x: f32,
    pub y: f32,
}

impl App {
    pub fn act(&mut self, a: Act, at: At) {
        // A menu is gone once something was chosen from it.
        if at.slot == Slot::Menu {
            self.close_menu();
        }
        match a {
            Act::None | Act::Slide(_) => {}
            Act::Open(What::Menu(m)) => {
                // A menu of the bar has nothing to do with the panel that is open next to it.
                if matches!(&at.slot, Slot::Bar(i) if self.panel().is_some_and(|p| !owns_panel(p, i))) {
                    self.close(false);
                }
                self.open_menu(What::Menu(m), at.monitor, at.x, at.y)
            }
            // It must not take the keyboard from whatever the screenshot is for.
            Act::Open(What::Shot) => self.open_soft(What::Shot, at.monitor, at.from),
            Act::Open(w) => {
                let from = matches!(w, What::Windows(_)).then_some(at.from);
                self.open(w, Some(at.monitor), from)
            }
            Act::Toggle(w) => {
                if self.is_open(&w, at.monitor) && !self.soft {
                    self.close(true)
                } else {
                    let from = if matches!(w, What::Widget(soul_core::config::Island::Apps)) {
                        Some(at.from)
                    } else if let Slot::Bar(clicked) = &at.slot {
                        self.screen(at.monitor).and_then(|s| s.island(clicked))
                    } else {
                        None
                    };
                    self.open(w, Some(at.monitor), from)
                }
            }
            Act::Close => self.close(true),

            Act::App(id) => self.app(&id),
            Act::Windows(id) => self.open(What::Windows(id), Some(at.monitor), Some(at.from)),
            Act::Launch(id) => self.launch(id, false),
            Act::Admin(id) => self.launch(id, true),
            Act::NewWindow(id) => self.launch(id, false),
            Act::Pin(id) => {
                let mut v = self.st.pins().to_vec();
                if !v.contains(&id) {
                    v.push(id);
                }
                self.set(|c| c.bar.pins = Some(v));
            }
            Act::Unpin(id) => {
                let mut v = self.st.pins().to_vec();
                v.retain(|p| *p != id);
                self.set(|c| c.bar.pins = Some(v));
            }
            Act::StartPin(id, on) => {
                let mut v = crate::views::start::pinned(&self.st);
                v.retain(|p| *p != id);
                if on {
                    v.push(id);
                }
                self.set(|c| c.bar.start_pins = Some(v));
            }
            Act::Uninstall(id) => {
                self.expect();
                self.close(false);
                if let Some(a) = self.st.app(&id).cloned() {
                    if matches!(a.remove, Remove::Package(_)) {
                        self.say(&tr("Uninstalling {}").replace("{}", &a.name), "");
                    }
                    jobs::uninstall(&self.link, a);
                }
            }
            Act::HideApp(id) => self.set(|c| c.bar.hidden_apps.push(id)),
            Act::ChooseIcon(id) => {
                self.close(false);
                jobs::choose_icon(&self.link, id);
            }
            Act::ResetIcon(id) => self.set(|c| {
                c.bar.icons.remove(&id);
            }),
            Act::CloseApp(id) => {
                for h in self.windows_of(&id) {
                    wins::close(h);
                }
            }
            Act::EndTask(id) => {
                let mut pids: Vec<u32> = self.st.wins.iter().filter(|w| self.st.owner.get(&w.hwnd) == Some(&id)).map(|w| w.pid).collect();
                pids.sort_unstable();
                pids.dedup();
                let failed = pids.into_iter().filter(|p| !wins::end_task(*p)).count();
                if failed > 0 {
                    self.say(tr("Windows did not allow it"), &self.st.app_name(&id));
                }
            }
            Act::EndProcess(pid) => {
                if !wins::end_task(pid) {
                    self.say(tr("Windows did not allow it"), "");
                }
            }
            Act::Window(h) => {
                self.close(false);
                wins::activate(h);
            }
            Act::CloseWindow(h) => {
                wins::close(h);
                self.after(Tick::Windows, 200);
            }
            Act::MinimizeWindow(h) => {
                wins::minimize(h);
                self.after(Tick::Windows, 120);
            }
            Act::ToggleTopmost(h) => {
                let on = !wins::is_topmost(h);
                if wins::set_topmost(h, on) {
                    if let Some(w) = self.st.wins.iter_mut().find(|w| w.hwnd == h) {
                        w.topmost = on;
                    }
                    self.say(if on { tr("Pinned on top") } else { tr("Unpinned from top") }, &wins::title(h));
                    self.dirty |= topic::APPS | topic::VIEW;
                } else {
                    self.say(tr("Windows did not allow it"), &wins::title(h));
                }
            }
            Act::SnapWindow(h, zone) => {
                self.close(false);
                if wins::snap_window(h, zone) {
                    wins::front(h);
                    self.after(Tick::Windows, 150);
                } else {
                    self.say(tr("This window stays where it is"), tr("It runs as administrator, so Windows does not let others move it."));
                }
            }
            Act::HearthToggleChore(idx) => {
                if let Some(h) = &mut self.st.hearth {
                    if let Some(ch) = h.chores.get_mut(idx) {
                        ch.done = !ch.done;
                        let (id, done) = (ch.id.clone(), ch.done);
                        if let Ok(json) = serde_json::to_string_pretty(h) {
                            let _ = soul_core::store::write_atomic(&soul_platform::util::data_dir().join("hearth.json"), json.as_bytes());
                        }
                        if !id.is_empty() {
                            jobs::hearth_patch_chore(&self.link, idx, id, done);
                        }
                        self.dirty |= topic::AGENDA | topic::VIEW;
                    }
                }
            }
            Act::HearthAddGrocery(item) => {
                let item = item.trim().to_string();
                if !item.is_empty() {
                    if let Some(h) = &mut self.st.hearth {
                        h.groceries_left = h.groceries_left.saturating_add(1);
                    }
                    let pref = if self.st.cfg.general.name.is_empty() { self.st.user.clone() } else { self.st.cfg.general.name.clone() };
                    jobs::hearth_add_grocery(&self.link, item.clone(), pref);
                    self.say("Hearth", &format!("{}: {item}", tr("Added to groceries")));
                    self.dirty |= topic::AGENDA | topic::VIEW;
                }
            }
            Act::HearthSendMsg(body) => {
                let body = body.trim().to_string();
                if !body.is_empty() {
                    let author = if self.st.cfg.general.name.is_empty() { self.st.user.split(' ').next().unwrap_or("Me").to_string() } else { self.st.cfg.general.name.clone() };
                    if let Some(h) = &mut self.st.hearth {
                        h.messages.insert(0, soul_core::feeds::HearthMsg { id: String::new(), author: author.clone(), body: body.clone() });
                        h.messages.truncate(5);
                    }
                    let pref = if self.st.cfg.general.name.is_empty() { self.st.user.clone() } else { self.st.cfg.general.name.clone() };
                    jobs::hearth_send_msg(&self.link, author, body, pref);
                    self.dirty |= topic::AGENDA | topic::VIEW;
                }
            }
            Act::HearthConnect => {
                let passcode = self.st.draft(Field::HearthPasscode).trim().to_string();
                self.st.drafts.insert(Field::HearthPasscode, TextBox::default());
                let url = self.st.draft(Field::HearthUrl).trim().to_string();
                let key = self.st.draft(Field::HearthKey).trim().to_string();
                let app_url = self.st.draft(Field::HearthAppUrl).trim().to_string();
                let pref = if self.st.cfg.general.name.is_empty() { self.st.user.clone() } else { self.st.cfg.general.name.clone() };
                self.st.hearth_status = tr("Connecting…").into();
                jobs::hearth_connect_passcode(&self.link, url, key, app_url, passcode, pref);
                self.dirty |= topic::VIEW;
            }
            Act::HearthSaveSync => {
                let mut sync = jobs::load_hearth_sync();
                sync.url = self.st.draft(Field::HearthUrl).trim().to_string();
                sync.key = self.st.draft(Field::HearthKey).trim().to_string();
                sync.household_id = self.st.draft(Field::HearthHousehold).trim().to_string();
                sync.app_url = self.st.draft(Field::HearthAppUrl).trim().to_string();
                match jobs::save_hearth_sync(&sync) {
                    Ok(()) => {
                        self.st.hearth_sync_ready = sync.is_connected();
                        self.st.hearth_status.clear();
                        self.say("Hearth", tr("Saved — syncing now"));
                        self.later(Tick::Hearth, 0);
                    }
                    Err(e) => self.say(tr("That did not work"), &e.to_string()),
                }
                self.dirty |= topic::VIEW;
            }
            Act::FocusMediaApp => {
                if let Some(t) = self.st.track.clone() {
                    let app = self.st.apps.iter().find(|a| a.id.eq_ignore_ascii_case(&t.app) || a.name.eq_ignore_ascii_case(&t.app)).map(|a| a.id.clone());
                    if let Some(id) = app {
                        self.app(&id);
                    } else if let Some(hwnd) = self.st.wins.iter().find(|w| w.aumid.eq_ignore_ascii_case(&t.app) || w.exe.to_ascii_lowercase().contains(&t.app.to_ascii_lowercase())).map(|w| w.hwnd) {
                        self.close(false);
                        wins::activate(hwnd);
                    }
                }
            }
            Act::MicMute => {
                self.st.sound.mic_muted ^= true;
                let _ = self.to.audio.send(audio::Cmd::MicToggleMute);
                self.say(tr("Microphone"), if self.st.sound.mic_muted { tr("Muted") } else { tr("Active") });
                self.dirty |= topic::SOUND | topic::PRIVACY;
            }
            Act::MicDevice(id) => {
                self.st.sound.mic_device.clone_from(&id);
                let _ = self.to.audio.send(audio::Cmd::MicDevice(id));
                self.dirty |= topic::SOUND;
            }
            Act::BluetoothToggle(address, name, on) => {
                let _ = self.to.net.send(net::Cmd::BluetoothToggle(address, name, on));
                self.dirty |= topic::NET;
            }

            Act::Media(c) => {
                if c == media::Cmd::Toggle {
                    // Do not wait for the player to answer.
                    if let Some(t) = &mut self.st.track {
                        (t.position, t.at, t.playing) = (t.now(), Instant::now(), !t.playing);
                        self.dirty |= topic::MEDIA;
                    }
                }
                let _ = self.to.media.send(c);
            }
            Act::Timer(s) => self.timer(s, false),
            Act::Focus => self.timer(self.st.cfg.home.focus_minutes * 60, true),
            Act::TimerPause => {
                if let Some(t) = &mut self.st.timer {
                    match t.paused.take() {
                        Some(left) => t.ends = Instant::now() + left,
                        None => t.paused = Some(t.left()),
                    }
                }
                self.cancel(Tick::Second);
                self.dirty |= topic::TIMER;
            }
            Act::TimerStop => {
                let was_focus = self.st.timer.take().is_some_and(|t| t.focus);
                if was_focus {
                    self.restore_focus_assist();
                }
                self.cancel(Tick::Second);
                self.dirty |= topic::TIMER;
            }

            Act::Tab(t) => {
                self.set_field(None);
                self.st.tab = t;
                self.dirty |= topic::VIEW;
            }
            Act::Paste(id) => self.paste(id),
            Act::StashCopy(id) => self.copy_item(id),
            Act::Sort(s) => self.sort_clips(s),
            Act::Edit(p) => self.draw_on(p),
            Act::StashPin(id) => {
                if let Some(i) = self.st.stash.items.iter_mut().find(|i| i.id == id) {
                    i.pinned ^= true;
                }
                self.forget_pictures(vec![]);
            }
            Act::StashDelete(id) => {
                let gone = self.st.stash.remove(id);
                self.forget_pictures(gone);
            }
            Act::StashClear => {
                let gone = self.st.stash.clear();
                self.forget_pictures(gone);
            }
            Act::TodoDone(i) => {
                if let Some(t) = self.st.todos.get_mut(i) {
                    t.done ^= true;
                }
                self.todos_changed();
            }
            Act::TodoDelete(i) => {
                if i < self.st.todos.len() {
                    self.st.todos.remove(i);
                }
                self.todos_changed();
            }
            Act::ChatSend(id) => {
                let text = self.st.draft(Field::ChatReply).trim().to_string();
                if text.is_empty() {
                    return;
                }
                self.st.drafts.remove(&Field::ChatReply);
                self.st.chat_error = None;
                let mut thread_name = String::new();
                if let Some(t) = self.st.chat_threads.iter_mut().find(|x| x.id == id) {
                    thread_name = t.name.clone();
                    t.unread = 0;
                    t.messages.push(soul_platform::chat::ChatMessage { from_me: true, text: text.clone(), ts: util::now().max(0) as u64 });
                    if t.messages.len() > 30 {
                        let drop_n = t.messages.len() - 30;
                        t.messages.drain(..drop_n);
                    }
                }
                if let Some(bridge) = &self.chat_bridge {
                    bridge.send_reply(id.clone(), thread_name, text);
                } else {
                    self.st.chat_error = Some((id, "Extension bridge offline".into()));
                }
                self.dirty |= topic::VIEW | topic::EDIT;
            }
            Act::ChatDismiss(id) => {
                self.st.chat_dismissed.insert(id.clone());
                if self.panel() == Some(&What::Chat(id)) {
                    self.close(false);
                }
                self.dirty |= topic::VIEW | topic::APPS;
            }
            Act::WidgetSettings(w) => {
                self.st.widget_settings = w;
                self.dirty |= topic::VIEW | topic::WEATHER | topic::EDIT;
            }
            Act::SportsPickerLeague(code) => {
                if self.st.sports_picker_league.as_deref() == Some(code.as_str()) {
                    self.st.sports_picker_league = None;
                } else {
                    self.st.sports_picker_league = Some(code);
                }
                self.dirty |= topic::VIEW | topic::WEATHER;
            }
            Act::ToggleSportsTeam(entry) => {
                let Some((league, abbr)) = entry.split_once(':') else { return };
                let (league, abbr) = (league.trim().to_ascii_lowercase(), abbr.trim().to_ascii_uppercase());
                self.set(|c| {
                    let mut list = soul_core::feeds::parse_sports_teams(&c.feeds.sports_teams);
                    if let Some(pos) = list.iter().position(|(l, t)| l == &league && t == &abbr) {
                        list.remove(pos);
                    } else {
                        list.push((league.clone(), abbr.clone()));
                    }
                    c.feeds.sports_teams = list.into_iter().map(|(l, t)| format!("{l}:{t}")).collect::<Vec<_>>().join(", ");
                });
                self.st.drafts.remove(&Field::SportsTeams);
            }
            Act::SportsLeague(league) => {
                if self.st.sports_league != league {
                    self.st.sports_league = league.clone();
                    self.st.sports_expanded = None;
                    if !league.is_empty() {
                        self.st.league_games.clear();
                        jobs::sports_league(&self.link, league);
                    }
                    self.dirty |= topic::WEATHER | topic::VIEW;
                }
            }
            Act::SportsExpand(key) => {
                if self.st.sports_expanded.as_deref() == Some(key.as_str()) {
                    self.st.sports_expanded = None;
                } else {
                    self.st.sports_expanded = Some(key.clone());
                    // On-demand fetch ESPN live/final drive if this is an NFL game without drive data yet.
                    let need_drive = self
                        .st
                        .league_games
                        .iter()
                        .chain(self.st.games.iter())
                        .find(|g| g.event_id == key || g.matchup == key)
                        .filter(|g| g.league == "NFL" && !g.event_id.is_empty() && g.drive_plays.is_empty() && (g.live || g.final_game))
                        .map(|g| g.event_id.clone());
                    if let Some(eid) = need_drive {
                        jobs::sports_drive(&self.link, eid);
                    }
                }
                self.dirty |= topic::WEATHER | topic::VIEW;
            }
            Act::ChatFocus => {
                if let Some(bridge) = &self.chat_bridge {
                    bridge.request_focus();
                }
                if let Some(w) = self.st.wins.iter().find(|w| w.title.to_ascii_lowercase().contains("facebook") || w.title.to_ascii_lowercase().contains("messenger")) {
                    wins::activate(w.hwnd);
                }
            }
            Act::DismissAgent(id) => {
                if let Some(phase) = self.st.agents.iter().flatten().find(|a| a.id == id).map(|a| a.phase) {
                    self.st.dismissed_agents.insert(id.clone(), phase);
                }
                if self.st.toast.as_ref().is_some_and(|t| t.to == To::Thread(id.clone())) {
                    self.st.toast = None;
                }
                self.dirty |= topic::APPS | topic::PILL | topic::VIEW;
            }
            Act::ClearDoneAgents => {
                if let Some(list) = &self.st.agents {
                    for a in list.iter().filter(|a| matches!(a.phase, soul_core::agents::Phase::Done | soul_core::agents::Phase::Failed)) {
                        self.st.dismissed_agents.insert(a.id.clone(), a.phase);
                    }
                }
                if self.st.toast.as_ref().is_some_and(|t| matches!(t.to, To::Thread(ref id) if self.st.dismissed_agents.contains_key(id))) {
                    self.st.toast = None;
                }
                self.dirty |= topic::APPS | topic::PILL | topic::VIEW;
            }
            Act::AgentVoice(id) => self.open_agent(id, at, true),
            Act::Agent(id) => self.open_agent(id, at, false),
            Act::NoteOpen(id) => {
                let note = self.st.notes.iter().find(|n| n.id == id).or(self.st.toast.as_ref().map(|t| &t.note)).cloned();
                self.dismiss(id);
                if let Some(n) = note.filter(|n| !n.aumid.is_empty()) {
                    self.app(&self.st.sender(&n));
                    self.close(false);
                }
            }
            Act::NoteAction(id, idx) => {
                let Some(note) = self.st.notes.iter().find(|n| n.id == id).cloned() else { return };
                let Some(action) = note.actions.get(idx).cloned() else { return };
                if action.activation == soul_core::toast::Activation::System {
                    self.dismiss(id);
                    return;
                }
                let mut inputs = vec![];
                if let Some(input_id) = action.input_id.clone() {
                    let reply = self.st.draft(Field::NoteReply(id)).trim().to_string();
                    if reply.is_empty() {
                        self.set_field(Some(Field::NoteReply(id)));
                        return;
                    }
                    inputs.push((input_id, reply));
                }
                let _ = self.to.notes.send(notify::Cmd::Invoke { id, aumid: note.aumid, app: note.app, arguments: action.arguments, activation: action.activation, inputs });
                self.drop_note_local(id);
                if matches!(action.activation, soul_core::toast::Activation::Foreground | soul_core::toast::Activation::Protocol) {
                    self.close(false);
                }
            }
            Act::NoteReply(id) => self.send_note_reply(id),
            Act::NoteDismiss(id) => self.dismiss(id),
            Act::NoteDismissApp(key) => {
                let ids: Vec<u32> = self.st.notes.iter().filter(|n| crate::views::home::note_group_key(n) == key).map(|n| n.id).collect();
                for id in ids {
                    self.dismiss(id);
                }
            }
            Act::NotesClear => {
                let _ = self.to.notes.send(notify::Cmd::Clear);
                self.st.notes.clear();
                self.st.toast = None;
                self.st.drafts.retain(|f, _| !matches!(f, Field::NoteReply(_)));
                if matches!(self.st.field, Some(Field::NoteReply(_))) {
                    self.set_field(None);
                }
                self.dirty |= topic::NOTES;
            }
            Act::ToggleDnd => {
                let next = !self.st.dnd_active();
                let was_cfg = self.st.cfg.alerts.do_not_disturb;
                self.st.focus_override = None;
                self.set(|c| c.alerts.do_not_disturb = next);
                if was_cfg == next {
                    self.sync_focus_assist();
                    self.dirty |= topic::VIEW | topic::NOTES;
                }
            }
            Act::CopyCode => {
                if let Some(c) = self.st.code.clone() {
                    if self.copy(&c.digits) {
                        self.st.code = Some(Code { copied: true, until: Instant::now() + Duration::from_millis(1800), ..c });
                        self.dirty |= topic::PILL;
                    }
                }
            }

            Act::Day(d) => {
                self.st.day = d;
                self.dirty |= topic::VIEW;
            }
            Act::Month => {
                self.st.month ^= true;
                self.dirty |= topic::VIEW;
            }
            Act::EventDelete(i) => {
                if i < self.st.own.len() {
                    self.st.own.remove(i);
                }
                self.events_changed();
            }
            Act::Field(f) => self.set_field(Some(f)),
            Act::Submit(f) => self.submit(f),
            Act::Result(i) => {
                if let Some(h) = self.st.results.get(i).cloned() {
                    if !h.frecency_key.is_empty() {
                        self.st.frecency.record(&h.frecency_key, util::now());
                        self.unsaved.frecency = true;
                        self.after(Tick::Save, 800);
                    }
                    self.act(h.act, at);
                }
            }

            Act::Session(s) => {
                self.close(false);
                self.save();
                match s {
                    Session::Lock => util::session::lock(),
                    Session::Sleep => util::session::sleep(),
                    Session::SignOut => util::session::sign_out(),
                    Session::Restart => util::session::restart(),
                    Session::ShutDown => util::session::shut_down(),
                }
            }

            Act::Wifi(on) => {
                self.st.net.wifi = Some(on);
                let _ = self.to.net.send(net::Cmd::WifiPower(on));
                self.dirty |= topic::NET;
            }
            Act::Bluetooth(on) => {
                self.st.net.bluetooth = Some(on);
                let _ = self.to.net.send(net::Cmd::BluetoothPower(on));
                self.dirty |= topic::NET;
            }
            Act::Connect(ssid, ask) => {
                if ask {
                    self.st.drafts.insert(Field::WifiPassword, TextBox::default());
                    self.st.wifi_ask = Some(ssid);
                    self.set_field(Some(Field::WifiPassword));
                    self.dirty |= topic::VIEW;
                } else {
                    self.st.wifi_ask = None;
                    let _ = self.to.net.send(net::Cmd::Connect(ssid, None));
                }
            }
            Act::ForgetWifi(profile) => {
                let matches_ask = self.st.wifi_ask.as_deref() == Some(profile.as_str())
                    || self.st.net.networks.iter().any(|w| (w.profile == profile || w.ssid == profile) && self.st.wifi_ask.as_deref() == Some(w.ssid.as_str()));
                if matches_ask {
                    self.st.wifi_ask = None;
                    self.set_field(None);
                }
                let _ = self.to.net.send(net::Cmd::Forget(profile));
                self.dirty |= topic::NET;
            }
            Act::Disconnect => {
                let _ = self.to.net.send(net::Cmd::Disconnect);
            }
            Act::Output(id) => {
                self.st.sound.device.clone_from(&id);
                let _ = self.to.audio.send(audio::Cmd::Device(id));
                self.dirty |= topic::SOUND;
            }
            Act::Mute => {
                self.st.sound.muted ^= true;
                let _ = self.to.audio.send(audio::Cmd::ToggleMute);
                self.dirty |= topic::SOUND;
            }
            Act::MuteApp(exe, on) => {
                for s in self.st.sound.sessions.iter_mut().filter(|s| s.exe == exe) {
                    s.muted = on;
                }
                let _ = self.to.audio.send(audio::Cmd::SessionMute(exe, on));
                self.dirty |= topic::SOUND;
            }
            Act::SessionDevice(pid, dev_id) => {
                for s in self.st.sound.sessions.iter_mut().filter(|s| s.pid == pid) {
                    s.output = dev_id.clone();
                }
                let _ = self.to.audio.send(audio::Cmd::SessionDevice(pid, dev_id));
                self.shown.menu = None;
                self.dirty |= topic::SOUND | topic::VIEW;
            }
            Act::Mode(m) => {
                power::set_mode(m);
                self.st.mode = power::mode();
                self.dirty |= topic::POWER;
            }
            Act::Plan(id) => {
                power::set_plan(id);
                self.st.plans = power::plans();
                self.st.mode = power::mode();
                self.dirty |= topic::POWER;
            }

            Act::Tray(i) => {
                let again = self.tray_click.take().is_some_and(|(k, t)| k == i && t.elapsed() < tray::double_click_time());
                if !again {
                    self.tray_click = Some((i, Instant::now()));
                    self.later(Tick::TrayClick, tray::double_click_time().as_millis() as u64);
                }
                self.tray_icon(i, at, if again { tray::Click::Double } else { tray::Click::Left });
            }
            Act::TrayMenu(i) => self.tray_icon(i, at, tray::Click::Right),
            Act::PinTray(id) => self.set(|c| {
                c.bar.hidden_tray.retain(|x| x != &id);
                if !c.bar.pinned_tray.contains(&id) {
                    c.bar.pinned_tray.push(id.clone());
                }
            }),
            Act::UnpinTray(id) => self.set(|c| {
                c.bar.pinned_tray.retain(|x| x != &id);
            }),
            Act::HideTray(id) => self.set(|c| {
                c.bar.pinned_tray.retain(|x| x != &id);
                if !c.bar.hidden_tray.contains(&id) {
                    c.bar.hidden_tray.push(id.clone());
                }
            }),

            Act::Wallpaper(p) => util::thread("set wallpaper", move || {
                wallpaper::set(&p);
            }),
            Act::ScreenDay(d) => {
                self.st.screen_day = d.clamp(-59, 0);
                self.dirty |= topic::VIEW | topic::SCREEN;
            }
            Act::Url(u) => {
                self.expect();
                self.close(false);
                let shot = u.starts_with("ms-screenclip:");
                util::thread("open", move || {
                    if shot {
                        // Our own panel should not be in the picture.
                        std::thread::sleep(Duration::from_millis(350));
                    }
                    util::open(&u);
                });
            }
            Act::Reveal(p) => {
                self.expect();
                self.close(false);
                util::thread("open", move || util::reveal(&p));
            }
            Act::Copy(t) => {
                if self.copy(&t) {
                    self.close(true);
                    self.say(tr("Copied"), &t);
                }
            }
            Act::Town(t) => {
                self.st.drafts.insert(Field::Town, TextBox::default());
                self.set_field(None);
                self.set(|c| c.weather.town = Some(t));
            }
            Act::Set(f) => self.set(|c| f(c)),
            Act::Autostart(on) => {
                if let Err(e) = crate::install::set_autostart(on) {
                    self.say(tr("That did not work"), &e.message());
                }
                self.st.autostart = crate::install::autostart();
                self.dirty |= topic::VIEW;
            }
            Act::ClaudeSetup => {
                match crate::install::claude_setup() {
                    Ok(()) => self.say("Claude Code", tr("Connected. The limits appear after its next answer.")),
                    Err(e) => self.say(tr("That did not work"), &e),
                }
                self.st.claude_ready = crate::install::claude_ready();
                self.dirty |= topic::VIEW | topic::LIMITS;
            }
            Act::LookForUpdate => self.look_for_update(),
            Act::Update => {
                if let (Some(r), false) = (self.st.update.newer().cloned(), self.st.update.busy()) {
                    self.st.update.stage = Stage::Fetching(0.0);
                    self.dirty |= topic::UPDATE;
                    crate::update::fetch(&self.link, r, self.run.trial);
                }
            }
            Act::ColorPicker => {
                self.close(false);
                crate::pick::colour(&self.link);
            }
            Act::KeepAwake(mins) => {
                self.cancel(Tick::Awake);
                match mins {
                    None => {
                        self.st.keep_awake = None;
                        power::keep_awake(false);
                        self.say(tr("Keep awake off"), "");
                    }
                    Some(0) => {
                        self.st.keep_awake = Some(None);
                        power::keep_awake(true);
                        self.say(tr("Keeping screen awake"), tr("Until turned off"));
                    }
                    Some(m) => {
                        let until = Instant::now() + Duration::from_secs(m * 60);
                        self.st.keep_awake = Some(Some(until));
                        power::keep_awake(true);
                        self.at(Tick::Awake, until);
                        self.say(tr("Keeping screen awake"), &soul_core::date::span((m * 60) as i64));
                    }
                }
                self.dirty |= topic::POWER | topic::VIEW;
            }
            Act::SetRefreshRate(dev, hz) => {
                let link = self.link.clone();
                util::thread("refresh-rate", move || {
                    let _ = soul_platform::display::set_refresh_rate(&dev, hz);
                    jobs::displays(&link);
                });
            }
            Act::SetHdr(low, high, tgt, on) => {
                let link = self.link.clone();
                util::thread("hdr", move || {
                    let _ = soul_platform::display::set_hdr(low, high, tgt, on);
                    jobs::displays(&link);
                });
            }
            Act::SetMonitorInput(mon, code) => {
                let link = self.link.clone();
                let label = soul_platform::display::input_label(code);
                self.say(tr("Switching input"), &label);
                util::thread("ddc-input", move || {
                    let _ = soul_platform::display::set_input(mon, code);
                    std::thread::sleep(Duration::from_millis(400));
                    jobs::displays(&link);
                });
            }
            Act::SelectDisplay(idx) => {
                if !self.st.displays.is_empty() {
                    self.st.display_idx = idx.min(self.st.displays.len() - 1);
                    self.dirty |= topic::VIEW;
                }
            }
            Act::RescueSnapshot => {
                let count = self.snapshot_rescue_now();
                self.say(tr("Window layout saved"), &format!("{count} {}", tr("windows")));
            }
            Act::RescueRestore => {
                let n = self.restore_rescue_now();
                if n > 0 {
                    self.say(tr("Window Rescue"), &format!("{n} {}", tr("windows restored")));
                } else {
                    self.say(tr("Window Rescue"), tr("All windows are already in place"));
                }
            }
            Act::RescueUndo => {
                let moves = self.st.rescue.take_undo();
                let n = wins::apply_rescue(&moves);
                if n > 0 {
                    self.say(tr("Undone"), &format!("{n} {}", tr("windows moved back")));
                }
                self.dirty |= topic::VIEW;
            }
            Act::ShelfAdd(paths) => {
                let added = self.st.shelf.add_paths(&paths, util::now());
                self.shown.menu = None;
                if added > 0 {
                    self.unsaved.shelf = true;
                    self.after(Tick::Save, 500);
                    self.sync_beam_shared();
                    self.say(tr("Parked in Drop Shelf"), &format!("{added} {}", if added == 1 { tr("item") } else { tr("items") }));
                }
                self.dirty |= topic::LISTS | topic::VIEW | topic::PILL;
            }
            Act::ShelfRemove(path) => {
                if self.st.shelf.remove(&path) {
                    self.unsaved.shelf = true;
                    self.after(Tick::Save, 500);
                    self.sync_beam_shared();
                    self.dirty |= topic::LISTS | topic::VIEW | topic::PILL;
                }
            }
            Act::ShelfClear => {
                self.st.shelf.clear();
                self.st.shelf_zip_status.clear();
                self.unsaved.shelf = true;
                self.after(Tick::Save, 500);
                self.sync_beam_shared();
                self.dirty |= topic::LISTS | topic::VIEW | topic::PILL;
            }
            Act::ShelfZip => {
                let paths = self.st.shelf.paths();
                if !paths.is_empty() {
                    self.st.shelf_zip_status = tr("Creating ZIP archive…").into();
                    self.dirty |= topic::VIEW;
                    jobs::zip_shelf(&self.link, paths);
                }
            }
            Act::ShelfCopyPaths => {
                let joined = self.st.shelf.paths().join("\r\n");
                if !joined.is_empty() && self.copy(&joined) {
                    self.say(tr("Copied paths"), &format!("{} {}", self.st.shelf.items.len(), tr("items")));
                }
            }
            Act::ShelfDragAll => {
                let paths = self.st.shelf.paths();
                if !paths.is_empty() {
                    let _ = crate::take::start(&self.link, crate::take::Load::Files(paths));
                }
            }
            Act::ShelfDragOne(path) => {
                if std::path::Path::new(&path).exists() {
                    let _ = crate::take::start(&self.link, crate::take::Load::Files(vec![path]));
                }
            }
            Act::Peek(path) => {
                self.shown.menu = None;
                jobs::peek_path(&self.link, path);
            }
            Act::PeekPage(delta) => {
                if let Some(p) = &self.st.peek {
                    if let soul_platform::peek::PeekKind::Pdf { page, page_count, .. } = p.kind {
                        if page_count > 1 {
                            let target = (page as i64 + delta as i64).clamp(0, (page_count - 1) as i64) as u32;
                            if target != page {
                                jobs::peek_pdf_page(&self.link, p.path.clone(), target);
                            }
                        }
                    }
                }
            }
            Act::PlainPaste => {
                let direct = self.shown.panel.is_none();
                if let Some(clipboard::Clip::Text(t)) = clipboard::read(self.link_host()) {
                    self.paste_plain(t, direct);
                } else {
                    self.say(tr("Clipboard has no text"), "");
                }
            }
            Act::PasteSnippet(text) => {
                self.paste_plain(text, false);
            }
            Act::DeleteSnippet(trig) => {
                if self.st.snippets.remove(&trig) {
                    self.unsaved.snippets = true;
                    self.after(Tick::Save, 500);
                    self.dirty |= topic::VIEW | topic::SEARCH;
                }
            }
            Act::ToggleTweak(id, enable) => {
                let guarded = self.st.cfg.tweaks.guarded.clone();
                let link = self.link.clone();
                util::thread("apply-tweak", move || {
                    let _ = soul_platform::tweaks::apply(id, enable);
                    jobs::refresh_tweaks(&link, guarded);
                });
                if let Some(t) = self.st.tweaks.iter_mut().find(|x| x.id == id) {
                    t.enabled = enable;
                }
                if self.st.cfg.tweaks.guarded.contains_key(id) {
                    self.set(|c| {
                        c.tweaks.guarded.insert(id.into(), enable);
                    });
                }
                self.dirty |= topic::VIEW;
            }
            Act::GuardTweak(id, guard) => {
                let cur = self.st.tweaks.iter().find(|t| t.id == id).is_some_and(|t| t.enabled);
                self.set(|c| {
                    if guard {
                        c.tweaks.guarded.insert(id.into(), cur);
                    } else {
                        c.tweaks.guarded.remove(id);
                    }
                });
                jobs::refresh_tweaks(&self.link, self.st.cfg.tweaks.guarded.clone());
            }
            Act::RestoreDriftedTweaks => {
                let drifted = self.st.tweaks_drifted.clone();
                let guarded = self.st.cfg.tweaks.guarded.clone();
                let link = self.link.clone();
                util::thread("restore-tweaks", move || {
                    for (id, _, want) in drifted {
                        let _ = soul_platform::tweaks::apply(&id, want);
                    }
                    jobs::refresh_tweaks(&link, guarded);
                });
                self.say(tr("Tweaks restored"), "");
            }
            Act::BeamToggle => {
                self.toggle_beam();
            }
            Act::BeamCopyUrl => {
                if let Some(u) = self.st.beam_url.clone() {
                    if self.copy(&u) {
                        self.say(tr("Copied link"), &u);
                    }
                }
            }
            Act::BeamOpenFolder => {
                let dir = std::env::var_os("USERPROFILE").map(std::path::PathBuf::from).unwrap_or_else(std::env::temp_dir).join("Downloads").join("Soul Beam");
                let _ = std::fs::create_dir_all(&dir);
                util::open(&dir.to_string_lossy());
            }
            Act::AppsMgrTab(startup) => {
                self.st.apps_mgr_startup_tab = startup;
                if startup {
                    jobs::refresh_startup(&self.link);
                }
                self.dirty |= topic::VIEW;
            }
            Act::CheckAppUpdates => {
                if !self.st.updates_busy {
                    self.st.updates_busy = true;
                    self.st.updates_status = tr("Scanning…").into();
                    self.dirty |= topic::VIEW;
                    jobs::check_app_updates(&self.link);
                }
            }
            Act::UpgradeApp(id) => {
                if !self.st.updates_busy {
                    self.st.updates_busy = true;
                    self.st.updates_status = format!("{} {id}…", tr("Updating"));
                    self.dirty |= topic::VIEW;
                    jobs::upgrade_app(&self.link, id);
                }
            }
            Act::UpgradeAllApps => {
                if !self.st.updates_busy {
                    self.st.updates_busy = true;
                    self.st.updates_status = tr("Updating all apps…").into();
                    self.dirty |= topic::VIEW;
                    jobs::upgrade_all_apps(&self.link);
                }
            }
            Act::ToggleStartup(idx) => {
                if let Some(item) = self.st.startup_items.get_mut(idx) {
                    let next = !item.enabled;
                    item.enabled = next;
                    let cloned = item.clone();
                    let link = self.link.clone();
                    util::thread("startup-toggle", move || {
                        let _ = soul_platform::apps_mgr::set_startup_enabled(&cloned, next);
                        jobs::refresh_startup(&link);
                    });
                    self.dirty |= topic::VIEW;
                }
            }
            Act::TotpCopy(id) => {
                let unix = util::now().max(0) as u64;
                if let Some((name, code)) = self.st.totp_accounts.iter().find(|a| a.id == id).and_then(|a| Some((a.display_name(), a.code_at(unix)?.0))) {
                    if self.copy_sensitive(&code) {
                        self.st.totp_copied_id = Some((id, Instant::now() + Duration::from_secs(2)));
                        self.say(&format!("{name}: 2FA code"), tr("Copied to clipboard"));
                        self.dirty |= topic::VIEW | topic::CLOCK;
                        if self.panel() == Some(&What::Start) {
                            self.close(true);
                        }
                    }
                }
            }
            Act::TotpAdd => {
                self.submit(Field::TotpAdd);
            }
            Act::TotpDelete(id) => {
                let before = self.st.totp_accounts.len();
                self.st.totp_accounts.retain(|a| a.id != id);
                if self.st.totp_accounts.len() != before {
                    let _ = soul_platform::vault::save(&crate::app::file("vault.bin"), &self.st.totp_accounts);
                    self.dirty |= topic::VIEW;
                }
            }
            Act::ToggleNightLight => {
                let next = !self.st.night_light.unwrap_or(false);
                let link = self.link.clone();
                util::thread("night-light", move || {
                    if !soul_platform::display::set_night_light(next) {
                        util::open("ms-settings:nightlight");
                    }
                    std::thread::sleep(Duration::from_millis(120));
                    jobs::displays(&link);
                });
                self.st.night_light = Some(next);
                self.dirty |= topic::POWER | topic::VIEW;
            }
            Act::EmptyRecycleBin => {
                jobs::empty_bin(&self.link, self.link_host());
            }
            Act::EjectDrive(letter) => {
                jobs::eject_drive(&self.link, letter);
            }
            Act::DesktopPrev => {
                soul_platform::desktops::prev();
                jobs::desktops(&self.link);
            }
            Act::DesktopNext => {
                soul_platform::desktops::next();
                jobs::desktops(&self.link);
            }
            Act::DesktopNew => {
                soul_platform::desktops::create_new();
                jobs::desktops(&self.link);
            }
            Act::DesktopClose => {
                soul_platform::desktops::close_current();
                jobs::desktops(&self.link);
            }
            Act::DesktopGo(target) => {
                soul_platform::desktops::switch_to(self.st.desktops.current, target);
                self.st.desktops.current = target;
                self.dirty |= topic::VIEW;
                jobs::desktops(&self.link);
            }
            Act::BoardTab(gallery) => {
                self.st.board_gallery = gallery;
                self.st.board_settings_instance = None;
                self.st.board_drag = None;
                if gallery {
                    self.st.board_edit = false;
                    self.set_field(Some(Field::BoardSearch));
                } else {
                    self.set_field(None);
                }
                self.dirty |= topic::VIEW | topic::EDIT;
            }
            Act::BoardCat(cat) => {
                self.st.board_cat = cat;
                self.dirty |= topic::VIEW;
            }
            Act::BoardEdit => {
                self.st.board_edit ^= true;
                self.st.board_drag = None;
                if !self.st.board_edit {
                    self.st.board_settings_instance = None;
                }
                self.dirty |= topic::VIEW;
            }
            Act::BoardPin(id) => {
                let default_size = soul_core::widgets::find_runtime(&self.st.custom_widgets, &id).map_or(soul_core::config::WidgetSize::Compact, |w| w.default_size);
                let mut created_inst = String::new();
                self.set(|c| {
                    let inst = soul_core::config::next_instance_id(&c.board.widgets, &id);
                    created_inst = inst.clone();
                    c.board.widgets.push(soul_core::config::PinnedWidget::new(id.clone(), inst, default_size));
                });
                if id.starts_with(soul_core::custom_widgets::CUSTOM_PREFIX) {
                    self.refresh_custom_widgets(true);
                }
                self.say(tr("Pinned to board"), &created_inst);
            }
            Act::BoardUnpin(instance_id) => {
                if self.st.board_settings_instance.as_deref() == Some(instance_id.as_str()) {
                    self.st.board_settings_instance = None;
                }
                self.set(|c| c.board.widgets.retain(|w| w.instance_id != instance_id));
            }
            Act::BoardResize(instance_id) => {
                self.set(|c| {
                    if let Some(w) = c.board.widgets.iter_mut().find(|w| w.instance_id == instance_id) {
                        w.size = soul_core::widgets::next_size(w.size);
                    }
                });
            }
            Act::BoardMove(instance_id, delta) => {
                self.set(|c| {
                    if let Some(i) = c.board.widgets.iter().position(|w| w.instance_id == instance_id) {
                        let to = (i as isize + delta as isize).clamp(0, c.board.widgets.len().saturating_sub(1) as isize) as usize;
                        if to != i {
                            let item = c.board.widgets.remove(i);
                            c.board.widgets.insert(to, item);
                        }
                    }
                });
            }
            Act::BoardSettings(instance_id) => {
                if let Some(pinned) = self.st.cfg.board.widgets.iter().find(|w| w.instance_id == instance_id).cloned() {
                    let specs = crate::views::board::setting_specs(&self.st, &pinned);
                    for (idx, (key, _, _)) in specs.iter().enumerate() {
                        if let Some(&field) = crate::views::board::SETTING_FIELDS.get(idx) {
                            let val = pinned.settings.get(key).cloned().unwrap_or_default();
                            self.st.drafts.insert(field, soul_core::edit::TextBox::new(&val));
                        }
                    }
                    self.st.board_settings_instance = Some(instance_id);
                    self.set_field(Some(Field::WidgetSetting0));
                    self.dirty |= topic::VIEW | topic::EDIT;
                }
            }
            Act::BoardSettingsClose => {
                self.st.board_settings_instance = None;
                self.set_field(None);
                self.dirty |= topic::VIEW | topic::EDIT;
            }
            Act::BoardSettingsSave => {
                if let Some(inst_id) = self.st.board_settings_instance.take() {
                    if let Some(pinned) = self.st.cfg.board.widgets.iter().find(|w| w.instance_id == inst_id).cloned() {
                        let specs = crate::views::board::setting_specs(&self.st, &pinned);
                        let mut updated = pinned.settings.clone();
                        for (idx, (key, _, _)) in specs.iter().enumerate() {
                            if let Some(&field) = crate::views::board::SETTING_FIELDS.get(idx) {
                                let val = self.st.draft(field).trim().to_string();
                                if val.is_empty() {
                                    updated.remove(key);
                                } else {
                                    updated.insert(key.clone(), val);
                                }
                            }
                        }
                        let widget_id = pinned.id.clone();
                        let saved_settings = updated.clone();
                        self.set(|c| {
                            if let Some(w) = c.board.widgets.iter_mut().find(|w| w.instance_id == inst_id) {
                                w.settings = updated.clone();
                            }
                        });
                        if widget_id == "weather" {
                            let city = saved_settings.get("city").cloned().unwrap_or_default();
                            let lat = saved_settings.get("lat").and_then(|s| s.parse::<f64>().ok());
                            let lon = saved_settings.get("lon").and_then(|s| s.parse::<f64>().ok());
                            if !city.is_empty() || (lat.is_some() && lon.is_some()) {
                                jobs::instance_weather(&self.link, inst_id, city, lat, lon);
                            }
                        } else if widget_id.starts_with(soul_core::custom_widgets::CUSTOM_PREFIX) {
                            self.refresh_custom_widgets(true);
                        }
                    }
                    self.set_field(None);
                    self.dirty |= topic::VIEW | topic::EDIT;
                }
            }
            Act::BoardSettingsPinBar(instance_id) => {
                if let Some(pinned) = self.st.cfg.board.widgets.iter().find(|w| w.instance_id == instance_id).cloned() {
                    let isl = soul_core::config::Island::Card(format!("{}#{}", pinned.id, pinned.instance_id));
                    self.set(|c| {
                        if c.bar.order.contains(&isl) {
                            c.bar.order.retain(|x| *x != isl);
                        } else {
                            c.bar.order.push(isl.clone());
                        }
                    });
                }
            }
            Act::OpenWidgetsDir => {
                let dir = jobs::widgets_dir();
                let _ = std::fs::create_dir_all(&dir);
                util::open(&dir.to_string_lossy());
            }
            Act::CreateSampleWidget => {
                let dir = jobs::widgets_dir();
                let _ = std::fs::create_dir_all(&dir);
                let mut slug = "github-status".to_string();
                let mut path = dir.join(format!("{slug}.toml"));
                let mut n = 2usize;
                while path.exists() {
                    slug = format!("github-status-{n}");
                    path = dir.join(format!("{slug}.toml"));
                    n += 1;
                }
                let content = soul_core::custom_widgets::sample_widget_toml(&slug);
                if soul_core::store::write_atomic(&path, content.as_bytes()).is_ok() {
                    jobs::load_custom_widgets(&self.link);
                    self.say(tr("Created custom widget"), &path.file_name().unwrap_or_default().to_string_lossy());
                }
            }
            Act::CopyImage(path) => {
                let ok = if let Ok(bytes) = std::fs::read(&path) {
                    if path.to_ascii_lowercase().ends_with(".png") {
                        clipboard::write(self.link_host(), &clipboard::Clip::Png(bytes))
                    } else if let Ok(px) = soul_platform::image::decode(&bytes, 0) {
                        clipboard::write(self.link_host(), &clipboard::Clip::Image(px))
                    } else {
                        false
                    }
                } else {
                    false
                };
                if ok {
                    self.say(tr("Copied image"), "");
                }
            }
            Act::OcrImage(path) => {
                self.say(tr("Reading text…"), "");
                jobs::ocr(&self.link, path);
            }
            Act::StashTransform(id, kind) => {
                if let Some(StashKind::Text(t)) = self.st.stash.get(id).map(|i| i.kind.clone()) {
                    if let Some(out) = soul_core::stash::transform(&t, kind) {
                        if self.copy(&out) {
                            self.keep(StashKind::Text(out));
                            self.say(tr(kind.label()), tr("Copied"));
                        }
                    }
                }
            }
            Act::SetProfile(prof) => {
                use soul_core::config::Profile;
                self.set(|c| {
                    c.quick.profile = prof;
                    match prof {
                        Profile::Default => {
                            c.alerts.do_not_disturb = false;
                        }
                        Profile::Work => {
                            c.alerts.do_not_disturb = true;
                        }
                        Profile::Gaming => {
                            c.alerts.do_not_disturb = true;
                            c.games.step_aside = true;
                        }
                        Profile::Chill => {
                            c.alerts.do_not_disturb = false;
                        }
                    }
                });
                match prof {
                    Profile::Default => {
                        let _ = power::set_mode(power::Mode::Balanced);
                        self.act(Act::KeepAwake(None), at);
                    }
                    Profile::Work => {
                        let _ = power::set_mode(power::Mode::Balanced);
                        self.act(Act::KeepAwake(Some(60)), at);
                    }
                    Profile::Gaming => {
                        let _ = power::set_mode(power::Mode::Performance);
                        self.act(Act::KeepAwake(Some(0)), at);
                    }
                    Profile::Chill => {
                        let _ = power::set_mode(power::Mode::Efficiency);
                        self.act(Act::KeepAwake(None), at.clone());
                        if self.st.night_light == Some(false) {
                            self.act(Act::ToggleNightLight, at);
                        }
                    }
                }
                self.st.mode = power::mode();
                self.say(tr("Profile active"), &format!("{prof:?}"));
                self.dirty |= topic::POWER | topic::VIEW;
            }
            Act::NoteAdd(body) => {
                let body = body.trim().to_string();
                if !body.is_empty() {
                    let id = util::now().max(1) as u64;
                    let title = body.lines().next().unwrap_or("").chars().take(36).collect();
                    self.st.vault.notes.insert(0, soul_core::store::StickyNote { id, title, body, pinned: false, updated: util::now() });
                    self.st.vault.notes.truncate(24);
                    self.unsaved.vault = true;
                    self.after(Tick::Save, 500);
                    self.say(tr("Note saved"), "");
                    self.dirty |= topic::VIEW;
                }
            }
            Act::NoteRemove(id) => {
                self.st.vault.notes.retain(|n| n.id != id);
                self.unsaved.vault = true;
                self.after(Tick::Save, 500);
                self.dirty |= topic::VIEW;
            }
            Act::NoteCopy(id) => {
                if let Some(text) = self.st.vault.notes.iter().find(|n| n.id == id).map(|n| n.body.clone()) {
                    if self.copy(&text) {
                        self.say(tr("Copied"), &text.chars().take(48).collect::<String>());
                    }
                }
            }
            Act::FlushDns => {
                jobs::flush_dns(&self.link);
            }
            Act::Soundscape(mode) => {
                let next = if self.st.ambient == mode { soul_platform::ambient::Soundscape::Off } else { mode };
                self.st.ambient = next;
                soul_platform::ambient::set_volume(self.st.ambient_vol);
                soul_platform::ambient::set_mode(next);
                self.dirty |= topic::SOUND | topic::VIEW;
            }
            Act::ExportBackup => {
                let date = self.st.today().key();
                let dst = util::data_dir().join(format!("backup-{date}.toml"));
                if self.st.cfg.save(&dst).is_ok() {
                    let s = dst.to_string_lossy().into_owned();
                    util::reveal(&s);
                    self.say(tr("Backup exported"), &format!("backup-{date}.toml"));
                } else {
                    self.say(tr("That did not work"), "");
                }
            }
            Act::Quit => {
                soul_platform::ambient::stop();
                power::keep_awake(false);
                self.quit();
            }
            Act::RestartExplorer => util::thread("explorer", || {
                let mut pids: Vec<u32> = taskbar::explorer_bars().into_iter().map(wins::pid).collect();
                pids.dedup();
                for p in pids {
                    wins::end(p);
                }
                // Windows usually starts it again by itself.
                std::thread::sleep(Duration::from_secs(3));
                if taskbar::explorer_bars().is_empty() {
                    util::run("explorer.exe", "", false);
                }
            }),
        }
    }

    fn windows_of(&self, id: &str) -> Vec<isize> {
        self.st.tasks.iter().find(|t| t.id == id).map(|t| t.windows.clone()).unwrap_or_default()
    }
    /// A click on an app: start it, bring it forward, put it away, or go to its next window.
    pub(crate) fn focus_app(&mut self, id: &str) {
        self.app(id);
    }
    fn app(&mut self, id: &str) {
        let w = self.windows_of(id);
        let front = w.iter().position(|h| *h == self.st.active);
        let away = front.is_some_and(|i| self.st.wins.iter().any(|x| x.hwnd == w[i] && x.minimized));
        let Some(first) = w.first().copied() else {
            return self.launch(id.to_string(), false);
        };
        match front.filter(|_| !away) {
            Some(i) if w.len() == 1 => {
                self.close(false);
                self.poke(id, Poke::Dip);
                wins::minimize(w[i]);
            }
            Some(_) => {
                self.close(false);
                self.poke(id, Poke::Hop(STEP));
                // The one at the very back comes next, so clicking again goes through all of them.
                wins::activate(*w.last().unwrap());
            }
            None => {
                self.close(false);
                self.poke(id, Poke::Hop(STEP));
                wins::activate(first);
            }
        }
    }
    fn launch(&mut self, id: String, admin: bool) {
        self.expect();
        self.close(false);
        self.starts(&id);
        util::thread("launch", move || {
            apps::launch(&id, admin);
        });
    }
    fn timer(&mut self, secs: i64, focus: bool) {
        if focus && self.focus_prior.is_none() {
            self.focus_prior = match self.st.focus_sync {
                notify::FocusSync::Synced(level) => Some(level),
                _ => Some(if self.st.dnd_active() { notify::FocusLevel::from(self.st.cfg.alerts.focus_profile) } else { notify::FocusLevel::Off }),
            };
        }
        self.st.timer = Some(Timer { total: secs, ends: Instant::now() + Duration::from_secs(secs.max(1) as u64), paused: None, focus });
        if focus {
            self.sync_focus_assist();
        }
        self.cancel(Tick::Second);
        self.dirty |= topic::TIMER;
        if self.panel() == Some(&What::Start) {
            self.close(true);
        }
    }
    fn drop_note_local(&mut self, id: u32) {
        if id != 0 {
            self.st.notes.retain(|n| n.id != id);
            self.st.drafts.remove(&Field::NoteReply(id));
            if self.st.field == Some(Field::NoteReply(id)) {
                self.set_field(None);
            }
        }
        if self.st.toast.as_ref().is_some_and(|t| t.note.id == id) {
            self.st.toast = None;
        }
        self.dirty |= topic::NOTES | topic::VIEW;
    }
    fn send_note_reply(&mut self, id: u32) {
        let Some(note) = self.st.notes.iter().find(|n| n.id == id).cloned() else { return };
        let reply = self.st.draft(Field::NoteReply(id)).trim().to_string();
        if reply.is_empty() {
            self.set_field(Some(Field::NoteReply(id)));
            return;
        }
        let input_id = note.inputs.first().map(|i| i.id.clone()).unwrap_or_default();
        let action = note.actions.iter().find(|a| a.input_id.as_deref() == Some(input_id.as_str())).or_else(|| note.actions.iter().find(|a| a.input_id.is_some()));
        let (arguments, activation) = action.map_or((String::new(), soul_core::toast::Activation::Background), |a| (a.arguments.clone(), a.activation));
        let _ = self.to.notes.send(notify::Cmd::Invoke { id, aumid: note.aumid, app: note.app, arguments, activation, inputs: vec![(input_id, reply)] });
        self.drop_note_local(id);
    }
    fn dismiss(&mut self, id: u32) {
        if id != 0 {
            let _ = self.to.notes.send(notify::Cmd::Remove(id));
        }
        self.drop_note_local(id);
    }
    fn tray_icon(&mut self, i: usize, at: At, c: tray::Click) {
        // Keyboard users can have their pointer on an entirely different monitor.
        if let (Some(t), Some(screen)) = (self.st.tray.get(i), self.screen(at.monitor)) {
            let rect = Self::screen_rect(screen, at.from);
            tray::update_icon_rect(t, rect);
            let x = screen.m.x + (at.x * screen.scale).round() as i32;
            let y = screen.m.y + (at.y * screen.scale).round() as i32;
            tray::click(t, c, x, y);
        }
    }
    pub fn copy(&self, t: &str) -> bool {
        // Automatic checks leave the user's clipboard alone.
        if self.run.hands_off {
            return true;
        }
        clipboard::write(self.link_host(), &clipboard::Clip::Text(t.into()))
    }
    pub fn copy_sensitive(&self, t: &str) -> bool {
        if self.run.hands_off {
            return true;
        }
        clipboard::write_sensitive_text(self.link_host(), t)
    }
    fn todos_changed(&mut self) {
        self.unsaved.todos = true;
        self.after(Tick::Save, 500);
        self.dirty |= topic::LISTS;
    }
    fn events_changed(&mut self) {
        self.unsaved.own = true;
        self.after(Tick::Save, 500);
        self.dirty |= topic::AGENDA;
    }

    /// Enter in a field, or the button next to it.
    pub fn submit(&mut self, f: Field) {
        let text = self.st.draft(f).trim().to_string();
        let clear = |a: &mut App| {
            a.st.drafts.insert(f, TextBox::default());
            a.dirty |= topic::EDIT;
        };
        match f {
            Field::ChatReply => {
                if let Some(What::Chat(id)) = self.panel().cloned() {
                    self.act(Act::ChatSend(id), self.keyboard());
                }
            }
            Field::Search | Field::Filter | Field::Clips | Field::BoardSearch => {}
            Field::WidgetSetting0 | Field::WidgetSetting1 | Field::WidgetSetting2 | Field::WidgetSetting3 | Field::WidgetSetting4 | Field::WidgetSetting5 => {
                let at = At { monitor: self.st.monitor, slot: Slot::Sheet, from: soul_core::rect(0.0, 0.0, 0.0, 0.0), x: 0.0, y: 0.0 };
                self.act(Act::BoardSettingsSave, at);
            }
            Field::Todo | Field::Agenda => {
                let today = self.st.today();
                let Some(e) = quickadd::parse(&text, today) else { return };
                // On another day's page a day has to be named only to mean a different one.
                let day = if f == Field::Agenda && e.day == today { self.st.day } else { e.day };
                match (f, e.minutes) {
                    (Field::Todo, None) => {
                        self.st.todos.push(Todo { text: e.title, done: false, day });
                        self.todos_changed();
                    }
                    (_, m) => {
                        self.st.own.push(OwnEvent { title: e.title, start: day.at(m.unwrap_or(0)) });
                        self.events_changed();
                        if f == Field::Todo {
                            self.st.day = day;
                        }
                    }
                }
                clear(self);
            }
            Field::Timer => {
                if let Some(s) = quickadd::duration(&text) {
                    clear(self);
                    self.set_field(None);
                    self.timer(s, false);
                }
            }
            Field::WifiPassword => {
                if let Some(ssid) = self.st.wifi_ask.take() {
                    let _ = self.to.net.send(net::Cmd::Connect(ssid, Some(self.st.draft(f).to_string())));
                }
                clear(self);
                self.set_field(None);
                self.dirty |= topic::VIEW;
            }
            Field::Town => {
                if let Some(t) = self.st.towns.first().cloned() {
                    clear(self);
                    self.set_field(None);
                    self.set(|c| c.weather.town = Some(t));
                }
            }
            Field::Calendar => {
                let url = text.replacen("webcal://", "https://", 1);
                if url.starts_with("http://") {
                    self.say(tr("Only addresses that start with https:// work"), "");
                } else if url.starts_with("https://") {
                    clear(self);
                    self.set_field(None);
                    self.set(|c| {
                        if !c.feeds.calendars.contains(&url) {
                            c.feeds.calendars.push(url)
                        }
                    });
                }
            }
            Field::Limits => {
                // Explorer copies paths in quotes.
                let from = text.trim().trim_matches('"').to_string();
                if from.starts_with("http://") {
                    self.say(tr("Only addresses that start with https:// work"), "");
                } else if from.starts_with("https://") || std::path::Path::new(&from).is_file() {
                    clear(self);
                    self.set_field(None);
                    self.set(|c| {
                        if !c.ai.sources.contains(&from) {
                            c.ai.sources.push(from)
                        }
                    });
                } else if !from.is_empty() {
                    self.say(tr("There is no such file"), &from);
                }
            }
            Field::HearthGrocery => {
                if !text.is_empty() {
                    clear(self);
                    self.act(Act::HearthAddGrocery(text), self.keyboard());
                }
            }
            Field::HearthMsg => {
                if !text.is_empty() {
                    clear(self);
                    self.act(Act::HearthSendMsg(text), self.keyboard());
                }
            }
            Field::CustomBang => {
                if let Some((k, u)) = text.split_once(' ') {
                    let (k, u) = (k.trim().to_ascii_lowercase(), u.trim().to_string());
                    if !k.is_empty() && u.starts_with("https://") {
                        clear(self);
                        self.set_field(None);
                        self.set(|c| {
                            c.search.bangs.insert(k, u);
                        });
                    } else {
                        self.say(tr("Only addresses that start with https:// work"), "");
                    }
                }
            }
            Field::HearthPasscode => {
                if !text.is_empty() {
                    self.set_field(None);
                    self.act(Act::HearthConnect, self.keyboard());
                }
            }
            Field::HearthUrl | Field::HearthKey | Field::HearthHousehold | Field::HearthAppUrl => {
                self.set_field(None);
            }
            Field::Scratchpad => {
                if !text.is_empty() {
                    clear(self);
                    self.act(Act::NoteAdd(text), self.keyboard());
                }
            }
            Field::TotpAdd => {
                if !text.is_empty() {
                    match soul_core::totp::parse_input(&text, util::now().max(1) as u64) {
                        Ok(acc) => {
                            self.st.totp_error.clear();
                            self.st.totp_accounts.push(acc);
                            let _ = soul_platform::vault::save(&crate::app::file("vault.bin"), &self.st.totp_accounts);
                            clear(self);
                            self.set_field(None);
                            self.dirty |= topic::VIEW;
                        }
                        Err(err) => {
                            self.st.totp_error = tr(err).into();
                            self.dirty |= topic::VIEW;
                        }
                    }
                }
            }
            Field::SnippetAdd => {
                if let Some((trig, body)) = text.split_once('|') {
                    if self.st.snippets.add(trig.trim(), "", body.trim()) {
                        self.unsaved.snippets = true;
                        self.after(Tick::Save, 500);
                        clear(self);
                        self.set_field(None);
                        self.dirty |= topic::VIEW | topic::SEARCH;
                    }
                }
            }
            Field::NoteReply(id) => self.send_note_reply(id),
            Field::Name | Field::Font | Field::Github | Field::NflTeam | Field::SportsTeams | Field::AutoQuiet | Field::GlowColor => self.set_field(None),
        }
    }
    /// Fields that hold a setting take effect when they are left.
    pub fn commit_field(&mut self) {
        let Some(f) = self.st.field else { return };
        let t = self.st.draft(f).trim().to_string();
        match f {
            Field::Name => self.set(|c| c.general.name = t),
            Field::Font => self.set(|c| c.look.font = t),
            Field::Github => {
                // A pasted address of the profile is fine too.
                let name = t.trim_end_matches('/').rsplit(['/', '@']).next().unwrap_or("").to_string();
                self.set(|c| c.feeds.github = name)
            }
            Field::NflTeam => {
                let team = t.trim().to_ascii_uppercase();
                self.set(|c| c.feeds.nfl_team = team)
            }
            Field::SportsTeams => self.set(|c| c.feeds.sports_teams = t),
            Field::AutoQuiet => {
                let list: Vec<String> = t.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
                self.set(|c| c.alerts.auto_quiet = list);
            }
            Field::GlowColor => {
                if t.is_empty() {
                    self.set(|c| c.look.glow_color.clear());
                } else if let Some(col) = soul_core::color::Color::parse(&t) {
                    let hex = col.hex();
                    self.set(|c| {
                        c.look.glow = true;
                        c.look.glow_color = hex.clone();
                    });
                } else {
                    self.say(tr("Invalid hex colour"), tr("Use #rrggbb (e.g. #ff55aa)"));
                }
            }
            _ => {}
        }
    }

    /// The colour under the pointer, and the click that takes it.
    pub fn picked(&mut self, p: Option<(soul_core::color::Color, i32, i32, bool)>) {
        self.shown.picker = None;
        self.dirty |= topic::VIEW;
        let Some((c, x, y, taken)) = p else { return };
        let hex = c.hex();
        if taken {
            self.copy(&hex);
            self.keep(StashKind::Text(hex.clone()));
            self.st.vault.colors.push(hex.clone());
            self.unsaved.vault = true;
            self.after(Tick::Save, 500);
            self.say(tr("Copied"), &hex);
        } else {
            self.cursor_tip(hex, x, y);
        }
    }

    /// Jump to an agent conversation (and optionally toggle Antigravity Voice Input via Ctrl+M).
    fn open_agent(&mut self, id: String, at: At, voice: bool) {
        if let Some(phase) = self.st.agents.iter().flatten().find(|a| a.id == id).map(|a| a.phase) {
            if matches!(phase, soul_core::agents::Phase::Done | soul_core::agents::Phase::Failed) {
                self.st.dismissed_agents.insert(id.clone(), phase);
            }
        }
        if self.st.toast.as_ref().is_some_and(|t| t.to == To::Thread(id.clone())) {
            self.st.toast = None;
            self.dirty |= topic::NOTES;
        }
        if id.starts_with("agy:") {
            let conv_title = self.st.agents.iter().flatten().find(|a| a.id == id).map(|a| a.title.clone()).unwrap_or_default();
            let agy_wins: Vec<_> = self.st.wins.iter().filter(|w| w.exe.to_ascii_lowercase().contains("antigravity")).collect();
            let exact = agy_wins.iter().find(|w| soul_platform::agents::window_matches_conversation(&w.title, &conv_title)).map(|w| w.hwnd);
            let first = agy_wins.first().map(|w| w.hwnd);
            if let Some(hwnd) = exact {
                self.close(false);
                wins::activate(hwnd);
                if voice {
                    util::thread("agy-voice", move || {
                        for _ in 0..20 {
                            std::thread::sleep(Duration::from_millis(25));
                            if wins::foreground() == hwnd && !soul_platform::keys::busy() {
                                break;
                            }
                        }
                        if wins::foreground() == hwnd {
                            std::thread::sleep(Duration::from_millis(80));
                            soul_platform::keys::send_ctrl_m();
                        }
                    });
                }
            } else if let Some(hwnd) = first {
                self.close(false);
                wins::activate(hwnd);
                if !conv_title.is_empty() && !conv_title.eq_ignore_ascii_case("Antigravity") {
                    util::thread("agy-jump", move || {
                        for _ in 0..20 {
                            std::thread::sleep(Duration::from_millis(25));
                            if wins::foreground() == hwnd && !soul_platform::keys::busy() {
                                break;
                            }
                        }
                        if wins::foreground() == hwnd {
                            soul_platform::keys::send_ctrl_k();
                            std::thread::sleep(Duration::from_millis(160));
                            soul_platform::keys::type_text(&conv_title);
                            std::thread::sleep(Duration::from_millis(260));
                            soul_platform::keys::send_enter();
                            if voice {
                                std::thread::sleep(Duration::from_millis(260));
                                soul_platform::keys::send_ctrl_m();
                            }
                        }
                    });
                }
            } else if let Some(app_id) =
                self.st.apps.iter().find(|a| a.name.to_ascii_lowercase().contains("antigravity") || a.target.to_ascii_lowercase().contains("antigravity")).map(|a| a.id.clone())
            {
                self.act(Act::Launch(app_id), at);
            }
        } else if let Some(link) = soul_platform::agents::root().and_then(|r| soul_platform::agents::link(&r, &id)) {
            self.act(Act::Url(link), at);
        }
    }

    /// To-dos ticked off before today have done their duty.
    pub fn tidy(&mut self) {
        let today = self.st.today();
        self.st.todos.retain(|t| !(t.done && t.day < today));
        let old = self.st.now - 90 * 86400;
        self.st.own.retain(|e| e.start > old);
    }
}
