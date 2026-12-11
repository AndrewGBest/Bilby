//! Searching and browsing a category.

use crate::text::{counted, l, plural};
use crate::{i18n, App, AppWindow, Store};
use crumpet_fetch::catalog::SearchOutcome;
use crumpet_fetch::model::AppId;
use slint::{ComponentHandle, ModelRc, SharedString};
use std::sync::atomic::Ordering;
use std::sync::Arc;

impl App {
    /// Out of a search and back to Home: the box is emptied and the results put away,
    /// so Home shows the store again and not what was last looked for.
    /// Browse one category in full. `name` is its title as shown, or nothing to go
    /// back to every category; `as_page` gives it the page to itself, as on a TV.
    pub fn browse_category(self: &Arc<Self>, ui: &AppWindow, name: &str, as_page: bool) {
        let store = ui.global::<Store>();
        let mut titles: Vec<String> = self.catalog().categories();
        titles.extend(self.catalog().featured().into_iter().map(|row| row.title));
        titles.extend(self.collections.lock().unwrap().iter().map(|row| row.title.clone()));
        titles.extend(crumpet_fetch::categories::GAME_KINDS.iter().map(|kind| kind.title.to_string()));
        let Some(title) = titles.into_iter().find(|title| title == name || i18n::tr(title) == name) else {
            *self.browsing.lock().unwrap() = None;
            return self.refresh(ui);
        };
        if self.browsing.lock().unwrap().as_ref().is_some_and(|(now, _)| *now == title) && !as_page {
            return;
        }
        *self.browsing.lock().unwrap() = Some((title.clone(), Vec::new()));
        self.browsing_lists.lock().unwrap().clear();
        if as_page {
            self.close_details(ui);
            *self.results.lock().unwrap() = (String::new(), Vec::new());
            store.set_query(SharedString::new());
            store.set_results(ModelRc::default());
            store.set_page(1);
            store.set_searching(true);
        }
        self.refresh(ui);
        let generation = self.search_generation.load(Ordering::SeqCst);
        self.job(
            move |app| (app.catalog().category_lists(&title, 200), title),
            move |app, ui, (lists, title)| {
                let apps = crumpet_fetch::catalog::Catalog::in_turn(lists.clone(), 200);
                // Only if this is still the category that is wanted, and no search has
                // begun since: a search's results are not to be overwritten by it.
                let mut browsing = app.browsing.lock().unwrap();
                let searched = app.search_generation.load(Ordering::SeqCst) != generation;
                let wanted = browsing.as_ref().is_some_and(|(now, _)| *now == title) && !searched;
                // On a computer or a phone the category fills the search page as a
                // search's results do; a TV lays it out in rows of its own.
                let store = ui.global::<Store>();
                let listed = wanted && as_page && store.get_shell() != crate::Shell::Tv;
                if listed {
                    store.set_searched(true);
                    store.set_search_note(l(format!(
                        "What Crumpet Store has under {}: {}.",
                        i18n::tr(&title),
                        plural(tiles(&apps), "app")
                    )));
                    *app.results.lock().unwrap() = (String::new(), apps.clone());
                }
                if wanted {
                    *browsing = Some((title, apps));
                    *app.browsing_lists.lock().unwrap() = lists;
                }
                drop(browsing);
                if wanted {
                    if as_page {
                        ui.global::<Store>().set_searching(false);
                    }
                    app.refresh(ui);
                }
            },
        );
    }

    /// Browse one source by itself ("" to stop): what it puts forward fills the
    /// search page, and a search from then on shows what that source has. A source
    /// with nothing to put forward (it can only be searched) says so.
    pub fn browse_source(self: &Arc<Self>, ui: &AppWindow, name: &str) {
        let store = ui.global::<Store>();
        let kind = crate::settings::source_named(name).filter(|kind| self.catalog().active_sources().contains(kind));
        *self.pinned.lock().unwrap() = kind;
        *self.kind_filter.lock().unwrap() = None;
        *self.result_filter.lock().unwrap() = kind;
        *self.browsing.lock().unwrap() = None;
        self.search_generation.fetch_add(1, Ordering::SeqCst);
        self.close_details(ui);
        *self.results.lock().unwrap() = (String::new(), Vec::new());
        store.set_query(SharedString::new());
        store.set_results(ModelRc::default());
        store.set_search_error(SharedString::new());
        store.set_search_note(SharedString::new());
        store.set_page(1);
        let Some(kind) = kind else {
            store.set_searched(false);
            store.set_searching(false);
            return self.refresh(ui);
        };
        store.set_searching(true);
        self.refresh(ui);
        self.job(
            move |app| app.catalog().browse(kind, 60),
            move |app, ui, apps| {
                // Only if this is still the source that is wanted, and nothing was searched meanwhile.
                let store = ui.global::<Store>();
                if *app.pinned.lock().unwrap() != Some(kind) || !store.get_query().is_empty() {
                    return;
                }
                store.set_searching(false);
                store.set_searched(!apps.is_empty());
                store.set_search_note(l(match apps.len() {
                    0 => format!(
                        "{} has no list of its own to browse. Search, and only what it has is shown.",
                        kind.label()
                    ),
                    n => format!(
                        "What {} puts forward: {}. Search, and only what it has is shown.",
                        kind.label(),
                        plural(n, "app")
                    ),
                }));
                *app.results.lock().unwrap() = (String::new(), apps);
                app.refresh(ui);
            },
        );
    }

    pub fn leave_search(&self, ui: &AppWindow) {
        let store = ui.global::<Store>();
        *self.browsing.lock().unwrap() = None;
        *self.pinned.lock().unwrap() = None;
        // A search still under way has nowhere to show its answer.
        self.search_generation.fetch_add(1, Ordering::SeqCst);
        *self.kind_filter.lock().unwrap() = None;
        *self.result_filter.lock().unwrap() = None;
        *self.results.lock().unwrap() = (String::new(), Vec::new());
        store.set_query(SharedString::new());
        store.set_searching(false);
        store.set_searched(false);
        store.set_search_note(SharedString::new());
        store.set_search_error(SharedString::new());
        store.set_results(ModelRc::default());
        self.close_details(ui);
        store.set_page(0);
        self.refresh(ui);
    }

    pub fn search(self: &Arc<Self>, ui: &AppWindow, query: &str) {
        let query = query.trim().to_string();
        if query.is_empty() {
            return;
        }
        // A pasted link or owner/repo goes straight to that app.
        // A new search starts unfiltered, unless one source is being browsed.
        *self.kind_filter.lock().unwrap() = None;
        *self.result_filter.lock().unwrap() = *self.pinned.lock().unwrap();
        // A `.torrent` file, by where it is or by its address: read, then shown.
        if crate::torrents::names_a_file(&query) {
            return self.open_torrent_file(ui, &query);
        }
        // A Flathub app's `.flatpakref` (its website's Install button gives one): its page.
        let flatpakref =
            query.to_lowercase().ends_with(".flatpakref") && (!query.contains("://") || query.starts_with("file://"));
        if flatpakref {
            // (Such a file is a few lines: anything large by that name is not read.)
            let path = crumpet_fetch::torrent::local_path(&query);
            let small = std::fs::metadata(&path).is_ok_and(|file| file.is_file() && file.len() <= 64 * 1024);
            let app = small
                .then(|| std::fs::read_to_string(&path).ok())
                .flatten()
                .and_then(|text| crumpet_fetch::source::flathub::app_of_flatpakref(&text));
            return match app {
                Some(app) => self.open(ui, &format!("flathub:{app}")),
                None => self.toast(ui, "That file is not one of Flathub's apps.", true),
            };
        }
        if let Some(id) = AppId::from_user_input(&query) {
            // A link opens even when its source is switched off: the person asked for it.
            if self.catalog().available_sources().contains(&id.source) {
                self.open(ui, &id.to_string());
                return;
            }
        }
        let store = ui.global::<Store>();
        if query.chars().count() < 2 {
            store.set_page(1);
            store.set_search_note(l("Type at least two characters."));
            return;
        }
        self.close_details(ui);
        store.set_page(1);
        store.set_searching(true);
        // What was on screen before (the home page's rows) goes now: the search page
        // waits, with its own animation, until the results come.
        store.set_results(ModelRc::default());
        store.set_tv_rows(ModelRc::default());
        store.set_search_note(SharedString::new());
        store.set_search_error(SharedString::new());
        self.update_state(ui, |state| state.add_search(&query));
        let generation = self.search_generation.fetch_add(1, Ordering::SeqCst) + 1;
        *self.late_results.lock().unwrap() = (generation, Vec::new());
        let work_query = query.clone();
        let shown_query = query.clone();
        // What the sources that answered first found is shown while the rest are
        // asked: the results grow, under "Searching…", until the last has answered.
        let me = self.clone();
        let (weak, inline) = (self.ui.clone(), self.inline);
        let partial_query = query.clone();
        self.job(
            move |app| {
                let so_far = move |outcome: SearchOutcome| {
                    let (me, query) = (me.clone(), partial_query.clone());
                    let show = move |ui: AppWindow| {
                        if me.search_generation.load(Ordering::SeqCst) == generation {
                            me.show_search(&ui, &query, &outcome);
                            ui.global::<Store>().set_searching(true);
                        }
                    };
                    if inline {
                        if let Some(ui) = weak.upgrade() {
                            show(ui);
                        }
                    } else {
                        let weak = weak.clone();
                        let _ = slint::invoke_from_event_loop(move || {
                            if let Some(ui) = weak.upgrade() {
                                show(ui);
                            }
                        });
                    }
                };
                app.catalog().search_with(&work_query, &so_far)
            },
            move |app, ui, outcome| {
                if app.search_generation.load(Ordering::SeqCst) == generation {
                    app.show_search(ui, &shown_query, &outcome);
                }
            },
        );
        // The person's torrent search plugins are asked apart, each by itself: a
        // plugin can be slow, and what the rest found does not wait for it. Its
        // results join the page when they come.
        // None of them in Family mode: no torrent site, nor the Internet Archive,
        // says what is for adults, and what they find is not filtered as the
        // sources' own results are.
        let settings = self.state().settings;
        let long_enough = query.chars().count() >= 3 && !settings.family_mode;
        let plugins = if long_enough { self.catalog().torrent_plugins() } else { Vec::new() };
        // The person's qBittorrent searches too, with the plugins installed in it.
        let qbittorrent = self.qbittorrent().filter(|_| long_enough);
        let torrents_on = self.catalog().available_sources().contains(&crumpet_fetch::model::SourceKind::Torrent)
            && !settings.disabled_sources.iter().any(|name| name == "torrent"); // (not shown)
        let qbittorrent = qbittorrent.filter(|_| torrents_on);
        // And so does the person's Prowlarr or Jackett, with the sites set up in it.
        let indexers = self.indexers().filter(|_| torrents_on && long_enough);
        // And the Internet Archive, unless the person switched that off.
        let archive = (!settings.archive_off && torrents_on && long_enough).then_some(!settings.archive_stated_only);
        let asked = plugins.len()
            + usize::from(qbittorrent.is_some())
            + usize::from(indexers.is_some())
            + usize::from(archive.is_some());
        self.plugins_asked.store(asked, Ordering::SeqCst);
        if let Some(unstated) = archive {
            let (asked, shown) = (query.clone(), query.clone());
            self.job(
                move |app| {
                    let http = app.catalog().http();
                    let found = crumpet_fetch::archive::search(http.as_ref(), &asked, unstated).unwrap_or_default();
                    crumpet_fetch::source::torrent::archive_as_apps(&found, 20)
                },
                move |app, ui, found| {
                    if app.search_generation.load(Ordering::SeqCst) == generation {
                        app.add_late_results(ui, &shown, found);
                    }
                },
            );
        }
        if let Some((connection, kind)) = indexers {
            let (asked, shown) = (query.clone(), query.clone());
            self.job(
                move |app| {
                    let http = app.catalog().http();
                    let found =
                        crumpet_fetch::indexers::search(http.as_ref(), &connection, kind, &asked).unwrap_or_default();
                    crumpet_fetch::source::torrent::found_by_site_as_apps(&found, 20)
                },
                move |app, ui, found| {
                    if app.search_generation.load(Ordering::SeqCst) == generation {
                        app.add_late_results(ui, &shown, found);
                    }
                },
            );
        }
        if let Some(connection) = qbittorrent {
            let (asked, shown) = (query.clone(), query.clone());
            self.job(
                move |app| {
                    let http = app.catalog().http();
                    let found = crumpet_fetch_install::qbittorrent::sign_in(http.as_ref(), &connection)
                        .and_then(|session| session.search(&asked, std::time::Duration::from_secs(20)))
                        .unwrap_or_default();
                    crumpet_fetch::source::torrent::found_by_site_as_apps(&found, 20)
                },
                move |app, ui, found| {
                    if app.search_generation.load(Ordering::SeqCst) == generation {
                        app.add_late_results(ui, &shown, found);
                    }
                },
            );
        }
        for plugin in plugins {
            let (asked, shown) = (query.clone(), query.clone());
            self.job(
                move |app| app.catalog().search_torrents_with(&plugin, &asked),
                move |app, ui, found| {
                    if app.search_generation.load(Ordering::SeqCst) == generation {
                        app.add_late_results(ui, &shown, found);
                    }
                },
            );
        }
    }

    /// What a torrent search plugin found, arriving after the rest: added to the
    /// results, at their end, if the page is still showing that search.
    fn add_late_results(&self, ui: &AppWindow, query: &str, found: Vec<crumpet_fetch::model::AppSummary>) {
        let store = ui.global::<Store>();
        // (Counted down on the interface's own thread, where every answer arrives.)
        let left = self.plugins_asked.load(Ordering::SeqCst);
        self.plugins_asked.store(left.saturating_sub(1), Ordering::SeqCst);
        self.late_results.lock().unwrap().1.extend(found.iter().cloned());
        // Before the rest has come in, they wait: `show_search` puts them in then.
        let shown = {
            let mut results = self.results.lock().unwrap();
            if results.0 != query || store.get_searching() {
                return;
            }
            for app in found {
                if !results.1.iter().any(|known| known.id == app.id) {
                    results.1.push(app);
                }
            }
            tiles(&results.1)
        };
        store.set_search_note(self.search_note(query, shown));
        self.refresh(ui);
    }

    /// "3 apps for “harbor”.", and how many more matched that do not work here, in the
    /// language in use: each sentence by itself, as each is known by itself.
    fn search_note(&self, query: &str, shown: usize) -> SharedString {
        let (meant, about, meant_first) = self.search_said.lock().unwrap().clone();
        let mut note = Vec::new();
        match (&meant, shown) {
            (_, 0) => {}
            // The words typed found things, but none named so: what was meant leads.
            (Some(meant), _) if meant_first => {
                note.push(format!("{} for “{query}”, those for “{meant}” first.", plural(shown, "app")))
            }
            // The words typed found nothing, and a known name was a slip away.
            (Some(meant), _) => {
                note.push(format!("Nothing was found for “{query}”. {} for “{meant}” instead.", plural(shown, "app")))
            }
            (None, _) => note.push(format!("{} for “{query}”.", plural(shown, "app"))),
        }
        // A search that described a job: the apps kept on record for it lead.
        if let Some(kind) = about.filter(|_| shown > 0) {
            note.push(format!("The first are what Crumpet Store knows for this: {kind}."));
        }
        let hidden = self.search_hidden.load(Ordering::SeqCst) as u64;
        if hidden > 0 {
            note.push(counted(
                hidden,
                "{n} more matched but does not work on this device.",
                "{n} more matched but do not work on this device.",
            ));
        }
        // Said in every layout the same way: the note is what they all show.
        if self.plugins_asked.load(Ordering::SeqCst) > 0 {
            note.push("Still looking for torrents…".to_string());
        }
        note.iter().map(|sentence| i18n::tr(sentence)).collect::<Vec<_>>().join(" ").into()
    }

    pub(crate) fn show_search(&self, ui: &AppWindow, query: &str, outcome: &SearchOutcome) {
        let store = ui.global::<Store>();
        store.set_searching(false);
        store.set_searched(true);
        // With what the torrent plugins have found so far, if they were quicker.
        let mut apps = outcome.apps.clone();
        {
            let late = self.late_results.lock().unwrap();
            if late.0 == self.search_generation.load(Ordering::SeqCst) {
                for app in &late.1 {
                    if !apps.iter().any(|known| known.id == app.id) {
                        apps.push(app.clone());
                    }
                }
            }
        }
        self.search_hidden.store(outcome.hidden, Ordering::SeqCst);
        *self.search_said.lock().unwrap() = (outcome.meant.clone(), outcome.about.clone(), outcome.meant_first);
        store.set_search_note(self.search_note(query, tiles(&apps)));
        store.set_search_error(l(outcome.errors.join("\n")));
        *self.results.lock().unwrap() = (query.to_string(), apps);
        self.refresh(ui);
    }
}

/// How many tiles these results make: one an app found in several sources is shown
/// once, as the page groups them (see `refresh`), and counted once.
fn tiles(apps: &[crumpet_fetch::model::AppSummary]) -> usize {
    crumpet_fetch::merge::group(apps.to_vec()).len()
}
