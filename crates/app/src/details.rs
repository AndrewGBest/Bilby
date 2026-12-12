//! An app's own page: opening it, its description, versions and files.

use crate::cards::{at_the_top, find_card, option_row, tint_for, CATEGORY_CARD, SYSTEM_CARD};
use crate::gate::Guarded;
use crate::pictures::{decode_picture, decode_screenshot, picture_for, picture_sizes, PICTURES};
use crate::state::{now_unix, Favourite};
use crate::text::{initials, l, links_in, plain_about, plain_licence, plain_notes};
use crate::{App, AppCard, AppWindow, Current, Detail, HiddenRow, NewsRow, PageLink, Store, VideoRow, Weighed};
use crumpet_fetch::advice;
use crumpet_fetch::model::{age_label, AppDetails, AppId, AppSummary, SourceKind};
use crumpet_fetch_install::install::{self, Action};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::Arc;

/// What an app's page fetches after it opens: the description, screenshots, the
/// project's logo, what people wrote, and where a review can be left.
pub(crate) type PageExtras = (
    String,
    Vec<slint::SharedPixelBuffer<slint::Rgba8Pixel>>,
    Vec<(crumpet_fetch::model::Video, slint::SharedPixelBuffer<slint::Rgba8Pixel>)>,
    Option<PathBuf>,
    Vec<crumpet_fetch::ratings::Review>,
    Vec<crumpet_fetch::reviewing::Place>,
);

/// Put the links of what is being shown where a remote can pick them.
pub(crate) fn show_links(store: &Store) {
    // The project's own page and the other pages its makers name come first: on a
    // TV this list is the way to them.
    let named: Vec<String> = std::iter::once(store.get_homepage().to_string())
        .chain(store.get_links().iter().map(|link| link.url.to_string()))
        .collect();
    let text = format!("{}\n{}\n{}", named.join("\n"), store.get_about(), store.get_notes());
    let links: Vec<SharedString> = links_in(&text).into_iter().map(SharedString::from).collect();
    store.set_about_links(ModelRc::new(VecModel::from(links)));
}

impl App {
    /// Open an app's page. A thing known at several sources opens on the one the
    /// person has (see `lead_of`); [`App::switch_source`] opens the one named.
    pub fn open(self: &Arc<Self>, ui: &AppWindow, id: &str) {
        let lead = self.lead_of(id);
        self.switch_source(ui, &lead)
    }

    /// The page of an app from this source of it, as the person chose with the
    /// page's switch (or of anything that has one source only).
    pub fn switch_source(self: &Arc<Self>, ui: &AppWindow, id: &str) {
        let store = ui.global::<Store>();
        // The end of a TV's home page: its two tiles are not apps.
        if id == crate::cards::HOME_TOP_CARD {
            store.set_home_top_tick(store.get_home_top_tick() + 1);
            return;
        }
        if id == crate::cards::HOME_REFRESH_CARD {
            return self.home_refresh(ui);
        }
        if id == SYSTEM_CARD {
            store.set_details_open(false);
            // The device page is listed in Settings.
            store.set_system_from(3);
            store.set_page(4);
            return;
        }
        // A torrent a search found by its file's address is read first; one just
        // brought to the store is written down before it is shown.
        if id.starts_with("torrent:") {
            if self.reads_torrent_first(ui, id) {
                return;
            }
            self.keep_torrents(ui);
        }
        if let Some(title) = id.strip_prefix(CATEGORY_CARD) {
            return self.browse_category(ui, title, true);
        }
        // A TV's tiles for sorting and narrowing what a search found.
        if let Some(order) = id.strip_prefix(crate::cards::SORT_CARD) {
            self.result_refine.lock().unwrap().0 = order.parse().unwrap_or(0);
            return self.refresh(ui);
        }
        if id == crate::cards::FREE_CARD {
            let mut refine = self.result_refine.lock().unwrap();
            refine.1 = !refine.1;
            drop(refine);
            return self.refresh(ui);
        }
        if id == crate::cards::INSTALL_ALL_CARD {
            return self.install_favourites(ui);
        }
        if let Some(key) = id.strip_prefix(crate::cards::KIND_CARD) {
            *self.kind_filter.lock().unwrap() = crumpet_fetch::categories::by_key(key).map(|category| category.key);
            return self.refresh(ui);
        }
        if let Some(name) = id.strip_prefix(crate::cards::SOURCE_CARD) {
            *self.result_filter.lock().unwrap() = crate::settings::source_named(name);
            return self.refresh(ui);
        }
        if let Some(name) = id.strip_prefix(crate::cards::BROWSE_CARD) {
            return self.browse_source(ui, name);
        }
        if let Some(query) = id.strip_prefix(crate::cards::RECENT_CARD) {
            store.set_query(query.into());
            return self.search(ui, query);
        }
        // Something for adults: ask first, once, or for the PIN; never in Family mode.
        let listed_adult = find_card(&store, id).is_some_and(|card| card.adult)
            || id.strip_prefix("web:").and_then(crumpet_fetch::source::web::listed).is_some_and(|site| site.adult)
            || self.known_adult.lock().unwrap().contains(id);
        if listed_adult {
            use crumpet_fetch::parental::Gate;
            self.known_adult.lock().unwrap().insert(id.to_string());
            match self.gate_for_adult() {
                Gate::Open => {}
                Gate::Blocked => {
                    self.toast(ui, "This is not available while Family mode is on.", true);
                    return;
                }
                Gate::ConfirmAdult => {
                    let waiting = Guarded::OpenAdult(id.to_string());
                    // (Nothing of it is shown until the answer: no picture, no description.)
                    let text = "Its pictures and description stay hidden until you say so. Are you 18 or over?";
                    self.ask(ui, 1, "This is marked for adults", text, waiting);
                    return;
                }
                Gate::Pin => {
                    let waiting = Guarded::OpenAdult(id.to_string());
                    self.ask(
                        ui,
                        2,
                        "Enter the PIN",
                        "This is meant for adults, and a PIN guards it on this device.",
                        waiting,
                    );
                    return;
                }
            }
        }
        let generation = self.details_generation.fetch_add(1, Ordering::SeqCst) + 1;
        // Show what the list already knew while the releases load.
        let known = find_card(&store, id);
        store.set_is_favourite(self.state().is_favourite(id));
        let name = known.as_ref().map(|card| card.name.to_string()).unwrap_or_default();
        store.set_can_open(self.to_start(id, &name).is_some());
        store.set_in_library(self.state.lock().unwrap().installed(id).is_some());
        store.set_held(self.state.lock().unwrap().installed(id).is_some_and(|app| app.held));
        store.set_app_auto_update(crate::pages::auto_choice(self.state.lock().unwrap().installed(id)));
        store.set_can_uninstall(false);
        store.set_outside_update(false);
        store.set_details_open(true);
        store.set_details_error(SharedString::new());
        store.set_unavailable(SharedString::new());
        store.set_warning(SharedString::new());
        store.set_notes(SharedString::new());
        show_links(&store);
        store.set_about(SharedString::new());
        show_links(&store);
        store.set_screenshots(ModelRc::default());
        store.set_videos(ModelRc::default());
        self.videos.lock().unwrap().clear();
        store.set_is_steam(id.starts_with("steam:"));
        store.set_torrent_status(SharedString::new());
        store.set_torrent_progress(-1.0);
        store.set_torrent_place(SharedString::new());
        store.set_torrent_offer(SharedString::new());
        store.set_torrent_detail(SharedString::new());
        store.set_torrent_files(ModelRc::default());
        store.set_torrent_files_more(0);
        // One from the Internet Archive leads to the Archive's page for having
        // something removed, for whoever holds the rights to it.
        let archived = id
            .strip_prefix("torrent:")
            .and_then(crumpet_fetch::torrent::remembered)
            .is_some_and(|torrent| !torrent.rights.is_empty());
        store.set_removal_link(if archived { crumpet_fetch::archive::REMOVAL.into() } else { SharedString::new() });
        store.set_safety(ModelRc::default());
        store.set_verdict(ModelRc::default());
        // Folded behind their short line, but where the facts are the point (a
        // torrent, a build script): there they start open.
        store.set_safety_open(AppId::parse(id).is_some_and(|id| advice::details_start_open(id.source)));
        store.set_source_notes(SharedString::new());
        store.set_health(SharedString::new());
        store.set_health_state(0);
        store.set_runs(SharedString::new());
        store.set_runs_brief(SharedString::new());
        store.set_runs_state(0);
        store.set_license_kind(SharedString::new());
        store.set_technical(ModelRc::default());
        store.set_news(ModelRc::default());
        store.set_review_stores(ModelRc::default());
        store.set_review_word(SharedString::new());
        store.set_review_share(-1.0);
        store.set_review_spread(ModelRc::default());
        store.set_reviews_more(false);
        store.set_add_ons(ModelRc::default());
        store.set_add_ons_free(false);
        store.set_reviews_from(SharedString::new());
        store.set_add_on_to(AppCard::default());
        self.clear_same(ui);
        self.clear_recipes(ui);
        store.set_similar(ModelRc::default());
        store.set_similar_kind(SharedString::new());
        store.set_similar_guessed(false);
        store.set_weighed(ModelRc::default());
        store.set_other_sources(ModelRc::default());
        self.safety_own.lock().unwrap().clear();
        store.set_picture(-1);
        store.set_reviews(ModelRc::default());
        self.show_review_places(ui, Vec::new());
        store.set_release_date(SharedString::new());
        store.set_release_age(SharedString::new());
        store.set_license(SharedString::new());
        store.set_homepage(SharedString::new());
        store.set_links(ModelRc::default());
        store.set_source_page(SharedString::new());
        store.set_options(ModelRc::default());
        store.set_hidden(ModelRc::default());
        // Still being downloaded from an earlier visit to this page: it shows.
        // Under way, or paused partway (4: its page offers to resume).
        let state = if self.installing_is(id) {
            1
        } else if self.is_paused(id) {
            4
        } else {
            0
        };
        store.set_install_state(state);
        store.set_install_locked(state == 1 && self.install_changes_system.load(Ordering::SeqCst));
        if state == 4 {
            store.set_install_index(0);
            store.set_install_message(crate::text::l("Paused. Resume carries on from where it stopped."));
        }
        store.set_queued(self.is_queued(id));
        store.set_installed_version(
            self.state.lock().unwrap().installed(id).map(|a| a.version.clone()).unwrap_or_default().into(),
        );
        store.set_played(self.played_text(id));
        store.set_versions(ModelRc::default());
        store.set_selected_version(0);
        *self.current.lock().unwrap() = Current { id: id.to_string(), details: None, selected: None };
        let mut card = known.unwrap_or_else(|| {
            let name = id.rsplit(['/', ':']).next().unwrap_or(id);
            AppCard {
                id: id.into(),
                name: name.into(),
                source: AppId::parse(id).map(|parsed| parsed.source.label()).unwrap_or_default().into(),
                source_hue: crate::cards::hue_of(id),
                initials: initials(name).into(),
                tint: tint_for(id),
                icon: picture_for(id),
                ..Default::default()
            }
        });
        // Library cards carry "old → new" as their version; the page shows the release's.
        card.version = SharedString::new();
        store.set_app(at_the_top(card));
        // Once the page is this app's: what its store says of how long it was played,
        // and how its saves stand in GOG's cloud.
        self.ask_gog_playtime(id);
        self.saves_on_open(ui, id);
        // And, for a Steam game, which of its achievements the person has.
        self.ask_achievements(ui, id);
        // And what comes with it, for a GOG game.
        self.ask_extras(ui, id);
        // What its last install did, folded away until asked for.
        store.set_log_open(false);
        self.show_install_log(ui);
        // Known before anything is fetched for a Flatpak or a Steam game; for a
        // system package, once its page has loaded.
        store.set_can_uninstall(self.can_uninstall(&self.state(), &store));
        self.show_outside_update(&store);
        self.show_app_sources(ui);
        let Some(app_id) = AppId::parse(id) else {
            store.set_details_loading(false);
            store.set_details_error(l(format!("“{id}” is not an app id.")));
            return;
        };
        store.set_details_loading(true);
        let about_id = app_id.clone();
        // Taken now, so it applies to this opening only and never to a later visit.
        let auto_install = self.install_when_loaded.lock().unwrap().take();
        self.job(
            move |app| {
                let catalog = app.catalog();
                let details = catalog.details(&app_id).map_err(|e| e.to_string())?;
                // Who publishes it and what its build does, now: kept at an install,
                // and set against what was kept at the last one.
                let seen = catalog.seen_now(&details.summary);
                Ok::<_, String>((details, seen))
            },
            move |app, ui, result| {
                if app.details_generation.load(Ordering::SeqCst) != generation {
                    return;
                }
                match result {
                    Ok((details, seen)) => {
                        let id = details.summary.id.to_string();
                        let before = app.state().installed(&id).and_then(|installed| installed.seen.clone());
                        let changes = before
                            .map(|before| crumpet_fetch::guard::changes(details.summary.id.source, &before, &seen))
                            .unwrap_or_default();
                        *app.guard.lock().unwrap() = Some((id.clone(), seen, changes));
                        app.show_details(ui, details);
                        // For a Windows program here: which run recipe it is set up with.
                        app.load_recipes(ui);
                        // For a game from one store: the other stores that have it.
                        app.load_elsewhere(ui);
                        // And what is sold to add to it, or the game it adds to.
                        app.load_add_ons(ui);
                        // A torrent the chosen client already has: how far it has got.
                        // (Its own page, or a project's that offers one Crumpet Store is fetching.)
                        let fetching = app.torrents.as_ref().is_some_and(|client| client.progress(&id).is_some());
                        if id.starts_with("torrent:") || fetching {
                            app.watch_torrent(ui, &id);
                        }
                        app.load_safety(about_id.clone(), generation);
                        app.load_similar(generation);
                        app.load_news(generation);
                        app.load_about(about_id, generation);
                        // Asked for from a list: carry on to the install.
                        let direct = {
                            let current = app.current.lock().unwrap();
                            current
                                .release()
                                .and_then(|r| r.options.first())
                                .is_some_and(|o| o.plan.action != Action::ShowCommand)
                        };
                        if auto_install.as_deref() == Some(id.as_str()) && direct {
                            app.install(ui, 0);
                        }
                    }
                    Err(message) => {
                        let store = ui.global::<Store>();
                        store.set_details_loading(false);
                        store.set_details_error(l(message));
                        app.show_glance(&store);
                    }
                }
            },
        );
    }

    /// Fetch the project's own description once the page is usable. It is extra: if it
    /// cannot be had (no README, offline, out of requests) the page simply has no
    /// About section.
    pub(crate) fn load_about(self: &Arc<Self>, id: AppId, generation: u64) {
        let key = crumpet_fetch::icons::app_key(&id);
        let logo_known = PICTURES.with(|p| p.borrow().contains_key(&key));
        self.job(
            move |app| {
                let catalog = app.catalog();
                let http = catalog.http();
                let readme = catalog.about(&id).ok().flatten().unwrap_or_default();
                // Pictures are fetched and decoded here, off the interface's thread. The
                // source's own screenshots first (Flathub has them), else the README's.
                let mut urls = catalog.pictures(&id);
                if urls.is_empty() {
                    urls = crumpet_fetch::screenshots::from_readme(&readme, &id);
                }
                let dir = app.dirs.cache.join("screenshots");
                let pictures = urls
                    .iter()
                    .filter_map(|url| crumpet_fetch::screenshots::fetch(http.as_ref(), &dir, url).ok().flatten())
                    .filter_map(|path| decode_screenshot(&path))
                    .collect();
                // A video is shown as its still; one whose still cannot be had is left out.
                let videos = catalog
                    .videos(&id)
                    .into_iter()
                    .filter_map(|video| {
                        let still =
                            crumpet_fetch::screenshots::fetch(http.as_ref(), &dir, &video.thumbnail).ok().flatten()?;
                        Some((video, decode_screenshot(&still)?))
                    })
                    .collect();
                // The project's own logo: what its README shows, else the usual places.
                let mut logo = None;
                if !logo_known && id.source == SourceKind::GitHub {
                    let icons = app.dirs.cache.join("icons");
                    let key = crumpet_fetch::icons::app_key(&id);
                    let places = crumpet_fetch::screenshots::logo_from_readme(&readme, &id)
                        .into_iter()
                        .chain(crumpet_fetch::screenshots::usual_logo_places(&id));
                    for (n, url) in places.enumerate() {
                        // Each place is remembered separately, so a miss is not asked again.
                        let attempt = format!("{key}-try{n}");
                        if let Ok(Some(path)) =
                            crumpet_fetch::icons::fetch_picture(http.as_ref(), &icons, &attempt, &url, 2 * 1024 * 1024)
                        {
                            // Kept under the app's own name, where lists look for it.
                            let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("png").to_string();
                            let kept = icons.join(format!("{key}.{ext}"));
                            if std::fs::copy(&path, &kept).is_ok() {
                                logo = Some(kept);
                            }
                            break;
                        }
                    }
                }
                // What people wrote, for apps the ratings service knows; none otherwise.
                // Which apps it knows comes from the ratings file, so that is read first
                // (a page opened right at start-up would otherwise find none).
                if !app.state().settings.hide_ratings {
                    catalog.load_ratings(&app.dirs.cache);
                }
                // In the person's own language first, where the service can be asked.
                let reviews = catalog.reviews_in(&id, crate::i18n::language());
                let places = app.review_places_for(&catalog, &id);
                (plain_about(&readme), pictures, videos, logo, reviews, places)
            },
            move |app, ui, (about, pictures, videos, logo, reviews, places): PageExtras| {
                if let Some(image) = logo.as_deref().and_then(|path| decode_picture(path, picture_sizes(ui))) {
                    crate::pictures::forget_large(&key);
                    PICTURES.with(|p| p.borrow_mut().insert(key.clone(), image));
                    app.repaint_pictures(ui);
                }
                if app.details_generation.load(Ordering::SeqCst) == generation {
                    let store = ui.global::<Store>();
                    let about = crate::text::without_summary(&about, &store.get_app().summary);
                    store.set_about(about.into());
                    show_links(&store);
                    let images: Vec<slint::Image> = pictures.into_iter().map(slint::Image::from_rgba8).collect();
                    store.set_screenshots(ModelRc::new(VecModel::from(images)));
                    *app.videos.lock().unwrap() = videos.iter().map(|(video, _)| video.url.clone()).collect();
                    let rows: Vec<VideoRow> = videos
                        .into_iter()
                        .map(|(video, still)| VideoRow {
                            thumb: slint::Image::from_rgba8(still),
                            name: video.name.into(),
                        })
                        .collect();
                    store.set_videos(ModelRc::new(VecModel::from(rows)));
                    let rows = app.review_rows(&reviews);
                    store.set_reviews(ModelRc::new(VecModel::from(rows)));
                    // As they were written, for translating and for going back.
                    *app.reviews.lock().unwrap() = reviews.clone();
                    store.set_translating(-1);
                    // Whose they are: the store's own, or the shared service's.
                    let shown = AppId::parse(&store.get_app().id);
                    let own = shown.filter(|id| app.catalog().reviews_are_the_stores(id));
                    store.set_reviews_from(own.map(|id| id.source.label()).unwrap_or_default().into());
                    app.show_review_places(ui, places);
                    // The stores that have reviews of it, the one open first, and
                    // whether there are more to fetch after these.
                    *app.review_mark.lock().unwrap() = (store.get_app().id.to_string(), String::new());
                    store.set_reviews_more(app.reviews.lock().unwrap().len() >= 20);
                    store.set_reviews_fetching(false);
                    app.load_review_stores(generation);
                    let mut card = store.get_app();
                    card.icon = picture_for(&card.id);
                    store.set_app(at_the_top(card));
                }
            },
        );
    }

    pub(crate) fn show_details(&self, ui: &AppWindow, details: AppDetails) {
        // A favourite that came by a list has now been looked at: it goes by the name
        // its store gives it, not the one the list gave, and is the person's own.
        let id = details.summary.id.to_string();
        if self.state().shared.favourites.iter().any(|f| f.brought && f.id.eq_ignore_ascii_case(&id)) {
            let name = details.summary.name.clone();
            self.update_state(ui, |state| {
                for favourite in state.favourites.iter_mut().filter(|f| f.id.eq_ignore_ascii_case(&id)) {
                    favourite.brought = false;
                    favourite.name = name.clone();
                }
            });
        }
        let store = ui.global::<Store>();
        // A Steam game that costs money and is not known to be the person's leads
        // with its page in Steam, where it is bought, not with an install that
        // Steam would refuse.
        let mut details = details;
        let owned = self.owns(&details.summary.id);
        crumpet_fetch::source::steam::lead_with_its_page(&mut details, owned);
        // Signed in to Steam, the game is known not to be the person's: its page in
        // Steam is then where it is bought, and the button says so. (Not signed in,
        // nobody knows, and the button only says where it leads.)
        if !owned && self.steam.read().unwrap().is_some() {
            for release in details.release.iter_mut().chain(details.versions.iter_mut()) {
                if let Some(first) = release.options.first_mut().filter(|o| o.asset.url.starts_with("steam://store/")) {
                    first.plan.verb = "Buy on Steam".to_string();
                }
            }
        }
        store.set_details_loading(false);
        // The list's display name ("Tidewave") reads better than the repository's ("tidewave").
        // Something for adults that was opened by its link, not chosen from a covered
        // tile: it is closed again, and the question is asked when it is next opened.
        if details.summary.adult && self.gate_for_adult() != crumpet_fetch::parental::Gate::Open {
            self.known_adult.lock().unwrap().insert(details.summary.id.to_string());
            store.set_details_open(false);
            store.invoke_open(details.summary.id.to_string().into());
            return;
        }
        let mut card = self.card_open(&details.summary);
        let shown = store.get_app();
        if shown.id == card.id && !shown.name.is_empty() && !shown.author.is_empty() && !shown.adult {
            card.name = shown.name;
            card.initials = shown.initials;
            // What the list already knew is kept when the app's own page does not repeat it.
            if card.popularity.is_empty() {
                card.popularity = shown.popularity;
            }
            if card.headline.is_empty() {
                card.headline = shown.headline;
            }
            card.verified |= shown.verified;
        }
        store.set_app(at_the_top(card));
        store.set_license(plain_licence(details.summary.license.as_deref().unwrap_or_default()).into());
        store.set_license_kind(l(advice::licence_kind(details.summary.license.as_deref().unwrap_or_default())));
        store.set_homepage(details.summary.homepage.as_str().into());
        // A game whose anti-cheat keeps it from being played here (see
        // `anticheat`): said below, with a way to the report it rests on.
        let blocked = {
            let device = self.platform.read().unwrap();
            crumpet_fetch::anticheat::of(&details.summary.id, &details.summary.name, &device)
        };
        let mut links: Vec<PageLink> = details
            .summary
            .links
            .iter()
            .filter_map(|(kind, url)| {
                let label = match *kind {
                    "bugs" => "Report a problem",
                    "donate" => "Donate",
                    "source" => "Source code",
                    "help" => "Help",
                    _ => return None,
                };
                Some(PageLink { label: l(label), url: url.as_str().into() })
            })
            .collect();
        if let Some(page) = blocked.as_ref().and_then(|blocked| blocked.page.as_ref()) {
            links.push(PageLink { label: l("Anti-cheat report"), url: page.as_str().into() });
        }
        store.set_links(ModelRc::new(VecModel::from(links)));
        // The app's own page where it is downloaded from, always a press away.
        let distro = self.platform.read().unwrap().linux.as_ref().map(|linux| linux.distro.clone()).unwrap_or_default();
        let source_page = crumpet_fetch::model::source_page(&details.summary.id, &distro).or_else(|| {
            // A store whose pages go by a name: the page its own entry gives.
            let page = details.summary.homepage.clone();
            (details.summary.id.source == SourceKind::Gog && install::store_link_ok(&page)).then_some(page)
        });
        store.set_source_page(source_page.unwrap_or_default().into());
        store.set_unavailable(l(details.unavailable_reason.clone().unwrap_or_default()));
        store.set_versions(ModelRc::new(VecModel::from(
            details.versions.iter().map(|r| SharedString::from(&r.version)).collect::<Vec<_>>(),
        )));
        // Installed with a command the person runs: AUR and repository packages. Flathub
        // apps are installed for them, so they read like any other app.
        store.set_is_package(matches!(
            details.summary.id.source,
            SourceKind::Aur
                | SourceKind::Pacman
                | SourceKind::Apt
                | SourceKind::Dnf
                | SourceKind::Zypper
                | SourceKind::Web
                | SourceKind::Snap
                | SourceKind::Winget
        ));
        store.set_is_website(details.summary.id.source == SourceKind::Web);
        store.set_is_steam(details.summary.id.source == SourceKind::Steam);
        // What the system's package manager has, when the store's own library has nothing.
        if store.get_installed_version().is_empty() {
            store.set_installed_version(details.summary.installed_version.clone().unwrap_or_default().into());
        }
        self.show_aur_installed(&store);
        store.set_can_uninstall(self.can_uninstall(&self.state(), &store));
        self.show_outside_update(&store);
        // Start on the release the catalog picked (the newest stable one that fits).
        let picked = details.release.as_ref().map(|r| r.version.clone());
        let selected = details.versions.iter().position(|r| Some(&r.version) == picked.as_ref());
        {
            let mut current = self.current.lock().unwrap();
            current.details = Some(details);
            current.selected = selected;
        }
        self.show_release(ui);
        self.show_safety(ui);
    }

    /// Fill the page from the release that is currently selected.
    pub(crate) fn show_release(&self, ui: &AppWindow) {
        let store = ui.global::<Store>();
        let current = self.current.lock().unwrap();
        let Some(details) = current.details.as_ref() else { return };
        let release = current.release();
        let (options, hidden, notes, date) = match release {
            Some(r) => (r.options.clone(), r.hidden.clone(), plain_notes(&r.notes), r.published.clone()),
            None => (vec![], vec![], String::new(), String::new()),
        };
        store.set_selected_version(current.selected.unwrap_or(0) as i32);
        let mut card = store.get_app();
        card.version = release.map(|r| r.version.as_str()).unwrap_or_default().into();
        // A torrent has no version: the piece of its hash that stands in for one in
        // the store's own records means nothing to anybody.
        // (One whose name carries a real version shows that.)
        let stand_in = details.summary.id.key.starts_with(card.version.as_str());
        if details.summary.id.source == SourceKind::Torrent && stand_in {
            card.version = SharedString::new();
        }
        card.badge = options.first().map(|o| o.label()).unwrap_or_default().into();
        store.set_app(at_the_top(card));
        let shown = store.get_app().id.to_string();
        store.set_install_state(if self.installing_is(&shown) {
            1
        } else if self.is_paused(&shown) {
            4
        } else {
            0
        });
        store.set_options(ModelRc::new(VecModel::from(options.iter().map(option_row).collect::<Vec<_>>())));
        // Now that the kind of file is known: does this system have what it needs?
        self.show_app_sources(ui);
        store.set_hidden(ModelRc::new(VecModel::from(
            hidden
                .iter()
                .map(|h| HiddenRow { file: h.name.clone().into(), reason: h.reason.clone().into() })
                .collect::<Vec<_>>(),
        )));
        store.set_notes(notes.into());
        show_links(&store);
        // Things worth knowing before installing, most important first.
        let age = age_label(&date, now_unix());
        // "Will it run here?" has a line of its own, in the colour of its answer:
        // it is taken out of the source's other words, which stay a warning.
        let said = details.summary.warning.clone().unwrap_or_default();
        // A game whose anti-cheat keeps it from being played here (`anticheat`), unless
        // Valve has tested it and says otherwise (`advice::runs_line`).
        let blocked = {
            let device = self.platform.read().unwrap();
            crumpet_fetch::anticheat::of(&details.summary.id, &details.summary.name, &device)
        };
        let runs = advice::runs_line(&said, blocked.as_ref());
        store.set_runs_state(match runs.as_ref().map(|(runs, _, _)| *runs) {
            None => 0,
            Some(advice::Runs::Well) => 1,
            Some(advice::Runs::Partly) => 2,
            Some(advice::Runs::Badly) => 3,
        });
        let line: Vec<String> =
            runs.iter().flat_map(|(_, line, _)| line.iter().map(|sentence| crate::i18n::tr(sentence))).collect();
        store.set_runs(line.join(" ").into());
        // The same in a few words, for beside the main button: who says so.
        const VALVE: &str = "Valve"; // (not shown)
        const PLAYERS: &str = "players"; // (not shown)
        let brief = match (&runs, &blocked) {
            (None, _) => "",
            (Some((advice::Runs::Badly, ..)), Some(_)) => "Its anti-cheat blocks it",
            (Some((_, line, _)), _) if line.iter().any(|said| said.contains(VALVE)) => "Tested by Valve",
            (Some((_, line, _)), _) if line.iter().any(|said| said.contains(PLAYERS)) => "Players say so",
            (Some((advice::Runs::Well, ..)), _) => "Made for this system",
            (Some((advice::Runs::Partly, ..)), _) => "It may need some care",
            (Some((advice::Runs::Badly, ..)), _) => "Something stops it here",
        };
        store.set_runs_brief(l(brief));
        let said = runs.map(|(_, _, rest)| rest).unwrap_or(said);
        let mut warnings: Vec<String> = Some(said).filter(|said| !said.is_empty()).into_iter().collect();
        if details.summary.id.source == SourceKind::Web
            && self.opens_sites_in_browser()
            && install::find_tv_browser(&self.dirs).is_none()
        {
            warnings.push("Websites open in Crumpet Browser, a browser for TVs. It is not on this TV yet, so Crumpet Store installs it along with this.".to_string());
        }
        // What is no longer as it was when the person installed it comes first.
        let shown_id = details.summary.id.to_string();
        if let Some((_, _, changes)) = self.guard.lock().unwrap().as_ref().filter(|(id, _, _)| *id == shown_id) {
            if !changes.is_empty() {
                // (Each sentence is put into the person's language by itself.)
                let said: Vec<String> = std::iter::once("Changed since you installed it.")
                    .chain(changes.iter().map(String::as_str))
                    .map(crate::i18n::tr)
                    .collect();
                warnings.insert(0, said.join(" "));
            }
        }
        let newest = details.versions.first().map(|r| r.version.as_str());
        let is_newest = release.map(|r| r.version.as_str()) == newest;
        if let (false, Some(newest)) = (is_newest, newest) {
            warnings.push(format!("This is an older version. The newest for this device is {newest}."));
        }
        if release.is_some_and(|r| r.prerelease && !r.options.is_empty()) {
            warnings.push("This is a pre-release. It may be unfinished or unstable.".to_string());
        }
        // Whether anyone still looks after it, in one line. Where its source says so
        // outright (archived, no maintainer), the line says it and the warning that
        // said the same is not repeated above it.
        let health =
            advice::health(details.summary.id.source, details.summary.warning.as_deref(), &details.history, now_unix())
                .filter(|_| is_newest || release.is_none());
        let dated = advice::health(details.summary.id.source, None, &details.history, now_unix());
        if health.is_some() && health != dated {
            warnings.retain(|warning| Some(warning) != details.summary.warning.as_ref());
        }
        store.set_health_state(match health.as_ref().map(|line| line.state) {
            None => 0,
            Some(advice::Health::Active) => 1,
            Some(advice::Health::Quiet) => 2,
            Some(advice::Health::Ended) => 3,
        });
        store.set_health(l(health.map(|line| line.text).unwrap_or_default()));
        store.set_technical(ModelRc::new(VecModel::from(technical(&details.summary, release, &store))));
        // Each in the language in use by itself, and one made of a store's several
        // notices a sentence at a time.
        let warnings: Vec<String> = warnings.iter().map(|warning| crate::i18n::tr_sentences(warning)).collect();
        store.set_warning(warnings.join("\n").into());
        // A shop says when a game came out, which is not when it last changed:
        // the day is shown, and nothing is said of how long ago it was "updated".
        let a_shop = matches!(details.summary.id.source, SourceKind::Gog | SourceKind::Steam);
        store.set_release_age(if a_shop { SharedString::new() } else { l(age) });
        store.set_release_date(date.into());
    }

    /// Fetch what the app's makers have written lately for the people who use it,
    /// once the page is usable. Extra: without an answer the page has no such part.
    pub(crate) fn load_news(self: &Arc<Self>, generation: u64) {
        let Some(id) = self.current.lock().unwrap().details.as_ref().map(|d| d.summary.id.clone()) else { return };
        self.job(
            move |app| {
                let catalog = app.catalog();
                let mut news = catalog.news(&id);
                // A project on a code host says what it has to say in its release
                // notes: its newest release is its news.
                if let Some((version, mut release)) = catalog.release_news(&id) {
                    let version = version
                        .strip_prefix(['v', 'V'])
                        .filter(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
                        .unwrap_or(&version)
                        .to_string();
                    release.title = crate::l(format!("Version {version}")).to_string();
                    release.text = crate::text::brief_notes(&release.text);
                    if !release.text.is_empty() {
                        news.insert(0, release);
                    }
                }
                news.truncate(8);
                // Each post's picture is fetched and decoded here, off the
                // interface's thread; a post whose picture cannot be had is shown
                // without one.
                let http = catalog.http();
                let dir = app.dirs.cache.join("screenshots");
                news.into_iter()
                    .map(|one| {
                        let picture = (!one.picture.is_empty())
                            .then(|| {
                                crumpet_fetch::screenshots::fetch(http.as_ref(), &dir, &one.picture).ok().flatten()
                            })
                            .flatten()
                            .and_then(|path| decode_screenshot(&path));
                        (one, picture)
                    })
                    .collect::<Vec<_>>()
            },
            move |app, ui, news| {
                if app.details_generation.load(Ordering::SeqCst) != generation {
                    return;
                }
                let rows: Vec<NewsRow> = news
                    .into_iter()
                    .map(|(one, picture)| {
                        use crumpet_fetch::model::NewsKind;
                        let attached = match (one.video && picture.is_some(), one.pictures) {
                            (true, _) => crate::l("video").to_string(),
                            (false, 0) => String::new(),
                            (false, n) => crate::i18n::trn("{n} picture", "{n} pictures", n),
                        };
                        NewsRow {
                            title: one.title.into(),
                            meta: [one.by, crate::text::said_date(&one.date)]
                                .into_iter()
                                .filter(|part| !part.is_empty())
                                .collect::<Vec<_>>()
                                .join("  ·  ")
                                .into(),
                            text: one.text.into(),
                            link: one.link.into(),
                            kind: match one.kind {
                                NewsKind::Update => 0,
                                NewsKind::Announcement => 1,
                                NewsKind::Event => 2,
                            },
                            pictured: picture.is_some(),
                            video: one.video && picture.is_some(),
                            picture: picture.map(slint::Image::from_rgba8).unwrap_or_default(),
                            attached: attached.into(),
                        }
                    })
                    .collect();
                ui.global::<Store>().set_news(ModelRc::new(VecModel::from(rows)));
            },
        );
    }

    /// A game's or an app's add-ons, and for an add-on what it is for. Extra: without an
    /// answer the page has neither.
    pub(crate) fn load_add_ons(self: &Arc<Self>, ui: &AppWindow) {
        let Some(id) = self.current.lock().unwrap().details.as_ref().map(|d| d.summary.id.clone()) else { return };
        if !matches!(id.source, SourceKind::Steam | SourceKind::Gog | SourceKind::Flathub) {
            return;
        }
        // Flathub's are not sold, and are for apps as much as for games: the page
        // words them so.
        ui.global::<Store>().set_add_ons_free(id.source == SourceKind::Flathub);
        let shown = id.to_string();
        self.job(
            move |app| {
                let catalog = app.catalog();
                Ok((catalog.add_ons(&id), catalog.add_on_to(&id)))
            },
            move |app, ui, found: crumpet_fetch::Result<(Vec<AppSummary>, Option<AppSummary>)>| {
                let store = ui.global::<Store>();
                let Ok((add_ons, game)) = found else { return };
                if store.get_app().id != shown.as_str() {
                    return;
                }
                // One the account already has says so where its price would be.
                let mut cards: Vec<AppCard> = add_ons.iter().map(|a| app.card(a)).collect();
                for (card, add_on) in cards.iter_mut().zip(&add_ons) {
                    if !card.installed && app.owns(&add_on.id) {
                        card.price = crate::l("Yours");
                    }
                }
                store.set_add_ons(ModelRc::new(VecModel::from(cards)));
                if let Some(card) = game.and_then(|game| app.cards(&[game]).iter().next()) {
                    store.set_add_on_to(card);
                }
                app.load_pictures(ui);
            },
        );
    }

    /// A game's page that knows of one store only (it was not opened from a search,
    /// which puts a game's stores together): ask the other stores for the game, and
    /// offer them beside the button like any other source of an app.
    pub(crate) fn load_elsewhere(self: &Arc<Self>, ui: &AppWindow) {
        let Some(summary) = self.current.lock().unwrap().details.as_ref().map(|d| d.summary.clone()) else { return };
        let id = summary.id.to_string();
        // Asked once for a game: what was found is kept (see `merge::remember`).
        let stores = |member: &(String, String)| member.0.starts_with("steam:") || member.0.starts_with("gog:");
        if self.sources_of(&id).iter().filter(|member| stores(member)).count() > 1 {
            return;
        }
        let _ = ui;
        self.job(
            move |app| Ok((app.catalog().elsewhere(&summary), summary)),
            move |app, ui, found: crumpet_fetch::Result<(Vec<AppSummary>, AppSummary)>| {
                let Ok((others, summary)) = found else { return };
                if others.is_empty() {
                    return;
                }
                let _ = summary;
                if ui.global::<Store>().get_app().id == id.as_str() {
                    app.show_app_sources(ui);
                    // Cards of it on the pages behind say so too.
                    app.refresh(ui);
                }
            },
        );
    }

    /// Look for other apps that do the same job, once the page is usable. Extra:
    /// without an answer the page has no such section.
    pub(crate) fn load_similar(self: &Arc<Self>, generation: u64) {
        let Some(summary) = self.current.lock().unwrap().details.as_ref().map(|d| d.summary.clone()) else { return };
        let id = summary.id.to_string();
        let also: Vec<AppId> = self.sources_of(&id).iter().filter_map(|(other, _)| AppId::parse(other)).collect();
        self.job(
            move |app| {
                let catalog = app.catalog();
                // Which apps have ratings comes from the ratings file: read first.
                if !app.state().settings.hide_ratings {
                    catalog.load_ratings(&app.dirs.cache);
                }
                let found = catalog.similar(&summary, &also, 6);
                (summary, found)
            },
            move |app, ui, (summary, found)| {
                if app.details_generation.load(Ordering::SeqCst) != generation {
                    return;
                }
                let store = ui.global::<Store>();
                let system = app.platform.read().unwrap().os_name.clone();
                // This app first, then each of the others, by the same few facts.
                let mut this = app.weighed(&summary, &system);
                this.name = store.get_app().name;
                let weighed: Vec<Weighed> =
                    std::iter::once(this).chain(found.apps.iter().map(|other| app.weighed(other, &system))).collect();
                store.set_similar(app.cards(&found.apps));
                store.set_similar_kind(l(found.group.as_str()));
                store.set_similar_guessed(found.guessed);
                store.set_weighed(ModelRc::new(VecModel::from(if found.apps.is_empty() {
                    Vec::new()
                } else {
                    weighed
                })));
                // The TV lists them among its other choices.
                app.show_app_sources(ui);
            },
        );
    }

    /// The few facts one app is weighed against another by, in words.
    fn weighed(&self, app: &AppSummary, system: &str) -> Weighed {
        let card = self.card_open(app);
        let facts = crumpet_fetch::safety::of_app(app, None, Vec::new(), system);
        let safety: Vec<String> = advice::verdict(&facts, app.id.source, system)
            .iter()
            .filter(|brief| brief.text != "Download checked") // (not shown)
            .map(|brief| crate::i18n::tr(&brief.text))
            .collect();
        let licence = app.license.as_deref().unwrap_or_default();
        let kind = advice::licence_kind(licence);
        let rating: SharedString = if card.rating.is_empty() {
            SharedString::new()
        } else {
            format!("★ {}  ·  {}", card.rating, card.rating_count).into()
        };
        let licence: SharedString = if kind.is_empty() { plain_licence(licence).into() } else { l(kind) };
        let safety = safety.join(", ");
        // Under its name in the list: what people think of it, what it costs, and
        // what sets its source apart.
        let line = [rating.as_str(), card.price.as_str(), licence.as_str(), safety.as_str()]
            .iter()
            .filter(|part| !part.is_empty())
            .cloned()
            .collect::<Vec<_>>()
            .join("  ·  ");
        Weighed {
            line: line.into(),
            name: card.name.clone(),
            rating,
            // No price at a source means nothing there costs anything.
            price: if card.price.is_empty() { l("Free") } else { card.price.clone() },
            licence,
            safety: safety.into(),
            source: card.source.clone(),
            used: card.headline.clone(),
        }
    }

    pub fn select_version(&self, ui: &AppWindow, index: i32) {
        {
            let mut current = self.current.lock().unwrap();
            let count = current.details.as_ref().map(|d| d.versions.len()).unwrap_or(0);
            if index < 0 || index as usize >= count || ui.global::<Store>().get_install_state() == 1 {
                return;
            }
            current.selected = Some(index as usize);
        }
        self.show_release(ui);
        self.show_safety(ui);
    }

    pub fn close_details(&self, ui: &AppWindow) {
        // Invalidate any details request still in flight.
        self.details_generation.fetch_add(1, Ordering::SeqCst);
        ui.global::<Store>().set_details_open(false);
        self.stop_video(ui);
    }

    /// Add the open app to the favourites, or take it out.
    pub fn toggle_favourite(&self, ui: &AppWindow) {
        let card = ui.global::<Store>().get_app();
        if AppId::parse(card.id.as_str()).is_none() {
            return;
        }
        let favourite = Favourite {
            id: card.id.to_string(),
            name: card.name.to_string(),
            author: card.author.to_string(),
            summary: card.summary.to_string(),
            brought: false,
        };
        let mut added = false;
        self.update_state(ui, |state| added = state.toggle_favourite(favourite));
        self.refresh(ui);
        let message = if added { "Added to favourites. Find them in your library." } else { "Removed from favourites" };
        self.toast(ui, message, false);
    }
}

impl App {
    /// Play one of the videos of the app on screen: in the store's own window where
    /// it can decode the stream, and in a player on the device where it cannot.
    pub fn play_video(self: &Arc<Self>, ui: &AppWindow, index: i32) {
        let Some(url) = usize::try_from(index).ok().and_then(|at| self.videos.lock().unwrap().get(at).cloned()) else {
            return;
        };
        // A stream in pieces is what the store's own player reads. [A plain file,
        // as Steam once gave, goes to a player outside.]
        // Switched off, Cisco's decoder is never fetched: another player has it.
        #[cfg(not(target_os = "android"))]
        if url.split('?').next().is_some_and(|path| path.ends_with(".m3u8")) && !self.state().settings.no_openh264 {
            return self.play_inside(ui, &url);
        }
        if let Err(e) = self.play_outside(&url) {
            self.toast(ui, &format!("Couldn't play the video: {e}"), true);
        }
    }

    /// Hand a video to a video player on the device, or to the browser where there
    /// is none.
    pub(crate) fn play_outside(&self, url: &str) -> crumpet_fetch::Result<()> {
        // (Under the names their packages give them, and the ones Flatpak does.)
        const PLAYERS: [&str; 8] = [
            "mpv",       // (not shown)
            "vlc",       // (not shown)
            "celluloid", // (not shown)
            "totem",     // (not shown)
            "io.mpv.Mpv",
            "org.videolan.VLC",
            "io.github.celluloid_player.Celluloid",
            "org.gnome.Totem",
        ];
        match PLAYERS.iter().find_map(|name| on_path(name)) {
            Some(player) => (self.runner)(&player, &[url.to_string()]),
            None => (self.browser)(url),
        }
    }

    /// Stop the video and put the player away. [Nothing to stop on Android, where
    /// videos are played outside the store.]
    #[cfg(target_os = "android")]
    pub fn stop_video(&self, _ui: &AppWindow) {}
}

/// What only some people ask of an app, as rows for the page's technical details:
/// the exact version and licence, the file and its checksum, where it is filed.
fn technical(
    summary: &AppSummary,
    release: Option<&crumpet_fetch::model::ResolvedRelease>,
    store: &Store,
) -> Vec<Detail> {
    let mut rows = Vec::new();
    let mut row = |name: &str, value: String, copy: bool| {
        if !value.is_empty() {
            rows.push(Detail { name: l(name), value: value.into(), copy });
        }
    };
    let card = store.get_app();
    let version = release.map(|r| r.version.clone()).filter(|_| !card.version.is_empty()).unwrap_or_default();
    row("Version", version, false);
    row("Exact licence", plain_licence(summary.license.as_deref().unwrap_or_default()), false);
    if let Some(option) = release.and_then(|r| r.options.first()) {
        row("Kind of file", option.label(), false);
        // A package is known by its name, said below; a file by what it is called.
        if option.asset.name != summary.id.key {
            row("File", option.asset.name.clone(), false);
        }
        let digest = option.asset.digest.clone().unwrap_or_default();
        row("Checksum (SHA-256)", digest.strip_prefix("sha256:").unwrap_or(&digest).to_string(), true);
    }
    row("Repository", summary.origin.clone().unwrap_or_default(), false);
    row("Downloads", [card.downloads.as_str(), card.downloads_note.as_str()].join(" ").trim().to_string(), false);
    row("Popularity", card.popularity.to_string(), false);
    row("Known to Crumpet Store as", summary.id.to_string(), true);
    rows
}

/// A program by this name among the folders the system looks for programs in.
fn on_path(program: &str) -> Option<PathBuf> {
    let folders = std::env::var_os("PATH")?;
    std::env::split_paths(&folders).map(|folder| folder.join(program)).find(|path| path.is_file())
}
