//! The store's brain: combines sources, the index and the compatibility engine into the
//! three questions a UI asks: what should I show, what matches this search, and what
//! exactly can this machine install from this app?

use crate::asset::classify;
use crate::compat::evaluate;
use crate::error::{Error, Result};
use crate::http::Http;
use crate::index::{Index, Section};
use crate::install;
use crate::model::{AppDetails, AppId, AppSummary, HiddenAsset, InstallOption, Release, ResolvedRelease, SourceKind};
use crate::platform::Platform;
use crate::source::system::{Backend, SystemRepos};
use crate::source::{aur::Aur, github::GitHub, Source};
use std::sync::Arc;

#[derive(Debug, Default)]
pub struct SearchOutcome {
    /// Only apps with something installable on this machine.
    pub apps: Vec<AppSummary>,
    /// How many matches were dropped because nothing in their releases fits this machine.
    pub hidden: usize,
    /// One message per source that failed; the other sources' results are still shown.
    pub errors: Vec<String>,
    /// What was searched for instead, when the words typed found nothing and a
    /// known name lies a slip of the fingers away (see `spelling`).
    pub meant: Option<String>,
    /// The words typed found things, but nothing named like them: what was meant was
    /// looked for too, and comes first ("firfox": Firefox, then the rest).
    pub meant_first: bool,
    /// The kind of app the search described without naming one ("PDF readers"
    /// for "edit a pdf"), whose apps then come first.
    pub about: Option<String>,
}

/// What one source answered to a search (see `Catalog::answer_of`).
struct Answer {
    kind: SourceKind,
    hits: Vec<AppSummary>,
    hidden: usize,
    error: Option<Error>,
}

/// The row and the category of whole systems (see `categories::ALL`).
pub const OPERATING_SYSTEMS: &str = "Operating systems";

pub struct Catalog {
    pub platform: Platform,
    sources: Vec<Arc<dyn Source>>,
    index: Index,
    http: Arc<dyn Http>,
    /// How many search hits per source get their releases checked. Each check is one
    /// API request, so this is the knob that trades completeness for rate limit.
    pub check_limit: usize,
    /// Signed in to GitHub, with its larger allowance.
    pub github_signed_in: bool,
    /// The folder of torrent search plugins the person added, and a folder of the
    /// store's own for what runs them. `None`: no plugin is ever asked.
    torrent_plugins: Option<(std::path::PathBuf, std::path::PathBuf)>,
    /// Treat pre-releases like stable releases (a user setting).
    pub include_prereleases: bool,
    /// Also find what does not run on this device (a user setting): projects with no
    /// file for it, and what the stores of other systems have. Marked [`NOT_HERE`],
    /// last in a search, never on the home page and never installable here.
    pub show_everything: bool,
    /// Sources the person switched off in Settings: not searched, not on the home page.
    /// An app from one can still be opened by its link.
    pub disabled: Vec<SourceKind>,
    /// Recommend the apps nearly everyone expects (`essentials`): rows on the home
    /// page and extra weight in a search. On unless the person switched it off.
    pub essentials: bool,
    /// The kind of app the person asked to be offered first, where there is a choice.
    pub prefer: crate::compat::Prefer,
    /// Family mode and whether adult things may be on the home page. See `parental`.
    pub parental: crate::parental::Policy,
    /// Whether Family mode goes by age just now, shared with the sources that look
    /// ratings up harder when it does. Set with [`Catalog::set_parental`].
    ages_matter: Arc<std::sync::atomic::AtomicBool>,
    /// The games the person's GOG account owns, shared with the GOG source: for
    /// these it offers the installer itself, not only GOG's page.
    gog_owned: Arc<std::sync::RwLock<Vec<u64>>>,
    /// Star ratings, once loaded, and the catalog that links packages to rated ids.
    /// Shared, so a rebuilt catalog keeps what an earlier one fetched.
    ratings: Arc<std::sync::RwLock<Option<Rated>>>,
    /// Where the distribution's AppStream catalog is (empty in the demo and tests).
    pub appstream_dirs: Vec<std::path::PathBuf>,
    /// The home page's rows as last worked out, with what they were worked out from
    /// (the sources in use, and whether the essentials are shown). The page is redrawn
    /// often and a search looks at it too; the rows only change when those do.
    featured_cache: std::sync::Mutex<Option<FeaturedRows>>,
}

/// The home page's rows, and what they were worked out from.
struct FeaturedRows {
    sources: Vec<SourceKind>,
    essentials: bool,
    rows: Vec<Section>,
}

struct Rated {
    ratings: crate::ratings::Ratings,
    components: crate::appstream::Components,
}

/// Releases highest version first, not whichever the source lists first: a fix for
/// an old line (Godot 3.6.3) published after a new one (4.7.2) does not come before
/// it. Only where every version can be read; otherwise the source's own order, newest
/// first, stands.
fn by_version(releases: &[Release]) -> Vec<&Release> {
    let mut ordered: Vec<&Release> = releases.iter().collect();
    if releases.iter().all(|r| crate::version::compare(&r.version, &r.version).is_some()) {
        ordered.sort_by(|a, b| crate::version::compare(&b.version, &a.version).unwrap_or(std::cmp::Ordering::Equal));
    }
    ordered
}

/// The versions as an app's page lists them: highest first, real versions before test
/// builds unless the person asked for those too.
fn as_listed(releases: &[Release], with_test_builds: bool) -> Vec<&Release> {
    let mut ordered = by_version(releases);
    if !with_test_builds {
        ordered.sort_by_key(|r| r.prerelease);
    }
    ordered
}

/// One line for the search page: which source failed and why, without stuttering
/// ("GitHub: GitHub's request limit ...").
fn describe_source_error(source: SourceKind, error: &Error) -> String {
    match error {
        Error::RateLimited { .. } => error.to_string(),
        other => format!("{} search failed: {other}", source.label()),
    }
}

/// How many times the files of an app's recent releases were downloaded, when its host
/// counts. `None` when it does not, which is different from nobody having downloaded it.
fn downloads_of(releases: &[Release]) -> Option<u64> {
    let counted: Vec<u64> = releases.iter().filter_map(|r| r.downloads).collect();
    (!counted.is_empty()).then(|| counted.iter().sum())
}

/// Add a failed source to what the person is told, once per distinct problem: being
/// offline fails every source the same way, and one line says it.
fn report(errors: &mut Vec<String>, offline: &mut bool, source: SourceKind, error: &Error) {
    let network = matches!(error, Error::Network(_));
    let message = describe_source_error(source, error);
    if !(network && *offline) && !errors.contains(&message) {
        errors.push(message);
    }
    *offline |= network;
}

/// Where the store itself is published. Its own releases are found, filtered and
/// installed exactly like any other app's.
pub const STORE_REPOSITORY: &str = "AndrewGBest/Bilby";

/// Result of checking one library entry for a newer release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateStatus {
    UpToDate,
    Available {
        version: String,
        label: String,
    },
    /// The check itself failed (offline, rate limited, project gone).
    Unknown(String),
}

/// What an app is labelled when it is shown although it does not run on this device.
pub const NOT_HERE: &str = "Not for this device";

impl Catalog {
    pub fn new(platform: Platform, http: Arc<dyn Http>, index: Index) -> Catalog {
        let sources: Vec<Arc<dyn Source>> = vec![
            Arc::new(GitHub::new(http.clone())),
            Arc::new(crate::source::flathub::Flathub::new(http.clone(), Vec::new()).for_arch(platform.arch)),
            Arc::new(crate::source::forgejo::Forgejo::codeberg(http.clone())),
            Arc::new(Aur::new(http.clone())),
            Arc::new(crate::source::web::Websites::new(&platform)),
            // Torrents the person brings: a pasted magnet link, an opened file.
            Arc::new(crate::source::torrent::Torrents),
        ];
        Catalog {
            platform,
            sources,
            index,
            http,
            check_limit: 8,
            github_signed_in: false,
            torrent_plugins: None,
            include_prereleases: false,
            show_everything: false,
            disabled: Vec::new(),
            essentials: true,
            prefer: Default::default(),
            parental: crate::parental::Policy::default(),
            ages_matter: Default::default(),
            gog_owned: Default::default(),
            featured_cache: std::sync::Mutex::new(None),
            ratings: Arc::default(),
            appstream_dirs: Vec::new(),
        }
    }

    /// Tell the catalog where Flatpak keeps installed apps, so Flathub apps that are
    /// already on the device are marked as such.
    pub fn use_flatpak_roots(&mut self, roots: Vec<std::path::PathBuf>) {
        self.use_flatpak(roots, "en");
    }

    /// The same, and say which language Flathub's names and descriptions are wanted in.
    pub fn use_flatpak(&mut self, roots: Vec<std::path::PathBuf>, language: &str) {
        let flathub = Arc::new(
            crate::source::flathub::Flathub::new(self.http.clone(), roots)
                .in_language(language)
                .for_arch(self.platform.arch),
        );
        if let Some(slot) = self.sources.iter_mut().find(|s| s.kind() == SourceKind::Flathub) {
            *slot = flathub;
        }
    }

    /// Assemble a catalog from explicit sources (other hosts, tests, future stores).
    pub fn with_sources(
        platform: Platform,
        http: Arc<dyn Http>,
        sources: Vec<Arc<dyn Source>>,
        index: Index,
    ) -> Catalog {
        Catalog {
            platform,
            sources,
            index,
            http,
            check_limit: 8,
            github_signed_in: false,
            torrent_plugins: None,
            include_prereleases: false,
            show_everything: false,
            disabled: Vec::new(),
            essentials: true,
            prefer: Default::default(),
            parental: crate::parental::Policy::default(),
            ages_matter: Default::default(),
            gog_owned: Default::default(),
            featured_cache: std::sync::Mutex::new(None),
            ratings: Arc::default(),
            appstream_dirs: Vec::new(),
        }
    }

    /// Talks to the real GitHub and AUR, caching responses under `cache_dir`.
    #[cfg(feature = "net")]
    pub fn live(platform: Platform, github_token: Option<String>, cache_dir: std::path::PathBuf) -> Catalog {
        let country = crate::region::from_env().unwrap_or_else(|| "US".to_string());
        Catalog::live_in(platform, github_token, cache_dir, &country)
    }

    /// The same, asking the stores that sell things for the prices of one country
    /// (two letters, as in `CA`).
    #[cfg(feature = "net")]
    pub fn live_in(
        platform: Platform,
        github_token: Option<String>,
        cache_dir: std::path::PathBuf,
        country: &str,
    ) -> Catalog {
        use crate::http::{CachedHttp, NetHttp};
        use std::time::Duration;
        let has_token = github_token.as_deref().is_some_and(|t| !t.trim().is_empty());
        // An hour: GitHub's allowance without signing in is sixty requests an hour,
        // and what a search or a page asks for seldom changes sooner.
        let http = CachedHttp::new(NetHttp::new(github_token), cache_dir.join("http"), Duration::from_secs(60 * 60));
        let mut catalog = Catalog::new(platform.clone(), Arc::new(http), Index::bundled());
        // The repositories this machine's own package manager is set up for come first:
        // they are maintained, signed and kept up to date by the distribution.
        for backend in
            [Backend::system_pacman(), Backend::system_apt(), Backend::system_dnf(), Backend::system_zypper()]
        {
            catalog.sources.insert(0, Arc::new(SystemRepos::new(backend, platform.clone())));
        }
        // More places apps are published. They are asked only by the live catalog; the
        // demo has no stand-in for them.
        let shared = catalog.http.clone();
        catalog.sources.push(Arc::new(crate::source::gitlab::GitLab::new(shared.clone())));
        catalog.sources.push(Arc::new(crate::source::homebrew::Homebrew::new(shared.clone(), &platform)));
        catalog.sources.push(Arc::new(crate::source::snap::SnapStore::new(shared.clone()).for_arch(platform.arch)));
        catalog.sources.push(Arc::new(crate::source::fdroid::FDroid::new(shared)));
        // Windows asks its own winget; a Linux system that can run Windows programs
        // reads winget's catalog itself.
        catalog.sources.push(Arc::new(match platform.os {
            crate::platform::Os::Linux => {
                crate::source::winget::Winget::from_the_catalog(catalog.http.clone(), cache_dir.join("winget"))
            }
            _ => crate::source::winget::Winget::new(),
        }));
        // Other stores, handed over to: they install and run what they sell.
        let shared = catalog.http.clone();
        catalog.sources.push(Arc::new(
            crate::source::steam::Steam::new(shared.clone(), &platform)
                .in_country(country)
                .rating_for(catalog.ages_matter.clone()),
        ));
        catalog.sources.push(Arc::new(
            crate::source::appstore::MacAppStore::new(shared.clone()).in_country(country).on_macos(platform.macos),
        ));
        catalog.sources.push(Arc::new(crate::source::msstore::MicrosoftStore::new(shared.clone()).in_country(country)));
        catalog.sources.push(Arc::new(
            crate::source::gog::Gog::new(shared.clone(), &platform)
                .in_country(country)
                .owned_by(catalog.gog_owned.clone()),
        ));
        catalog.sources.push(Arc::new(crate::source::play::GooglePlay::new(shared).in_country(country)));
        // Apps on no store, fetched from their makers' websites by following recipes:
        // the shared ones, and any in the person's own folder.
        let (own, _) = crate::recipe::read_folder(&crate::install::Dirs::for_current_user().config.join("recipes"));
        catalog.sources.push(Arc::new(crate::source::recipes::Recipes::new(catalog.http.clone()).with_own(own)));
        if has_token {
            catalog.check_limit = 20;
            catalog.github_signed_in = true;
        }
        catalog.use_flatpak_roots(crate::install::Dirs::for_current_user().flatpak_roots);
        catalog.appstream_dirs = crate::appstream::system_dirs();
        catalog
    }

    /// Self-contained catalog of fictional apps: no network, used for demos and tests.
    pub fn demo(platform: Platform) -> Catalog {
        let mut catalog = Catalog::new(platform.clone(), Arc::new(crate::demo::DemoHttp), crate::demo::index());
        // Fictional system repositories, so the demo never reads the real machine's.
        for backend in crate::demo::system_repos() {
            catalog.sources.insert(0, Arc::new(SystemRepos::new(backend, platform.clone())));
        }
        // F-Droid, for its list of what is new and nothing else (see `demo::NewOnFDroid`).
        let shared = catalog.http.clone();
        catalog.sources.push(Arc::new(crate::demo::NewOnFDroid(crate::source::fdroid::FDroid::new(shared))));
        // The list of what everyone expects names real apps; this catalog is made up.
        catalog.essentials = false;
        catalog
    }

    /// GitHub's remaining request allowance, once known.
    pub fn quota(&self) -> Option<crate::http::Quota> {
        self.http.quota()
    }

    pub fn http(&self) -> Arc<dyn Http> {
        self.http.clone()
    }

    fn source(&self, kind: SourceKind) -> Result<&Arc<dyn Source>> {
        self.sources.iter().find(|s| s.kind() == kind).filter(|s| s.available_on(&self.platform)).ok_or_else(|| {
            Error::Unsupported(format!("{} is not available on {}", kind.label(), self.platform.os_name))
        })
    }

    /// The names of the system repositories being read (`cachyos-v3`, `extra`, ...).
    /// Reads the package databases if that has not happened yet.
    pub fn system_repositories(&self) -> Vec<String> {
        self.sources.iter().filter(|s| self.uses(s.as_ref())).flat_map(|s| s.origins()).collect()
    }

    /// Sources that make sense on this machine.
    /// A source that applies to this device and has not been switched off.
    fn uses(&self, source: &dyn Source) -> bool {
        source.available_on(&self.platform) && !self.disabled.contains(&source.kind())
    }

    /// Is this source asked in a search? Those of this device; and, when everything is
    /// to be shown, the stores of other systems that can be asked from anywhere (they
    /// answer over the network, not through a program only their own system has).
    fn searched(&self, source: &dyn Source) -> bool {
        use SourceKind::*;
        let anywhere = matches!(source.kind(), Flathub | Snap | Aur | FDroid | MacAppStore | MicrosoftStore | Homebrew);
        self.uses(source) || (self.show_everything && anywhere && !self.disabled.contains(&source.kind()))
    }

    /// The sources the person has switched on, for this device.
    pub(crate) fn sources_in_use(&self) -> Vec<&Arc<dyn Source>> {
        self.sources.iter().filter(|source| self.uses(source.as_ref())).collect()
    }

    /// Every source that applies to this device, switched off or not.
    pub fn available_sources(&self) -> Vec<SourceKind> {
        self.sources.iter().filter(|s| s.available_on(&self.platform)).map(|s| s.kind()).collect()
    }

    /// The same game at the other game stores in use. A search puts a game's stores
    /// together by itself; this is for a page opened another way (from the home
    /// page, the library, a link), which would otherwise know of one store only.
    /// Each other store is asked for the game by its name, and only a listing the
    /// grouping itself would call the same app is taken. Nothing for anything that
    /// is not a game from a store.
    pub fn elsewhere(&self, app: &AppSummary) -> Vec<AppSummary> {
        let stores = [SourceKind::Steam, SourceKind::Gog];
        if !stores.contains(&app.id.source) || app.name.trim().chars().count() < 2 {
            return Vec::new();
        }
        self.sources
            .iter()
            .filter(|source| {
                stores.contains(&source.kind()) && source.kind() != app.id.source && self.uses(source.as_ref())
            })
            .filter_map(|source| {
                let hits = source.search(&app.name, 8).ok()?;
                hits.into_iter().find(|hit| crate::merge::same_app(app, hit))
            })
            .collect()
    }

    pub fn active_sources(&self) -> Vec<SourceKind> {
        self.sources.iter().filter(|s| self.uses(s.as_ref())).map(|s| s.kind()).collect()
    }

    /// The Discover page. Costs no network requests.
    pub fn featured(&self) -> Vec<Section> {
        let active = self.active_sources();
        let mut cache = self.featured_cache.lock().unwrap();
        if let Some(kept) = cache.as_ref() {
            if kept.sources == active && kept.essentials == self.essentials {
                return kept.rows.clone();
            }
        }
        let rows = self.featured_from(&active);
        *cache = Some(FeaturedRows { sources: active, essentials: self.essentials, rows: rows.clone() });
        rows
    }

    fn featured_from(&self, active: &[SourceKind]) -> Vec<Section> {
        let mut sections = self.index.sections(&self.platform);
        for s in &mut sections {
            s.apps.retain(|a| active.contains(&a.id.source));
        }
        sections.retain(|s| !s.apps.is_empty());
        // The names everyone knows come first, in the version this device can use.
        if self.essentials {
            let rows = crate::essentials::rows(active, &self.platform);
            let picked: Vec<Section> = rows.into_iter().map(|(title, apps)| Section { title, apps }).collect();
            // On a TV, what was made for TVs stays on top.
            let at = usize::from(sections.first().is_some_and(|s| s.title == "Made for TV"));
            sections.splice(at..at, picked);
        }
        // Whole systems to put on a computer, which their makers give away: a row
        // of its own on a computer, from the recipes that came with the store.
        if active.contains(&SourceKind::Recipe) && self.platform.form_factor == crate::platform::FormFactor::Desktop {
            let systems: Vec<AppSummary> = crate::recipe::bundled()
                .iter()
                .filter(|recipe| recipe.category.as_deref() == Some(OPERATING_SYSTEMS))
                .map(crate::source::recipes::summary_of)
                .collect();
            if !systems.is_empty() {
                sections.push(Section { title: OPERATING_SYSTEMS.to_string(), apps: systems });
            }
        }
        // Websites are among the apps of their kind above; one row is only websites.
        if active.contains(&SourceKind::Web) {
            sections.push(Section { title: "Web apps".to_string(), apps: crate::source::web::featured() });
        }
        // One row per name: the starter list's apps join the row of the same name.
        let mut merged: Vec<Section> = Vec::new();
        for section in sections {
            match merged.iter_mut().find(|m| m.title == section.title) {
                Some(row) => {
                    for app in section.apps {
                        if !row.apps.iter().any(|a| a.id == app.id || a.name.eq_ignore_ascii_case(&app.name)) {
                            row.apps.push(app);
                        }
                    }
                }
                None => merged.push(section),
            }
        }
        // What was made for TVs is in its own row and nowhere else: Kodi is not there
        // and again among the essentials under it.
        if merged.first().is_some_and(|row| row.title == "Made for TV") {
            let (tv, rest) = merged.split_at_mut(1);
            for row in rest.iter_mut() {
                row.apps
                    .retain(|app| !tv[0].apps.iter().any(|a| a.id == app.id || a.name.eq_ignore_ascii_case(&app.name)));
            }
            merged.retain(|row| !row.apps.is_empty());
        }
        merged
    }

    /// Lists the sources themselves keep, such as what is popular on Flathub. Unlike
    /// [`Catalog::featured`] this uses the network, so call it off the UI thread.
    /// Search for torrents with the plugins in `folder`, which the person added.
    /// `helpers` is a folder of the store's own to keep what runs them in.
    pub fn use_torrent_plugins(&mut self, folder: std::path::PathBuf, helpers: std::path::PathBuf) {
        self.torrent_plugins = Some((folder, helpers));
    }

    /// The search plugins to ask, by name: none where torrents are switched off.
    pub fn torrent_plugins(&self) -> Vec<String> {
        let on = self.sources.iter().any(|s| s.kind() == SourceKind::Torrent && self.searched(s.as_ref()));
        match (&self.torrent_plugins, on) {
            (Some((folder, _)), true) => crate::torrent_search::plugins(folder),
            _ => Vec::new(),
        }
    }

    /// What one search plugin finds. It may take a while: each is asked apart from
    /// the search of everything else, and shown when it answers.
    pub fn search_torrents_with(&self, plugin: &str, query: &str) -> Vec<AppSummary> {
        let Some((folder, helpers)) = &self.torrent_plugins else { return Vec::new() };
        crate::source::torrent::search_with(folder, helpers, plugin, query, 20)
    }

    /// Add the sources the person set up themselves (see `source::own`).
    pub fn use_own_sources(&mut self, added: Vec<crate::source::own::Added>) {
        self.sources.retain(|source| source.kind() != SourceKind::Own);
        if !added.is_empty() {
            self.sources.push(Arc::new(crate::source::own::OwnSources::new(self.http.clone(), added)));
        }
    }

    /// Names of the packages the system's own package manager has installed.
    pub fn installed_packages(&self) -> Vec<String> {
        self.sources.iter().flat_map(|source| source.installed_names()).collect()
    }

    /// The apps on this system that its package manager installed, with the names the
    /// app menu shows them under and the menu entry that starts them. One that the
    /// system's repositories do not list is taken to be from the AUR where that is a
    /// source here, and left out otherwise: there would be no page to show for it.
    pub fn installed_programs(&self) -> Vec<(AppId, String, Option<std::path::PathBuf>)> {
        let has_aur = self.sources.iter().any(|s| s.kind() == SourceKind::Aur && self.uses(s.as_ref()));
        let mut found = Vec::new();
        for source in self.sources.iter().filter(|s| self.uses(s.as_ref())) {
            for crate::source::OnDevice { key, name, offered, entry } in source.installed_apps() {
                let kind = match (offered, has_aur) {
                    (true, _) => source.kind(),
                    (false, true) => SourceKind::Aur,
                    (false, false) => continue,
                };
                if crate::model::valid_key(kind, &key) {
                    found.push((AppId::new(kind, key), name, entry));
                }
            }
        }
        found
    }

    /// The games the person's GOG account owns (none, signed out): for these the GOG
    /// source offers the game's installer to be fetched with their sign-in.
    pub fn set_gog_owned(&self, mut owned: Vec<u64>) {
        owned.sort_unstable();
        *self.gog_owned.write().unwrap() = owned;
    }

    /// What the person chose about adult things and ages.
    pub fn set_parental(&mut self, policy: crate::parental::Policy) {
        self.parental = policy;
        let by_age = policy.family_mode && policy.up_to_age.is_some();
        self.ages_matter.store(by_age, std::sync::atomic::Ordering::Relaxed);
    }

    pub fn collections(&self, limit: usize) -> Vec<Section> {
        self.lists_of(|source| source.collections(limit))
    }

    /// The sources' lists that are fetched only once the person has reached the end of
    /// the home page (see `Source::later_collections`), kept to the same rules.
    pub fn later_collections(&self, limit: usize) -> Vec<Section> {
        self.lists_of(|source| source.later_collections(limit))
    }

    fn lists_of(&self, lists: impl Fn(&dyn Source) -> Vec<(String, Vec<AppSummary>)>) -> Vec<Section> {
        let mut sections = Vec::new();
        for source in &self.sources {
            if !self.uses(source.as_ref()) {
                continue;
            }
            for (title, mut apps) in lists(source.as_ref()) {
                // The home page carries adult things only where the person asked for that.
                if self.parental.family_mode || !self.parental.adult_on_home {
                    apps.retain(|app| !app.adult);
                }
                // Gambling and piracy are never recommended, whatever the settings; and
                // in Family mode, nothing rated older than its age.
                apps.retain(|app| !app.restricted && !self.parental.too_old(app));
                for app in &mut apps {
                    app.rating = app.rating.or_else(|| self.rating_for(&app.id));
                }
                sections.push(Section { title, apps });
            }
        }
        sections
    }

    /// The kinds of app this device can be shown, by name: a store's list of
    /// categories, not the home page's rows. Costs no network requests. A category is
    /// listed when there is something to put in it: names the store knows itself, or a
    /// source in use that files apps under it.
    pub fn categories(&self) -> Vec<String> {
        let active = self.active_sources();
        crate::categories::ALL
            .iter()
            .filter(|category| category.suits(&self.platform))
            .filter(|category| {
                self.sources.iter().any(|source| self.uses(source.as_ref()) && source.lists_kind(category.key))
                    || (self.essentials && !category.known(&active, &self.platform).is_empty())
                    // Or a recipe that came with the store is filed under it.
                    || (active.contains(&SourceKind::Recipe)
                        && crate::recipe::bundled().iter().any(|r| r.category.as_deref() == Some(category.title)))
            })
            .map(|category| category.title.to_string())
            .collect()
    }

    /// The title of a category's first list: what Bilby itself knows of the kind.
    pub const PICKS: &'static str = "Picked by Bilby";

    /// A category, a kind of game, or one of the home page's rows, in full: the names
    /// everyone knows first, then each source's apps of the kind taken in turn, each
    /// in its own order. Fetched over the network.
    pub fn category(&self, title: &str, limit: usize) -> Vec<AppSummary> {
        Self::in_turn(self.category_lists(title, limit), limit)
    }

    /// A category's lists as one: Picked by Bilby first, then one from each source in
    /// turn. The sources' own orders do not compare (installs on Flathub, sales on
    /// Steam), so none is put above another.
    pub fn in_turn(mut lists: Vec<Section>, limit: usize) -> Vec<AppSummary> {
        let mut apps: Vec<AppSummary> = match lists.first() {
            Some(first) if first.title == Self::PICKS => lists.remove(0).apps,
            _ => Vec::new(),
        };
        let rest: Vec<std::vec::IntoIter<AppSummary>> = lists.into_iter().map(|list| list.apps.into_iter()).collect();
        apps.extend(crate::source::in_turn(rest));
        apps.truncate(limit);
        apps
    }

    /// The same, a list at a time: Bilby's own picks (titled "Picked by Bilby", and
    /// always first when there are any), then each source's, titled with what its
    /// order is ("Top sellers on Steam"). The sources are asked at the same time.
    pub fn category_lists(&self, title: &str, limit: usize) -> Vec<Section> {
        let kind: Option<(&str, Option<&str>)> = crate::categories::find(title).map(|c| (c.key, None)).or_else(|| {
            crate::categories::GAME_KINDS.iter().find(|k| k.title == title).map(|k| ("games", Some(k.key)))
        });
        let mut picks: Vec<AppSummary> =
            match kind.and_then(|(key, game)| crate::categories::by_key(key).filter(|_| game.is_none())) {
                Some(category) if self.essentials => category.known(&self.active_sources(), &self.platform),
                _ => Vec::new(),
            };
        // A row of the home page with this name holds what the bundled list adds to it.
        for app in self.featured().into_iter().find(|row| row.title == title).map(|row| row.apps).unwrap_or_default() {
            if !picks.iter().any(|seen| seen.id == app.id || seen.name.eq_ignore_ascii_case(&app.name)) {
                picks.push(app);
            }
        }
        // Each source at once: one waiting on a slow store does not hold up the rest.
        let each = limit.min(60);
        let found: Vec<Section> = std::thread::scope(|scope| {
            let asked: Vec<_> = self
                .sources
                .iter()
                .filter(|source| self.uses(source.as_ref()))
                .map(|source| {
                    scope.spawn(move || {
                        let mut lists = Vec::new();
                        if let Some((key, game)) = kind {
                            if let Some(browsed) = source.browse(key, game, each) {
                                lists.push(Section { title: browsed.order, apps: browsed.apps });
                            }
                        }
                        // Or a list of its own by this name (a recipe's category, a row):
                        // not as well, which would show Flathub's games twice.
                        let named = if lists.is_empty() { source.collection(title, each) } else { Vec::new() };
                        if !named.is_empty() {
                            lists.push(Section { title: source.kind().label().to_string(), apps: named });
                        }
                        lists
                    })
                })
                .collect();
            asked.into_iter().flat_map(|asked| asked.join().unwrap_or_default()).collect()
        });
        let mut lists = Vec::new();
        if !picks.is_empty() {
            lists.push(Section { title: Self::PICKS.to_string(), apps: picks });
        }
        lists.extend(found);
        for list in &mut lists {
            // As on the home page: adult things only where asked for, and never what is
            // not recommended at all.
            if self.parental.family_mode || !self.parental.adult_on_home {
                list.apps.retain(|app| !app.adult);
            }
            list.apps.retain(|app| !app.restricted && !self.parental.too_old(app));
            // Launchers and game tools have a page of their own: the whole of Games is
            // the games themselves (Bilby's own picks aside, which name the launchers).
            if kind == Some(("games", None)) && list.title != Self::PICKS {
                list.apps.retain(|app| app.game_kind != Some("launchers"));
            }
            for app in &mut list.apps {
                app.rating = app.rating.or_else(|| self.rating_for(&app.id));
            }
        }
        // What Bilby picked is not shown again in a source's list: one of each.
        let picked: Vec<AppId> = lists
            .first()
            .filter(|first| first.title == Self::PICKS)
            .map(|first| first.apps.iter().map(|app| app.id.clone()).collect())
            .unwrap_or_default();
        for list in lists.iter_mut().skip(1) {
            list.apps.retain(|app| !picked.contains(&app.id));
        }
        lists.retain(|list| !list.apps.is_empty());
        lists
    }

    /// Sort a release's files into "works here" (best first) and "hidden, because ...".
    pub fn resolve_release(&self, release: &Release) -> ResolvedRelease {
        let mut options = Vec::new();
        let mut hidden = Vec::new();
        for asset in &release.assets {
            let Some(info) = asset.info.clone().or_else(|| classify(&asset.name)) else {
                // Checksums, signatures, sources: not worth a line in the UI.
                continue;
            };
            let mut verdict = evaluate(&info, &self.platform);
            if verdict.usable() && self.prefer.wants(info.format) {
                verdict.score += crate::compat::Prefer::LIFT;
            }
            if verdict.usable() {
                let plan = install::plan(asset, &info, &self.platform);
                options.push(InstallOption { asset: asset.clone(), info, verdict, plan });
            } else {
                hidden.push(HiddenAsset {
                    name: asset.name.clone(),
                    reason: verdict.note.unwrap_or_default(),
                    asset: asset.clone(),
                });
            }
        }
        // Something that installs and runs as it comes is always ahead of a file the
        // person has to unpack and set up themselves, however well that file fits.
        let by_hand = |o: &InstallOption| {
            use crate::asset::Format;
            matches!(o.info.format, Format::Archive | Format::Binary | Format::ApkBundle)
        };
        // But a program made for this system comes before one made for Windows and
        // set up to run here, even where the first is a file to unpack: its own
        // build is the one that is known to work.
        let borrowed = |o: &InstallOption| o.verdict.note.as_deref() == Some(crate::compat::VIA_PROTON);
        options.sort_by(|a, b| {
            borrowed(a)
                .cmp(&borrowed(b))
                .then_with(|| by_hand(a).cmp(&by_hand(b)))
                .then_with(|| b.verdict.score.cmp(&a.verdict.score))
                .then_with(|| a.asset.name.cmp(&b.asset.name))
        });
        ResolvedRelease {
            version: release.version.clone(),
            published: release.published.clone(),
            prerelease: release.prerelease,
            notes: release.notes.clone(),
            options,
            hidden,
        }
    }

    /// The newest release with something for this machine: stable releases first, then
    /// pre-releases. If nothing fits, the newest release is returned with no options so
    /// the UI can explain why.
    pub fn pick_release(&self, releases: &[Release]) -> (Option<ResolvedRelease>, Option<String>) {
        if releases.is_empty() {
            return (None, Some("This project has not published any releases.".to_string()));
        }
        // The highest version first, not whichever the source lists first: a fix for an
        // old line published after a new one is not offered over it. (Only where every
        // version can be read; otherwise the source's own order, newest first, stands.)
        let ordered = by_version(releases);
        // Stable first, then pre-releases; or simply newest first when the person opted in.
        let passes: &[Option<bool>] = if self.include_prereleases { &[None] } else { &[Some(false), Some(true)] };
        for want in passes {
            for release in ordered.iter().filter(|r| want.is_none_or(|w| r.prerelease == w)) {
                let resolved = self.resolve_release(release);
                if !resolved.options.is_empty() {
                    return (Some(resolved), None);
                }
            }
        }
        let newest = self.resolve_release(ordered[0]);
        let reason = format!("None of the files in recent releases work on {}.", self.platform.title());
        (Some(newest), Some(reason))
    }

    /// The project's README as Markdown, or `None` when there is none to show.
    pub fn about(&self, id: &AppId) -> Result<Option<String>> {
        self.source(id.source)?.about(&id.key)
    }

    /// Fetch star ratings (at most once a day; see `ratings`) and read the system's
    /// catalog that links packages to rated apps. Returns whether ratings are now known.
    pub fn load_ratings(&self, cache_dir: &std::path::Path) -> bool {
        if self.ratings.read().unwrap().is_some() {
            return true;
        }
        let Ok(ratings) = crate::ratings::Ratings::load(self.http.as_ref(), cache_dir) else { return false };
        let components = crate::appstream::Components::load(&self.appstream_dirs);
        *self.ratings.write().unwrap() = Some(Rated { ratings, components });
        true
    }

    /// Forget the ratings (the person turned them off).
    pub fn drop_ratings(&self) {
        *self.ratings.write().unwrap() = None;
    }

    /// Keep using the ratings another catalog already loaded.
    pub fn share_ratings_with(&mut self, other: &Catalog) {
        self.ratings = other.ratings.clone();
    }

    /// The star rating of an app, when ratings are loaded and the app can be matched to
    /// a rated id: directly for Flathub, through the system's catalog for packages and
    /// GitHub projects.
    pub fn rating_for(&self, id: &AppId) -> Option<crate::model::Rating> {
        self.rated_as(id).map(|(_, rating)| rating)
    }

    /// Do this app's reviews come from its own store, and not from the ratings
    /// service several app stores share? (So that the page can say whose they are.)
    pub fn reviews_are_the_stores(&self, id: &AppId) -> bool {
        self.rated_as(id).is_none()
    }

    /// The id the ratings service knows the app by, and its rating. `None` when
    /// ratings are off, or the service does not know the app.
    fn rated_as(&self, id: &AppId) -> Option<(String, crate::model::Rating)> {
        let appstream_id = self.rated_id(id)?;
        let rating = self.ratings.read().unwrap().as_ref()?.ratings.get(&appstream_id)?;
        Some((appstream_id, rating))
    }

    /// The id the ratings service would know the app by, whether or not anyone has
    /// rated it yet: its own for Flathub, through the system's catalog for packages
    /// and GitHub projects. `None` when ratings are off.
    pub fn rated_id(&self, id: &AppId) -> Option<String> {
        let guard = self.ratings.read().unwrap();
        let rated = guard.as_ref()?;
        let appstream_id = match id.source {
            SourceKind::Flathub => id.key.as_str(),
            SourceKind::Pacman | SourceKind::Apt | SourceKind::Dnf | SourceKind::Zypper => {
                rated.components.id_of_package(&id.key)?
            }
            SourceKind::GitHub => rated.components.id_of_repo(&id.key)?,
            SourceKind::Codeberg
            | SourceKind::Aur
            | SourceKind::Web
            | SourceKind::GitLab
            | SourceKind::Homebrew
            | SourceKind::Winget
            | SourceKind::Snap
            | SourceKind::FDroid
            | SourceKind::Torrent
            | SourceKind::Steam
            | SourceKind::MacAppStore
            | SourceKind::MicrosoftStore
            | SourceKind::Gog
            | SourceKind::GooglePlay
            | SourceKind::Own
            | SourceKind::Recipe => return None,
        };
        Some(appstream_id.to_string())
    }

    /// Where a review of the app can be left: from here for the open ratings service,
    /// and on their own pages for the stores among `ids` (the app itself and the
    /// other places the same app comes from). `skip` leaves a store out, for one the
    /// person is known not to be able to review at.
    pub fn review_places(&self, ids: &[AppId], skip: &dyn Fn(&AppId) -> bool) -> Vec<crate::reviewing::Place> {
        let mut places: Vec<crate::reviewing::Place> = Vec::new();
        if let Some(appstream_id) = ids.iter().find_map(|id| self.rated_id(id)) {
            places.push(crate::reviewing::open_place(&appstream_id));
        }
        for id in ids {
            if skip(id) || places.iter().any(|place| place.id == id.source.prefix()) {
                continue;
            }
            // GOG's pages go by a name, which the game's own entry has.
            let page = match id.source {
                SourceKind::Gog => self.source_summary(id).map(|app| app.homepage).unwrap_or_default(),
                _ => String::new(),
            };
            places.extend(crate::reviewing::store_place(id, &page, &self.platform));
        }
        places
    }

    /// What people wrote about the app: from the ratings service where it knows the
    /// app, else from the app's own store where that publishes reviews. A source that
    /// has none answers without a request.
    pub fn reviews(&self, id: &AppId) -> Vec<crate::ratings::Review> {
        self.reviews_in(id, "en")
    }

    /// The same for someone who reads `language` (one of Bilby's, by its code):
    /// reviews in their language first, and English ones after where those are few.
    pub fn reviews_in(&self, id: &AppId, language: &str) -> Vec<crate::ratings::Review> {
        match self.rated_as(id) {
            Some((appstream_id, _)) => crate::ratings::own_language_first(language, |code| {
                crate::ratings::fetch_reviews_in(self.http.as_ref(), &appstream_id, code).unwrap_or_default()
            }),
            None => self.source(id.source).map(|source| source.reviews_in(&id.key, language)).unwrap_or_default(),
        }
    }

    /// Screenshots the source publishes for the app (Flathub does; release pages do not).
    pub fn pictures(&self, id: &AppId) -> Vec<String> {
        self.source(id.source).map(|s| s.pictures(&id.key)).unwrap_or_default()
    }

    /// What the app's makers have written lately for the people who use it.
    pub fn news(&self, id: &AppId) -> Vec<crate::model::News> {
        self.source(id.source).map(|s| s.news(&id.key)).unwrap_or_default()
    }

    /// What one source puts forward itself (its most popular, its newest: the lists
    /// it gives for the home page), as one list, for browsing that source alone.
    /// Empty for a source that has no such lists: it can only be searched.
    pub fn browse(&self, kind: SourceKind, limit: usize) -> Vec<AppSummary> {
        let Some(source) = self.sources.iter().find(|source| source.kind() == kind && self.uses(source.as_ref()))
        else {
            return Vec::new();
        };
        let mut seen = std::collections::HashSet::new();
        let mut apps: Vec<AppSummary> = source
            .collections(limit)
            .into_iter()
            .flat_map(|(_, apps)| apps)
            .filter(|app| seen.insert(app.id.clone()))
            // Never what is for adults, in a list nobody searched for; and gambling
            // and piracy are never put forward, whatever the settings.
            .filter(|app| {
                !app.restricted
                    && !(app.adult && (self.parental.family_mode || !self.parental.adult_on_home))
                    && !self.parental.too_old(app)
            })
            .take(limit)
            .collect();
        for app in &mut apps {
            app.rating = app.rating.or_else(|| self.rating_for(&app.id));
        }
        apps
    }

    /// What there is to add to a game or an app, at the store its page is from.
    pub fn add_ons(&self, id: &AppId) -> Vec<AppSummary> {
        self.source(id.source).map(|s| s.add_ons(&id.key)).unwrap_or_default()
    }

    /// The game or app an add-on is for.
    pub fn add_on_to(&self, id: &AppId) -> Option<AppSummary> {
        self.source(id.source).ok().and_then(|s| s.add_on_to(&id.key))
    }

    /// Videos the source publishes for the app (Steam's trailers).
    pub fn videos(&self, id: &AppId) -> Vec<crate::model::Video> {
        self.source(id.source).map(|s| s.videos(&id.key)).unwrap_or_default()
    }

    /// The newest version a source has of each of these keys, for the ones it knows.
    pub fn versions(&self, kind: SourceKind, keys: &[String]) -> Vec<(String, String)> {
        self.source(kind).map(|s| s.versions(keys)).unwrap_or_default()
    }

    /// What the app's source says of this one app's safety.
    pub fn safety(&self, id: &AppId) -> Vec<crate::safety::Fact> {
        self.source(id.source).map(|s| s.safety(&id.key)).unwrap_or_default()
    }

    /// What is true of the app now that is worth keeping an eye on between one
    /// install and the next: who publishes it, and what its build does (see `guard`).
    pub fn seen_now(&self, app: &AppSummary) -> crate::guard::Seen {
        let build = self.source(app.id.source).ok().and_then(|source| source.build(&app.id.key));
        crate::guard::now(app, build)
    }

    /// The app as its own source describes it, without its releases: a quick way to
    /// ask whether a source has something by that name.
    /// What each of these costs now, from a store the person has not switched off
    /// (see [`Source::prices`]).
    pub fn prices(
        &self,
        kind: SourceKind,
        keys: &[String],
    ) -> Vec<(String, Option<String>, Option<crate::model::Discount>)> {
        if !self.active_sources().contains(&kind) {
            return Vec::new();
        }
        self.source(kind).map(|source| source.prices(keys)).unwrap_or_default()
    }

    /// What these apps of one source are called (see `Source::names`): nothing from a
    /// source that is switched off.
    pub fn names(&self, kind: SourceKind, keys: &[String]) -> Vec<(String, String)> {
        if !self.active_sources().contains(&kind) {
            return Vec::new();
        }
        self.source(kind).map(|source| source.names(keys)).unwrap_or_default()
    }

    pub fn source_summary(&self, id: &AppId) -> Result<AppSummary> {
        self.source(id.source)?.summary(&id.key)
    }

    /// One name for an app wherever it shows (its page, a search, the home page): the
    /// one the store's own list gives it, over its repository's or package's.
    fn name_as_listed(&self, app: &mut AppSummary) {
        if let Some(name) = self.index.name_of(&app.id) {
            app.name = name.to_string();
        }
    }

    pub fn details(&self, id: &AppId) -> Result<AppDetails> {
        // Something from another system's store, found because everything is shown:
        // its page says what it is and that it is not for this device.
        let elsewhere = self
            .sources
            .iter()
            .find(|s| s.kind() == id.source)
            .filter(|s| self.show_everything && self.searched(s.as_ref()) && !s.available_on(&self.platform));
        if let Some(source) = elsewhere {
            let mut summary = source.summary(&id.key)?;
            self.name_as_listed(&mut summary);
            summary.install_label = Some(NOT_HERE.to_string());
            summary.rating = summary.rating.or_else(|| self.rating_for(&summary.id));
            let reason = format!("{} is not available on {}", id.source.label(), self.platform.os_name);
            return Ok(AppDetails {
                summary,
                release: None,
                unavailable_reason: Some(reason),
                versions: Vec::new(),
                history: Vec::new(),
            });
        }
        let source = self.source(id.source)?;
        // "Not found" in a person's terms, not as the URL that was asked for.
        let named = |e: Error| match e {
            Error::NotFound(_) => {
                let what = if id.source.is_forge() { "project" } else { "package" };
                Error::NotFound(format!("{} has no {what} called “{}”.", id.source.label(), id.key))
            }
            other => other,
        };
        let mut summary = source.summary(&id.key).map_err(named)?;
        self.name_as_listed(&mut summary);
        if ((summary.adult || summary.restricted) && self.parental.family_mode) || self.parental.too_old(&summary) {
            return Err(Error::Unsupported("This is not available while Family mode is on.".into()));
        }
        let releases = source.releases(&id.key).map_err(named)?;
        let (release, unavailable_reason) = self.pick_release(&releases);
        if let Some(r) = &release {
            summary.version = Some(r.version.clone());
            summary.install_label = r.options.first().map(|o| o.label());
            // Made for a TV (an Android TV build, a site in Longboard): a remote works it.
            if r.options.first().is_some_and(|o| o.info.tv) {
                summary.controls.remote = true;
            }
        }
        summary.downloads = downloads_of(&releases).or(summary.downloads);
        summary.rating = summary.rating.or_else(|| self.rating_for(&summary.id));
        // In the order the offered one is chosen by: the page's "newest" is the same one.
        // (Real versions before test builds, as there, unless the person asked for those:
        // the newest stable one is not "older" because a release candidate is out.)
        let versions: Vec<ResolvedRelease> = as_listed(&releases, self.include_prereleases)
            .into_iter()
            .map(|r| self.resolve_release(r))
            .filter(|r| !r.options.is_empty())
            .collect();
        // Test builds come and go at their own pace: the pace is of real versions.
        let history: Vec<String> =
            releases.iter().filter(|r| !r.prerelease && !r.published.is_empty()).map(|r| r.published.clone()).collect();
        Ok(AppDetails { summary, release, unavailable_reason, versions, history })
    }

    /// Is there a newer release than `installed_version` with a file for this machine?
    /// One request per app.
    pub fn check_update(&self, id: &AppId, installed_version: &str) -> UpdateStatus {
        let releases = match self.source(id.source).and_then(|s| s.releases(&id.key)) {
            Ok(releases) => releases,
            Err(e) => return UpdateStatus::Unknown(e.to_string()),
        };
        match self.pick_release(&releases) {
            (Some(release), None) if crate::version::offers_newer(id.source, &release.version, installed_version) => {
                let label = release.options.first().map(|o| o.label()).unwrap_or_default();
                UpdateStatus::Available { version: release.version, label }
            }
            _ => UpdateStatus::UpToDate,
        }
    }

    /// Check many apps at once, in parallel. The result is in the same order as `apps`.
    pub fn check_updates(&self, apps: &[(AppId, String)]) -> Vec<UpdateStatus> {
        std::thread::scope(|scope| {
            let handles: Vec<_> =
                apps.iter().map(|(id, version)| scope.spawn(move || self.check_update(id, version))).collect();
            handles.into_iter().map(|h| h.join().expect("update check panicked")).collect()
        })
    }

    /// The same check, for the other parts of the catalog (see `similar`).
    pub(crate) fn check_here(&self, source: &dyn Source, app: AppSummary) -> Result<Option<AppSummary>> {
        self.check(source, app)
    }

    /// Check one search hit against this machine. `Ok(None)` means "nothing for you here".
    fn check(&self, source: &dyn Source, mut app: AppSummary) -> Result<Option<AppSummary>> {
        let releases = source.releases(&app.id.key)?;
        let (release, reason) = self.pick_release(&releases);
        match (release, reason) {
            (Some(r), None) => {
                app.downloads = downloads_of(&releases).or(app.downloads);
                app.version = Some(r.version.clone());
                app.install_label = r.options.first().map(|o| o.label());
                Ok(Some(app))
            }
            // Nothing for this device, and everything is to be shown: said so.
            _ if self.show_everything => {
                app.install_label = Some(NOT_HERE.to_string());
                Ok(Some(app))
            }
            _ => Ok(None),
        }
    }

    /// Have each source that is searched get ready apart from any search (see
    /// `Source::warm_up`).
    pub fn warm_up(&self) {
        for source in self.sources.iter().filter(|source| self.searched(source.as_ref())) {
            source.warm_up();
        }
    }

    /// Search every source. A search that describes a job without naming an app
    /// ("edit a pdf") is led by the apps kept on record for that job; one that
    /// finds nothing, with a known name a slip of the fingers away, is made again
    /// for that name.
    pub fn search(&self, query: &str) -> SearchOutcome {
        self.search_with(query, &|_| {})
    }

    /// The same, saying what has been found so far (to `partial`) each time one
    /// source answers while others have yet to. The last word is what this returns.
    pub fn search_with(&self, query: &str, partial: &(dyn Fn(SearchOutcome) + Sync)) -> SearchOutcome {
        let mut outcome = self.search_as_typed_with(query, partial);
        // Part of recommending what everyone knows, so it goes with that setting.
        let groups = crate::alike::groups();
        let job = crate::alike::for_task(groups, query)
            .filter(|_| self.essentials && crate::alike::named(groups, query).is_none());
        if let Some(group) = job {
            let sources = self.active_sources();
            let mut first: Vec<AppSummary> = Vec::new();
            for member in &group.members {
                // What a source said about it is kept, where one found it.
                let found = outcome.apps.iter().position(|app| member.is(&app.id)).map(|at| outcome.apps.remove(at));
                first.extend(found.or_else(|| member.here(&sources, &self.platform)));
            }
            if !first.is_empty() {
                outcome.about = Some(group.name.clone());
                outcome.apps.splice(0..0, first);
            }
        }
        // Nothing found, or nothing named like what was typed: a known name a slip of the
        // fingers away is looked for too.
        let letters =
            |text: &str| text.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
        let typed = letters(query);
        // Only what can be installed here counts: an app shown for another device (a
        // GitHub project with no file for this one) is not what was looked for.
        let named_so = outcome
            .apps
            .iter()
            .any(|app| app.install_label.as_deref() != Some(NOT_HERE) && letters(&app.name).contains(&typed));
        // One store out of reach (GitHub's hourly limit, often) says nothing about the
        // spelling, so the others' answers are still set right. Only when nothing
        // answered at all is the search not made again: it would fail the same way.
        let answered = outcome.errors.is_empty() || !outcome.apps.is_empty();
        if answered && !named_so && !typed.is_empty() {
            // The names known without asking anyone: what the store lists itself,
            // the apps it keeps together by kind, and its categories.
            let featured = self.featured();
            let listed = featured.iter().flat_map(|row| row.apps.iter().map(|app| app.name.as_str()));
            let kept = groups.iter().flat_map(|group| group.members.iter().map(|member| member.name.as_str()));
            let everyone = crate::essentials::all().iter().map(|app| app.name.as_str());
            let kinds = crate::categories::ALL.iter().map(|category| category.title);
            if let Some(meant) = crate::spelling::nearest(query, listed.chain(kept).chain(everyone).chain(kinds)) {
                let again = self.search_as_typed(&meant);
                if !again.apps.is_empty() {
                    if outcome.apps.is_empty() {
                        outcome = SearchOutcome { meant: Some(meant), ..again };
                    } else {
                        outcome.apps = meant_first(again.apps, std::mem::take(&mut outcome.apps));
                        outcome.meant = Some(meant);
                        outcome.meant_first = true;
                    }
                }
            }
        }
        outcome
    }

    fn search_as_typed(&self, query: &str) -> SearchOutcome {
        self.search_as_typed_with(query, &|_| {})
    }

    /// The search as typed, saying what is known so far (to `partial`) each time a
    /// source answers while others have yet to: a slow or silent source no longer
    /// keeps the rest off the screen.
    fn search_as_typed_with(&self, query: &str, partial: &(dyn Fn(SearchOutcome) + Sync)) -> SearchOutcome {
        let query = query.trim();
        if query.is_empty() {
            return SearchOutcome::default();
        }
        // Every source is asked at the same time, each answer gone through as it
        // comes; the list is always put together in the sources' own order, so it
        // comes out the same every time, whichever answered first.
        let sources: Vec<&Arc<dyn Source>> = self.sources.iter().filter(|s| self.searched(s.as_ref())).collect();
        let (said, heard) = std::sync::mpsc::channel::<(usize, Answer)>();
        std::thread::scope(|scope| {
            for (at, source) in sources.iter().enumerate() {
                let said = said.clone();
                scope.spawn(move || {
                    let _ = said.send((at, self.answer_of(source.as_ref(), query)));
                });
            }
            drop(said);
            let mut answers: Vec<Option<Answer>> = sources.iter().map(|_| None).collect();
            for (at, answer) in heard {
                answers[at] = Some(answer);
                if answers.iter().any(Option::is_none) {
                    partial(self.assemble(query, &answers));
                }
            }
            self.assemble(query, &answers)
        })
    }

    /// One source's answer to a search: its hits, each checked against this device
    /// where the source's hits are not final, how many did not fit, and what went
    /// wrong, if anything.
    fn answer_of(&self, source: &dyn Source, query: &str) -> Answer {
        let kind = source.kind();
        let hits = match source.search(query, self.check_limit) {
            Ok(hits) => hits,
            Err(e) => return Answer { kind, hits: Vec::new(), hidden: 0, error: Some(e) },
        };
        // Another system's store: everything it has is for that system.
        let here = source.available_on(&self.platform);
        if let Some(label) = source.search_hits_are_final().or((!here).then_some(NOT_HERE)) {
            let label = if here { label } else { NOT_HERE };
            let finished = hits.into_iter().take(self.check_limit).map(|mut app| {
                app.install_label = Some(label.to_string());
                app
            });
            return Answer { kind, hits: finished.collect(), hidden: 0, error: None };
        }
        // Each hit is checked in parallel: one request each, bounded by check_limit,
        // and for GitHub without signing in by less: its allowance is sixty an
        // hour, and a search should not spend a tenth of it.
        let limit = match (kind, self.github_signed_in) {
            (SourceKind::GitHub, false) => self.check_limit.min(5),
            _ => self.check_limit,
        };
        let checked: Vec<Result<Option<AppSummary>>> = std::thread::scope(|scope| {
            let handles: Vec<_> =
                hits.into_iter().take(limit).map(|app| scope.spawn(move || self.check(source, app))).collect();
            handles.into_iter().map(|h| h.join().expect("check thread panicked")).collect()
        });
        let mut answer = Answer { kind, hits: Vec::new(), hidden: 0, error: None };
        for result in checked {
            match result {
                Ok(Some(app)) => answer.hits.push(app),
                Ok(None) => answer.hidden += 1,
                // A repository without releases answers 404-free with [], so errors
                // here are real (rate limit, network). Reported once per source.
                Err(e) => answer.error = answer.error.or(Some(e)),
            }
        }
        answer
    }

    /// The sources' answers so far as one list, ranked.
    fn assemble(&self, query: &str, answers: &[Option<Answer>]) -> SearchOutcome {
        let mut outcome = SearchOutcome::default();
        let mut offline = false;
        let mut per_source: Vec<Vec<AppSummary>> = Vec::new();
        for answer in answers.iter().flatten() {
            if let Some(e) = &answer.error {
                report(&mut outcome.errors, &mut offline, answer.kind, e);
            }
            outcome.hidden += answer.hidden;
            per_source.push(answer.hits.clone());
        }
        // One list, best match first: how close the name is, how many people use it,
        // and what else is known. See `rank`.
        let featured: Vec<AppId> = self.featured().into_iter().flat_map(|s| s.apps).map(|a| a.id).collect();
        // Apps kept on record as ways to use the service that was named.
        let family = crate::related::family_named(crate::related::families(), query);
        let mut hits = Vec::new();
        for list in per_source {
            let of = list.len();
            for (position, mut app) in list.into_iter().enumerate() {
                app.rating = app.rating.or_else(|| self.rating_for(&app.id));
                self.name_as_listed(&mut app);
                let related =
                    family.is_some_and(|f| f.members.iter().any(|m| m.id.eq_ignore_ascii_case(&app.id.to_string())));
                let essential = self.essentials && crate::essentials::is_essential(&app.id, &self.platform);
                let context =
                    crate::rank::Context { position, of, featured: featured.contains(&app.id), related, essential };
                hits.push((app, context));
            }
        }
        // Family mode: nothing for adults, and no word that anything was left out.
        if self.parental.family_mode {
            hits.retain(|(app, _)| !app.adult && !app.restricted && !self.parental.too_old(app));
        }
        let mut apps = crate::rank::sort(query, hits);
        // A service named outright ("plex"): every way of using it that is kept on
        // record comes first, in the order the ranking gave them, ahead of projects
        // that merely share the name.
        if let Some(family) = family {
            let member =
                |app: &AppSummary| family.members.iter().any(|m| m.id.eq_ignore_ascii_case(&app.id.to_string()));
            let (mut first, rest): (Vec<AppSummary>, Vec<AppSummary>) = apps.into_iter().partition(member);
            // Among them, the one this kind of device should be offered leads: on a
            // TV the service's own TV app, then its website.
            let here = family.here(&self.available_sources(), &self.platform);
            // By how each stands as a way of using the service; equals keep the
            // order the ranking gave them.
            let place = |app: &AppSummary| {
                here.iter()
                    .find(|m| m.id.eq_ignore_ascii_case(&app.id.to_string()))
                    .map(|m| family.standing(m, &self.platform))
                    .unwrap_or((u8::MAX, true, usize::MAX))
            };
            // On a computer or a phone, the service's own app for it, then its
            // website, then others' apps (see `related::Member`): searching "epic
            // games" on Linux finds Epic's own launcher first, not a launcher of
            // someone else's that more people happen to have starred.
            first.sort_by_key(place);
            apps = first.into_iter().chain(rest).collect();
        }
        // An app of a kind named outright ("chrome"): the others of its kind that are
        // kept on record follow it, because their names would not have brought them
        // up (Chromium, Brave). Part of recommending what everyone knows, so it goes
        // with that setting.
        if let Some((group, at)) = crate::alike::named(crate::alike::groups(), query).filter(|_| self.essentials) {
            let sources = self.active_sources();
            let named = &group.members[at];
            let mut others = Vec::new();
            for member in group.members.iter().enumerate().filter(|(i, _)| *i != at).map(|(_, member)| member) {
                // What a source said about it is kept, where one found it.
                let found = apps.iter().position(|app| member.is(&app.id)).map(|i| apps.remove(i));
                others.extend(found.or_else(|| member.here(&sources, &self.platform)));
            }
            // The one that was named leads them, and leads the list: "epic" is Epic's
            // launcher before any project that happens to be called that. (Where the
            // service's own ways of using it were put first already, above, they stay
            // first: Plex's app before plex.tv.) No source may have found it, when it
            // was named by another word ("excel" for LibreOffice): it is put in.
            let after = match apps.iter().position(|app| named.is(&app.id)) {
                Some(found) if family.is_some() => found + 1,
                Some(found) => {
                    let app = apps.remove(found);
                    apps.insert(0, app);
                    1
                }
                None => {
                    let known = named.here(&sources, &self.platform);
                    let put_in = known.is_some() as usize;
                    apps.splice(0..0, known);
                    put_in
                }
            };
            apps.splice(after..after, others);
        }
        // What does not run here comes after everything that does.
        apps.sort_by_key(|app| app.install_label.as_deref() == Some(NOT_HERE));
        outcome.apps = apps;
        outcome
    }
}

/// What was meant, then what the words typed found that it did not: each once.
fn meant_first(meant: Vec<AppSummary>, found: Vec<AppSummary>) -> Vec<AppSummary> {
    let mut apps = meant;
    for app in found {
        if !apps.iter().any(|known| known.id == app.id) {
            apps.push(app);
        }
    }
    apps
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::asset::Format;
    use crate::compat::Level;

    /// A source that answers a search after a while, with one app whose hits are
    /// final (a web app needs no further look).
    struct Slow(SourceKind, &'static str, std::time::Duration);
    impl Source for Slow {
        fn kind(&self) -> SourceKind {
            self.0
        }
        fn available_on(&self, _: &Platform) -> bool {
            true
        }
        fn search(&self, _: &str, _: usize) -> Result<Vec<AppSummary>> {
            std::thread::sleep(self.2);
            Ok(vec![AppSummary::new(AppId::new(self.0, self.1.to_string()), self.1)])
        }
        fn search_hits_are_final(&self) -> Option<&'static str> {
            Some("Web app")
        }
        fn summary(&self, key: &str) -> Result<AppSummary> {
            Err(Error::NotFound(key.to_string()))
        }
        fn releases(&self, key: &str) -> Result<Vec<Release>> {
            Err(Error::NotFound(key.to_string()))
        }
    }

    /// What a quick source found is shown before a slow one has answered; the last
    /// word has both.
    #[test]
    fn a_search_shows_what_quick_sources_found_while_a_slow_one_is_asked() {
        let platform = Platform::preset("linux-x64-arch").unwrap();
        let quick: Arc<dyn Source> = Arc::new(Slow(SourceKind::Web, "quick.example", std::time::Duration::ZERO));
        let slow: Arc<dyn Source> =
            Arc::new(Slow(SourceKind::Recipe, "slow-one", std::time::Duration::from_millis(400)));
        let mut catalog =
            Catalog::with_sources(platform, Arc::new(crate::demo::DemoHttp), vec![slow, quick], Index::default());
        catalog.essentials = false;
        let seen = std::sync::Mutex::new(Vec::<(Vec<String>, std::time::Instant)>::new());
        let started = std::time::Instant::now();
        let last = catalog.search_with("example", &|so_far| {
            let ids = so_far.apps.iter().map(|app| app.id.to_string()).collect();
            seen.lock().unwrap().push((ids, std::time::Instant::now()));
        });
        let seen = seen.into_inner().unwrap();
        assert_eq!(seen.len(), 1, "one source answered while the other was still asked");
        assert_eq!(seen[0].0, ["web:quick.example"]);
        assert!(seen[0].1.duration_since(started) < std::time::Duration::from_millis(300), "before the slow one");
        let mut all: Vec<String> = last.apps.iter().map(|app| app.id.to_string()).collect();
        all.sort();
        assert_eq!(all, ["recipe:slow-one", "web:quick.example"]);
    }

    /// A source that lists three games of each kind it is asked for, in its own order.
    struct Lister(SourceKind, &'static str);
    impl Source for Lister {
        fn kind(&self) -> SourceKind {
            self.0
        }
        fn available_on(&self, _: &Platform) -> bool {
            true
        }
        fn lists_kind(&self, key: &str) -> bool {
            key == "games"
        }
        fn browse(&self, key: &str, game: Option<&str>, _: usize) -> Option<crate::source::Browsed> {
            let kind = game.unwrap_or("any");
            let apps = (1..=3)
                .map(|n| AppSummary::new(AppId::new(self.0, format!("{kind}-{n}")), format!("{} {kind} {n}", self.1)))
                .collect();
            (key == "games").then(|| crate::source::Browsed { order: format!("Top on {}", self.1), apps })
        }
        fn search(&self, _: &str, _: usize) -> Result<Vec<AppSummary>> {
            Ok(Vec::new())
        }
        fn summary(&self, key: &str) -> Result<AppSummary> {
            Err(Error::NotFound(key.to_string()))
        }
        fn releases(&self, key: &str) -> Result<Vec<Release>> {
            Err(Error::NotFound(key.to_string()))
        }
    }

    /// A category, or a kind of game, is filled by every source that lists it: each
    /// source's list under what its order is, and all of them taken in turn, since
    /// one store's best sellers and another's installs do not compare.
    #[test]
    fn a_category_takes_each_sources_own_list_in_turn() {
        let platform = Platform::preset("linux-x64-arch").unwrap();
        let steam: Arc<dyn Source> = Arc::new(Lister(SourceKind::Steam, "Steam"));
        let gog: Arc<dyn Source> = Arc::new(Lister(SourceKind::Gog, "GOG"));
        let mut catalog =
            Catalog::with_sources(platform, Arc::new(crate::demo::DemoHttp), vec![steam, gog], Index::default());
        catalog.essentials = false;
        assert!(catalog.categories().contains(&"Games".to_string()));
        assert!(!catalog.categories().contains(&"Music".to_string()), "nothing here fills it");
        let lists = catalog.category_lists("Strategy", 10);
        let titles: Vec<&str> = lists.iter().map(|list| list.title.as_str()).collect();
        assert_eq!(titles, ["Top on Steam", "Top on GOG"]);
        let names: Vec<String> = catalog.category("Strategy", 4).into_iter().map(|app| app.name).collect();
        assert_eq!(names, ["Steam strategy 1", "GOG strategy 1", "Steam strategy 2", "GOG strategy 2"]);
        assert_eq!(catalog.category("Games", 1)[0].name, "Steam any 1", "the whole category: no kind asked");
        assert!(catalog.category("Nothing of the kind", 10).is_empty());
    }

    fn demo(preset: &str) -> Catalog {
        Catalog::demo(Platform::preset(preset).unwrap())
    }
    fn id(s: &str) -> AppId {
        AppId::parse(s).unwrap()
    }
    fn best(preset: &str, app: &str) -> String {
        let d = demo(preset).details(&id(app)).unwrap();
        d.release.unwrap().options.first().map(|o| o.asset.name.clone()).unwrap_or_default()
    }

    #[test]
    fn a_build_for_this_system_comes_before_a_windows_one_run_through_proton() {
        // As GitLab's own command-line tool publishes them: a Windows installer and
        // an archive for Linux. The archive has to be unpacked by hand, and is still
        // the one to offer first on Linux.
        let mut platform = Platform::preset("linux-x64-arch").unwrap();
        platform.linux.as_mut().unwrap().windows = true;
        let catalog = Catalog::demo(platform);
        let file = |name: &str| crate::model::Asset {
            name: name.to_string(),
            size: 1,
            url: String::new(),
            digest: None,
            info: None,
        };
        let release = Release {
            version: "1.0".to_string(),
            published: String::new(),
            prerelease: false,
            downloads: None,
            notes: String::new(),
            assets: vec![file("glab_1.0_Windows_x86_64_installer.exe"), file("glab_1.0_linux_amd64.tar.gz")],
        };
        let offered: Vec<String> =
            catalog.resolve_release(&release).options.iter().map(|o| o.asset.name.clone()).collect();
        assert_eq!(offered, ["glab_1.0_linux_amd64.tar.gz", "glab_1.0_Windows_x86_64_installer.exe"]);
    }

    #[test]
    fn what_does_not_run_here_can_be_shown_marked_and_last() {
        // An Android phone looking for "monitor": two projects have nothing for it.
        let mut catalog = demo("android-arm64");
        let usual = catalog.search("monitor");
        assert_eq!(usual.hidden, 2);
        assert!(usual.apps.iter().all(|app| app.install_label.as_deref() != Some(NOT_HERE)));

        catalog.show_everything = true;
        let all = catalog.search("monitor");
        assert_eq!(all.hidden, 0, "nothing is left out now");
        assert_eq!(all.apps.len(), usual.apps.len() + 2);
        let marked: Vec<bool> = all.apps.iter().map(|app| app.install_label.as_deref() == Some(NOT_HERE)).collect();
        assert_eq!(marked.iter().filter(|m| **m).count(), 2);
        assert!(marked.windows(2).all(|pair| !pair[0] || pair[1]), "they come last: {marked:?}");
        // Its page says what is the matter (nothing for this device, or only an
        // older version).
        let one = all.apps.last().unwrap();
        assert!(catalog.details(&one.id).unwrap().unavailable_reason.is_some());

        // A store of another system (Flathub, from a Windows computer) is asked too,
        // and what it has is marked the same way.
        let mut windows = demo("windows-x64");
        assert!(windows.search("quillpad").apps.iter().all(|app| app.id.source != SourceKind::Flathub));
        windows.show_everything = true;
        let found = windows.search("quillpad");
        let flathub: Vec<&AppSummary> = found.apps.iter().filter(|app| app.id.source == SourceKind::Flathub).collect();
        assert!(!flathub.is_empty() && flathub.iter().all(|app| app.install_label.as_deref() == Some(NOT_HERE)));
        let page = windows.details(&flathub[0].id).unwrap();
        assert!(page.release.is_none() && page.versions.is_empty());
        assert_eq!(page.unavailable_reason.as_deref(), Some("Flathub is not available on Windows 11"));
        // Switched off in Settings, it is not asked either way.
        windows.disabled = vec![SourceKind::Flathub];
        assert!(windows.search("quillpad").apps.iter().all(|app| app.id.source != SourceKind::Flathub));
    }

    #[test]
    fn a_search_for_an_app_lists_the_others_of_its_kind() {
        // "chrome" names Google Chrome. Chromium and Brave have no "chrome" in their
        // names, so only the list kept by hand brings them up.
        let mut catalog = demo("linux-x64-debian");
        // The demo leaves recommendations out; this is one.
        catalog.essentials = true;
        let names: Vec<String> = catalog.search("chrome").apps.into_iter().map(|app| app.name).collect();
        let place = |name: &str| names.iter().position(|n| n == name);
        assert!(place("Chromium").is_some() && place("Ungoogled Chromium").is_some(), "{names:?}");
        assert!(place("Chromium") < place("Brave"), "in the list's order: {names:?}");
        assert_eq!(names.iter().filter(|n| *n == "Brave").count(), 1);
        // Named by another word, which no source would match: it leads all the same.
        let office: Vec<String> = catalog.search("excel").apps.into_iter().take(2).map(|app| app.name).collect();
        assert_eq!(office, ["LibreOffice", "ONLYOFFICE"]);
        // A word that names none of them brings none of them.
        assert!(catalog.search("monitor").apps.iter().all(|app| app.name != "Brave"));
        // It is a recommendation, and goes when those are switched off.
        catalog.essentials = false;
        assert!(catalog.search("chrome").apps.iter().all(|app| app.name != "Chromium"));
    }

    #[test]
    fn a_misspelt_search_is_made_again_for_the_name_that_was_meant() {
        let catalog = demo("linux-x64-debian");
        let outcome = catalog.search("kestral");
        assert_eq!(outcome.meant.as_deref(), Some("Kestrel"));
        assert!(outcome.apps.iter().any(|app| app.id.to_string() == "github:kestrel-sh/kestrel"));
        // Spelt right, nothing is second-guessed; and nonsense finds nothing.
        assert_eq!(catalog.search("kestrel").meant, None);
        let nothing = catalog.search("qzxjvwpk");
        assert!(nothing.apps.is_empty() && nothing.meant.is_none());
    }

    /// A store that forgives misspelt words the way Flathub does: whatever is typed,
    /// it answers with the same apps, the one meant among them but not first.
    struct Forgiving;
    impl Source for Forgiving {
        fn kind(&self) -> SourceKind {
            SourceKind::Web
        }
        fn available_on(&self, _: &Platform) -> bool {
            true
        }
        fn search(&self, _: &str, _: usize) -> Result<Vec<AppSummary>> {
            let app = |key: &str, name: &str| AppSummary::new(AppId::new(SourceKind::Web, key.to_string()), name);
            Ok(vec![app("parabolic.example", "Parabolic"), app("stremio.example", "Stremio")])
        }
        fn search_hits_are_final(&self) -> Option<&'static str> {
            Some("Web app")
        }
        fn summary(&self, key: &str) -> Result<AppSummary> {
            Err(Error::NotFound(key.to_string()))
        }
        fn releases(&self, key: &str) -> Result<Vec<Release>> {
            Err(Error::NotFound(key.to_string()))
        }
    }

    /// A store that cannot be reached.
    struct Down;
    impl Source for Down {
        fn kind(&self) -> SourceKind {
            SourceKind::GitHub
        }
        fn available_on(&self, _: &Platform) -> bool {
            true
        }
        fn search(&self, _: &str, _: usize) -> Result<Vec<AppSummary>> {
            Err(Error::Network("the connection was interrupted".into()))
        }
        fn summary(&self, key: &str) -> Result<AppSummary> {
            Err(Error::NotFound(key.to_string()))
        }
        fn releases(&self, key: &str) -> Result<Vec<Release>> {
            Err(Error::NotFound(key.to_string()))
        }
    }

    /// "streamio" on a TV whose GitHub limit was used up came back without Stremio
    /// in the first row: one store failing kept the misspelling from being set right
    /// for the stores that did answer.
    #[test]
    fn a_misspelt_name_is_set_right_when_another_store_cannot_be_reached() {
        let platform = Platform::preset("linux-x64-debian").unwrap();
        let sources: Vec<Arc<dyn Source>> = vec![Arc::new(Forgiving), Arc::new(Down)];
        let mut catalog = Catalog::with_sources(platform, Arc::new(crate::demo::DemoHttp), sources, Index::default());
        catalog.essentials = false;
        let outcome = catalog.search("streamio");
        assert!(!outcome.errors.is_empty(), "the store that is down is still reported");
        assert_eq!(outcome.meant.as_deref(), Some("Stremio"));
        assert_eq!(outcome.apps.first().map(|app| app.name.as_str()), Some("Stremio"));
        // With no store answering, nothing is guessed at: there is nothing to set right.
        let platform = Platform::preset("linux-x64-debian").unwrap();
        let catalog =
            Catalog::with_sources(platform, Arc::new(crate::demo::DemoHttp), vec![Arc::new(Down)], Index::default());
        let outcome = catalog.search("streamio");
        assert!(outcome.apps.is_empty() && outcome.meant.is_none());
    }

    /// GitHub, with a project actually named "streamio" that has no file for this
    /// device (there are several: a Ruby library, a server run in Docker).
    struct Elsewhere;
    impl Source for Elsewhere {
        fn kind(&self) -> SourceKind {
            SourceKind::GitHub
        }
        fn available_on(&self, _: &Platform) -> bool {
            true
        }
        fn search(&self, _: &str, _: usize) -> Result<Vec<AppSummary>> {
            Ok(vec![AppSummary::new(AppId::new(SourceKind::GitHub, "someone/streamio".to_string()), "streamio")])
        }
        fn summary(&self, key: &str) -> Result<AppSummary> {
            Err(Error::NotFound(key.to_string()))
        }
        fn releases(&self, _: &str) -> Result<Vec<Release>> {
            Ok(Vec::new())
        }
    }

    /// With apps for other devices shown, one of them carrying the misspelt name
    /// kept Stremio out of the first row: what cannot be installed here does not
    /// make the words typed a name the person could have meant to get.
    #[test]
    fn a_name_only_another_device_can_use_does_not_stop_a_misspelling_being_set_right() {
        let platform = Platform::preset("linux-x64-debian").unwrap();
        let sources: Vec<Arc<dyn Source>> = vec![Arc::new(Forgiving), Arc::new(Elsewhere)];
        let mut catalog = Catalog::with_sources(platform, Arc::new(crate::demo::DemoHttp), sources, Index::default());
        catalog.essentials = false;
        catalog.show_everything = true;
        let outcome = catalog.search("streamio");
        assert_eq!(outcome.meant.as_deref(), Some("Stremio"));
        assert_eq!(outcome.apps.first().map(|app| app.name.as_str()), Some("Stremio"));
        assert!(outcome.apps.iter().any(|app| app.name == "streamio"), "still listed, last");
    }

    #[test]
    fn what_was_meant_comes_before_what_the_words_found() {
        let app = |key: &str| AppSummary::new(id(key), key);
        let meant = vec![app("flathub:org.mozilla.firefox"), app("flathub:io.gitlab.librewolf-community")];
        let found = vec![app("flathub:io.gitlab.librewolf-community"), app("flathub:app.zen_browser.zen")];
        let ids: Vec<String> = meant_first(meant, found).iter().map(|a| a.id.to_string()).collect();
        assert_eq!(
            ids,
            ["flathub:org.mozilla.firefox", "flathub:io.gitlab.librewolf-community", "flathub:app.zen_browser.zen"]
        );
    }

    #[test]
    fn a_search_that_describes_a_job_is_led_by_the_apps_for_it() {
        let mut catalog = demo("linux-x64-debian");
        catalog.essentials = true;
        let outcome = catalog.search("edit a pdf");
        assert_eq!(outcome.about.as_deref(), Some("PDF editors"));
        let names: Vec<&str> = outcome.apps.iter().take(2).map(|app| app.name.as_str()).collect();
        assert!(names.contains(&"PDF Arranger") || names.contains(&"Xournal++"), "{names:?}");
        // Reading one is another job.
        let outcome = catalog.search("read a pdf");
        assert_eq!(outcome.about.as_deref(), Some("PDF readers"));
        let names: Vec<&str> = outcome.apps.iter().take(2).map(|app| app.name.as_str()).collect();
        assert!(names.contains(&"Okular") || names.contains(&"Evince"), "{names:?}");
        // A recommendation, like the rest: gone when those are switched off.
        catalog.essentials = false;
        assert_eq!(catalog.search("edit a pdf").about, None);
    }

    #[test]
    fn details_offer_the_right_file_per_machine() {
        let app = "github:tidewave/tidewave";
        assert_eq!(best("windows-x64", app), "Tidewave-3.4.0-x64.msi");
        assert_eq!(best("linux-x64-debian", app), "tidewave_3.4.0_amd64.deb");
        assert_eq!(best("linux-x64-fedora", app), "tidewave-3.4.0-1.x86_64.rpm");
        assert_eq!(best("macos-arm64", app), "Tidewave-3.4.0-universal.dmg");
        assert_eq!(best("android-arm64", app), "tidewave-3.4.0-arm64-v8a.apk");
        assert_eq!(best("android-tv", app), "tidewave-3.4.0-androidtv-arm64-v8a.apk");
        assert_eq!(best("ios", app), "Tidewave-3.4.0.ipa");
    }

    #[test]
    fn every_listed_option_is_usable_and_hidden_ones_say_why() {
        for preset in crate::platform::PRESETS {
            let d = demo(preset).details(&id("github:tidewave/tidewave")).unwrap();
            let r = d.release.unwrap();
            assert!(!r.options.is_empty(), "{preset}");
            assert!(r.options.iter().all(|o| o.verdict.level != Level::Incompatible), "{preset}");
            assert!(!r.hidden.is_empty(), "{preset}");
            assert!(r.hidden.iter().all(|h| !h.reason.is_empty()), "{preset}");
            // Checksums never show up on either list.
            assert!(r.hidden.iter().all(|h| h.name != "SHA256SUMS"));
        }
    }

    #[test]
    fn app_without_a_build_for_this_machine_explains_itself() {
        let d = demo("linux-x64-debian").details(&id("github:winspect/winspect")).unwrap();
        assert!(d.unavailable_reason.unwrap().contains("Linux"));
        assert!(d.release.unwrap().options.is_empty());
    }

    #[test]
    fn a_missing_project_is_named_not_shown_as_a_url() {
        let error = demo("linux-x64-debian").details(&id("github:nobody/nothing")).unwrap_err();
        assert_eq!(error.to_string(), "GitHub has no project called “nobody/nothing”.");
        let error = demo("linux-x64-arch").details(&id("aur:no-such-package")).unwrap_err();
        assert_eq!(error.to_string(), "AUR has no package called “no-such-package”.");
    }

    #[test]
    fn the_stores_own_release_files_resolve_on_every_desktop() {
        use crate::model::{Asset, Release};
        // The names .github/workflows/release.yml produces.
        let names = [
            "bilby-v0.2.0-x86_64-unknown-linux-gnu.tar.gz",
            "bilby-v0.2.0-x86_64-pc-windows-msvc.zip",
            "bilby-v0.2.0-aarch64-apple-darwin.tar.gz",
            "SHA256SUMS",
        ];
        let release = Release {
            version: "v0.2.0".into(),
            published: String::new(),
            prerelease: false,
            downloads: None,
            notes: String::new(),
            assets: names
                .iter()
                .map(|n| Asset { name: n.to_string(), size: 1, url: String::new(), digest: None, info: None })
                .collect(),
        };
        let offered = |preset: &str| -> Vec<String> {
            demo(preset).resolve_release(&release).options.into_iter().map(|o| o.asset.name).collect()
        };
        assert_eq!(offered("linux-x64-debian"), [names[0]]);
        assert_eq!(offered("linux-x64-arch"), [names[0]]);
        assert_eq!(offered("windows-x64"), [names[1]]);
        assert_eq!(offered("windows-arm64"), [names[1]], "through emulation");
        assert_eq!(offered("macos-arm64"), [names[2]]);
        assert!(offered("macos-x64").is_empty(), "no Intel Mac build is published");
        assert!(offered("linux-arm64-debian").is_empty());
        assert!(offered("android-arm64").is_empty());
    }

    #[test]
    fn older_versions_with_a_build_are_listed() {
        let versions = |preset: &str| -> Vec<String> {
            let d = demo(preset).details(&id("github:kestrel-sh/kestrel")).unwrap();
            d.versions.into_iter().map(|r| r.version).collect()
        };
        assert_eq!(versions("linux-x64-debian"), ["v1.21.0", "v1.20.0"]);
        // The newest release has nothing for macOS, so it is not offered there at all.
        assert_eq!(versions("macos-arm64"), ["v1.20.0"]);
        assert!(demo("linux-x64-debian").details(&id("github:winspect/winspect")).unwrap().versions.is_empty());
    }

    #[test]
    fn an_app_has_one_name_wherever_it_shows() {
        // The repository is "kestrel"; the store's list calls it "Kestrel". Its page
        // says so even on a device whose home page does not show it.
        let phone = demo("android-arm64");
        assert_eq!(phone.details(&id("github:kestrel-sh/kestrel")).unwrap().summary.name, "Kestrel");
        let found = demo("linux-x64-debian").search("tidewave");
        let tidewave = found.apps.iter().find(|a| a.id.to_string() == "github:tidewave/tidewave").unwrap();
        assert_eq!(tidewave.name, "Tidewave");
    }

    #[test]
    fn falls_back_to_an_older_release_that_has_a_build() {
        // kestrel's newest release has no macOS files yet; the previous one does.
        let d = demo("macos-arm64").details(&id("github:kestrel-sh/kestrel")).unwrap();
        let r = d.release.unwrap();
        assert_eq!(r.version, "v1.20.0");
        assert!(d.unavailable_reason.is_none());
        let d = demo("linux-x64-debian").details(&id("github:kestrel-sh/kestrel")).unwrap();
        assert_eq!(d.release.unwrap().version, "v1.21.0");
    }

    #[test]
    fn the_apps_everyone_expects_lead_the_home_page_and_can_be_switched_off() {
        let platform = Platform::preset("linux-x64-debian").unwrap();
        let mut catalog = Catalog::new(platform, Arc::new(crate::demo::DemoHttp), crate::demo::index());
        let rows = catalog.featured();
        assert_eq!(rows[0].title, "Essentials");
        let first: Vec<String> = rows[0].apps.iter().map(|a| a.id.to_string()).collect();
        assert!(
            first.contains(&"flathub:org.mozilla.firefox".to_string()),
            "the version this device can use: {first:?}"
        );
        assert!(first.contains(&"web:youtube.com".to_string()) && first.contains(&"web:netflix.com".to_string()));
        assert!(rows.iter().any(|r| r.title == "Web browsers") && rows.iter().any(|r| r.title == "Games"));
        // A source switched off takes its apps out of these rows too.
        catalog.disabled = vec![SourceKind::Flathub];
        assert!(!catalog.featured().iter().flat_map(|r| &r.apps).any(|a| a.id.source == SourceKind::Flathub));
        catalog.disabled.clear();
        // Switched off: only what the sources and the starter list say.
        catalog.essentials = false;
        assert!(!catalog.featured().iter().any(|r| r.title == "Essentials" || r.title == "Web browsers"));
    }

    #[test]
    fn update_checks() {
        let c = demo("linux-x64-debian");
        let app = id("github:kestrel-sh/kestrel");
        assert_eq!(c.check_update(&app, "v1.21.0"), UpdateStatus::UpToDate);
        assert_eq!(c.check_update(&app, "v9.0.0"), UpdateStatus::UpToDate, "never offer a downgrade");
        assert_eq!(
            c.check_update(&app, "v1.20.0"),
            UpdateStatus::Available { version: "v1.21.0".into(), label: "Portable archive · x86_64".into() }
        );
        // On macOS the newest release has no files, so v1.20.0 is still the latest that works.
        assert_eq!(demo("macos-arm64").check_update(&app, "v1.20.0"), UpdateStatus::UpToDate);
        assert!(matches!(c.check_update(&id("github:nobody/nothing"), "v1"), UpdateStatus::Unknown(_)));

        let many =
            c.check_updates(&[(app.clone(), "v1.20.0".into()), (id("github:tidewave/tidewave"), "v3.4.0".into())]);
        assert!(matches!(many[0], UpdateStatus::Available { .. }));
        assert_eq!(many[1], UpdateStatus::UpToDate);
    }

    #[test]
    fn prereleases_are_opt_in() {
        use crate::model::{Asset, Release};
        let release = |version: &str, prerelease: bool| Release {
            version: version.to_string(),
            published: String::new(),
            prerelease,
            downloads: None,
            notes: String::new(),
            assets: vec![Asset {
                name: "app-x86_64.AppImage".into(),
                size: 1,
                url: String::new(),
                digest: None,
                info: None,
            }],
        };
        let releases = [release("v2.0.0-beta.1", true), release("v1.9.0", false)];
        let mut c = demo("linux-x64-debian");
        assert_eq!(c.pick_release(&releases).0.unwrap().version, "v1.9.0");
        c.include_prereleases = true;
        assert_eq!(c.pick_release(&releases).0.unwrap().version, "v2.0.0-beta.1");
        // A project that only ever ships pre-releases is still installable by default.
        c.include_prereleases = false;
        assert_eq!(c.pick_release(&releases[..1]).0.unwrap().version, "v2.0.0-beta.1");
    }

    #[test]
    fn the_highest_version_is_offered_not_the_first_listed() {
        use crate::model::{Asset, Release};
        let release = |version: &str| Release {
            version: version.to_string(),
            published: String::new(),
            prerelease: false,
            downloads: None,
            notes: String::new(),
            assets: vec![Asset {
                name: "app-x86_64.AppImage".into(),
                size: 1,
                url: String::new(),
                digest: None,
                info: None,
            }],
        };
        // A fix for the old line, published after the new one, comes first in the list.
        let releases = [release("v1.9.5"), release("v2.0.0"), release("v1.9.4")];
        let c = demo("linux-x64-debian");
        assert_eq!(c.pick_release(&releases).0.unwrap().version, "v2.0.0");
        // And the page's list of versions in the same order, so that what it calls the
        // newest is what it offers (it called Godot 4.7.2 older than 3.6.3).
        let listed: Vec<&str> = by_version(&releases).iter().map(|r| r.version.as_str()).collect();
        assert_eq!(listed, ["v2.0.0", "v1.9.5", "v1.9.4"]);
        // A release candidate out for the next version does not make the newest real
        // one "older": the page lists real versions first, as the choice is made.
        let mut candidate = release("v3.0.0-rc1");
        candidate.prerelease = true;
        let with_candidate = [candidate, release("v2.0.0"), release("v1.9.5")];
        let listed: Vec<&str> = as_listed(&with_candidate, false).iter().map(|r| r.version.as_str()).collect();
        assert_eq!(listed, ["v2.0.0", "v1.9.5", "v3.0.0-rc1"]);
        assert_eq!(c.pick_release(&with_candidate).0.unwrap().version, "v2.0.0");
        assert_eq!(as_listed(&with_candidate, true)[0].version, "v3.0.0-rc1");
        // Where a version cannot be read, the source's own order stands.
        let odd = [release("nightly"), release("v2.0.0")];
        assert_eq!(c.pick_release(&odd).0.unwrap().version, "nightly");
    }

    #[test]
    fn search_only_returns_installable_apps() {
        let on = |preset: &str, q: &str| -> Vec<String> {
            demo(preset).search(q).apps.into_iter().map(|a| a.id.to_string()).collect()
        };
        // "monitor" matches a macOS-only and a Windows-only app.
        assert_eq!(on("macos-arm64", "monitor"), vec!["github:barley/barley"]);
        assert_eq!(on("windows-x64", "monitor"), vec!["github:winspect/winspect"]);
        assert!(on("android-arm64", "monitor").is_empty());
        assert_eq!(demo("android-arm64").search("monitor").hidden, 2);
    }

    #[test]
    fn aur_only_appears_on_arch() {
        let sources = |preset: &str| -> Vec<SourceKind> {
            demo(preset).search("lumen").apps.into_iter().map(|a| a.id.source).collect()
        };
        assert_eq!(sources("linux-x64-arch"), vec![SourceKind::GitHub, SourceKind::Aur, SourceKind::Aur]);
        assert_eq!(sources("linux-x64-debian"), vec![SourceKind::GitHub]);
        assert_eq!(sources("windows-x64"), vec![SourceKind::GitHub]);
        assert!(demo("linux-x64-debian").details(&id("aur:lumen-bin")).is_err());

        let d = demo("linux-x64-arch").details(&id("aur:lumen-bin")).unwrap();
        let r = d.release.unwrap();
        assert_eq!(r.options[0].info.format, Format::AurBuild);
        assert_eq!(r.options[0].plan.command.as_deref(), Some("paru -S lumen-bin"));
    }

    #[test]
    fn featured_is_filtered_and_tv_gets_its_own_row() {
        let titles = |preset: &str| -> Vec<String> { demo(preset).featured().into_iter().map(|s| s.title).collect() };
        assert_eq!(titles("android-tv")[0], "Made for TV");
        assert!(!titles("windows-x64").contains(&"Made for TV".to_string()));
        assert!(titles("linux-x64-arch").contains(&"Arch User Repository".to_string()));
        assert!(!titles("linux-x64-debian").contains(&"Arch User Repository".to_string()));
        for preset in crate::platform::PRESETS {
            let catalog = demo(preset);
            // Everything Discover lists must really have a file for this machine.
            for section in catalog.featured() {
                for app in section.apps {
                    let d = catalog.details(&app.id).unwrap();
                    assert!(d.unavailable_reason.is_none(), "{preset}: {} listed but not installable", app.id);
                }
            }
        }
    }
}
