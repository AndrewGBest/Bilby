//! Filling the pages from the catalog and the saved state: home, the library and the
//! lists that load after the window is up.

use crate::cards::{at_the_top, spread_shares, tint_for, CATEGORY_CARD, SYSTEM_CARD};
use crate::pictures::picture_for;
use crate::state::now_unix;
use crate::text::{initials, kind_of, l, ratings_text};
use crate::{i18n, App, AppCard, AppWindow, LibraryRow, Section, SourceChoice, Store, TvChoice, VersionChoice};
use crumpet_fetch::catalog::UpdateStatus;
use crumpet_fetch::index::Section as CoreSection;
use crumpet_fetch::model::{age_label, date_from_unix, AppId, AppSummary, SourceKind};
use crumpet_fetch::platform::FormFactor;
use crumpet_fetch_install::install;
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::Ordering;
use std::sync::Arc;

/// How many apps at the start of each home row the day's picks are chosen among.
const PICKED_FROM_EACH_ROW: usize = 4;
/// How many picks the top of the home page turns through in a day.
const PICKS: usize = 5;
/// The rows a TV's picks come from (Crumpet Store's own, by their titles): what was made
/// for a TV, and things to watch and play. Its first row already keeps to those.
const TV_PICKS_FROM: [&str; 4] = ["Made for TV", "Essentials", "Music and video", "Games"]; // (not shown)

/// Apps named in a line: "Quill", "Quill and Handoff", "Quill, Handoff and Tunebox",
/// and past three, how many more.
fn names_in_a_line(apps: &[AppCard]) -> SharedString {
    let name = |n: usize| apps[n].name.to_string();
    let said = match apps.len() {
        0 => String::new(),
        1 => name(0),
        2 => l(format!("{} and {}", name(0), name(1))).to_string(),
        3 => l(format!("{}, {} and {}", name(0), name(1), name(2))).to_string(),
        n => i18n::trn("{}, {} and {n} more", "{}, {} and {n} more", n - 2).replacen("{}", &name(0), 1).replacen(
            "{}",
            &name(1),
            1,
        ),
    };
    said.into()
}

/// How often the pages have been made again, and how long that took in all, in
/// thousandths of a millisecond: read by a timed script run (see `script::timings`).
static REFRESHES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static REFRESH_MICROS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// How many times the pages were made again, and the milliseconds it took in all.
pub(crate) fn refreshes() -> (u64, f64) {
    (REFRESHES.load(Ordering::Relaxed), REFRESH_MICROS.load(Ordering::Relaxed) as f64 / 1000.0)
}

/// How far one source has been followed at the end of the home page.
#[derive(Default)]
pub(crate) struct Paging {
    /// The last helping had of it (see `Source::more`); 0 before the first.
    step: usize,
    /// It said it has no more.
    done: bool,
    /// Its next helping has been asked for and has not come.
    busy: bool,
    /// How many times running it could not be had, and when to ask again.
    failures: u32,
    wait_until: Option<std::time::Instant>,
}

/// Between a row's title and its place in a run of rows of that name ("Top sellers
/// on Steam", and its second and third helpings at the end of the home page): never
/// shown, and in no title a source gives.
const NTH: char = '\u{1f}';

/// A row's title as it is shown: in the person's language, and with its place in
/// the run where it is not the first.
fn row_title(title: &str) -> SharedString {
    match title.split_once(NTH) {
        Some((name, nth)) => format!("{}  ·  {nth}", l(name)).into(),
        None => l(title),
    }
}

impl App {
    /// Discover, the TV rows and the library all depend on the same data; redraw them
    /// together so "Installed" and "Update" markers never disagree between pages.
    ///
    /// Several things ending at once (a start-up's worth of lists arriving) each ask
    /// for this. The first asking in a turn of the event loop is done there and
    /// then, so whoever asked sees the pages as they now are; the rest of that turn's
    /// become one more, when the turn is over.
    pub fn refresh(&self, ui: &AppWindow) {
        let me = self.me.get().and_then(std::sync::Weak::upgrade).filter(|_| !self.inline);
        if let Some(me) = me {
            if self.refreshed.swap(true, Ordering::SeqCst) {
                self.refresh_due.store(true, Ordering::SeqCst);
                return;
            }
            let weak = ui.as_weak();
            slint::Timer::single_shot(std::time::Duration::ZERO, move || {
                me.refreshed.store(false, Ordering::SeqCst);
                if !me.refresh_due.swap(false, Ordering::SeqCst) {
                    return;
                }
                if let Some(ui) = weak.upgrade() {
                    me.refresh_timed(&ui);
                    me.load_pictures(&ui);
                }
            });
        }
        self.refresh_timed(ui);
    }

    fn refresh_timed(&self, ui: &AppWindow) {
        let began = std::time::Instant::now();
        self.refresh_now(ui);
        REFRESHES.fetch_add(1, Ordering::Relaxed);
        REFRESH_MICROS.fetch_add(began.elapsed().as_micros() as u64, Ordering::Relaxed);
    }

    fn refresh_now(&self, ui: &AppWindow) {
        let store = ui.global::<Store>();
        // The bundled starter list first, then the lists the sources keep themselves.
        let mut featured = self.catalog().featured();
        // Crumpet Store is not recommended in Crumpet Store: whoever sees this page has it.
        for row in &mut featured {
            row.apps.retain(|app| !crumpet_fetch::model::is_itself(&app.id));
        }
        // Crumpet Store's own rows, before the sources' lists join them: what the pick of the
        // day is chosen from, so it is never simply what a store is selling this week.
        let own_rows = featured.clone();
        // What a row above already shows is not shown again further down: the same
        // few well-known apps would otherwise fill the start of every list.
        // Nor is the same thing from another source: a game high on both Steam's and
        // GOG's lists is one card, which says it has both.
        let mut seen = crate::one::Shown::default();
        for app in featured.iter().flat_map(|section| &section.apps) {
            seen.first(app);
        }
        let on_tv = self.platform.read().unwrap().form_factor == FormFactor::Tv;
        let later = self.later.lock().unwrap().clone();
        for mut section in self.collections.lock().unwrap().iter().cloned().chain(later) {
            section.apps.retain(|app| !crumpet_fetch::model::is_itself(&app.id) && seen.first(app));
            if section.apps.is_empty() {
                continue;
            }
            // A source's list of one kind of app (Flathub's games) joins the row of
            // that kind, after the names everyone knows.
            match featured.iter_mut().find(|row| row.title == section.title) {
                Some(row) => row.apps.extend(section.apps),
                // Nobody writes code from the sofa: a TV gets no rows it did not have.
                None if on_tv && crumpet_fetch::essentials::is_kind_row(&section.title) => {}
                None => {
                    // Rows of a kind stay together, ahead of "Web apps" and the
                    // sources' own lists of what is popular.
                    let at = match crumpet_fetch::essentials::is_kind_row(&section.title) {
                        true => featured.iter().position(|row| row.title == "Web apps").unwrap_or(featured.len()),
                        // What a games store has on sale goes straight after the games.
                        false if section.title == "On sale" => featured
                            .iter()
                            .position(|row| row.title == "Games")
                            .map_or(featured.len(), |games| games + 1),
                        false => featured.len(),
                    };
                    featured.insert(at, section);
                }
            }
        }
        // The category chosen to browse shows everything in it, not a home page's few.
        let browsing = self.browsing.lock().unwrap().clone();
        if let Some((title, apps)) = browsing.as_ref().filter(|(_, apps)| !apps.is_empty()) {
            if let Some(row) = featured.iter_mut().find(|row| row.title == *title) {
                row.apps = apps.iter().filter(|app| !crumpet_fetch::model::is_itself(&app.id)).cloned().collect();
            }
        }
        // A TV recommends what belongs on a TV (see `AppSummary::suits_tv`); a search
        // there finds the rest.
        if on_tv {
            for row in &mut featured {
                row.apps.retain(|app| app.suits_tv());
            }
            // A row left with a single app is no row: across a room it looks like
            // something failed to load. (The starter list's rows keep to the same.)
            featured.retain(|row| row.apps.len() > 1);
        }
        let to_sections = |list: &[CoreSection]| -> Vec<Section> {
            list.iter()
                .map(|s| Section { title: row_title(&s.title), apps: self.cards(&s.apps), ..Default::default() })
                .collect()
        };
        // Built once and shared with the TV's rows below: the same tiles, not a second set.
        let mut home = to_sections(&featured);
        // What a games store has on sale is a banner of its own on a desktop and a phone,
        // saying how many there are and from where; a TV shows the row with the same line.
        for (row, list) in home.iter_mut().zip(&featured) {
            if list.title == "On sale" {
                let mut from: Vec<&str> = Vec::new();
                for app in &list.apps {
                    if !from.contains(&app.id.source.label()) {
                        from.push(app.id.source.label());
                    }
                }
                let said =
                    i18n::trn("{n} game you can run, from {}", "{n} games you can run, from {}", list.apps.len());
                row.look = 1;
                row.note = said.replace("{}", &from.join(", ")).into();
            }
        }
        // Every other row says how it was made, under its title: Crumpet Store's own choice,
        // and whose lists joined it; or a source's own list, marked in its colour.
        let own: HashMap<&str, HashSet<String>> = own_rows
            .iter()
            .map(|row| (row.title.as_str(), row.apps.iter().map(|app| app.id.to_string()).collect()))
            .collect();
        for (row, list) in home.iter_mut().zip(&featured).filter(|(row, _)| row.note.is_empty()) {
            let mine = own.get(list.title.as_str());
            let mut joined: Vec<&str> = Vec::new();
            for app in &list.apps {
                let label = app.id.source.label();
                if !mine.is_some_and(|ids| ids.contains(&app.id.to_string())) && !joined.contains(&label) {
                    joined.push(label);
                }
            }
            let from = joined.iter().map(|label| i18n::tr(label)).collect::<Vec<_>>().join(", ");
            (row.note, row.marked) = match (mine.is_some(), joined.len()) {
                (true, 0) => (l("Chosen by Crumpet Store, kept to what runs here"), false),
                (true, _) => (l(format!("Chosen by Crumpet Store, then from {from}")), false),
                (false, 1) => (l(format!("{from}’s own list, kept to what runs here")), true),
                (false, _) => (l(format!("From {from}, kept to what runs here")), false),
            };
        }
        // The games played last, first of all: what the person is most likely to want.
        // (Not in a category being browsed: that page is the category's.)
        if browsing.is_none() {
            // Then what the person bought or saved and has not installed.
            let mine: Vec<Section> = [self.continue_row(), self.yours_row()].into_iter().flatten().collect();
            home.splice(0..0, mine);
            // What is popular now across the stores, near the top: a chart, not a row.
            if let Some(row) = self.top_row() {
                home.insert(2.min(home.len()), row);
            }
            // A big new version of something the person has, under the first rows.
            if let Some(row) = self.big_update_row() {
                home.insert(2.min(home.len()), row);
            }
            // Apps that do the same job as one the person has, a little further down:
            // something to weigh, not the first thing seen.
            if let Some(row) = self.side_by_side_row() {
                home.insert(3.min(home.len()), row);
            }
            // What the makers of the person's apps wrote lately: a reason to come back
            // to Home besides installing something.
            if let Some(row) = self.home_news_row(ui) {
                home.insert(5.min(home.len()), row);
            }
            // One review of one of the day's picks, further down.
            if let Some(row) = self.home_review_row(ui) {
                home.insert(7.min(home.len()), row);
            }
            // The sources, in their colours, near the end: what the colours on every
            // card mean, and the way to more of them.
            if let Some(row) = self.home_sources_row(ui) {
                home.insert(9.min(home.len()), row);
            }
            // What is taking room, largest first: a way in to removing things.
            if let Some(row) = self.room_row() {
                home.insert(10.min(home.len()), row);
            }
        }
        // On a TV the page opens on the day's picks and the row under them, which is
        // the device's own first row ("Made for TV"): what the person was playing
        // comes next, not first. Across a room the first thing seen is the shop
        // window; on a desk it stays what they are most likely to open.
        if on_tv && browsing.is_none() {
            let first = featured.first().map(|row| l(&row.title));
            if let Some(at) = first.and_then(|title| home.iter().position(|row| row.title == title)) {
                let row = home.remove(at);
                home.insert(0, row);
            }
        }
        // Set only when they differ: the chips are made again when this is, and the
        // one just pressed would lose the keyboard's focus.
        let categories: Vec<SharedString> = featured.iter().map(|s| l(&s.title)).collect();
        if store.get_categories().iter().ne(categories.iter().cloned()) {
            store.set_categories(ModelRc::new(VecModel::from(categories)));
        }
        // A row of Home's own ("Continue playing") shown in full is no category, and
        // stays chosen.
        let own_row = home.iter().any(|row| row.title == store.get_category());
        if !own_row && !featured.iter().any(|s| i18n::tr(&s.title) == store.get_category().as_str()) {
            store.set_category(SharedString::new());
        }
        // The day's picks: from the first few of each of Crumpet Store's own rows (the names worth
        // knowing, not the end of a long list), those not on the device already, a
        // different one first each day. Only when all of those are installed are they
        // among them.
        let offered: Vec<AppCard> = {
            let mut seen = HashSet::new();
            own_rows
                .iter()
                .map(|s| CoreSection {
                    title: s.title.clone(),
                    apps: s.apps.iter().filter(|app| !on_tv || app.suits_tv()).cloned().collect(),
                })
                .collect::<Vec<_>>()
                .iter()
                // A TV's picks are things to watch and play: its other rows are there
                // to be found, not put first on a screen across the room.
                .filter(|s| !on_tv || TV_PICKS_FROM.contains(&s.title.as_str()))
                .flat_map(|s| s.apps.iter().take(PICKED_FROM_EACH_ROW))
                .filter(|a| !a.adult && seen.insert(a.id.to_string()))
                .map(|a| self.card(a))
                .collect()
        };
        // (Under test it is always the first day, so the page is the same whenever the
        // tests run.)
        let day = if self.inline { 0 } else { now_unix() / (24 * 60 * 60) };
        let picks: Vec<AppCard> =
            crate::cards::picks_of_the_day(&offered, day, PICKS).into_iter().map(at_the_top).collect();
        if let Some(made) = crate::models::put(store.get_picks(), picks.clone()) {
            store.set_picks(made);
        }
        // Further down a page that goes on and on, the day's other picks come back one
        // at a time between the rows, every few rows. (Not on a TV, where the picks
        // are a row of their own.)
        let mut shown = home.clone();
        if browsing.is_none() {
            for (n, at) in [4, 9, 14].into_iter().enumerate() {
                let Some(pick) = picks.get(n + 1).filter(|_| at < shown.len()) else { break };
                let one = ModelRc::new(VecModel::from(vec![pick.clone()]));
                shown.insert(
                    at,
                    Section { title: pick.name.clone(), apps: one, look: 4, pick: n as i32 + 1, ..Default::default() },
                );
            }
        }
        // (Rows of apps: the panels among them, the sources' and the room's, are not rows.)
        store.set_home_end_note(self.home_end_note(shown.iter().filter(|section| section.look == 0).count()));
        if let Some(made) = crate::models::put_sections(store.get_sections(), shown) {
            store.set_sections(made);
        }
        crate::pictures::tint_banners(ui);

        let state = self.state();
        let updates = self.updates.lock().unwrap().clone();
        let now = now_unix();
        let mut rows: Vec<LibraryRow> = state
            .library
            .iter()
            .map(|app| {
                // Entries that came from a backup or an older file have no install time.
                let date = if app.installed_at == 0 {
                    String::new()
                } else {
                    age_label(&date_from_unix(app.installed_at as i64), now)
                };
                // The kind of file is on the app's page; here the version and age are enough.
                let mut detail = app.version.clone();
                if !date.is_empty() {
                    detail.push_str(&format!("  ·  installed {date}"));
                }
                let (status, status_text) = match updates.get(&app.id) {
                    None => (0, String::new()),
                    Some(UpdateStatus::UpToDate) if app.held => (2, format!("Kept at {}", app.version)),
                    Some(UpdateStatus::UpToDate) if !app.skipped_version.is_empty() => {
                        (2, format!("Up to date  ·  skipping {}", app.skipped_version))
                    }
                    Some(UpdateStatus::UpToDate) => (2, "Up to date".to_string()),
                    Some(UpdateStatus::Available { version, .. }) => (3, format!("Update available: {version}")),
                    Some(UpdateStatus::Unknown(why)) => (4, format!("Couldn't check: {why}")),
                };
                // How long it was played and when last, where it was started from here.
                let mut detail = l(detail).to_string();
                let played = self.played_text(&app.id);
                if !played.is_empty() {
                    detail = format!("{detail}  ·  {played}");
                }
                LibraryRow {
                    card: self.library_card(app),
                    detail: detail.into(),
                    status,
                    status_text: l(status_text),
                    store_managed: app.store_managed,
                    outside: false,
                }
            })
            .collect();
        // Apps with an update waiting come first; otherwise most recently installed first.
        rows.sort_by_key(|r| r.status != 3);
        let update_count = rows.iter().filter(|r| r.status == 3).count();
        store.set_updates_count(update_count as i32);
        let waiting: Vec<AppCard> = rows.iter().filter(|r| r.status == 3).map(|r| r.card.clone()).collect();
        store.set_updates_names(names_in_a_line(&waiting));
        store.set_updates_ready(ModelRc::new(VecModel::from(waiting.into_iter().take(3).collect::<Vec<_>>())));
        // Everything waiting, whoever looks after it: the library's own, what the
        // system's tools have (firmware too), and what came from the AUR. With more
        // than one, there is an "Update all".
        let system = self.system_check.lock().unwrap().as_ref().map_or(0, |check| check.pending.len());
        let aur = self.aur.lock().unwrap().pending.len();
        store.set_all_waiting((update_count + system + aur) as i32);
        let mut everything = rows.clone();
        if let Some(made) = crate::models::put(store.get_library(), rows) {
            store.set_library(made);
        }
        let favourites: Vec<AppCard> =
            crate::one::once_each(state.favourites.iter().map(|f| self.favourite_card(f)).collect());
        if let Some(made) = crate::models::put(store.get_favourites(), favourites) {
            store.set_favourites(made);
        }
        // How many of them are not on this device yet: "Install them all" is for those.
        store.set_favourites_to_install(
            state.favourites.iter().filter(|f| state.installed(&f.id).is_none()).count() as i32
        );
        store.set_is_favourite(state.is_favourite(store.get_app().id.as_str()));
        store.set_can_open(self.to_start(store.get_app().id.as_str(), store.get_app().name.as_str()).is_some());
        store.set_in_library(state.installed(store.get_app().id.as_str()).is_some());
        store.set_held(state.installed(store.get_app().id.as_str()).is_some_and(|app| app.held));
        store.set_app_auto_update(auto_choice(state.installed(store.get_app().id.as_str())));
        store.set_can_uninstall(self.can_uninstall(&state, &store));
        self.show_outside_update(&store);
        store.set_queued(self.is_queued(store.get_app().id.as_str()));
        let checked = self.last_checked.load(Ordering::SeqCst);
        store.set_last_checked(l(match now.saturating_sub(checked) {
            _ if checked == 0 => String::new(),
            s if s < 90 => "just now".to_string(),
            s if s < 3600 => format!("{} minutes ago", s / 60),
            s => format!("{} hours ago", s / 3600),
        }));
        store.set_recent(ModelRc::new(VecModel::from(
            state.recent_searches.iter().map(SharedString::from).collect::<Vec<_>>(),
        )));

        // Search results keep their markers in sync too.
        let (query, results) = self.results.lock().unwrap().clone();
        // In the order the person asked for, and only what is free where they asked.
        let (order, free_only) = *self.result_refine.lock().unwrap();
        store.set_result_order(order);
        store.set_free_only(free_only);
        store.set_results_found(results.len() as i32);
        let results =
            crumpet_fetch::refine::arrange(results, crumpet_fetch::refine::Order::from_number(order), free_only);
        // The sources that can be browsed by themselves, and the one that is.
        let pinned = *self.pinned.lock().unwrap();
        store.set_pinned_source(pinned.map(|kind| l(kind.label())).unwrap_or_default());
        // (The one being browsed leads, so that it is in sight to be let go of.)
        let mut browsable = self.catalog().active_sources();
        browsable.sort_by_key(|kind| pinned != Some(*kind));
        store.set_browse_sources(ModelRc::new(VecModel::from(
            browsable
                .into_iter()
                .map(|kind| SourceChoice {
                    id: kind.prefix().into(),
                    label: l(kind.label()),
                    on: pinned == Some(kind),
                    count: 0,
                })
                .collect::<Vec<_>>(),
        )));
        // The sources these results came from, for the filter under the search box.
        let mut found: Vec<(SourceKind, i32)> = Vec::new();
        for app in &results {
            match found.iter_mut().find(|(kind, _)| *kind == app.id.source) {
                Some((_, n)) => *n += 1,
                None => found.push((app.id.source, 1)),
            }
        }
        let filter = self.result_filter.lock().unwrap().filter(|kind| found.iter().any(|(k, _)| k == kind));
        store.set_source_filter(filter.map(|k| k.prefix()).unwrap_or_default().into());
        store.set_result_sources(ModelRc::new(VecModel::from(
            found
                .iter()
                .map(|(kind, n)| SourceChoice { id: kind.prefix().into(), label: l(kind.label()), on: true, count: *n })
                .collect::<Vec<_>>(),
        )));
        // One app from several sources is one result; its page offers the sources.
        let groups = crumpet_fetch::merge::group(results.clone());
        // (Grouping also keeps what it found for every other page: `merge::remember`.)
        // Why each such app's first source is its first: the store's own list
        // names it for this system, or what the grouping itself found.
        let device = self.platform.read().unwrap().clone();
        // (Not in the demo, whose apps are made up, nor with that list switched off.)
        let recommends = !store.get_demo() && !state.settings.hide_essentials;
        *self.lead_why.lock().unwrap() = groups
            .iter()
            .filter(|g| !g.others.is_empty())
            .map(|g| {
                let named = recommends
                    && g.why == crumpet_fetch::merge::Why::Ranked
                    && crumpet_fetch::essentials::is_essential(&g.lead.id, &device);
                let why = if named { crumpet_fetch::merge::RECOMMENDED } else { g.why.sentence() };
                (g.lead.id.to_string(), why.to_string())
            })
            .collect();
        *self.alternate_versions.lock().unwrap() = groups
            .iter()
            .filter(|g| !g.others.is_empty())
            .flat_map(|g| g.members())
            .filter_map(|m| Some((m.id.to_string(), m.version.clone()?)))
            .collect();
        // The kinds of app these results are, for narrowing them by kind: each app
        // counted under each of its kinds, its card's (which has its sources') kinds.
        // Not on a category's own page, which is all of one kind already.
        let mut kinds: Vec<(&'static str, i32)> = Vec::new();
        if browsing.is_none() {
            for group in &groups {
                for key in &group.lead.categories {
                    match kinds.iter_mut().find(|(seen, _)| seen == key) {
                        Some((_, n)) => *n += 1,
                        None => kinds.push((key, 1)),
                    }
                }
            }
        }
        // In the store's own order of kinds.
        kinds.sort_by_key(|(key, _)| crumpet_fetch::categories::ALL.iter().position(|c| c.key == *key));
        let kind = self.kind_filter.lock().unwrap().filter(|key| kinds.iter().any(|(k, _)| k == key));
        store.set_kind_filter(kind.unwrap_or_default().into());
        store.set_result_kinds(ModelRc::new(VecModel::from(if kinds.len() > 1 {
            kinds
                .iter()
                .filter_map(|(key, n)| {
                    let title = crumpet_fetch::categories::by_key(key)?.title;
                    Some(SourceChoice { id: (*key).into(), label: l(title), on: kind == Some(*key), count: *n })
                })
                .collect::<Vec<_>>()
        } else {
            Vec::new()
        })));
        let of_kind: Option<std::collections::HashSet<String>> = kind.map(|key| {
            groups
                .iter()
                .filter(|group| group.lead.categories.contains(&key))
                .flat_map(|group| group.members().map(|m| m.id.to_string()).collect::<Vec<_>>())
                .collect()
        });
        // Why each matched, said on its card: its name, its maker, its kind, its
        // description, the service named, or only its source's search.
        let named = crumpet_fetch::related::family_named(crumpet_fetch::related::families(), &query);
        let matched = |app: &AppSummary, card: AppCard| -> AppCard {
            let id = app.id.to_string();
            let family = named
                .filter(|family| family.members.iter().any(|m| m.id.eq_ignore_ascii_case(&id)))
                .map(|family| family.name.as_str());
            let (matched, matched_what) = crumpet_fetch::rank::why(&query, app, family)
                .map(|why| crate::cards::matched_text(&why, app))
                .unwrap_or_default();
            AppCard { matched, matched_what, ..card }
        };
        let cards: Vec<AppCard> = match filter {
            // Narrowed to one source, each entry is shown as that source has it.
            // (With no word of its other sources: the person asked for this one's.)
            Some(kind) => results
                .iter()
                .filter(|app| app.id.source == kind)
                .map(|app| AppCard { more_sources: 0, more_hues: ModelRc::default(), ..matched(app, self.card(app)) })
                .collect(),
            None => groups
                .iter()
                .map(|group| {
                    let mut card = matched(&group.lead, self.card(&group.lead));
                    card.more_sources = group.others.len() as i32;
                    card.more_hues = crate::cards::other_hues(group.lead.id.source, &group.others);
                    card
                })
                .collect(),
        };
        let mut cards = cards;
        if let Some(of_kind) = &of_kind {
            cards.retain(|card| of_kind.contains(card.id.as_str()));
        }
        if filter.is_none() {
            // A service was named ("youtube"): where the search found none of the ways
            // to use it, the first that works here is put at the head of the list. Its
            // page leads to the others.
            let available = self.catalog().available_sources();
            let families = crumpet_fetch::related::families();
            if let Some(family) = crumpet_fetch::related::family_named(families, &query) {
                let platform = self.platform.read().unwrap().clone();
                let here = family.here(&available, &platform);
                let found = |id: &str| results.iter().any(|app| app.id.to_string().eq_ignore_ascii_case(id));
                if let Some(first) = here.first().filter(|_| !here.iter().any(|m| found(&m.id))) {
                    if let Some(id) = AppId::parse(&first.id) {
                        let mut app = AppSummary::new(id, first.label.clone());
                        app.summary = first.note.clone();
                        let (matched, matched_what) = crate::cards::matched_text(
                            &crumpet_fetch::rank::Matched::Family(family.name.clone()),
                            &app,
                        );
                        cards.insert(0, AppCard { matched, matched_what, ..self.card(&app) });
                    }
                }
            }
        }
        // Everything for adults goes to the end of the list, covered.
        let (mut cards, adult): (Vec<AppCard>, Vec<AppCard>) = cards.into_iter().partition(|card| !card.adult);
        cards.extend(adult);
        let found = cards.clone();
        if let Some(made) = crate::models::put(store.get_results(), cards) {
            store.set_results(made);
        }
        self.show_app_sources(ui);

        // TV: the Library page has updates first, then the rest, then favourites.
        let section = |title: &str, cards: Vec<AppCard>| Section {
            title: l(title),
            apps: ModelRc::new(VecModel::from(cards)),
            ..Default::default()
        };
        let (waiting, current): (Vec<AppCard>, Vec<AppCard>) =
            state.library.iter().map(|a| self.library_card(a)).partition(|card| card.has_update);
        let mut tv_library = Vec::new();
        // What the store is doing right now, and how the last installs ended, as
        // a row of its own: each tile says what is happening to it and opens its
        // page. (Downloads have their row further down.)
        self.show_activity(ui);
        let doing: Vec<AppCard> = store
            .get_activity()
            .iter()
            .filter(|row| row.kind != 2)
            .map(|row| AppCard {
                initials: crate::text::initials(row.name.as_str()).into(),
                tint: tint_for(row.id.as_str()),
                icon: crate::pictures::picture_for(row.id.as_str()),
                name: row.name,
                summary: row.status,
                id: row.id,
                ..Default::default()
            })
            .collect();
        if !doing.is_empty() {
            tv_library.push(section("Activity", doing));
        }
        // The device itself and the store come first: what they run and whether
        // either has an update, whoever installed what.
        let mut device = Vec::new();
        if store.get_system_supported() || !store.get_system_name().is_empty() {
            device.push(AppCard {
                id: SYSTEM_CARD.into(),
                name: if store.get_system_name().is_empty() {
                    store.get_device_name()
                } else {
                    store.get_system_name()
                },
                author: "This device's own software".into(),
                summary: store.get_system_headline(),
                has_update: store.get_system_state() == 3,
                installed: true,
                tint: tint_for(SYSTEM_CARD),
                // No picture of its own: its initials, like any app without one.
                initials: initials(&if store.get_system_name().is_empty() {
                    store.get_device_name()
                } else {
                    store.get_system_name()
                })
                .into(),
                ..Default::default()
            });
        }
        if !device.is_empty() {
            tv_library.push(section(&store.get_device_name(), device));
        }
        // Everything else on the device, however it got there. What has an update
        // waiting with the tool that installed it comes first, and says so.
        let mut others: Vec<AppCard> = self
            .elsewhere
            .read()
            .unwrap()
            .apps
            .iter()
            .filter(|(id, _)| state.installed(id).is_none())
            .map(|(id, name)| AppCard {
                id: id.as_str().into(),
                name: name.as_str().into(),
                source: l(AppId::parse(id).map(|id| id.source.label()).unwrap_or("")),
                author: l(AppId::parse(id).map(|id| id.source.label()).unwrap_or("")),
                installed: true,
                tint: tint_for(id),
                initials: initials(name).into(),
                icon: picture_for(id),
                ..Default::default()
            })
            .collect();
        for card in &mut others {
            if let Some(waiting) = self.outside_update(card.id.as_str()) {
                card.has_update = true;
                card.summary = crate::outside::change_of(&waiting).into();
            }
        }
        others.sort_by_key(|card| !card.has_update);
        store.set_also_installed(ModelRc::new(VecModel::from(others.clone())));
        // The desktop's and the phone's library is one list of them all: those with
        // an update first, then the store's own, then the rest.
        everything.extend(others.iter().map(|card| LibraryRow {
            detail: card.source.clone(),
            status: if card.has_update { 3 } else { 0 },
            // What changes is said where the tool that looks after it said so.
            status_text: match (card.has_update, card.summary.is_empty()) {
                (true, false) => l(format!("Update available: {}", card.summary)),
                (true, true) => l("Update available"),
                (false, _) => SharedString::new(),
            },
            store_managed: false,
            outside: true,
            card: card.clone(),
        }));
        everything.sort_by_key(|row| row.status != 3);
        if let Some(made) = crate::models::put(store.get_everything(), everything) {
            store.set_everything(made);
        }
        // On a TV an update is an update, whoever installed the app.
        let (others_waiting, others): (Vec<AppCard>, Vec<AppCard>) =
            others.into_iter().partition(|card| card.has_update);
        let mut waiting = waiting;
        waiting.extend(others_waiting);
        store.set_updates_waiting(waiting.len() as i32);
        if !waiting.is_empty() {
            tv_library.push(section("Updates available", waiting));
        }
        // One row of what is installed, whoever installed it: the store's own first.
        let mut current = current;
        current.extend(others);
        if !current.is_empty() {
            tv_library.push(section("Installed", current));
        }
        // Torrents the store's own client is fetching or has fetched: each a tile
        // that says how far it is, and opens its page.
        let downloads: Vec<AppCard> = self
            .torrents
            .as_ref()
            .map(|client| client.all())
            .unwrap_or_default()
            .into_iter()
            .map(|(id, progress)| {
                let said = match (progress.finished, progress.waiting || progress.checking) {
                    (true, _) => "Downloaded".to_string(),
                    (_, true) => "Starting…".to_string(),
                    _ => format!("Downloading: {}%", (progress.done * 100.0).floor() as u32),
                };
                let name = if progress.name.is_empty() { id.clone() } else { progress.name };
                AppCard {
                    initials: crate::text::initials(&name).into(),
                    tint: tint_for(&id),
                    name: name.into(),
                    summary: l(said),
                    id: id.into(),
                    download_only: true,
                    ..Default::default()
                }
            })
            .collect();
        if !downloads.is_empty() {
            tv_library.push(section("Downloads", downloads));
        }
        if !state.favourites.is_empty() {
            // First in the row, where some are not here yet: a tile to install them all.
            let mut cards: Vec<AppCard> = Vec::new();
            if state.favourites.iter().any(|f| state.installed(&f.id).is_none()) {
                let id = crate::cards::INSTALL_ALL_CARD;
                cards.push(AppCard {
                    name: l("Install them all"),
                    initials: "↓".into(),
                    tint: tint_for(id),
                    id: id.into(),
                    ..Default::default()
                });
            }
            cards.extend(crate::one::once_each(state.favourites.iter().map(|f| self.favourite_card(f)).collect()));
            tv_library.push(section("Favourites", cards));
        }
        // What the person owns on GOG and has not installed: each opens its page,
        // where its installer is fetched with their sign-in.
        let yours = self.gog_owned_cards(&state);
        if !yours.is_empty() {
            tv_library.push(section("Yours on GOG", yours.clone()));
        }
        store.set_owned(ModelRc::new(VecModel::from(yours)));
        if let Some(made) = crate::models::put_sections(store.get_tv_library_rows(), tv_library) {
            store.set_tv_library_rows(made);
        }
        // On the Games page and each kind's: the kinds of game, each a way to narrow it.
        let narrowing = browsing.as_ref().map(|(title, _)| game_kinds(title)).unwrap_or_default();
        store.set_game_kinds(ModelRc::new(VecModel::from(
            narrowing
                .into_iter()
                .map(|(label, opens, on)| SourceChoice { id: opens.into(), label: l(label), on, count: 0 })
                .collect::<Vec<_>>(),
        )));
        // The kinds of app there are, each one a way in to all of that kind. They have a
        // page of their own, behind a button at the top: they are not a row among the rows.
        let kinds: Vec<AppCard> = self
            .catalog()
            .categories()
            .iter()
            .map(|title| {
                let id = format!("{CATEGORY_CARD}{title}");
                AppCard { name: l(title), tint: tint_for(&id), id: id.into(), ..Default::default() }
            })
            .collect();
        if store.get_tv_categories().iter().ne(kinds.iter().cloned()) {
            store.set_tv_categories(ModelRc::new(VecModel::from(kinds)));
        }
        // TV home: search results, then the store.
        // TV: a search is the whole page. The likeliest few first, then the rest by
        // kind, so a game is not buried under packages or the other way round.
        let mut tv = Vec::new();
        let browsed = browsing.filter(|_| store.get_page() == 1 && found.is_empty());
        if store.get_searching() {
            // A search is under way: the page waits for it, empty, however often the
            // rest of the store is redrawn meanwhile (a picture arriving does that).
        } else if let Some((title, apps)) = browsed {
            // A category in full. A game's kinds first, each a way to narrow it; then
            // a row for each source's list, under what its order is, the first also
            // under the category's name.
            let kinds = game_kinds(&title);
            if !kinds.is_empty() {
                let tiles: Vec<AppCard> = kinds
                    .iter()
                    .map(|(label, opens, _)| {
                        let id = format!("{CATEGORY_CARD}{opens}");
                        AppCard { name: l(*label), tint: tint_for(&id), id: id.into(), ..Default::default() }
                    })
                    .collect();
                tv.push(Section {
                    title: l("Kinds of game"),
                    apps: ModelRc::new(VecModel::from(tiles)),
                    ..Default::default()
                });
            }
            let lists = self.browsing_lists.lock().unwrap().clone();
            if lists.is_empty() {
                // A home page's row by this name: row after row of it.
                let cards = self.cards(&apps);
                let all: Vec<AppCard> = cards.iter().collect();
                for (n, row) in all.chunks(8).enumerate() {
                    tv.push(Section {
                        title: if n == 0 { l(&title) } else { SharedString::new() },
                        apps: ModelRc::new(VecModel::from(row.to_vec())),
                        ..Default::default()
                    });
                }
            }
            for (n, list) in lists.iter().enumerate() {
                let order = l(&list.title);
                // Crumpet Store's own picks are simply the category's; a source's list says whose
                // it is and in what order.
                let title = match n {
                    0 if list.title == crumpet_fetch::catalog::Catalog::PICKS => l(&title),
                    0 => format!("{} · {order}", l(&title)).into(),
                    _ => order,
                };
                tv.push(Section { title, apps: self.cards(&list.apps), ..Default::default() });
            }
        } else if found.is_empty() {
            // The day's picks above everything, turning on their own; the remote starts on
            // the row under them, and Up reaches them.
            if !picks.is_empty() {
                tv.push(Section {
                    title: l("Today’s picks"),
                    apps: ModelRc::new(VecModel::from(picks)),
                    look: 3,
                    ..Default::default()
                });
            }
            // (A section of no apps, the sources' panel, is shown by the TV's own row
            // of sources to browse.)
            tv.extend(home.into_iter().filter(|row| row.apps.row_count() > 0));
            let known: Vec<AppCard> = tv.iter().flat_map(|row| row.apps.iter()).collect();
            // What was searched for lately, to search for again with one press: a
            // remote types slowly. (The desk and the phone have these on their
            // search page.)
            let recent: Vec<AppCard> = self
                .state
                .lock()
                .unwrap()
                .recent_searches
                .iter()
                .take(8)
                .map(|query| {
                    let id = format!("{}{query}", crate::cards::RECENT_CARD);
                    AppCard {
                        initials: crate::text::initials(query).into(),
                        tint: tint_for(&id),
                        name: query.into(),
                        summary: l("Search again"),
                        id: id.into(),
                        ..Default::default()
                    }
                })
                .collect();
            if !recent.is_empty() {
                tv.push(Section {
                    title: l("Recent searches"),
                    apps: ModelRc::new(VecModel::from(recent)),
                    ..Default::default()
                });
            }
            tv.extend(self.tv_browse_row(ui, pinned, &known));
            // The end of the page, once every source has no more: a way back up, and
            // one to fetch it all afresh.
            if store.get_home_ended() {
                let button = |id: &str, name: &str| AppCard { name: l(name), id: id.into(), ..Default::default() };
                let rows = tv.len();
                tv.push(Section {
                    title: l("You have reached the end"),
                    note: self.home_end_note(rows),
                    // One band, with its two buttons (see `ui/tv.slint`).
                    look: 12,
                    apps: ModelRc::new(VecModel::from(vec![
                        button(crate::cards::HOME_TOP_CARD, "Back to top"),
                        button(crate::cards::HOME_REFRESH_CARD, "Refresh"),
                    ])),
                    ..Default::default()
                });
            }
        } else {
            const TOP: usize = 6;
            // Things for adults are never among the top results or the other rows:
            // they have a row of their own, last, each one covered.
            let (adult, found): (Vec<AppCard>, Vec<AppCard>) = found.into_iter().partition(|card| card.adult);
            let top: Vec<AppCard> = found.iter().take(TOP).cloned().collect();
            if !top.is_empty() {
                tv.push(Section {
                    // (One source being browsed has no words that were searched for.)
                    title: match (query.is_empty(), pinned) {
                        (true, Some(kind)) => l(format!("What {} puts forward", kind.label())),
                        _ => l(format!("Top results for “{query}”")),
                    },
                    apps: ModelRc::new(VecModel::from(top)),
                    ..Default::default()
                });
            }
            // Under the likeliest: the orders to sort by, only what is free, and only
            // what one source gave, as tiles the remote presses like any other.
            let tile = |id: String, name: &str, on: bool, said: String| AppCard {
                initials: if on { "✓".into() } else { crate::text::initials(name).into() },
                tint: tint_for(&id),
                name: l(name),
                summary: if on { l("Chosen") } else { said.into() },
                id: id.into(),
                ..Default::default()
            };
            let mut narrow: Vec<AppCard> = ["Best match", "Most popular", "Lowest price", "Highest price"]
                .iter()
                .enumerate()
                .map(|(n, name)| {
                    tile(format!("{}{n}", crate::cards::SORT_CARD), name, order == n as i32, l("Sort by").to_string())
                })
                .collect();
            narrow.push(tile(crate::cards::FREE_CARD.to_string(), "Free only", free_only, String::new()));
            if pinned.is_none() {
                let mut per_source: Vec<(SourceKind, usize)> = Vec::new();
                for app in &results {
                    match per_source.iter_mut().find(|(kind, _)| *kind == app.id.source) {
                        Some((_, n)) => *n += 1,
                        None => per_source.push((app.id.source, 1)),
                    }
                }
                if per_source.len() > 1 {
                    narrow.push(tile(
                        crate::cards::SOURCE_CARD.to_string(),
                        "All sources",
                        filter.is_none(),
                        String::new(),
                    ));
                    for (kind, n) in per_source {
                        let id = format!("{}{}", crate::cards::SOURCE_CARD, kind.prefix());
                        narrow.push(tile(id, kind.label(), filter == Some(kind), n.to_string()));
                    }
                }
            }
            let kinds = store.get_result_kinds();
            if kinds.row_count() > 1 {
                narrow.push(tile(crate::cards::KIND_CARD.to_string(), "All kinds", kind.is_none(), String::new()));
                for choice in kinds.iter() {
                    let id = format!("{}{}", crate::cards::KIND_CARD, choice.id);
                    let title = crumpet_fetch::categories::by_key(&choice.id).map(|c| c.title).unwrap_or_default();
                    narrow.push(tile(id, title, choice.on, choice.count.to_string()));
                }
            }
            tv.push(Section {
                title: l("Sort and narrow"),
                apps: ModelRc::new(VecModel::from(narrow)),
                ..Default::default()
            });
            tv.extend(self.tv_browse_row(ui, pinned, &found).filter(|_| pinned.is_some()));
            for kind in
                ["Apps", "Games", "Web apps", "From your own sources", "From developers", "System packages", "Adult"]
            {
                let of_kind: Vec<AppCard> = if kind == "Adult" {
                    adult.clone()
                } else {
                    found.iter().skip(TOP).filter(|card| kind_of(card.id.as_str()) == kind).take(24).cloned().collect()
                };
                if !of_kind.is_empty() {
                    tv.push(Section {
                        title: l(kind),
                        apps: ModelRc::new(VecModel::from(of_kind)),
                        ..Default::default()
                    });
                }
            }
        }
        if let Some(made) = crate::models::put_sections(store.get_tv_rows(), tv) {
            store.set_tv_rows(made);
        }
        crate::pictures::tint_banners(ui);
        self.show_activity(ui);
    }

    /// A TV's row of the sources that can be browsed by themselves: one tile each,
    /// and first, while one is being browsed, the way back to all of them. What
    /// each tile says besides its name is in `Store.browse-tiles`, in the same
    /// order: what the source is, what it does for the person, and the pictures of
    /// a few things from it, taken from `known` (the cards already on the page:
    /// nothing is fetched for a tile).
    fn tv_browse_row(&self, ui: &AppWindow, pinned: Option<SourceKind>, known: &[AppCard]) -> Option<Section> {
        let store = ui.global::<Store>();
        let sources = self.catalog().active_sources();
        if sources.len() < 2 {
            if let Some(made) = crate::models::put_by(store.get_browse_tiles(), Vec::new(), crate::library::same_tile) {
                store.set_browse_tiles(made);
            }
            return None;
        }
        let card = |id: String, name: &str| AppCard {
            initials: crate::text::initials(name).into(),
            tint: tint_for(&id),
            name: l(name),
            id: id.into(),
            ..Default::default()
        };
        let mut cards = Vec::new();
        let mut tiles = Vec::new();
        if pinned.is_some() {
            cards.push(card(crate::cards::BROWSE_CARD.to_string(), "All sources"));
            tiles.push(crate::SourceTile {
                name: l("All sources"),
                about: l("Everything, from every source this device uses"),
                ..Default::default()
            });
        }
        for (kind, mut tile) in sources.iter().zip(self.source_tiles(ui, &sources, &self.everything_mine())) {
            let mut card = card(format!("{}{}", crate::cards::BROWSE_CARD, kind.prefix()), kind.label());
            // What the top of the page says of the tile pointed at.
            card.summary = tile.about.clone();
            tile.on = pinned == Some(*kind);
            // (An app is on the page in several rows: its picture once.)
            let mut seen = HashSet::new();
            let icons: Vec<slint::Image> = known
                .iter()
                .filter(|app| app.source_hue == tile.hue && app.icon.size().width > 0 && !app.adult)
                // (By name: the same app from a second source, or under another
                // spelling of its id, has the same picture.)
                .filter(|app| seen.insert(app.name.to_lowercase()))
                .map(|app| app.icon.clone())
                .take(3)
                .collect();
            tile.icons = ModelRc::new(VecModel::from(icons));
            cards.push(card);
            tiles.push(tile);
        }
        if let Some(made) = crate::models::put_by(store.get_browse_tiles(), tiles, crate::library::same_tile) {
            store.set_browse_tiles(made);
        }
        Some(Section {
            title: l("Browse one source"),
            apps: ModelRc::new(VecModel::from(cards)),
            look: 11,
            ..Default::default()
        })
    }

    /// Show how much of GitHub's hourly allowance is left, once GitHub has told us.
    pub(crate) fn refresh_quota(&self, ui: &AppWindow) {
        let text = self.catalog().quota().map(|q| q.describe(now_unix())).unwrap_or_default();
        ui.global::<Store>().set_quota_text(l(text));
    }

    /// Put the open app's sources beside its button, when it has more than one.
    pub(crate) fn show_app_sources(&self, ui: &AppWindow) {
        let store = ui.global::<Store>();
        let id = store.get_app().id.to_string();
        let members = self.sources_of(&id);
        let choices: Vec<SourceChoice> = members
            .iter()
            .map(|(app, label)| SourceChoice {
                id: app.as_str().into(),
                label: l(label.as_str()),
                on: app.eq_ignore_ascii_case(&id),
                count: 0,
            })
            .collect();
        // For a remote, which has one button for it: the sources in a line, the one
        // the page is on first, and the one a press goes to.
        let here = members.iter().position(|(app, _)| app.eq_ignore_ascii_case(&id));
        let (mut line, mut next) = (String::new(), String::new());
        if let (Some(here), true) = (here, members.len() > 1) {
            let turned: Vec<&(String, String)> = members.iter().cycle().skip(here).take(members.len()).collect();
            line = turned.iter().map(|(_, label)| l(label.as_str()).to_string()).collect::<Vec<_>>().join("  ·  ");
            next = turned[1].0.clone();
        }
        store.set_sources_line(line.into());
        store.set_next_source(next.into());
        store.set_app_sources(ModelRc::new(VecModel::from(choices)));
        self.show_source_comparison(&store);

        // The app as one version of a service (VacuumTube, of YouTube): the versions
        // this device can use, to choose between.
        let available = self.catalog().available_sources();
        let families = crumpet_fetch::related::families();
        // The page may be showing the app from a source the list does not name (its AUR
        // package, say): then it is known by one of its other sources.
        let known_as = std::iter::once(id.clone())
            .chain(store.get_app_sources().iter().map(|source| source.id.to_string()))
            .find(|id| crumpet_fetch::related::family_of(families, id).is_some())
            .unwrap_or_else(|| id.clone());
        let family = crumpet_fetch::related::family_of(families, &known_as);
        // One entry per app, however many sources have it: the one being shown, or
        // the first this device can use.
        let device = self.platform.read().unwrap().clone();
        let here = family.map(|family| family.here(&available, &device)).unwrap_or_default();
        let showing = family
            .and_then(|family| family.members.iter().find(|m| m.id.eq_ignore_ascii_case(&known_as)))
            .map(|m| m.label.as_str());
        // The other ways to use the service: on the service's own app, everything
        // else; on an app someone else made, the service's own. Never the app being
        // shown, from whichever source: that is a choice of source, made elsewhere.
        let versions: Vec<VersionChoice> = family
            .map(|family| family.others(&known_as, &available, &device))
            .unwrap_or_default()
            .into_iter()
            .filter(|member| !store.get_app_sources().iter().any(|source| source.id.eq_ignore_ascii_case(&member.id)))
            .map(|member| VersionChoice {
                id: member.id.as_str().into(),
                name: member.label.as_str().into(),
                note: l(member.note.as_str()),
                official: member.official,
                on: false,
            })
            .collect();
        // The other sources of the app being shown, when a search has not already said.
        if store.get_app_sources().row_count() == 0 {
            let same: Vec<SourceChoice> = here
                .iter()
                .filter(|m| showing == Some(m.label.as_str()))
                .filter_map(|m| {
                    let source = AppId::parse(&m.id)?.source.label();
                    Some(SourceChoice {
                        id: m.id.as_str().into(),
                        label: l(source),
                        on: m.id.eq_ignore_ascii_case(&id),
                        count: 0,
                    })
                })
                .collect();
            if same.len() > 1 {
                store.set_app_sources(ModelRc::new(VecModel::from(same)));
                self.show_source_comparison(&store);
            }
        }
        self.show_source_tabs(&store);
        store.set_app_family_name(family.map(|f| f.name.as_str()).unwrap_or_default().into());
        store.set_app_family(ModelRc::new(VecModel::from(versions)));

        // A Steam game without Steam: offer Steam itself, from wherever this device gets it.
        let mut helper = (String::new(), String::new());
        if id.starts_with("steam:") {
            use crumpet_fetch::source::steam;
            let platform = self.platform.read().unwrap().clone();
            let libraries = self.steam_libraries.clone().unwrap_or_else(|| steam::default_libraries(platform.os));
            if libraries.is_empty() {
                if let Some(steam_app) = steam::steam_itself(&platform, &available) {
                    helper = (steam_app.to_string(), "Install Steam".to_string());
                }
            }
        }
        // A web app on a computer whose browsers cannot give a website a window of its
        // own: said on its page, with a browser that can one press away. (A TV opens
        // them in Crumpet Browser, which is made for it.)
        let mut web_note = String::new();
        if id.starts_with("web:") && !self.opens_sites_in_browser() && install::find_app_browser(&self.dirs).is_none() {
            let platform = self.platform.read().unwrap().clone();
            if let Some(browser) = install::app_browser_to_install(&platform, &available) {
                helper = (browser.to_string(), "Install Chromium".to_string());
                web_note = "Web apps open in a window of their own, like any other app, in a browser that can do that: Chrome, Chromium, Brave, Edge or Vivaldi. None of them is on this computer. Install Chromium for that, or add this anyway and it opens as a page in your usual browser.".to_string();
            }
        }
        // An AppImage on a system that lacks what AppImages need to start: said before
        // it is downloaded, with the package that provides it one press away.
        let mut need_note = String::new();
        let mut needed = None;
        // The store's own page: it is running, so its kind of file starts here. It is
        // never unpacked or given a requirement on the way to updating itself.
        let own_page = self.store_app.as_ref().is_some_and(|own| own.to_string().eq_ignore_ascii_case(&id));
        // Installed here as something other than an AppImage (its Flatpak, or already
        // unpacked): what runs needs no FUSE, so there is nothing to say about it.
        let mut another_kind = false;
        if helper.0.is_empty() && !own_page {
            let running = self.launchable(&id);
            let placed = running.as_ref().and_then(|path| crumpet_fetch_install::needs::as_appimage(path));
            another_kind = running.is_some() && placed.is_none();
            let offered = store.get_options().row_data(0).is_some_and(|option| option.label.contains("AppImage"));
            if placed.is_some() || offered {
                let platform = self.platform.read().unwrap().clone();
                let catalog = self.catalog();
                let in_repositories = |package: &AppId| catalog.source_summary(package).is_ok();
                if let Some(need) = crumpet_fetch_install::needs::for_appimage(
                    &platform,
                    *self.fuse.read().unwrap(),
                    placed.as_deref(),
                    &in_repositories,
                ) {
                    need_note = need.why;
                    // Installed along with the app, or just before it is opened: the
                    // person is told, not sent to fetch it.
                    needed = need.package;
                    // A read-only system takes it on top of its image, from a restart on.
                    if self.layering.is_some() {
                        needed = None;
                        need_note = match self.fuse_staged.load(Ordering::SeqCst) {
                            true => "FUSE 2, which this app needs to run, has been added to this system and starts working after a restart.".to_string(),
                            false => "This app needs FUSE 2 to run, which this system does not have. Crumpet Store will add it to your system for you; it starts working after a restart, which Crumpet Store will offer.".to_string(),
                        };
                    }
                }
            }
        }
        // Kept for installing: choosing the AppImage from the list of files still gets
        // what it needs. The notice itself is only for when the AppImage is the choice.
        self.lacks_fuse.store(!need_note.is_empty(), Ordering::SeqCst);
        if another_kind {
            need_note.clear();
        }
        store.set_need_note(l(if need_note.is_empty() { web_note } else { need_note }));
        *self.needed.lock().unwrap() = needed;
        // The same choices as rows for the TV, in two groups that each say what they
        // are: other apps for the service, then other places to get this one.
        let mut rows: Vec<TvChoice> = Vec::new();
        let service = store.get_app_family_name();
        for (n, other) in store.get_app_family().iter().enumerate() {
            let whose = if other.official { "official" } else { "unofficial" };
            rows.push(TvChoice {
                id: other.id,
                name: other.name,
                note: if other.note.is_empty() { whose.into() } else { format!("{}  ·  {whose}", other.note).into() },
                heading: if n == 0 { format!("Other ways to use {service}").into() } else { SharedString::new() },
            });
        }
        // (Its other sources are in the switch at the top of its page, and the apps
        // that do the same job under Overview: neither is a choice of file.)
        store.set_tv_choices(ModelRc::new(VecModel::from(rows)));
        store.set_helper_id(helper.0.into());
        store.set_helper_label(l(helper.1));
    }

    /// Fetch the lists the sources keep (what is popular on Flathub and the like) and
    /// add them to the home page. The page is usable before they arrive.
    pub fn load_collections(self: &Arc<Self>, ui: &AppWindow) {
        let _ = ui;
        // What is fetched at the end of the page belonged to the lists as they were.
        self.later.lock().unwrap().clear();
        self.later_asked.store(false, Ordering::SeqCst);
        self.later_paging.lock().unwrap().clear();
        self.later_empty.store(0, Ordering::SeqCst);
        self.job(
            |app| app.catalog().collections(24),
            |app, ui, sections| {
                *app.collections.lock().unwrap() = sections;
                app.collections_in.store(true, Ordering::SeqCst);
                app.refresh(ui);
                // The person had come to the end before: its lists again, at once.
                if app.later_wanted.load(Ordering::SeqCst) {
                    app.load_later_collections(ui);
                }
            },
        );
    }

    /// The person has come to the end of the home page: every source that may have
    /// more to show there is asked for its next helping (see `Source::more`), and the
    /// rows are added after the last. Again at each coming to the end, until every
    /// source has said it has no more; the page then simply ends.
    ///
    /// The sources are not hammered: one request each per coming to the end, none
    /// while its last is still out, and one that failed is left alone for a while
    /// (half a minute, doubling to ten) and asked again after, not given up on.
    pub fn load_later_collections(self: &Arc<Self>, ui: &AppWindow) {
        let _ = ui;
        self.later_wanted.store(true, Ordering::SeqCst);
        self.later_asked.store(true, Ordering::SeqCst);
        let asked_of = self.catalog();
        let now = std::time::Instant::now();
        let mut asking: Vec<(SourceKind, usize)> = Vec::new();
        {
            let mut paging = self.later_paging.lock().unwrap();
            for kind in asked_of.active_sources() {
                let at = paging.entry(kind).or_default();
                if at.done || at.busy || at.wait_until.is_some_and(|until| until > now) {
                    continue;
                }
                at.busy = true;
                if at.step == 0 {
                    self.later_starts.fetch_add(1, Ordering::SeqCst);
                }
                asking.push((kind, at.step + 1));
            }
        }
        if asking.is_empty() {
            self.show_home_end(ui);
            return;
        }
        self.job(
            move |_| {
                // All at once: the page waits as long as the slowest, not their sum.
                let answers = std::thread::scope(|scope| {
                    let asked: Vec<_> = asking
                        .iter()
                        .map(|(kind, step)| {
                            let catalog = &asked_of;
                            (*kind, *step, scope.spawn(move || catalog.more_collections(*kind, *step, 24)))
                        })
                        .collect();
                    asked
                        .into_iter()
                        .map(|(kind, step, answer)| {
                            let answer = answer.join().unwrap_or(Ok(None)).map_err(|e| e.to_string());
                            (kind, step, answer)
                        })
                        .collect::<Vec<_>>()
                });
                (answers, asked_of)
            },
            |app, ui, (answers, asked_of)| {
                // The catalog was made anew meanwhile (a source switched off): what the
                // old one answered is not shown, and the new one is asked from its start.
                if !Arc::ptr_eq(&asked_of, &app.catalog()) {
                    return;
                }
                let now = std::time::Instant::now();
                let mut more_to_come = false;
                {
                    let mut paging = app.later_paging.lock().unwrap();
                    let mut later = app.later.lock().unwrap();
                    let own: Vec<String> = app.collections.lock().unwrap().iter().map(|s| s.title.clone()).collect();
                    for (kind, step, answer) in answers {
                        let at = paging.entry(kind).or_default();
                        at.busy = false;
                        match answer {
                            Ok(Some(rows)) => {
                                at.step = step;
                                at.failures = 0;
                                more_to_come = true;
                                for mut row in rows.into_iter().filter(|row| !row.apps.is_empty()) {
                                    // A list goes on under its own name: told apart from
                                    // what came before by its place in the run.
                                    let plain = |title: &str| title.split(NTH).next() == Some(row.title.as_str());
                                    let before = own.iter().filter(|title| plain(title)).count()
                                        + later.iter().filter(|section| plain(&section.title)).count();
                                    if before > 0 {
                                        row.title = format!("{}{NTH}{}", row.title, before + 1);
                                    }
                                    later.push(row);
                                }
                            }
                            Ok(None) => at.done = true,
                            Err(_) => {
                                at.failures += 1;
                                let wait = 30u64.saturating_mul(1 << at.failures.min(6).saturating_sub(1)).min(600);
                                at.wait_until = Some(now + std::time::Duration::from_secs(wait));
                            }
                        }
                    }
                }
                let store = ui.global::<Store>();
                let last = |store: &Store| store.get_sections().iter().last().map(|row| row.title);
                let was = last(&store);
                app.refresh_timed(ui);
                // Nothing new came to be shown (a helping of things the page has, or
                // that do not run here) and the person is still at the end, where no
                // row will come into view to ask again: the next helping, a few times.
                app.show_home_end(ui);
                let shown_more = last(&store) != was;
                let empty = if shown_more { 0 } else { app.later_empty.fetch_add(1, Ordering::SeqCst) + 1 };
                if shown_more {
                    app.later_empty.store(0, Ordering::SeqCst);
                } else if more_to_come && empty < 4 {
                    app.load_later_collections(ui);
                }
            },
        );
    }

    /// Say so once the home page has no more to bring: every source in use has
    /// answered that it has none left. (One that failed is waited for and asked
    /// again: the page has not ended while it may yet have more.) The page then
    /// closes with "Back to top" and "Refresh".
    fn show_home_end(&self, ui: &AppWindow) {
        let ended = {
            let paging = self.later_paging.lock().unwrap();
            let sources = self.catalog().active_sources();
            !sources.is_empty() && sources.iter().all(|kind| paging.get(kind).is_some_and(|at| at.done))
        };
        let store = ui.global::<Store>();
        if store.get_home_ended() != ended {
            store.set_home_ended(ended);
            // A TV's closing row is one of its rows: drawn with them.
            self.refresh_timed(ui);
        }
    }

    /// Under "You have reached the end": how much there was, and what Refresh does.
    pub(crate) fn home_end_note(&self, rows: usize) -> SharedString {
        let sources = self.catalog().active_sources().len();
        crate::i18n::tr(&format!("{rows} rows from {sources} sources. Refresh asks every source again from the start."))
            .into()
    }

    /// "Refresh" at the end of the home page: every source's lists fetched afresh,
    /// from the beginning, and the page at its top.
    pub fn home_refresh(self: &Arc<Self>, ui: &AppWindow) {
        let store = ui.global::<Store>();
        store.set_home_ended(false);
        self.seen_rows.lock().unwrap().clear();
        // From the beginning: the first lists again, and nothing more until the
        // person has come to the end of those.
        self.later_wanted.store(false, Ordering::SeqCst);
        self.load_collections(ui);
        self.refresh_timed(ui);
        store.set_home_top_tick(store.get_home_top_tick() + 1);
    }

    /// For tests: how far each source has been followed at the end of the home page,
    /// and whether it has said it has no more.
    #[doc(hidden)]
    pub fn later_followed(&self) -> Vec<(SourceKind, usize, bool)> {
        self.later_paging.lock().unwrap().iter().map(|(kind, at)| (*kind, at.step, at.done)).collect()
    }

    /// For tests: how many times a source has been asked for its first further
    /// helping. Refresh starts every source over, so each is counted again after it.
    #[doc(hidden)]
    pub fn later_starts(&self) -> usize {
        self.later_starts.load(Ordering::SeqCst)
    }

    /// For tests: whether the lists fetched at the end of the home page were asked for.
    #[doc(hidden)]
    pub fn later_lists_asked(&self) -> bool {
        self.later_asked.load(Ordering::SeqCst)
    }

    /// Fetch star ratings in the background (at most once a day), unless turned off.
    /// Fetch the list of games whose anti-cheat keeps them from Linux again, when the
    /// copy kept is more than a day old, and mark what is shown by it.
    pub fn load_anticheat(self: &Arc<Self>, ui: &AppWindow) {
        let _ = ui;
        // Only marked on Linux; a preview of another device makes do with the list
        // that came with Crumpet Store.
        if !self.real_device || self.platform.read().unwrap().os != crumpet_fetch::platform::Os::Linux {
            return;
        }
        self.job(
            |app| crumpet_fetch::anticheat::load(app.catalog().http().as_ref(), &app.dirs.cache),
            |app, ui, loaded| {
                if loaded {
                    app.refresh(ui);
                }
            },
        );
    }

    /// What the sources need before a search, fetched now, so that the first search
    /// does not wait for it.
    pub fn warm_up_sources(self: &Arc<Self>, ui: &AppWindow) {
        let _ = ui;
        if self.real_device {
            self.job(|app| app.catalog().warm_up(), |_, _, ()| {});
        }
    }

    pub fn load_ratings(self: &Arc<Self>, ui: &AppWindow) {
        let _ = ui;
        if self.state().settings.hide_ratings {
            return;
        }
        self.job(
            |app| app.catalog().load_ratings(&app.dirs.cache),
            |app, ui, loaded| {
                if loaded {
                    app.refresh(ui);
                    let store = ui.global::<Store>();
                    // Only where the ratings service knows the app: a rating its own
                    // store gave it (Steam's, the Microsoft Store's) is left as it is.
                    let open = AppId::parse(store.get_app().id.as_str());
                    if let Some(rating) = open.and_then(|id| app.catalog().rating_for(&id)) {
                        let mut card = store.get_app();
                        card.rating = crumpet_fetch::ratings::stars_text(rating).into();
                        card.rating_count = ratings_text(rating.count).into();
                        card.rating_spread = spread_shares(rating);
                        store.set_app(at_the_top(card));
                    }
                }
            },
        );
    }
}

/// The kinds of game to narrow the Games page by: what each is called, the page it
/// opens, and whether it is the one shown. All of them first, then each kind.
/// Nothing for any other page.
fn game_kinds(title: &str) -> Vec<(&'static str, &'static str, bool)> {
    use crumpet_fetch::categories::GAME_KINDS;
    let games = crumpet_fetch::categories::by_key("games").map(|c| c.title).unwrap_or("Games");
    if title != games && !GAME_KINDS.iter().any(|kind| kind.title == title) {
        return Vec::new();
    }
    let mut kinds = vec![("All games", games, title == games)];
    kinds.extend(GAME_KINDS.iter().map(|kind| (kind.title, kind.title, kind.title == title)));
    kinds
}

/// An app's own word on updating with nobody asked, as the interface counts it: 0 as
/// Settings says, 1 always, 2 never.
pub(crate) fn auto_choice(app: Option<&crate::state::InstalledApp>) -> i32 {
    match app.and_then(|app| app.auto_update) {
        None => 0,
        Some(true) => 1,
        Some(false) => 2,
    }
}
