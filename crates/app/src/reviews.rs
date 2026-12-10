//! Writing a review: where it can be left, and sending it.

use crate::text::l;
use crate::{i18n, App, AppWindow, ReviewPlace, Store};
use crumpet_fetch::model::{AppId, SourceKind};
use crumpet_fetch::{Catalog, Error};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use std::sync::Arc;

impl App {
    /// Where a review of this app can be left: the open ratings service, and the
    /// stores the same app comes from. A store the signed-in account does not own
    /// the game at is left out, since it would refuse the review.
    pub(crate) fn review_places_for(&self, catalog: &Catalog, id: &AppId) -> Vec<crumpet_fetch::reviewing::Place> {
        if self.state().settings.hide_ratings {
            return Vec::new();
        }
        let mut ids = vec![id.clone()];
        if let Some(members) = self.alternates.lock().unwrap().get(&id.to_string()) {
            ids.extend(members.iter().filter_map(|(other, _)| AppId::parse(other)).filter(|other| other != id));
        }
        let signed_in = |source: SourceKind| match source {
            SourceKind::Steam => self.steam.read().unwrap().is_some(),
            SourceKind::Gog => self.gog.read().unwrap().is_some(),
            _ => false,
        };
        let mut places = catalog.review_places(&ids, &|other| signed_in(other.source) && !self.owns(other));
        // Where the store's own page can post it in the sign-in window, it does: the
        // person writes, presses the button, and is done. (Not on a TV, where that
        // window cannot be worked with a remote.)
        if self.posts_reviews() {
            for place in places.iter_mut().filter(|place| crumpet_fetch::reviewing::posting_window(place).is_some()) {
                crumpet_fetch::reviewing::through_account(place);
            }
        }
        places
    }

    /// For tests, whose made-up catalog has no store that takes reviews: offer the
    /// places a review of the open app could go, as its page would.
    #[doc(hidden)]
    pub fn offer_review_at(&self, ui: &AppWindow, mut places: Vec<crumpet_fetch::reviewing::Place>) {
        if self.posts_reviews() {
            for place in places.iter_mut().filter(|place| crumpet_fetch::reviewing::posting_window(place).is_some()) {
                crumpet_fetch::reviewing::through_account(place);
            }
        }
        self.show_review_places(ui, places);
    }

    /// Can a store's own page post a review from this device, in the sign-in window?
    fn posts_reviews(&self) -> bool {
        let on_tv = self.platform.read().unwrap().form_factor == crumpet_fetch::platform::FormFactor::Tv;
        self.signin_ready && !on_tv
    }

    /// What the form needs to know of the places that are chosen: whether any is a
    /// page to paste into, whether any wants a name or a title, and what the button
    /// that sends the review says.
    fn show_review_flags(&self, store: &Store) {
        let rows = store.get_review_places();
        let chosen: Vec<String> = rows.iter().filter(|row| row.chosen).map(|row| row.id.to_string()).collect();
        let places = self.review_places.lock().unwrap();
        let chosen: Vec<&crumpet_fetch::reviewing::Place> =
            places.iter().filter(|place| chosen.contains(&place.id)).collect();
        store.set_review_copies(chosen.iter().any(|place| !place.from_here && !place.account));
        store.set_review_from_here(chosen.iter().any(|place| place.from_here));
        store.set_review_titled(chosen.iter().any(|place| place.from_here || place.id == "gog")); // (not shown)
                                                                                                  // Named for where it goes, when it goes to one store's own pages: it is a
                                                                                                  // post there, under the person's account, not something kept by Crumpet Store.
        let button = match chosen.as_slice() {
            [one] if one.account => i18n::tr(&format!("Post on {}", one.name)),
            all if !all.is_empty() && all.iter().all(|place| !place.from_here && !place.account) => {
                i18n::tr("Copy and open")
            }
            all if all.iter().any(|place| place.account) => i18n::tr("Post review"),
            _ => i18n::tr("Send review"),
        };
        store.set_review_button(button.into());
    }

    /// Show where a review can go, each place chosen to begin with.
    pub(crate) fn show_review_places(&self, ui: &AppWindow, places: Vec<crumpet_fetch::reviewing::Place>) {
        let store = ui.global::<Store>();
        let rows: Vec<ReviewPlace> = places
            .iter()
            .map(|place| ReviewPlace {
                id: place.id.as_str().into(),
                name: l(&place.name),
                note: l(&place.note),
                from_here: place.from_here,
                chosen: true,
            })
            .collect();
        store.set_review_places(ModelRc::new(VecModel::from(rows)));
        store.set_review_name(self.state().reviewer_name.as_str().into());
        store.set_review_title(SharedString::new());
        store.set_review_text(SharedString::new());
        store.set_review_problem(SharedString::new());
        store.set_review_result(SharedString::new());
        store.set_review_state(0);
        *self.review_places.lock().unwrap() = places;
        self.show_review_flags(&store);
    }

    /// Choose, or stop choosing, one of the places a review goes to.
    pub fn toggle_review_place(&self, ui: &AppWindow, id: &str) {
        let store = ui.global::<Store>();
        let places = store.get_review_places();
        for n in 0..places.row_count() {
            if let Some(mut row) = places.row_data(n) {
                if row.id == id {
                    row.chosen = !row.chosen;
                    places.set_row_data(n, row);
                }
            }
        }
        self.show_review_flags(&store);
        store.set_review_problem(SharedString::new());
    }

    /// Leave the review at every chosen place. A store that can be posted to gets it
    /// from its own page, in the sign-in window, under the person's account there;
    /// the open service gets it from here; and for a store that takes a review no
    /// other way, its page is opened (the words were copied by the page that called
    /// this, ready to paste).
    pub fn send_review(self: &Arc<Self>, ui: &AppWindow, draft: crumpet_fetch::reviewing::Draft) {
        use crumpet_fetch::reviewing;
        let store = ui.global::<Store>();
        if store.get_review_state() == 1 {
            return;
        }
        let chosen: Vec<String> =
            store.get_review_places().iter().filter(|row| row.chosen).map(|row| row.id.to_string()).collect();
        let places: Vec<reviewing::Place> =
            self.review_places.lock().unwrap().iter().filter(|place| chosen.contains(&place.id)).cloned().collect();
        let from_here = places.iter().find(|place| place.from_here).cloned();
        let by_account: Vec<reviewing::Place> = places.iter().filter(|place| place.account).cloned().collect();
        let problem = if places.is_empty() {
            Some("Choose where to leave your review.")
        } else {
            draft
                .problem()
                .or_else(|| from_here.as_ref().and_then(|_| draft.problem_from_here()))
                // (not shown: the store's short name)
                .or_else(|| {
                    by_account.iter().find(|place| place.id == "gog").and_then(|_| draft.problem_without_title())
                })
        };
        if let Some(problem) = problem {
            store.set_review_problem(l(problem));
            return;
        }
        store.set_review_problem(SharedString::new());
        // The stores that take a review only in their own box: each page opened.
        let mut said: Vec<String> = Vec::new();
        for place in places.iter().filter(|place| !place.from_here && !place.account) {
            let opened = if !reviewing::link_ok(&place.target) {
                Err(Error::Unsupported("That page cannot be opened from here.".into()))
            } else if place.target.starts_with("https://") {
                (self.browser)(&place.target)
            } else {
                (self.opener)(std::path::Path::new(&place.target))
            };
            let name = i18n::tr(&place.name);
            said.push(i18n::tr(&match opened {
                Ok(()) => format!("Opened {name}: paste your review into its box there."),
                Err(e) => format!("Could not open the page for {name}: {e}"),
            }));
        }
        if from_here.is_none() && by_account.is_empty() {
            store.set_review_result(said.join("\n").into());
            store.set_review_state(2);
            return;
        }
        // The made-up id that marks this person's reviews at the open service, from
        // the first one on.
        let mut writer_id = self.state().reviewer;
        if from_here.is_some() {
            if !reviewing::writer_id_ok(&writer_id) {
                writer_id = reviewing::new_writer_id();
            }
            let name = draft.name.trim().to_string();
            let kept = writer_id.clone();
            self.update_state(ui, move |state| {
                state.reviewer = kept;
                state.reviewer_name = name;
            });
            // Settings › Privacy shows it from now on.
            store.set_reviewer_number(writer_id.as_str().into());
        }
        let version = store.get_installed_version().to_string();
        let page = store.get_app().id.to_string();
        store.set_review_state(1);
        self.job(
            move |app| {
                // Each store's own page posts it, one after another; then the open
                // service. What became of each is said in a line of its own, and
                // whether anything went wrong.
                let mut lines: Vec<String> = Vec::new();
                let mut wrong: Vec<String> = Vec::new();
                for place in &by_account {
                    let name = i18n::tr(&place.name);
                    match app.post_through_account(place, &draft) {
                        Ok(Some(reviewing::Posted::Yes)) => {
                            lines.push(i18n::tr(&format!("Posted on {name}, under your account there.")));
                        }
                        Ok(Some(reviewing::Posted::Refused(why))) if why.is_empty() => {
                            wrong.push(i18n::tr(&format!(
                                "{name} did not take the review. It takes them from people who own the game."
                            )));
                        }
                        Ok(Some(reviewing::Posted::Refused(why))) => {
                            wrong.push(format!(
                                "{} {why}",
                                i18n::tr(&format!("{name} did not take the review. It said:"))
                            ));
                        }
                        Ok(Some(reviewing::Posted::Failed)) => {
                            wrong.push(i18n::tr(&format!(
                                "The review could not be sent to {name}. Nothing was posted there."
                            )));
                        }
                        Ok(None) => wrong.push(i18n::tr(&format!(
                            "Not posted on {name}: the window was closed before it was signed in."
                        ))),
                        Err(e) => wrong.push(format!("{name}: {}", i18n::tr(&e.to_string()))),
                    }
                }
                if let Some(service) = &from_here {
                    let catalog = app.catalog();
                    let writer = reviewing::Writer {
                        id: &writer_id,
                        locale: i18n::language(),
                        system: &catalog.platform.os_name,
                        version: &version,
                    };
                    match reviewing::send(catalog.http().as_ref(), &service.target, &draft, &writer) {
                        Ok(()) => lines.insert(
                            0,
                            i18n::tr("Sent, thank you. It can take a while to show, here and in other app stores."),
                        ),
                        Err(e) => wrong.push(i18n::tr(&e.to_string())),
                    }
                }
                (lines, wrong)
            },
            move |_app, ui, (lines, wrong)| {
                let store = ui.global::<Store>();
                // Another app's page by now: its form is not this review's.
                if store.get_app().id != page.as_str() {
                    return;
                }
                let done: Vec<String> = lines.into_iter().chain(said).collect();
                store.set_review_result(done.join("\n").into());
                store.set_review_problem(wrong.join("\n").into());
                // Something went wrong: the words stay in the form, to try again.
                store.set_review_state(if wrong.is_empty() { 2 } else { 0 });
            },
        );
    }

    /// Have a store's own page post the review, in the sign-in window (see
    /// `crumpet-fetch-signin`'s `post`). The review waits in a file in that window's folder,
    /// which the window reads once and removes. `None` when the person closed the
    /// window before the store had answered.
    fn post_through_account(
        &self,
        place: &crumpet_fetch::reviewing::Place,
        draft: &crumpet_fetch::reviewing::Draft,
    ) -> crumpet_fetch::Result<Option<crumpet_fetch::reviewing::Posted>> {
        use crumpet_fetch::reviewing;
        let window = reviewing::posting_window(place)
            .ok_or_else(|| Error::Unsupported("That store cannot be posted to from here.".into()))?;
        // The same folder its sign-in uses: that is where it is still signed in.
        let folder = self.dirs.config.join(format!("{}-session", place.id));
        crate::accounts::private_folder(&folder)?;
        let waiting = folder.join("review.json"); // (not shown)
        std::fs::write(&waiting, reviewing::posting_file(place, draft, i18n::language()))?;
        let answer = (self.signin)(window, &folder);
        // (Gone already when the window read it; this is for a window that never opened.)
        let _ = std::fs::remove_file(&waiting);
        Ok(answer?.map(|line| reviewing::posted(&line)))
    }
}
