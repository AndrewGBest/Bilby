//! The on-screen keyboard of the TV layout, and the system's password asked for on it.

use crate::text::l;
use crate::{i18n, osk, App, AppWindow, OskKey, Store};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use std::sync::atomic::Ordering;
use std::sync::Arc;

impl App {
    /// Draw the on-screen keyboard as it now stands.
    pub(crate) fn show_osk(&self, ui: &AppWindow) {
        let model = *self.osk.lock().unwrap();
        let asking = self.password_reply.lock().unwrap().is_some();
        let mut keys = Vec::new();
        let rows = model.rows();
        for (row, line) in rows.iter().enumerate() {
            for (key, col) in line.iter().zip(osk::starts(line)) {
                // "search" where it searches; where a password is typed, "enter".
                let label = match key.kind {
                    osk::Kind::Char | osk::Kind::Symbols | osk::Kind::Letters => key.label.clone(),
                    osk::Kind::Submit if asking => i18n::tr("enter"),
                    // Typing a review: the last key only puts the keyboard away.
                    osk::Kind::Submit if ui.global::<Store>().get_osk_target() != 0 => i18n::tr("done"),
                    osk::Kind::Shift if key.label == "SHIFT" => i18n::tr("shift").to_uppercase(),
                    osk::Kind::Phone => format!("{}  \u{203a}", i18n::tr(&key.label)),
                    _ => i18n::tr(&key.label),
                };
                keys.push(OskKey {
                    label: label.as_str().into(),
                    row: row as i32,
                    col: col as i32,
                    span: key.span as i32,
                    wide: key.kind != osk::Kind::Char,
                    go: key.kind == osk::Kind::Submit,
                    phone: key.kind == osk::Kind::Phone,
                });
            }
        }
        let store = ui.global::<Store>();
        store.set_osk_keys(ModelRc::new(VecModel::from(keys)));
        store.set_osk_at(model.flat() as i32);
        // The row that offers a phone is drawn in the strip under the keys.
        store.set_osk_rows((rows.len() - usize::from(model.phone)) as i32);
    }

    /// OK on the highlighted key. True when it was the one that says "search".
    pub(crate) fn osk_press(self: &Arc<Self>, ui: &AppWindow) -> bool {
        let key = self.osk.lock().unwrap().key();
        match key.kind {
            osk::Kind::Submit => return true,
            osk::Kind::Char => self.osk_add(ui, &key.label),
            osk::Kind::Space => self.osk_add(ui, " "),
            osk::Kind::Delete => self.osk_erase(ui),
            osk::Kind::NewLine => self.osk_add(ui, "\n"),
            osk::Kind::Phone => self.offer_handoff(ui),
            osk::Kind::Shift | osk::Kind::Symbols | osk::Kind::Letters => {
                self.osk.lock().unwrap().switch_face();
                self.show_osk(ui);
            }
        }
        false
    }

    /// Take the last letter off what has been typed.
    pub(crate) fn osk_erase(&self, ui: &AppWindow) {
        let store = ui.global::<Store>();
        if self.password_reply.lock().unwrap().is_some() {
            let mut password = self.password.lock().unwrap();
            password.pop();
            store.set_password_length(password.chars().count() as i32);
            return;
        }
        let erase = |text: SharedString| -> SharedString {
            let mut text = text.to_string();
            text.pop();
            text.into()
        };
        match store.get_osk_target() {
            1 => store.set_review_title(erase(store.get_review_title())),
            2 => store.set_review_text(erase(store.get_review_text())),
            3 => store.set_review_name(erase(store.get_review_name())),
            4 => store.set_same_query(erase(store.get_same_query())),
            5 => store.set_tv_typed(erase(store.get_tv_typed())),
            _ => store.set_query(erase(store.get_query())),
        }
    }

    /// Add to what is being typed: the search, or the password when one is asked for.
    pub(crate) fn osk_add(&self, ui: &AppWindow, text: &str) {
        let store = ui.global::<Store>();
        if self.password_reply.lock().unwrap().is_some() {
            let mut password = self.password.lock().unwrap();
            password.push_str(text);
            store.set_password_length(password.chars().count() as i32);
            return;
        }
        // A review's words have the ratings service's limits; more is not taken.
        let add = |to: SharedString, limit: usize| -> SharedString {
            match to.chars().count() + text.chars().count() > limit {
                true => to,
                false => format!("{to}{text}").into(),
            }
        };
        use crumpet_fetch::reviewing::{TEXT_LIMIT, TITLE_LIMIT};
        match store.get_osk_target() {
            1 => store.set_review_title(add(store.get_review_title(), TITLE_LIMIT)),
            2 => store.set_review_text(add(store.get_review_text(), TEXT_LIMIT)),
            3 => store.set_review_name(add(store.get_review_name(), 40)),
            4 => store.set_same_query(add(store.get_same_query(), 60)),
            5 => store.set_tv_typed(add(store.get_tv_typed(), 300)),
            _ => store.set_query(format!("{}{}", store.get_query(), text).into()),
        }
    }

    /// May a phone type what the TV's keyboard is typing just now? Only on a TV, and
    /// never a secret: the system's password, or one the TV shows only as a count.
    pub fn phone_may_type(&self, ui: &AppWindow) -> bool {
        let store = ui.global::<Store>();
        let secret = self.password_reply.lock().unwrap().is_some() || store.get_osk_secret();
        store.get_shell() == crate::Shell::Tv && !secret
    }

    /// The keyboard comes up afresh: small letters, the highlight on the first. A
    /// review's words get a key for a new line; and wherever a phone may type (see
    /// [`App::phone_may_type`]) the last row offers that.
    pub(crate) fn open_osk(self: &Arc<Self>, ui: &AppWindow) {
        self.stop_handoff(ui);
        let lines = ui.global::<Store>().get_osk_target() == 2;
        let phone = self.phone_may_type(ui);
        *self.osk.lock().unwrap() = osk::Model { lines, phone, ..osk::Model::default() };
        self.show_osk(ui);
    }

    /// On a TV: once asked for (the last key of the keyboard, or "On your phone" where
    /// a review is written), a phone on the same network may type for
    /// it, through a page at a secret address shown as a code to scan (see
    /// `crumpet_fetch_accounts::handoff`). Never for a secret (the system's password, a torrent
    /// client's, an indexer's key), which would cross the home network in plain text.
    pub(crate) fn offer_handoff(self: &Arc<Self>, ui: &AppWindow) {
        self.stop_handoff(ui);
        let store = ui.global::<Store>();
        if !self.phone_may_type(ui) {
            return;
        }
        // Under test nothing answers on the network: the offer is shown, as it would
        // be, with nothing behind it.
        if self.inline {
            store.set_handoff_address("http://test.invalid/".into()); // (not shown)
            return;
        }
        let page = crumpet_fetch_accounts::handoff::Page {
            what: l("Type it here, and it goes to the TV.").to_string(),
            send: l("Send to the TV").to_string(),
            done: l("Sent. You can put your phone away.").to_string(),
            sealed: false,
        };
        // No network (or only this device): the remote is the only way, as before.
        let Ok(handoff) = crumpet_fetch_accounts::handoff::start(page) else { return };
        store.set_handoff_code(crate::pictures::code_image(handoff.url()));
        store.set_handoff_address(handoff.url().into());
        *self.handoff.lock().unwrap() = Some(handoff);
        let generation = self.handoff_generation.fetch_add(1, Ordering::SeqCst) + 1;
        self.wait_for_phone(generation);
    }

    /// Look for what the phone sent, a few times a second, until it comes or the
    /// keyboard goes.
    fn wait_for_phone(self: &Arc<Self>, generation: u64) {
        let app = self.clone();
        slint::Timer::single_shot(std::time::Duration::from_millis(400), move || {
            if app.handoff_generation.load(Ordering::SeqCst) != generation {
                return;
            }
            let Some(ui) = app.ui.upgrade() else { return };
            let sent = app.handoff.lock().unwrap().as_ref().and_then(|handoff| handoff.take());
            match sent {
                Some(text) => {
                    app.typed_on_phone(&ui, &text);
                    app.stop_handoff(&ui);
                }
                None if app.handoff.lock().unwrap().is_some() => app.wait_for_phone(generation),
                None => {}
            }
        });
    }

    /// The keyboard is put away: so is the page.
    pub(crate) fn stop_handoff(&self, ui: &AppWindow) {
        self.handoff_generation.fetch_add(1, Ordering::SeqCst);
        *self.handoff.lock().unwrap() = None;
        let store = ui.global::<Store>();
        store.set_handoff_code(slint::Image::default());
        store.set_handoff_address(SharedString::new());
    }

    /// What was typed on a phone takes the place of what had been typed on the TV.
    pub fn typed_on_phone(&self, ui: &AppWindow, text: &str) {
        let store = ui.global::<Store>();
        if !self.phone_may_type(ui) {
            return;
        }
        let cut = |limit: usize| -> SharedString { text.trim().chars().take(limit).collect::<String>().into() };
        use crumpet_fetch::reviewing::{TEXT_LIMIT, TITLE_LIMIT};
        match store.get_osk_target() {
            1 => store.set_review_title(cut(TITLE_LIMIT)),
            2 => store.set_review_text(cut(TEXT_LIMIT)),
            3 => store.set_review_name(cut(40)),
            4 => store.set_same_query(cut(60)),
            5 => store.set_tv_typed(cut(300)),
            _ => store.set_query(cut(200)),
        }
        // The highlight goes to the key that finishes, as after typing on a keyboard.
        self.osk.lock().unwrap().point_to(osk::Kind::Submit);
        self.show_osk(ui);
        self.toast(ui, "Typed on your phone. Choose done (or search) to use it.", false);
    }

    /// Ask for the system's password on screen, with the keyboard. `again`: the one
    /// just given was wrong. The answer goes to `reply`.
    pub(crate) fn show_password(&self, ui: &AppWindow, again: bool, reply: std::sync::mpsc::Sender<Option<String>>) {
        // One question at a time: an earlier one that was never answered is given up.
        if let Some(earlier) = self.password_reply.lock().unwrap().replace(reply) {
            let _ = earlier.send(None);
        }
        self.password.lock().unwrap().clear();
        *self.osk.lock().unwrap() = osk::Model::default();
        let store = ui.global::<Store>();
        store.set_password_length(0);
        store.set_password_wrong(again);
        store.set_password_ask(true);
        self.show_osk(ui);
    }

    /// The password prompt is answered (`give`) or put away.
    pub(crate) fn answer_password(&self, ui: &AppWindow, give: bool) {
        let typed = std::mem::take(&mut *self.password.lock().unwrap());
        if let Some(reply) = self.password_reply.lock().unwrap().take() {
            let _ = reply.send((give && !typed.is_empty()).then_some(typed));
        }
        let store = ui.global::<Store>();
        store.set_password_ask(false);
        store.set_password_length(0);
    }
}
