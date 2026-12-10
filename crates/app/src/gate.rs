//! Questions that stand in front of an action: is the person an adult, what is the PIN,
//! restart now or later.

use crate::settings::Change;
use crate::text::l;
use crate::{App, AppWindow, Store};
use slint::{ComponentHandle, SharedString};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

/// Something that may need an answer first: that the person is an adult, or the PIN.
#[derive(Debug, Clone)]
pub(crate) enum Guarded {
    OpenAdult(String),
    Setting(Change),
    Install(i32),
    /// Not a guard: the first install from a source where nobody checks what is
    /// published, and its short name. The question is whether to go on.
    FirstFrom(i32, String),
    Remove(String),
    /// Not a guard: the app changed hands since it was installed, and the question
    /// is whether to install it all the same.
    Changed(i32),
    /// Not a guard: FUSE was added and the question is whether to restart now.
    Restart,
    /// Not a guard: translating the review at this place needs a language pack that
    /// is not on the device, and the question is whether to fetch it.
    FetchPacks(i32),
    /// Not a guard: the window was closed for the first time, and the question is
    /// whether Crumpet Store stays in the system tray or closes.
    CloseOrTray,
    /// Not a guard: a newer Crumpet Store is in place and the question is whether to restart
    /// Crumpet Store into it now.
    RestartStore,
    /// Not a guard: updates that need the person are waiting, and the question is
    /// whether to finish them now.
    FinishUpdates,
    /// Not a guard: one app's update comes only with all of the system's, and the
    /// question is whether to install them all now.
    UpdateSystem,
    /// Not a guard: a search plugin, by its name and text, was shown with where it
    /// came from, and the question is whether to keep it.
    AddPlugin(String, String),
    /// Not a guard: the person chose to leave the TV layout for this one, and the
    /// question is whether they mean it.
    Interface(i32),
    /// Not a guard: what the person asked for comes over plain http from the
    /// internet (this address), and the question is whether to fetch it anyway.
    PlainHttp(String, AfterPlainHttp),
    /// Not a guard: installing option `.0` accepts these agreements for the person,
    /// and the question is whether they accept them.
    Accept(i32, Vec<crumpet_fetch::agreements::Agreement>),
}

/// What goes on once the person has said to fetch an address over plain http.
#[derive(Debug, Clone)]
pub(crate) enum AfterPlainHttp {
    /// The install of this option on the open page.
    Install(i32),
    /// Looking at this search plugin.
    Plugin(String),
    /// Adding this list of apps.
    OwnSource(String),
}

impl App {
    /// What stands between the person and something for adults, right now.
    pub(crate) fn gate_for_adult(&self) -> crumpet_fetch::parental::Gate {
        let settings = self.state().settings;
        // Asked to show adult things as they are: that was the question, answered.
        if settings.adult_uncovered && !settings.family_mode {
            return crumpet_fetch::parental::Gate::Open;
        }
        let policy = crumpet_fetch::parental::Policy {
            family_mode: settings.family_mode,
            adult_on_home: settings.adult_on_home,
            up_to_age: settings.family_age,
        };
        crumpet_fetch::parental::to_open_adult(
            policy,
            !settings.pin_hash.is_empty(),
            settings.adult_confirmed,
            self.adult_unlocked.load(Ordering::SeqCst),
        )
    }

    /// Installing and removing ask for the PIN where the person chose that. Entering
    /// it clears exactly one action: `what` (`install:` or `remove:` and the app's
    /// id) must be the one it was entered for.
    pub(crate) fn needs_pin_to_install(&self, what: &str) -> bool {
        let settings = self.state().settings;
        settings.pin_for_installs && !settings.pin_hash.is_empty() && !self.take_answer(&self.install_cleared, what)
    }

    /// An answer the person gave for one thing, used up by that thing alone.
    pub(crate) fn take_answer(&self, given: &Mutex<Option<String>>, what: &str) -> bool {
        given.lock().unwrap().take_if(|given_for| given_for.eq_ignore_ascii_case(what)).is_some()
    }

    /// Whether the person gave an answer for this thing, leaving it in place: an
    /// install asks several questions in turn, and an answer to an early one holds
    /// while a later one (the PIN) is asked. [`Self::forget_answers`] ends them.
    pub(crate) fn answered(&self, given: &Mutex<Option<String>>, what: &str) -> bool {
        given.lock().unwrap().as_deref().is_some_and(|given_for| given_for.eq_ignore_ascii_case(what))
    }

    /// Answers given for one action that has not happened: none of them may carry
    /// over to another.
    pub(crate) fn forget_answers(&self) {
        *self.install_cleared.lock().unwrap() = None;
        *self.program_confirmed.lock().unwrap() = None;
        *self.change_accepted.lock().unwrap() = None;
    }

    /// Put the question on screen: 1 "are you an adult?", 2 the PIN, 3 a new PIN,
    /// 4 the new PIN again. What was being done waits for the answer.
    pub(crate) fn ask(&self, ui: &AppWindow, kind: i32, title: &str, text: &str, waiting: Guarded) {
        *self.pending.lock().unwrap() = Some(waiting);
        let store = ui.global::<Store>();
        store.set_gate_title(l(title));
        store.set_gate_text(l(text));
        store.set_gate_error(SharedString::new());
        store.set_gate_no(l("No"));
        store.set_gate_yes(l("Yes, I am 18 or over"));
        store.set_gate(kind);
    }

    /// What the person asked for comes over plain http from the internet: said
    /// plainly, with what a checksum can and cannot do about it, and fetched only on
    /// a yes. `checked` is whether a published checksum will be checked (`None`
    /// where there is none to be had, as for a plugin or a list).
    pub(crate) fn ask_plain_http(
        &self,
        ui: &AppWindow,
        url: &str,
        host: &str,
        checked: Option<bool>,
        then: AfterPlainHttp,
    ) {
        let risk = format!(
            "{host} sends this over plain http, without encryption. Anyone between you and {host}, such as others on the same Wi-Fi or your internet provider, can see what you fetch and swap it for something harmful."
        );
        let check = match checked {
            Some(true) => "Crumpet Store still checks it against the checksum its source publishes, which would catch a swapped file.",
            Some(false) => "Its source publishes no checksum, so Crumpet Store cannot tell whether it was changed. Go on only if you trust the network you are on.",
            None => "Crumpet Store cannot tell whether it was changed on the way. Go on only if you trust the network you are on.",
        };
        let text = format!("{} {}", crate::i18n::tr(&risk), crate::i18n::tr(check));
        self.ask(ui, 1, "This download is not encrypted", "", Guarded::PlainHttp(url.to_string(), then));
        let store = ui.global::<Store>();
        store.set_gate_text(text.into());
        store.set_gate_no(l("Cancel"));
        store.set_gate_yes(l("Download anyway"));
    }

    /// The window is being closed. The first time, where there is a tray to stay in,
    /// the person is asked what closing should mean: the answer is theirs, and a
    /// program that stays running unasked is a surprise. True when the question was
    /// put (and the window must stay for the answer). Not asked of someone who has
    /// already chosen in Settings, by switching the tray off.
    pub fn ask_about_closing(&self, ui: &AppWindow) -> bool {
        let settings = self.state().settings;
        if settings.asked_about_close || settings.quit_on_close {
            return false;
        }
        let store = ui.global::<Store>();
        // Not in the TV layout, whose Settings have no word of a tray: there closing
        // does what it did before.
        if store.get_shell() == crate::Shell::Tv {
            return false;
        }
        // Another question is on screen and something waits on its answer (an
        // install on its PIN, a restart): that one stands, and the window with it.
        // Putting this one over it would drop what was waiting without a word.
        if store.get_gate() != 0 {
            return true;
        }
        // Closed from the taskbar while minimised: brought up, to be seen.
        ui.window().set_minimized(false);
        self.ask(
            ui,
            1,
            "When you close this window",
            "Crumpet Store can stay in the system tray, where it goes on looking for updates, or close completely. You can change this in Settings.",
            Guarded::CloseOrTray,
        );
        store.set_gate_no(l("Close Crumpet Store"));
        store.set_gate_yes(l("Keep it in the tray"));
        true
    }

    /// What closing the window means from now on, as the person chose it.
    pub(crate) fn choose_on_close(&self, ui: &AppWindow, keep_in_tray: bool) {
        self.update_state(ui, |state| {
            state.settings.quit_on_close = !keep_in_tray;
            state.settings.asked_about_close = true;
        });
        self.refresh_settings(ui);
        crate::tray::show_tray(keep_in_tray);
    }

    /// Close the window, which the person asked for before the question came: into
    /// the tray, or for good. Not for good while something is being installed, which
    /// that would cut off.
    fn close_as_chosen(&self, ui: &AppWindow) {
        if !self.state().settings.quit_on_close {
            self.window_closed_to_tray();
            let _ = ui.hide();
            return;
        }
        if self.working(ui) {
            self.toast(ui, "Something is still being installed. Close Crumpet Store when it has finished.", true);
            return;
        }
        let _ = ui.hide();
        let _ = slint::quit_event_loop();
    }

    /// FUSE has been added and works from the next restart: now, or later?
    pub(crate) fn ask_restart(&self, ui: &AppWindow) {
        self.ask(
            ui,
            1,
            "Restart to finish",
            "Crumpet Store has added FUSE to this system, which this app needs to run. It starts working after a restart.",
            Guarded::Restart,
        );
        let store = ui.global::<Store>();
        store.set_gate_no(l("Restart later"));
        store.set_gate_yes(l("Restart now"));
    }

    pub(crate) fn close_gate(&self, ui: &AppWindow) {
        let store = ui.global::<Store>();
        store.set_gate(0);
        store.set_gate_error(SharedString::new());
        store.set_gate_links(slint::ModelRc::default());
    }

    /// The person stepped back from the question: nothing happens.
    pub fn gate_cancel(&self, ui: &AppWindow) {
        *self.pending.lock().unwrap() = None;
        self.forget_answers();
        *self.new_pin.lock().unwrap() = None;
        self.close_gate(ui);
        self.refresh_settings(ui);
    }

    /// The answer to "are you 18 or over?". A yes is remembered; a no changes nothing.
    pub fn gate_answer(self: &Arc<Self>, ui: &AppWindow, yes: bool) {
        if matches!(*self.pending.lock().unwrap(), Some(Guarded::Restart)) {
            *self.pending.lock().unwrap() = None;
            self.close_gate(ui);
            // Not in the middle of an update: the device going off then can leave
            // the system half changed.
            if yes && self.working(ui) {
                self.toast(ui, "Something is still being installed. Restart when it has finished.", true);
                return;
            }
            match yes.then(|| (self.restart)()) {
                Some(Ok(())) => self.toast(ui, "Restarting…", false),
                Some(Err(e)) => {
                    self.toast(ui, &format!("Couldn't restart from here ({e}). Restart from your system's menu."), true)
                }
                None => self.toast(ui, "It will run after the next restart.", false),
            }
            return;
        }
        let first = match &*self.pending.lock().unwrap() {
            Some(Guarded::FirstFrom(index, source)) => Some((*index, source.clone())),
            _ => None,
        };
        if let Some((index, source)) = first {
            *self.pending.lock().unwrap() = None;
            self.close_gate(ui);
            if yes {
                if source == crate::safety::FROM_TORRENT {
                    // Asked again the next time: only this one install goes ahead.
                    *self.program_confirmed.lock().unwrap() = Some(self.current.lock().unwrap().id.clone());
                } else {
                    // Said once for each source: it is not news the second time.
                    self.update_state(ui, |state| state.settings.warned_sources.push(source));
                }
                self.install(ui, index);
            }
            return;
        }
        let accepting = match &*self.pending.lock().unwrap() {
            Some(Guarded::Accept(index, owed)) => Some((*index, owed.clone())),
            _ => None,
        };
        if let Some((index, owed)) = accepting {
            *self.pending.lock().unwrap() = None;
            self.close_gate(ui);
            if yes {
                self.accept(ui, owed);
                self.install(ui, index);
            }
            return;
        }
        let changed = match &*self.pending.lock().unwrap() {
            Some(Guarded::Changed(index)) => Some(*index),
            _ => None,
        };
        if let Some(index) = changed {
            *self.pending.lock().unwrap() = None;
            self.close_gate(ui);
            if yes {
                // Asked again at the next install, if it is still not what was seen.
                *self.change_accepted.lock().unwrap() = Some(self.current.lock().unwrap().id.clone());
                self.install(ui, index);
            }
            return;
        }
        if matches!(*self.pending.lock().unwrap(), Some(Guarded::FinishUpdates)) {
            *self.pending.lock().unwrap() = None;
            self.close_gate(ui);
            if yes {
                // Asked for by the person now: passwords and installers may appear.
                // Not firmware: that is never brought along by a question that came
                // up by itself, only by a button the person went to.
                self.update_all(ui);
                self.update_system(ui);
                self.update_aur_packages(ui);
            } else {
                self.toast(ui, "They wait in your Library until you are ready.", false);
            }
            return;
        }
        let plain = match &*self.pending.lock().unwrap() {
            Some(Guarded::PlainHttp(url, then)) => Some((url.clone(), then.clone())),
            _ => None,
        };
        if let Some((url, then)) = plain {
            *self.pending.lock().unwrap() = None;
            self.close_gate(ui);
            if yes {
                crumpet_fetch::http::allow_plain_http(&url);
                match then {
                    AfterPlainHttp::Install(index) => self.install(ui, index),
                    AfterPlainHttp::Plugin(from) => self.add_torrent_plugin(ui, &from),
                    AfterPlainHttp::OwnSource(address) => self.add_own_source(ui, &address),
                }
            }
            return;
        }
        let layout = match &*self.pending.lock().unwrap() {
            Some(Guarded::Interface(mode)) => Some(*mode),
            _ => None,
        };
        if let Some(mode) = layout {
            *self.pending.lock().unwrap() = None;
            self.close_gate(ui);
            if yes {
                self.apply_interface(ui, mode);
            } else {
                self.refresh_settings(ui);
            }
            return;
        }
        let plugin = match &*self.pending.lock().unwrap() {
            Some(Guarded::AddPlugin(name, text)) => Some((name.clone(), text.clone())),
            _ => None,
        };
        if let Some((name, text)) = plugin {
            *self.pending.lock().unwrap() = None;
            self.close_gate(ui);
            if yes {
                self.keep_torrent_plugin(ui, &name, &text);
            }
            return;
        }
        if matches!(*self.pending.lock().unwrap(), Some(Guarded::UpdateSystem)) {
            *self.pending.lock().unwrap() = None;
            self.close_gate(ui);
            if yes {
                self.update_system(ui);
            }
            return;
        }
        let fetch_for = match &*self.pending.lock().unwrap() {
            Some(Guarded::FetchPacks(index)) => Some(*index),
            _ => None,
        };
        if let Some(index) = fetch_for {
            *self.pending.lock().unwrap() = None;
            self.close_gate(ui);
            if yes {
                self.fetch_packs_and_translate(ui, index);
            }
            return;
        }
        if matches!(*self.pending.lock().unwrap(), Some(Guarded::CloseOrTray)) {
            *self.pending.lock().unwrap() = None;
            self.close_gate(ui);
            self.choose_on_close(ui, yes);
            self.close_as_chosen(ui);
            return;
        }
        if matches!(*self.pending.lock().unwrap(), Some(Guarded::RestartStore)) {
            *self.pending.lock().unwrap() = None;
            self.close_gate(ui);
            match yes {
                true => self.restart_into_new(ui),
                false => self.toast(ui, "The new Crumpet Store starts the next time you open it.", false),
            }
            return;
        }
        if ui.global::<Store>().get_gate() != 1 || !yes {
            self.gate_cancel(ui);
            return;
        }
        self.update_state(ui, |state| state.settings.adult_confirmed = true);
        self.close_gate(ui);
        self.carry_on(ui);
    }

    /// Four digits were entered at the gate.
    pub fn gate_pin(self: &Arc<Self>, ui: &AppWindow, entry: &str) {
        use crumpet_fetch::parental;
        let store = ui.global::<Store>();
        match store.get_gate() {
            2 => {
                // After three wrong in a row, a wait before the next is taken, longer
                // each time: four digits can otherwise be tried one after another.
                let waiting = self.pin_misses.lock().unwrap().1.and_then(|until| {
                    until.checked_duration_since(std::time::Instant::now()).filter(|left| !left.is_zero())
                });
                if let Some(left) = waiting {
                    let seconds = left.as_secs() + 1;
                    store.set_gate_error(l(format!("Too many wrong tries. Try again in {seconds} seconds.")));
                    return;
                }
                let settings = self.state().settings;
                let right =
                    parental::valid_pin(entry) && parental::hash_pin(&settings.pin_salt, entry) == settings.pin_hash;
                {
                    let mut misses = self.pin_misses.lock().unwrap();
                    *misses = match right {
                        true => (0, None),
                        false => {
                            let count = misses.0 + 1;
                            // 30 seconds after the third, doubling, at most an hour.
                            let wait = (count >= 3)
                                .then(|| std::time::Duration::from_secs((30u64 << (count - 3).min(7)).min(3600)));
                            (count, wait.map(|wait| std::time::Instant::now() + wait))
                        }
                    };
                }
                if right {
                    // Given to open adult content, it holds for the rest of this
                    // sitting; given for anything else, it covers that one thing.
                    if matches!(*self.pending.lock().unwrap(), Some(Guarded::OpenAdult(_))) {
                        self.adult_unlocked.store(true, Ordering::SeqCst);
                    }
                    self.close_gate(ui);
                    self.carry_on(ui);
                } else {
                    store.set_gate_error(l("That is not the PIN. Try again."));
                }
            }
            3 => {
                if parental::valid_pin(entry) {
                    *self.new_pin.lock().unwrap() = Some(entry.to_string());
                    store.set_gate_title(l("Enter the new PIN again"));
                    store.set_gate_text(l("To be sure it is the one you meant."));
                    store.set_gate_error(SharedString::new());
                    store.set_gate(4);
                }
            }
            4 => {
                let first = self.new_pin.lock().unwrap().take();
                if first.as_deref() == Some(entry) && parental::valid_pin(entry) {
                    let salt = parental::new_salt();
                    let hash = parental::hash_pin(&salt, entry);
                    self.update_state(ui, |state| {
                        state.settings.pin_salt = salt;
                        state.settings.pin_hash = hash;
                    });
                    *self.pending.lock().unwrap() = None;
                    self.close_gate(ui);
                    self.refresh_settings(ui);
                    self.toast(ui, "The PIN is set. Remember it: it cannot be shown again.", false);
                } else {
                    store.set_gate_title(l("Choose a PIN"));
                    store.set_gate_text(l("Those two were not the same. Choose four digits."));
                    store.set_gate(3);
                }
            }
            _ => {}
        }
    }

    /// Do what was waiting on the answer.
    pub(crate) fn carry_on(self: &Arc<Self>, ui: &AppWindow) {
        let Some(waiting) = self.pending.lock().unwrap().take() else { return };
        match waiting {
            Guarded::OpenAdult(id) => self.open(ui, &id),
            Guarded::Install(index) => {
                let here = self.current.lock().unwrap().id.clone();
                *self.install_cleared.lock().unwrap() = Some(format!("install:{here}"));
                self.install(ui, index);
            }
            Guarded::Remove(id) => {
                *self.install_cleared.lock().unwrap() = Some(format!("remove:{id}"));
                self.remove_from_library(ui, &id);
            }
            Guarded::Setting(change) => self.apply_setting(ui, change),
            Guarded::Restart
            | Guarded::FetchPacks(..)
            | Guarded::CloseOrTray
            | Guarded::RestartStore
            | Guarded::FinishUpdates
            | Guarded::UpdateSystem
            | Guarded::AddPlugin(..)
            | Guarded::Interface(..)
            | Guarded::PlainHttp(..)
            | Guarded::Changed(..)
            | Guarded::FirstFrom(..)
            | Guarded::Accept(..) => {}
        }
    }
}
