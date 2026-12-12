//! Writing a review: where it can be left, and sending it.

use crate::text::l;
use crate::{i18n, App, AppWindow, ReviewPlace, ReviewRow, ReviewStore, Store};
use crumpet_fetch::model::{AppId, SourceKind};
use crumpet_fetch::{Catalog, Error};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use std::sync::atomic::Ordering;
use std::sync::Arc;

impl App {
    /// What people wrote, as rows to show: who and when under each, and for a store
    /// without stars its verdict in place of them.
    pub(crate) fn review_rows(&self, reviews: &[crumpet_fetch::ratings::Review]) -> Vec<ReviewRow> {
        reviews
            .iter()
            .map(|r| {
                let mut meta: Vec<String> = Vec::new();
                if !r.author.is_empty() {
                    meta.push(r.author.clone());
                }
                if !r.date.is_empty() {
                    meta.push(crate::text::said_date(&r.date));
                }
                if !r.version.is_empty() {
                    meta.push(format!("version {}", r.version));
                }
                if !r.language.is_empty() && r.language != crate::i18n::language() {
                    let name = crate::i18n::languages().into_iter().find(|(code, _)| *code == r.language);
                    if let Some((_, name)) = name {
                        meta.push(name.to_string());
                    }
                }
                ReviewRow {
                    translatable: self.can_translate(&r.language),
                    translated: false,
                    // (A store without stars gives none: its verdict is the title.)
                    stars: match r.stars {
                        0 => SharedString::new(),
                        n => format!("{}{}", "★".repeat(n as usize), "☆".repeat(5 - n as usize)).into(),
                    },
                    verdict: match (r.stars, r.title.as_str()) {
                        (0, "Recommended") => 1,     // (not shown)
                        (0, "Not recommended") => 2, // (not shown)
                        _ => 0,
                    },
                    // What a person wrote is shown as they wrote it. Only a
                    // store's own verdict in place of a title ("Recommended",
                    // which comes without stars) is Crumpet Store's to translate: a
                    // title that began with "New" came out half translated.
                    title: match r.stars {
                        0 => l(r.title.as_str()),
                        _ => r.title.as_str().into(),
                    },
                    text: r.text.as_str().into(),
                    meta: meta.join("  ·  ").into(),
                    link: r.link.as_str().into(),
                    cut: r.cut,
                }
            })
            .collect()
    }

    /// One store's figure, in the terms the store itself uses: Steam asks only
    /// whether people recommend a game, so its figure is the share who do; the
    /// others have stars. With how many said.
    fn review_store_row(
        &self,
        id: &AppId,
        label: &str,
        rating: Option<crumpet_fetch::model::Rating>,
        on: bool,
    ) -> ReviewStore {
        let percent = id.source == SourceKind::Steam;
        let (figure, note) = match rating {
            Some(r) if percent => (format!("{}%", (r.stars * 20.0).round() as u32), i18n::tr("recommend it")),
            Some(r) => (
                format!("★ {:.1}", r.stars),
                crate::i18n::trn_shown(
                    "{n} rating",
                    "{n} ratings",
                    r.count as usize,
                    &crumpet_fetch::model::human_count(r.count as u64),
                ),
            ),
            None => (String::new(), i18n::tr("No ratings yet")),
        };
        ReviewStore {
            id: id.to_string().into(),
            name: l(label),
            hue: crate::cards::source_hue(id.source),
            figure: figure.into(),
            note: note.into(),
            percent,
            on,
        }
    }

    /// How the chosen store's reviews fall. Steam: the share who recommend it, the
    /// two counts, and Steam's own word for such a share. A store with stars: how
    /// many gave five, four, down to one, as shares of the most given.
    /// [Steam's words and where each begins are as Steam describes them on its
    /// own help page for review scores; they are worked out here from the counts,
    /// not read from Steam's answer.]
    fn show_review_spread(&self, store: &Store, id: &AppId, rating: Option<crumpet_fetch::model::Rating>) {
        store.set_review_word(SharedString::new());
        store.set_review_share(-1.0);
        store.set_review_yes(SharedString::new());
        store.set_review_no(SharedString::new());
        store.set_review_spread(ModelRc::default());
        let Some(r) = rating else { return };
        if id.source == SourceKind::Steam {
            let share = (r.stars / 5.0).clamp(0.0, 1.0);
            let yes = (share * r.count as f32).round() as u64;
            let no = (r.count as u64).saturating_sub(yes);
            let pct = (share * 100.0).round() as u32;
            let word = match (pct, r.count) {
                (95..=100, 500..) => "Overwhelmingly positive",
                (80..=100, 50..) => "Very positive",
                (80..=100, _) => "Positive",
                (70..=79, _) => "Mostly positive",
                (40..=69, _) => "Mixed",
                (20..=39, _) => "Mostly negative",
                (_, 500..) => "Overwhelmingly negative",
                (_, 50..) => "Very negative",
                _ => "Negative",
            };
            store.set_review_word(l(word));
            store.set_review_share(share);
            let count = crumpet_fetch::model::human_count;
            store.set_review_yes(i18n::tr("{} recommend it").replace("{}", &count(yes)).into());
            store.set_review_no(i18n::tr("{} do not").replace("{}", &count(no)).into());
        } else if r.spread.iter().any(|n| *n > 0) {
            let most = r.spread.iter().copied().max().unwrap_or(1).max(1) as f32;
            // Five stars first, as it is drawn.
            let shares: Vec<f32> = r.spread.iter().rev().map(|n| *n as f32 / most).collect();
            store.set_review_spread(ModelRc::new(VecModel::from(shares)));
        }
    }

    /// The stores that have reviews of the open app, each with its figure: asked
    /// once the page's own reviews are shown. One request per other store at most,
    /// and none where its answer is kept from before.
    pub(crate) fn load_review_stores(self: &Arc<Self>, generation: u64) {
        let Some(id) = self.current.lock().unwrap().details.as_ref().map(|d| d.summary.id.clone()) else { return };
        let own = self.current.lock().unwrap().details.as_ref().map(|d| d.summary.rating);
        let mut members = self.sources_of(&id.to_string());
        if !members.iter().any(|(other, _)| other.eq_ignore_ascii_case(&id.to_string())) {
            members.insert(0, (id.to_string(), id.source.label().to_string()));
        }
        self.job(
            move |app| {
                let catalog = app.catalog();
                members
                    .into_iter()
                    .filter_map(|(member, label)| {
                        let member = AppId::parse(&member)?;
                        // The open one's is on the page already; another store's is
                        // in what the store says of the app, asked for if not kept.
                        let rating = if member == id {
                            own.flatten().or_else(|| catalog.rating_for(&member))
                        } else {
                            catalog
                                .rating_for(&member)
                                .or_else(|| catalog.source_summary(&member).ok().and_then(|s| s.rating))
                        };
                        // A source with no reviews of its own to read is not a row.
                        let reads = rating.is_some() || member == id;
                        reads.then_some((member, label, rating))
                    })
                    .collect::<Vec<_>>()
            },
            move |app, ui, found| {
                if app.details_generation.load(Ordering::SeqCst) != generation {
                    return;
                }
                let store = ui.global::<Store>();
                let open = store.get_app().id.to_string();
                let rows: Vec<ReviewStore> = found
                    .iter()
                    .map(|(id, label, rating)| {
                        app.review_store_row(id, label, *rating, id.to_string().eq_ignore_ascii_case(&open))
                    })
                    .collect();
                if let Some((id, _, rating)) =
                    found.iter().find(|(id, _, _)| id.to_string().eq_ignore_ascii_case(&open))
                {
                    app.show_review_spread(&store, id, *rating);
                }
                *app.review_ratings.lock().unwrap() =
                    found.into_iter().map(|(id, _, rating)| (id.to_string(), rating)).collect();
                store.set_review_stores(ModelRc::new(VecModel::from(rows)));
            },
        );
    }

    /// Show another store's reviews of the open app: its row is the one chosen,
    /// the breakdown is its own, and what people wrote there takes the list's place.
    pub fn pick_review_store(self: &Arc<Self>, ui: &AppWindow, id: &str) {
        let store = ui.global::<Store>();
        let rows = store.get_review_stores();
        for n in 0..rows.row_count() {
            if let Some(mut row) = rows.row_data(n) {
                let on = row.id == id;
                if row.on != on {
                    row.on = on;
                    rows.set_row_data(n, row);
                }
            }
        }
        let Some(member) = AppId::parse(id) else { return };
        let rating = self.review_ratings.lock().unwrap().iter().find(|(known, _)| known == id).and_then(|(_, r)| *r);
        self.show_review_spread(&store, &member, rating);
        store.set_reviews_fetching(true);
        let generation = self.details_generation.load(Ordering::SeqCst);
        let asked = id.to_string();
        self.job(
            move |app| app.catalog().reviews_in(&member, crate::i18n::language()),
            move |app, ui, reviews| {
                let store = ui.global::<Store>();
                let still = store.get_review_stores().iter().any(|row| row.on && row.id == asked.as_str());
                if app.details_generation.load(Ordering::SeqCst) != generation || !still {
                    return;
                }
                store.set_reviews(ModelRc::new(VecModel::from(app.review_rows(&reviews))));
                store.set_reviews_more(reviews.len() >= 20);
                store.set_reviews_fetching(false);
                store.set_translating(-1);
                *app.reviews.lock().unwrap() = reviews;
                *app.review_mark.lock().unwrap() = (asked.clone(), String::new());
            },
        );
    }

    /// The reviews after those shown, added under them: asked for as the person
    /// nears the end of the list. A store that has no more says so, and is not
    /// asked again.
    pub fn more_reviews(self: &Arc<Self>, ui: &AppWindow) {
        let store = ui.global::<Store>();
        if !store.get_reviews_more() || store.get_reviews_fetching() {
            return;
        }
        let (of, mark) = self.review_mark.lock().unwrap().clone();
        let Some(id) = AppId::parse(&of) else { return };
        store.set_reviews_fetching(true);
        let generation = self.details_generation.load(Ordering::SeqCst);
        self.job(
            move |app| app.catalog().reviews_after(&id, crate::i18n::language(), &mark),
            move |app, ui, (more, next)| {
                let store = ui.global::<Store>();
                if app.details_generation.load(Ordering::SeqCst) != generation
                    || app.review_mark.lock().unwrap().0 != of
                {
                    return;
                }
                store.set_reviews_fetching(false);
                store.set_reviews_more(!next.is_empty() && !more.is_empty());
                app.review_mark.lock().unwrap().1 = next;
                if more.is_empty() {
                    return;
                }
                // Added to the rows that are there, which stay as they are (one of
                // them may be open, or translated).
                let rows = app.review_rows(&more);
                let shown = store.get_reviews();
                let mut all: Vec<ReviewRow> = shown.iter().collect();
                all.extend(rows);
                store.set_reviews(ModelRc::new(VecModel::from(all)));
                app.reviews.lock().unwrap().extend(more);
            },
        );
    }

    /// Where a review of this app can be left: the open ratings service, and the
    /// stores the same app comes from. A store the signed-in account does not own
    /// the game at is left out, since it would refuse the review.
    pub(crate) fn review_places_for(&self, catalog: &Catalog, id: &AppId) -> Vec<crumpet_fetch::reviewing::Place> {
        if self.state().settings.hide_ratings {
            return Vec::new();
        }
        let mut ids = vec![id.clone()];
        let members = self.sources_of(&id.to_string());
        ids.extend(members.iter().filter_map(|(other, _)| AppId::parse(other)).filter(|other| other != id));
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
        store.set_review_by_verdict(
            !chosen.is_empty() && chosen.iter().all(|place| place.account && place.id == "steam"),
        ); // (not shown)
        store.set_review_titled(chosen.iter().any(|place| place.from_here || place.id == "gog")); // (not shown)
                                                                                                  // Named for where it goes, when it goes to one store's own pages: it is a
                                                                                                  // post there, under the person's account, not something kept by Crumpet Store.
        let button = match chosen.as_slice() {
            // One place, and Crumpet Store posts it there itself.
            [one] if one.account || one.from_here => i18n::tr(&format!("Post to {}", one.name)),
            // One place that takes a review only in its own box: the button says
            // that it opens that place, not that it posts.
            [one] => i18n::tr(&format!("Open {} to post", one.name)),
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
        } else if draft.stars == 0 && store.get_review_by_verdict() {
            // (Asked "recommended or not", nobody was shown stars to choose.)
            Some("Say whether you recommend it first.")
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
                            lines.push(i18n::tr(&format!("Posted to {name}, under your account there.")));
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
