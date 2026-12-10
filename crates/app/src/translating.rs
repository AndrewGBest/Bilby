//! Translating a review into the person's language, on the device.
//!
//! A review that is not in the person's language says which it is in, and can be
//! translated where it stands (`crumpet_fetch::translate`). The first translation from
//! or into a language needs that language's pack, some 15 to 37 MB: the person is
//! asked before it is fetched, and told what it is and that the translating itself
//! happens on the device. Nothing of a review is ever sent anywhere.

use crate::gate::Guarded;
use crate::text::l;
use crate::{App, AppWindow, ReviewRow, Store};
use crumpet_fetch::translate;
use slint::{ComponentHandle, Model};
use std::sync::atomic::Ordering;
use std::sync::Arc;

/// The language's own name, for one of Crumpet Store's codes ("Deutsch").
fn name_of(language: &str) -> String {
    let own = crate::i18n::languages().into_iter().find(|(code, _)| *code == language);
    own.map_or_else(|| language.to_string(), |(_, name)| name.to_string())
}

impl App {
    /// Can a review in this language be translated into the person's? It can when it
    /// is in another of the languages there are packs for.
    pub(crate) fn can_translate(&self, language: &str) -> bool {
        let own = crate::i18n::language();
        !language.is_empty()
            && language != own
            && crate::i18n::languages().iter().any(|(code, _)| *code == language)
            && translate::way(translate::as_packs_name(language), translate::as_packs_name(own)).is_some()
    }

    /// The review at this place: translate it, or, when it already is, show it as it
    /// was written again.
    pub(crate) fn translate_review(self: &Arc<Self>, ui: &AppWindow, index: i32) {
        let store = ui.global::<Store>();
        let Some(row) = store.get_reviews().row_data(index.max(0) as usize) else { return };
        let Some(written) = self.reviews.lock().unwrap().get(index.max(0) as usize).cloned() else { return };
        if store.get_translating() >= 0 {
            return;
        }
        if row.translated {
            self.show_review(ui, index, &written.title, &written.text, false);
            return;
        }
        let (from, to) =
            (translate::as_packs_name(&written.language), translate::as_packs_name(crate::i18n::language()));
        let Some(missing) = translate::missing(self.translator.packs(), from, to) else { return };
        if missing.is_empty() {
            self.translate_now(ui, index);
            return;
        }
        // Asked first: it is a download, and the person should know what and why.
        let said = match missing.len() {
            1 => "To translate this, Crumpet Store needs a language pack, about 25 MB. It is fetched once, from Crumpet Store's own copies of the open translation models Firefox uses. The translating itself happens on this device: no part of a review is sent anywhere.",
            _ => "To translate this, Crumpet Store needs two language packs, about 50 MB together. They are fetched once, from Crumpet Store's own copies of the open translation models Firefox uses. The translating itself happens on this device: no part of a review is sent anywhere.",
        };
        self.ask(ui, 1, "Download a language pack?", said, Guarded::FetchPacks(index));
        store.set_gate_no(l("Not now"));
        store.set_gate_yes(l("Download"));
    }

    /// Fetch what packs the review at this place still needs, then translate it.
    pub(crate) fn fetch_packs_and_translate(self: &Arc<Self>, ui: &AppWindow, index: i32) {
        let Some(written) = self.reviews.lock().unwrap().get(index.max(0) as usize).cloned() else { return };
        let store = ui.global::<Store>();
        // One fetch at a time, whichever page asked: a second one of the same pack
        // would undo the first's work, and the first the second's.
        if self.fetching_packs.swap(true, Ordering::SeqCst) {
            self.toast(ui, "A language pack is already being fetched. Try again when it is here.", false);
            return;
        }
        let shown = store.get_app().id.to_string();
        store.set_translating(index);
        // (Shown as fetching from the start: the list of packs is asked for first.)
        store.set_translating_progress(0.01);
        let (from, to) = (
            translate::as_packs_name(&written.language).to_string(),
            translate::as_packs_name(crate::i18n::language()).to_string(),
        );
        let written_then = written.clone();
        let weak = ui.as_weak();
        self.job(
            move |app| -> crumpet_fetch::Result<()> {
                let http = app.catalog().http();
                let missing = translate::missing(app.translator.packs(), &from, &to).unwrap_or_default();
                let offered = translate::offered(&crumpet_fetch::moved::get(http.as_ref(), translate::PACKS_LIST)?)?;
                let wanted: Vec<&translate::Offered> = missing
                    .iter()
                    .map(|(from, to)| {
                        offered.iter().find(|pack| pack.from == *from && pack.to == *to).ok_or_else(|| {
                            crumpet_fetch::Error::Unsupported(format!(
                                "There is no language pack from {from} to {to} yet."
                            ))
                        })
                    })
                    .collect::<crumpet_fetch::Result<_>>()?;
                let whole: u64 = wanted.iter().map(|pack| pack.to_fetch()).sum::<u64>().max(1);
                let mut before = 0u64;
                for pack in wanted {
                    let mut last = 0u64;
                    translate::fetch_pack(http.as_ref(), app.translator.packs(), pack, &mut |so_far, _| {
                        // One update a percent is plenty.
                        let percent = (before + so_far) * 100 / whole;
                        if percent != last {
                            last = percent;
                            let _ = weak.upgrade_in_event_loop(move |ui| {
                                ui.global::<Store>().set_translating_progress(percent as f32 / 100.0);
                            });
                        }
                        true
                    })?;
                    before += pack.to_fetch();
                }
                Ok(())
            },
            move |app, ui, fetched| {
                app.fetching_packs.store(false, Ordering::SeqCst);
                let store = ui.global::<Store>();
                app.refresh_settings(ui);
                // Still on the page that asked, with that review still where it was?
                // Another page's own "translating" is not this one's to clear.
                let still = store.get_app().id == shown.as_str() && app.is_still(index, &written_then);
                if still {
                    store.set_translating(-1);
                    store.set_translating_progress(0.0);
                }
                match fetched {
                    Ok(()) if still => app.translate_now(ui, index),
                    Ok(()) => {}
                    Err(e) => app.toast(ui, &format!("Couldn't fetch the language pack. {e}"), true),
                }
            },
        );
    }

    /// Is the review at this place still the one that was there when something was
    /// started for it? (The page may have been opened afresh, with its reviews in
    /// another order.)
    fn is_still(&self, index: i32, written: &crumpet_fetch::ratings::Review) -> bool {
        self.reviews.lock().unwrap().get(index.max(0) as usize).is_some_and(|now| now == written)
    }

    /// Translate the review at this place with the packs that are there.
    fn translate_now(self: &Arc<Self>, ui: &AppWindow, index: i32) {
        let Some(written) = self.reviews.lock().unwrap().get(index.max(0) as usize).cloned() else { return };
        let store = ui.global::<Store>();
        let shown = store.get_app().id.to_string();
        store.set_translating(index);
        let (from, to) = (
            translate::as_packs_name(&written.language).to_string(),
            translate::as_packs_name(crate::i18n::language()).to_string(),
        );
        let kept = written.clone();
        self.job(
            move |app| -> crumpet_fetch::Result<(String, String)> {
                // (A store's verdict in place of a title is Crumpet Store's own text, already
                // in the person's language.)
                let title = match written.stars {
                    0 => written.title.clone(),
                    _ if written.title.trim().is_empty() => String::new(),
                    _ => app.translator.translate(&written.title, &from, &to)?,
                };
                Ok((title, app.translator.translate(&written.text, &from, &to)?))
            },
            move |app, ui, translated| {
                let store = ui.global::<Store>();
                if store.get_app().id != shown.as_str() || !app.is_still(index, &kept) {
                    return;
                }
                store.set_translating(-1);
                match translated {
                    Ok((title, text)) => app.show_review(ui, index, &title, &text, true),
                    Err(e) => app.toast(ui, &format!("Couldn't translate it. {e}"), true),
                }
            },
        );
    }

    /// Put a review's words on screen: its translation, or what was written.
    fn show_review(&self, ui: &AppWindow, index: i32, title: &str, text: &str, translated: bool) {
        let reviews = ui.global::<Store>().get_reviews();
        let Some(row) = reviews.row_data(index.max(0) as usize) else { return };
        let stars_given = !row.stars.is_empty();
        reviews.set_row_data(
            index.max(0) as usize,
            ReviewRow {
                // (A verdict in place of a title stays as it is shown.)
                title: if stars_given { title.into() } else { row.title.clone() },
                text: text.into(),
                translated,
                ..row
            },
        );
    }

    /// The language packs on the device, in a line for Settings: "German → English,
    /// English → Japanese: 84 MB". Empty when there are none.
    pub(crate) fn language_packs_line(&self) -> String {
        let here = translate::packs_here(self.translator.packs());
        if here.is_empty() {
            return String::new();
        }
        // (A pack's languages by Crumpet Store's own codes: Chinese is "zh" here.)
        let ours = |code: &str| name_of(if code == "zh-Hans" { "zh" } else { code });
        let named: Vec<String> = here.iter().map(|(from, to, _)| format!("{} → {}", ours(from), ours(to))).collect();
        let room: u64 = here.iter().map(|(_, _, room)| room).sum();
        format!("{}: {}", named.join(", "), crumpet_fetch::model::human_size(room))
    }

    /// Take every language pack off the device. The next translation asks again.
    pub(crate) fn remove_language_packs(&self, ui: &AppWindow) {
        // Not while one is being fetched: it would be put back as soon as it came.
        if self.fetching_packs.load(Ordering::SeqCst) {
            self.toast(ui, "A language pack is being fetched. Remove them when it is here.", true);
            return;
        }
        self.translator.forget();
        translate::tidy(self.translator.packs());
        for (from, to, _) in translate::packs_here(self.translator.packs()) {
            translate::remove_pack(self.translator.packs(), &from, &to);
        }
        self.refresh_settings(ui);
        // Said as it turned out: a file something still holds open stays (on Windows).
        match translate::packs_here(self.translator.packs()).is_empty() {
            true => self.toast(ui, "The language packs were removed", false),
            false => {
                self.toast(ui, "Some language packs could not be removed. Close Crumpet Store and try again.", true)
            }
        }
    }
}
