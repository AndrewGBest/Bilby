//! Tiles: one app as the lists on every page show it.

use crate::pictures::{large_picture_for, own_icon, picture_for};
use crate::state::{Favourite, InstalledApp};
use crate::text::{counted, initials, l, ratings_text};
use crate::{i18n, App, AppCard, OptionRow, Store};
use crumpet_fetch::catalog::UpdateStatus;
use crumpet_fetch::model::{human_size, AppId, AppSummary, InstallOption, SourceKind};
use crumpet_fetch_install::install::{self, Action};
use slint::{Model, ModelRc, SharedString, VecModel};

/// How a listing shows something for adults: the card as it is, but for its logo,
/// which is covered, and what it says about itself, which gives way to a warning
/// until it is chosen.
pub(crate) fn covered(card: AppCard) -> AppCard {
    AppCard {
        summary: format!("{}. {}", i18n::tr("Adult content"), i18n::tr("Select to view")).into(),
        initials: "A".into(), // (not shown)
        tint: slint::Color::from_rgb_u8(0x55, 0x5b, 0x68),
        icon: Default::default(),
        adult: true,
        ..card
    }
}

/// A source's place in `Theme.source-hues`, the colour its cards are marked with.
/// The theme lists the colours in this order, after an empty place 0 for "no source".
pub(crate) fn source_hue(kind: SourceKind) -> i32 {
    match kind {
        SourceKind::GitHub => 1,
        SourceKind::Flathub => 2,
        SourceKind::Codeberg => 3,
        SourceKind::Aur => 4,
        SourceKind::Pacman => 5,
        SourceKind::Apt => 6,
        SourceKind::Dnf => 7,
        SourceKind::Zypper => 8,
        SourceKind::Web => 9,
        SourceKind::GitLab => 10,
        SourceKind::Homebrew => 11,
        SourceKind::Winget => 12,
        SourceKind::Snap => 13,
        SourceKind::FDroid => 14,
        SourceKind::Steam => 15,
        SourceKind::MacAppStore => 16,
        SourceKind::MicrosoftStore => 17,
        SourceKind::Gog => 18,
        SourceKind::GooglePlay => 19,
        SourceKind::Own => 20,
        SourceKind::Recipe => 21,
        SourceKind::Torrent => 22,
    }
}

/// The colour of the source an app id names, or 0 where it names none.
pub(crate) fn hue_of(id: &str) -> i32 {
    AppId::parse(id).map_or(0, |id| source_hue(id.source))
}

/// The colours of an app's other sources, for the dots beside its source's name: at
/// most two, each source once, and not the colour of the one it is shown from.
pub(crate) fn other_hues(lead: SourceKind, others: &[AppSummary]) -> ModelRc<i32> {
    hues_beside(lead, others.iter().map(|other| other.id.source))
}

/// The same, from the sources themselves.
pub(crate) fn hues_beside(lead: SourceKind, others: impl Iterator<Item = SourceKind>) -> ModelRc<i32> {
    let mut hues: Vec<i32> = Vec::new();
    for hue in others.map(source_hue) {
        if hue != source_hue(lead) && !hues.contains(&hue) && hues.len() < 2 {
            hues.push(hue);
        }
    }
    // The same hues are the same list each time: a card made again with nothing
    // different is then equal to the one on screen, which is left as it is (see
    // `models::put`) and not drawn again.
    thread_local! {
        static KEPT: std::cell::RefCell<std::collections::HashMap<Vec<i32>, ModelRc<i32>>> = Default::default();
    }
    KEPT.with(|kept| {
        kept.borrow_mut().entry(hues.clone()).or_insert_with(|| ModelRc::new(VecModel::from(hues))).clone()
    })
}

pub(crate) const TINTS: [u32; 10] =
    [0x5b8def, 0x8e6cf0, 0xe0679a, 0xe8804a, 0xd9a521, 0x4fb477, 0x2fa7a0, 0x3d9bd8, 0x7a86a8, 0xc65fd0];

pub(crate) fn tint_for(id: &str) -> slint::Color {
    let key = id.split_once(':').map(|(_, key)| key).unwrap_or(id);
    let hash = key.bytes().fold(5381u32, |h, b| h.wrapping_mul(33) ^ b as u32);
    slint::Color::from_argb_encoded(0xff00_0000 | TINTS[hash as usize % TINTS.len()])
}

/// Release notes are Markdown, often with HTML mixed in; show them as readable plain
/// text. Links keep their words, images and tags go, list markers become bullets.
/// `install-index` values from here up mean "the hidden file numbered index - this".
pub(crate) const HIDDEN_BASE: i32 = 1000;

/// The share of an app's ratings at five stars, then four, down to one. Empty when the
/// breakdown is not known.
pub(crate) fn spread_shares(rating: crumpet_fetch::model::Rating) -> ModelRc<f32> {
    let total: u32 = rating.spread.iter().sum();
    if total == 0 {
        return ModelRc::default();
    }
    let shares: Vec<f32> = rating.spread.iter().rev().map(|n| *n as f32 / total as f32).collect();
    ModelRc::new(VecModel::from(shares))
}

pub(crate) fn option_row(o: &InstallOption) -> OptionRow {
    // Something another store installs is not a file: it goes by what pressing it
    // does ("Install with Steam"), with a line on what that means.
    let handover = o.info.format == crumpet_fetch::asset::Format::StoreApp;
    let (label, file) = match (handover, o.plan.verb.starts_with("Install")) {
        // (not shown)
        // "Portable archive · x86_64": each part by itself, the kind of file in words
        // and the processor as it is named.
        (false, _) => {
            let parts: Vec<String> = o.label().split(" · ").map(crate::i18n::tr).collect();
            (parts.join(" · ").into(), o.asset.name.clone().into())
        }
        (true, true) => (l(&o.asset.name), l("The store downloads it, installs it and keeps it up to date.")),
        (true, false) => (l(&o.asset.name), l("Opens its page there, where it can be bought or looked at.")),
    };
    OptionRow {
        handover,
        file,
        label,
        size: human_size(o.asset.size).into(),
        note: l(o.verdict.note.clone().unwrap_or_default()),
        native: o.verdict.level == crumpet_fetch::compat::Level::Native,
        verified: install::checkable_digest(&o.asset).is_some() && o.plan.action != Action::ShowCommand,
        verb: l(&o.plan.verb),
        steps: ModelRc::new(VecModel::from(o.plan.steps.iter().map(l).collect::<Vec<_>>())),
        command: o.plan.command.clone().unwrap_or_default().into(),
        // Filled in once the page knows what holds for the file its button installs.
        safety: ModelRc::default(),
    }
}

/// A card for the top of a page: the same app, with its picture at that size.
/// The app of a day (days counted from 1970): each not yet on the device in turn, one a
/// day; when all of them are, each of them in turn. `None` when there are none.
pub(crate) fn of_the_day(cards: &[AppCard], day: u64) -> Option<AppCard> {
    let new: Vec<&AppCard> = cards.iter().filter(|card| !card.installed).collect();
    let from: Vec<&AppCard> = if new.is_empty() { cards.iter().collect() } else { new };
    if from.is_empty() {
        return None;
    }
    // Stepped through by a stride that shares no factor with the count: each comes up
    // once in so many days, but neighbours in a row are not picked on neighbouring days.
    let n = from.len() as u64;
    let stride = [7u64, 5, 3, 1].into_iter().find(|s| !n.is_multiple_of(*s) || *s == 1).unwrap_or(1);
    Some(from[((day % n) * stride % n) as usize].clone())
}

/// The day's picks: the app of that day first, then those of the days after it, so
/// that each comes to the front in its turn and no two are the same. Fewer than `how_many`
/// when there are not so many to choose from.
pub(crate) fn picks_of_the_day(cards: &[AppCard], day: u64, how_many: usize) -> Vec<AppCard> {
    let mut picks: Vec<AppCard> = Vec::new();
    for next in day..day + cards.len() as u64 {
        if picks.len() == how_many {
            break;
        }
        match of_the_day(cards, next) {
            Some(card) if !picks.iter().any(|p| p.id == card.id) => picks.push(card),
            _ => {}
        }
    }
    // What is installed is a pick only when there is nothing else at all.
    if picks.iter().any(|p| !p.installed) {
        picks.retain(|p| !p.installed);
    }
    picks
}

/// Why a search found an app, for its card: what kind of match it was, in a word
/// ("Tag"), and what matched ("notes").
pub(crate) fn matched_text(why: &crumpet_fetch::rank::Matched, app: &AppSummary) -> (SharedString, SharedString) {
    use crumpet_fetch::rank::Matched;
    match why {
        Matched::Name => (l("Name"), app.name.clone().into()),
        Matched::Developer => (l("Developer"), app.author.clone().into()),
        Matched::Tag(kind) => (l("Tag"), l(*kind)),
        Matched::Description(word) => (l("Description"), word.clone().into()),
        Matched::Family(service) => (l("Family"), service.clone().into()),
        Matched::Source => (l("Source"), l(format!("{}’s own search", app.id.source.label()))),
    }
}

/// Whether a row's one app is drawn as a banner, with its picture larger than a
/// tile's: a big new version (look 2) and a pick between the rows (look 4).
pub(crate) fn drawn_large(section: &crate::Section) -> bool {
    matches!(section.look, 2 | 4)
}

pub(crate) fn at_the_top(card: AppCard) -> AppCard {
    let large = large_picture_for(&card.id);
    if large.size().width > 0 {
        AppCard { icon: large, ..card }
    } else {
        card
    }
}

pub(crate) fn find_card(store: &Store, id: &str) -> Option<AppCard> {
    let in_sections = store.get_sections().iter().flat_map(|s| s.apps.iter().collect::<Vec<_>>()).find(|c| c.id == id);
    in_sections
        .or_else(|| store.get_results().iter().find(|c| c.id == id))
        .or_else(|| store.get_library().iter().map(|r| r.card).find(|c| c.id == id))
        .or_else(|| store.get_favourites().iter().find(|c| c.id == id))
        .or_else(|| store.get_owned().iter().find(|c| c.id == id))
        .or_else(|| store.get_similar().iter().find(|c| c.id == id))
}

/// The id of the Library's card for the device itself, which opens its page.
pub(crate) const SYSTEM_CARD: &str = "crumpet:this-device";

/// A TV tile that is a category, not an app: what follows is the category's title.
pub(crate) const CATEGORY_CARD: &str = "category:";
/// Tiles of a TV's search page that are not apps: the orders to sort results by
/// (`sort:1`), only what is free (`free:`), only what one source gave
/// (`source:steam`, or `source:` for all), and one source to browse by itself
/// (`browse:steam`, or `browse:` to stop). Pressed like any tile, they do that.
pub(crate) const SORT_CARD: &str = "sort:"; // (not shown)
pub(crate) const FREE_CARD: &str = "free:"; // (not shown)
pub(crate) const SOURCE_CARD: &str = "source:"; // (not shown)
pub(crate) const KIND_CARD: &str = "kind:"; // (not shown)
/// A TV's tile that installs every favourite not here yet.
pub(crate) const INSTALL_ALL_CARD: &str = "install:favourites"; // (not shown)
pub(crate) const BROWSE_CARD: &str = "browse:"; // (not shown)
/// The two tiles that close a TV's home page once every source has no more: back
/// to its top, and everything fetched afresh.
pub(crate) const HOME_TOP_CARD: &str = "home:top"; // (not shown)
pub(crate) const HOME_REFRESH_CARD: &str = "home:refresh"; // (not shown)
/// A TV's tile that searches again for something searched for lately.
pub(crate) const RECENT_CARD: &str = "recent:"; // (not shown)

impl App {
    /// The card for a listing. Something for adults is covered: see `covered`.
    pub fn card(&self, app: &AppSummary) -> AppCard {
        // (Read and let go of at once: the card itself looks at the state again.)
        let uncovered = {
            let state = self.state.lock().unwrap();
            state.settings.adult_uncovered && !state.settings.family_mode
        };
        if app.adult && !uncovered {
            return covered(self.card_open(app));
        }
        // Shown as it is: then it is a card like any other.
        let mut card = self.card_open(app);
        card.adult = false;
        // Known at other sources too (a search, a page or a list found so): said on
        // the card wherever it is shown, as a search's own cards say it.
        let id = app.id.to_string();
        let others: Vec<SourceKind> = crumpet_fetch::merge::sources_of(&id)
            .iter()
            .filter(|member| !member.id.eq_ignore_ascii_case(&id))
            .filter_map(|member| AppId::parse(&member.id).map(|id| id.source))
            .collect();
        if !others.is_empty() {
            card.more_sources = others.len() as i32;
            card.more_hues = hues_beside(app.id.source, others.into_iter());
        }
        card
    }

    /// The card as it is, for the app's own page.
    pub(crate) fn card_open(&self, app: &AppSummary) -> AppCard {
        let id = app.id.to_string();
        let popularity = match (app.popularity, app.id.source) {
            // A count of nothing is left out: it reads as a verdict, and is usually just
            // an app nobody has got round to starring.
            (Some(0), _) | (None, _) => String::new(),
            (Some(n), SourceKind::GitHub | SourceKind::Codeberg | SourceKind::GitLab) => {
                counted(n, "{n} star", "{n} stars")
            }
            (Some(n), SourceKind::Flathub | SourceKind::Homebrew) => {
                counted(n, "{n} install a month", "{n} installs a month")
            }
            (Some(n), SourceKind::Aur) => counted(n, "{n} vote", "{n} votes"),
            (Some(n), SourceKind::Steam) => counted(n, "{n} recommendation", "{n} recommendations"),
            (Some(n), SourceKind::Torrent) => counted(n, "{n} seeder", "{n} seeders"),
            _ => String::new(),
        };
        let downloads = match app.downloads {
            Some(n) if n > 0 => counted(n, "{n} download", "{n} downloads"),
            _ => String::new(),
        };
        let (mut popularity, downloads) = (i18n::tr(&popularity), i18n::tr(&downloads));
        // A torrent a search found: how many were still fetching it, beside how
        // many had all of it.
        if app.id.source == SourceKind::Torrent {
            let known = crumpet_fetch::torrent::remembered(&app.id.key);
            // One from the Internet Archive says what is known of its rights there.
            match known.as_ref().map(|torrent| torrent.rights.as_str()).unwrap_or("") {
                "" => {}
                crumpet_fetch::archive::UNSTATED => popularity = i18n::tr("Uploader stated no rights"),
                // Whose word it is comes first: the tag is the uploader's, and unchecked.
                _ => popularity = i18n::tr("Uploader-tagged free to share"),
            }
            let leech = known.and_then(|torrent| torrent.leech);
            if let Some(n) = leech.filter(|n| *n > 0) {
                let fetching = i18n::tr(&counted(n, "{n} leecher", "{n} leechers"));
                popularity = if popularity.is_empty() { fetching } else { format!("{popularity} · {fetching}") };
            }
        }
        // Downloads say "people use this" in words everyone knows; stars need explaining.
        let headline = if downloads.is_empty() { popularity.clone() } else { downloads.clone() };
        let rating = app.rating.or_else(|| self.catalog().rating_for(&app.id));
        // The one figure a tile always shows: what people think of it, else how many
        // use it, and what it costs where it costs anything.
        // Nothing named but nothing to pay either (Flathub, GitHub, F-Droid and the
        // other sources that sell nothing) says so, as a store's own free game does.
        // Not a web app: opening one costs nothing, but the service may well not.
        let free = app.price.as_deref().is_none_or(|p| p.trim().is_empty())
            && app.id.source != SourceKind::Web
            && crumpet_fetch::refine::cost(app) == Some(0);
        let price = if self.owns(&app.id) {
            i18n::tr("Owned")
        } else if free {
            i18n::tr("Free")
        } else {
            i18n::tr(&app.price.clone().unwrap_or_default())
        };
        let mut stat = match rating {
            Some(r) => format!("★ {}  ·  {}", crumpet_fetch::ratings::stars_text(r), i18n::tr(&ratings_text(r.count))),
            None => headline.clone(),
        };
        // On sale, unless it is already the person's: how much is off, and the usual price.
        let sale = app.discount.as_ref().filter(|_| !self.owns(&app.id));
        let discount = sale.filter(|d| d.percent > 0).map(|d| format!("−{}%", d.percent)).unwrap_or_default();
        let was = sale.map(|d| d.was.clone()).unwrap_or_default();
        // The store itself and Crumpet Browser are made to be driven from the sofa.
        let made_for_it = self.store_app.as_ref().is_some_and(|own| own == &app.id)
            || (app.id.source == SourceKind::GitHub
                && app.id.key.eq_ignore_ascii_case(crumpet_fetch::source::web::BROWSER));
        let controls = match (app.controls.remote || made_for_it, app.controls.gamepad || made_for_it) {
            (true, true) => "Works with a remote control and a gamepad.",
            (true, false) => "Works with a remote control.",
            (false, true) => "Works with a gamepad.",
            (false, false) => "",
        };
        if !price.is_empty() {
            let price = if discount.is_empty() { price.clone() } else { format!("{discount}  {price}") };
            stat = if stat.is_empty() { price } else { format!("{price}  ·  {stat}") };
        }
        // Shown although it does not run here: that is the one thing its tile says.
        let not_here = app.install_label.as_deref() == Some(crumpet_fetch::catalog::NOT_HERE);
        if not_here {
            stat = i18n::tr(crumpet_fetch::catalog::NOT_HERE);
        }
        if let Some(url) = &app.icon_url {
            self.icon_urls.lock().unwrap().insert(id.clone(), url.clone());
        }
        // Kept for the switch between an app's sources (see `source_facts`): a
        // price where it has one, else its version.
        let fact = if price.is_empty() { app.version.clone().unwrap_or_default() } else { i18n::tr(&price) };
        if !fact.is_empty() {
            self.source_facts.lock().unwrap().insert(id.to_lowercase(), (fact, was.to_string()));
        }
        // In the store's library, or already installed by the system's package manager.
        let installed = self.state.lock().unwrap().installed(&id).is_some()
            || app.installed_version.is_some()
            || self.installed_elsewhere(&app.id, &app.name);
        let has_update = matches!(self.updates.lock().unwrap().get(&id), Some(UpdateStatus::Available { .. }));
        let rating_stars: SharedString = rating.map(crumpet_fetch::ratings::stars_text).unwrap_or_default().into();
        // A game whose anti-cheat keeps it from being played here says so first. On a
        // TV, what was made for a computer or a phone says so: it may want a mouse and
        // a keyboard, or a touch screen.
        let platform = self.platform.read().unwrap().clone();
        let alert = crumpet_fetch::anticheat::of(&app.id, &app.name, &platform)
            .map(|blocked| blocked.alert())
            .unwrap_or_else(|| alert_of(app.warning.as_deref().unwrap_or("")));
        let alert = match app.made_for_other_than_tv() {
            Some(other) if alert.is_empty() && platform.form_factor == crumpet_fetch::platform::FormFactor::Tv => other,
            _ => alert,
        };
        // Beside its page's main button: two figures, in the source's own terms.
        // Steam asks whether a game is recommended, not for stars: its share and
        // how many said. A torrent's are who has it and who is fetching it.
        let mut figures: Vec<(String, String)> = Vec::new();
        let on = |words: &str| i18n::tr(words).replace("{}", &i18n::tr(app.id.source.label()));
        match app.id.source {
            SourceKind::Steam => {
                if let Some(r) = rating {
                    figures.push((format!("{}%", (r.stars * 20.0).round() as u32), i18n::tr("recommend it")));
                    figures.push((crumpet_fetch::model::human_count(r.count as u64), on("reviews on {}")));
                } else if let Some(n) = app.popularity.filter(|n| *n > 0) {
                    figures.push((crumpet_fetch::model::human_count(n), i18n::tr("recommend it")));
                }
            }
            SourceKind::Torrent => {
                let known = crumpet_fetch::torrent::remembered(&app.id.key);
                if let Some(n) = app.popularity {
                    figures.push((crumpet_fetch::model::human_count(n), i18n::tr("sharing it")));
                }
                if let Some(n) = known.and_then(|torrent| torrent.leech) {
                    figures.push((crumpet_fetch::model::human_count(n), i18n::tr("downloading it")));
                }
            }
            kind => {
                if let Some(r) = rating {
                    figures.push((
                        format!("★ {}", crumpet_fetch::ratings::stars_text(r)),
                        i18n::tr(&ratings_text(r.count)),
                    ));
                }
                if let Some(n) = app.popularity.filter(|n| *n > 0) {
                    let what = match kind {
                        SourceKind::GitHub | SourceKind::Codeberg | SourceKind::GitLab => on("stars on {}"),
                        SourceKind::Flathub | SourceKind::Homebrew => i18n::tr("installs a month"),
                        SourceKind::Aur => on("votes on {}"),
                        _ => String::new(),
                    };
                    if !what.is_empty() {
                        figures.push((crumpet_fetch::model::human_count(n), what));
                    }
                }
                if let Some(n) = app.downloads.filter(|n| *n > 0) {
                    figures.push((crumpet_fetch::model::human_count(n), i18n::tr("downloads")));
                }
            }
        }
        figures.truncate(2);
        let figure = |n: usize| figures.get(n).cloned().unwrap_or_default();
        AppCard {
            fig1: figure(0).0.into(),
            fig1_note: figure(0).1.into(),
            fig2: figure(1).0.into(),
            fig2_note: figure(1).1.into(),
            adult: app.adult,
            stat: l(stat),
            tint: tint_for(&id),
            tinted: false,
            icon: picture_for(&id),
            id: id.into(),
            name: app.name.clone().into(),
            // A store's list that names no maker gives the store's name in their place,
            // which the card's chip already says.
            author: if app.author == app.id.source.label() { SharedString::new() } else { app.author.clone().into() },
            summary: i18n::exact(&app.summary).into(),
            // A repository package says which repository; the rest say which service.
            source: l(app.origin.clone().unwrap_or_else(|| app.id.source.label().to_string())),
            // As its page's button will say: a file that is only fetched is downloaded.
            download_only: app.id.source == SourceKind::Torrent
                || app.categories.contains(&"systems")
                || app.install_label.as_deref().is_some_and(install::only_downloaded),
            badge: l(app.install_label.clone().unwrap_or_default()),
            version: app.version.clone().unwrap_or_default().into(),
            popularity: l(popularity),
            initials: initials(&app.name).into(),
            installed,
            rating_count: l(rating.map(|r| ratings_text(r.count)).unwrap_or_default()),
            rating_spread: rating.map(spread_shares).unwrap_or_default(),
            // A forge counts the files of the releases it listed; Flathub counts every install.
            // What the figure counts: every install there has been, or the files of
            // the last few releases.
            downloads_note: l(match app.id.source {
                SourceKind::Flathub | SourceKind::GooglePlay => "in total",
                _ => "of recent versions",
            }),
            downloads: downloads.into(),
            price: l(price),
            discount: discount.into(),
            was: was.into(),
            controls: l(controls),
            headline: if not_here { l(crumpet_fetch::catalog::NOT_HERE) } else { l(headline) },
            rating: if not_here { SharedString::new() } else { rating_stars },
            verified: app.verified,
            alert: l(alert),
            fit: match app.fit(platform.form_factor) {
                None => 0,
                Some(crumpet_fetch::model::Fit::TvReady) => 1,
                Some(crumpet_fetch::model::Fit::TvWorkable) => 2,
                Some(crumpet_fetch::model::Fit::Desk) => 3,
                Some(crumpet_fetch::model::Fit::Phone) => 4,
            },
            installed_size: app.installed_size.map(crumpet_fetch::model::human_size).unwrap_or_default().into(),
            // As it is here, once installed; else as its store says it will be.
            size: app.installed_size.or(app.space).map(crumpet_fetch::model::human_size).unwrap_or_default().into(),
            more_sources: 0,
            source_hue: source_hue(app.id.source),
            more_hues: ModelRc::default(),
            recent: false,
            matched: SharedString::default(),
            matched_what: SharedString::default(),
            has_update: installed && has_update,
        }
    }

    pub(crate) fn cards(&self, apps: &[AppSummary]) -> ModelRc<AppCard> {
        ModelRc::new(VecModel::from(apps.iter().map(|a| self.card(a)).collect::<Vec<_>>()))
    }

    pub(crate) fn library_card(&self, app: &InstalledApp) -> AppCard {
        let update = self.updates.lock().unwrap().get(&app.id).cloned();
        let (version, has_update) = match update {
            Some(UpdateStatus::Available { version, .. }) => (format!("{} → {version}", app.version), true),
            _ => (app.version.clone(), false),
        };
        AppCard {
            fit: 0,
            id: app.id.as_str().into(),
            name: app.name.as_str().into(),
            author: app.author.as_str().into(),
            summary: i18n::exact(&app.summary).into(),
            source: l(AppId::parse(&app.id).map(|id| id.source.label()).unwrap_or("")),
            download_only: false,
            badge: l(&app.label),
            version: version.into(),
            popularity: SharedString::new(),
            fig1: SharedString::new(),
            fig1_note: SharedString::new(),
            fig2: SharedString::new(),
            fig2_note: SharedString::new(),
            initials: initials(&app.name).into(),
            tint: tint_for(&app.id),
            tinted: false,
            icon: if self.store_app.as_ref().is_some_and(|own| own.to_string().eq_ignore_ascii_case(&app.id)) {
                own_icon()
            } else {
                picture_for(&app.id)
            },
            installed: true,
            rating: SharedString::new(),
            rating_count: SharedString::new(),
            rating_spread: ModelRc::default(),
            downloads: SharedString::new(),
            downloads_note: SharedString::new(),
            price: SharedString::new(),
            discount: SharedString::new(),
            was: SharedString::new(),
            controls: SharedString::new(),
            headline: SharedString::new(),
            verified: false,
            alert: SharedString::new(),
            installed_size: SharedString::new(),
            size: SharedString::new(),
            adult: false,
            stat: SharedString::new(),
            more_sources: 0,
            source_hue: hue_of(&app.id),
            more_hues: ModelRc::default(),
            recent: false,
            matched: SharedString::default(),
            matched_what: SharedString::default(),
            has_update,
        }
    }

    pub(crate) fn favourite_card(&self, favourite: &Favourite) -> AppCard {
        // What its store asked for it at the last look (see `check_prices`), and the
        // cut, where it is on sale.
        let priced = self.fav_prices.lock().unwrap().get(&favourite.id).cloned();
        let price = priced.as_ref().map(|priced| priced.price.clone()).unwrap_or_default();
        let sale = priced.as_ref().and_then(|priced| priced.discount.clone()).filter(|cut| cut.percent > 0);
        let discount = sale.as_ref().map(|cut| format!("−{}%", cut.percent)).unwrap_or_default();
        let was = sale.as_ref().map(|cut| cut.was.clone()).unwrap_or_default();
        let stat = if discount.is_empty() { price.clone() } else { format!("{discount}  {price}") };
        let state = self.state.lock().unwrap();
        let installed = state.installed(&favourite.id);
        AppCard {
            fit: 0,
            id: favourite.id.as_str().into(),
            name: favourite.name.as_str().into(),
            author: favourite.author.as_str().into(),
            summary: i18n::exact(&favourite.summary).into(),
            source: l(AppId::parse(&favourite.id).map(|id| id.source.label()).unwrap_or("")),
            download_only: false,
            badge: SharedString::new(),
            version: installed.map(|a| a.version.clone()).unwrap_or_default().into(),
            popularity: SharedString::new(),
            fig1: SharedString::new(),
            fig1_note: SharedString::new(),
            fig2: SharedString::new(),
            fig2_note: SharedString::new(),
            initials: initials(&favourite.name).into(),
            tint: tint_for(&favourite.id),
            tinted: false,
            icon: picture_for(&favourite.id),
            installed: installed.is_some(),
            rating: SharedString::new(),
            rating_count: SharedString::new(),
            rating_spread: ModelRc::default(),
            downloads: SharedString::new(),
            downloads_note: SharedString::new(),
            price: l(price),
            discount: discount.into(),
            was: was.into(),
            controls: SharedString::new(),
            headline: SharedString::new(),
            verified: false,
            alert: SharedString::new(),
            installed_size: SharedString::new(),
            size: SharedString::new(),
            adult: false,
            stat: l(stat),
            more_sources: 0,
            source_hue: hue_of(&favourite.id),
            more_hues: ModelRc::default(),
            recent: false,
            matched: SharedString::default(),
            matched_what: SharedString::default(),
            has_update: false,
        }
    }
}

/// A source's warning, in the few words a tile has room for. Only for what says
/// the app itself may be a poor choice: a note on how it runs here is not one.
fn alert_of(warning: &str) -> &'static str {
    let small = warning.to_lowercase();
    let says = |words: &[&str]| words.iter().any(|word| small.contains(word));
    let archived = says(&["archived", "no longer maintained"]); // (not shown)
    let orphaned = says(&["orphan", "no maintainer"]); // (not shown)
    let stale = says(&["out of date", "out-of-date"]); // (not shown)
    let deprecated = says(&["deprecated", "disabled"]); // (not shown)
    let unreleased = says(&["not released", "coming soon"]); // (not shown)
    if archived {
        "No longer maintained"
    } else if orphaned {
        "No maintainer"
    } else if stale {
        "Out of date"
    } else if deprecated {
        "Deprecated"
    } else if unreleased {
        "Not released yet"
    } else {
        ""
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pick_of_the_day_goes_round_what_is_not_installed() {
        let card = |id: &str, installed: bool| AppCard { id: id.into(), installed, ..Default::default() };
        let cards: Vec<AppCard> = (0..10).map(|n| card(&format!("app:{n}"), n == 3)).collect();
        let picks: Vec<String> = (0..9).map(|day| of_the_day(&cards, day).unwrap().id.to_string()).collect();
        let mut each = picks.clone();
        each.sort();
        each.dedup();
        assert_eq!(each.len(), 9, "every one not installed, once in nine days: {picks:?}");
        assert!(!picks.contains(&"app:3".to_string()));
        assert_eq!(of_the_day(&cards, 9).unwrap().id, of_the_day(&cards, 0).unwrap().id, "then round again");
        assert_ne!(picks[1], "app:1", "the next day is not simply the next in the row");
        // When everything is installed, one of them all the same; with nothing, none.
        let all: Vec<AppCard> = (0..3).map(|n| card(&format!("app:{n}"), true)).collect();
        assert!(of_the_day(&all, 5).is_some());
        assert!(of_the_day(&[], 5).is_none());
    }

    #[test]
    fn the_days_picks_are_different_apps_led_by_the_app_of_the_day() {
        let card = |id: &str, installed: bool| AppCard { id: id.into(), installed, ..Default::default() };
        let cards: Vec<AppCard> = (0..10).map(|n| card(&format!("app:{n}"), n == 3)).collect();
        for day in 0..12 {
            let picks = picks_of_the_day(&cards, day, 5);
            assert_eq!(picks.len(), 5);
            assert_eq!(picks[0].id, of_the_day(&cards, day).unwrap().id, "the app of the day comes first");
            let mut ids: Vec<String> = picks.iter().map(|p| p.id.to_string()).collect();
            ids.sort();
            ids.dedup();
            assert_eq!(ids.len(), 5, "day {day}: {ids:?}");
            assert!(picks.iter().all(|p| !p.installed));
        }
        // Fewer to choose from than asked for: each of them once.
        assert_eq!(picks_of_the_day(&cards[..3], 4, 5).len(), 3);
        assert!(picks_of_the_day(&[], 4, 5).is_empty());
    }

    #[test]
    fn an_app_keeps_its_tint() {
        assert_eq!(tint_for("github:a/b"), tint_for("github:a/b"));
    }
}
