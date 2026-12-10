//! Flathub, through its public API.
//!
//! Endpoints used, as read from the service's source code
//! (<https://github.com/flathub-infra/website>, `backend/app/routes`); they have not
//! been tried against the live service from where this was written:
//! * `POST /api/v2/search?locale=en` with `{"query": ..., "hits_per_page": N}`
//! * `GET /api/v2/appstream/{app_id}`
//! * `GET /api/v2/summary/{app_id}`
//! * `GET /api/v2/stats/{app_id}`: installs in total and in the last month
//! * `GET /api/v2/addon/{app_id}`: the ids of an app's add-ons (this one was read
//!   from the live service, for Steam and for VLC)
//!
//! Flathub apps arrive with what release pages lack: a proper icon, screenshots, and
//! an id that ratings services know.

use super::Source;
use crate::asset::{AssetInfo, Format, TargetArch, TargetOs};
use crate::error::{Error, Result};
use crate::http::Http;
use crate::model::{valid_key, AppId, AppSummary, Asset, Release, SourceKind};
use crate::platform::{Os, Platform};
use serde::Deserialize;
use std::path::PathBuf;
use std::sync::Arc;

pub const FLATHUB_API: &str = "https://flathub.org/api/v2";

pub struct Flathub {
    http: Arc<dyn Http>,
    api: String,
    /// Where Flatpak keeps installed apps (`.../app/<id>`), to mark what is installed.
    roots: Vec<PathBuf>,
    /// The language names and descriptions are asked for in, as Flathub names it.
    locale: String,
    /// This device's processor as Flathub names it ("x86_64", "aarch64"): a search
    /// leaves out apps not built for it. None keeps every one.
    arch: Option<&'static str>,
}

/// The app a `.flatpakref` file is for, where it is one of Flathub's: its `Name=`,
/// when its `Url=` is Flathub's repository. (A file for any other repository is not
/// Flathub's to vouch for, and is not taken as such.)
pub fn app_of_flatpakref(text: &str) -> Option<String> {
    let field = |key: &str| text.lines().find_map(|line| line.strip_prefix(key).map(|value| value.trim().to_string()));
    let header = "[Flatpak Ref]"; // (not shown)
    if !text.trim_start().starts_with(header) || field("IsRuntime=").as_deref() == Some("true") {
        return None;
    }
    let url = field("Url=")?;
    let name = field("Name=")?;
    (url.trim_end_matches('/') == "https://dl.flathub.org/repo" && valid_key(SourceKind::Flathub, &name))
        .then_some(name)
}

/// Flathub's subcategories of Game for a kind of game, as freedesktop names them.
/// Racing has none of its own there.
fn game_subcategories(kind: &str) -> &'static [&'static str] {
    match kind {
        "action" => &["ActionGame"],
        "adventure" => &["AdventureGame"],
        "arcade" => &["ArcadeGame"],
        "puzzle" => &["LogicGame", "BlocksGame"],
        "board" => &["BoardGame", "CardGame"],
        "rpg" => &["RolePlaying"],
        "shooter" => &["Shooter"],
        "strategy" => &["StrategyGame"],
        "simulation" => &["Simulation"],
        "sports" => &["SportsGame"],
        "kids" => &["KidsGame"],
        "launchers" => &["LauncherStore"],
        _ => &[],
    }
}

impl Flathub {
    /// The copies of Flathub's catalog Flatpak keeps, for every installation and for
    /// this processor: `<root>/appstream/flathub/<arch>/active/appstream.xml`.
    fn catalog_files(&self) -> Vec<PathBuf> {
        let arch = self.arch.unwrap_or("x86_64");
        self.roots
            .iter()
            .map(|root| root.join("appstream").join("flathub").join(arch).join("active").join("appstream.xml"))
            .collect()
    }

    /// This kind of app, as the catalog on this computer has it, A to Z.
    /// [Read from Arch's /var/lib/flatpak: 4,874 apps.]
    fn on_disk(&self, key: &str, game: Option<&str>, limit: usize) -> Vec<AppSummary> {
        let mut apps: Vec<AppSummary> = Vec::new();
        for file in self.catalog_files() {
            let Some(text) = crate::appstream::read_maybe_gz(&file)
                .or_else(|| crate::appstream::read_maybe_gz(&file.with_extension("xml.gz")))
            else {
                continue;
            };
            let found =
                crate::appstream::listed_in(&text, |names| crate::categories::map::freedesktop_holds(names, key, game));
            for listed in found.into_iter().filter(|listed| valid_key(SourceKind::Flathub, &listed.id)) {
                if apps.iter().any(|seen| seen.id.key == listed.id) {
                    continue;
                }
                let mut app = AppSummary::new(AppId::new(SourceKind::Flathub, listed.id.clone()), listed.name);
                app.summary = listed.summary;
                app.author = listed.developer;
                app.homepage = format!("https://flathub.org/apps/{}", listed.id);
                app.icon_url = listed.icon_url.filter(|url| url.starts_with("https://dl.flathub.org/"));
                crate::categories::map::file_freedesktop(&mut app, &listed.categories);
                if self.installed(&listed.id) {
                    app.installed_version = Some("installed".to_string());
                }
                apps.push(app);
            }
        }
        apps.sort_by_key(|app| app.name.to_lowercase());
        apps.truncate(limit);
        apps
    }

    /// Flathub's lists at these paths under `collection/`, taken in turn, page after
    /// page, until there are `limit` apps or no more.
    fn pages_of(&self, paths: &[String], limit: usize) -> Vec<AppSummary> {
        const PAGE: usize = 50;
        let mut apps: Vec<AppSummary> = Vec::new();
        for page in 1..=limit.div_ceil(PAGE).max(1) {
            let mut lists = Vec::new();
            for path in paths {
                let url = format!("{}/collection/{path}page={page}&per_page={PAGE}&locale={}", self.api, self.locale);
                let hits = self.http.get(&url).ok().and_then(|text| serde_json::from_str::<SearchResponse>(&text).ok());
                lists.push(hits.map(|resp| self.summaries_of(resp.hits)).unwrap_or_default().into_iter());
            }
            let before = apps.len();
            while lists.iter().any(|list| list.len() > 0) {
                for app in lists.iter_mut().filter_map(Iterator::next) {
                    if !apps.iter().any(|seen| seen.id == app.id) {
                        apps.push(app);
                    }
                }
            }
            if apps.len() == before || apps.len() >= limit {
                break;
            }
        }
        apps.truncate(limit);
        apps
    }

    pub fn new(http: Arc<dyn Http>, roots: Vec<PathBuf>) -> Flathub {
        Flathub::with_api(http, FLATHUB_API, roots)
    }

    pub fn with_api(http: Arc<dyn Http>, api: &str, roots: Vec<PathBuf>) -> Flathub {
        Flathub { http, api: api.trim_end_matches('/').to_string(), roots, locale: "en".to_string(), arch: None }
    }

    /// Search only for what is built for this processor.
    pub fn for_arch(mut self, arch: crate::platform::Arch) -> Flathub {
        use crate::platform::Arch;
        self.arch = Some(match arch {
            Arch::X86_64 => "x86_64",
            Arch::Aarch64 => "aarch64",
            // Flathub builds for those two alone.
            Arch::X86 => "i386",
            Arch::Arm32 => "arm",
            Arch::Riscv64 => "riscv64",
        });
        self
    }

    /// Ask for names and descriptions in this language (a code such as `fr`), where
    /// an app's makers have published them in it; English otherwise.
    pub fn in_language(mut self, code: &str) -> Flathub {
        self.locale = match code {
            "" => "en",
            "pt" => "pt-BR",
            "zh" => "zh-Hans-CN",
            other => other,
        }
        .to_string();
        self
    }

    fn installed(&self, id: &str) -> bool {
        is_installed(&self.roots, id)
    }
}

/// Is this Flatpak app on the device, in the system-wide or the per-user installation?
/// An add-on is kept among the runtimes, and is looked for there too.
pub fn is_installed(roots: &[PathBuf], id: &str) -> bool {
    valid_key(SourceKind::Flathub, id)
        && roots.iter().any(|root| root.join("app").join(id).is_dir() || root.join("runtime").join(id).is_dir())
}

/// Is it on the device as something that can be started? An add-on is there to be
/// used by its app, and has nothing to open.
pub fn can_be_started(roots: &[PathBuf], id: &str) -> bool {
    valid_key(SourceKind::Flathub, id) && roots.iter().any(|root| root.join("app").join(id).is_dir())
}

/// Every Flatpak app on the device, however it got there: its id and the name its own
/// menu entry gives it. Runtimes are not apps and are not listed.
pub fn installed_apps(roots: &[PathBuf]) -> Vec<(String, String)> {
    let mut apps: Vec<(String, String)> = Vec::new();
    for root in roots {
        let Ok(entries) = std::fs::read_dir(root.join("app")) else { continue };
        for entry in entries.flatten() {
            let id = entry.file_name().to_string_lossy().to_string();
            if !valid_key(SourceKind::Flathub, &id) || apps.iter().any(|(seen, _)| *seen == id) {
                continue;
            }
            let menu = entry.path().join("current/active/export/share/applications").join(format!("{id}.desktop"));
            let name = std::fs::read_to_string(menu)
                .ok()
                .and_then(|text| text.lines().find_map(|line| line.strip_prefix("Name=").map(|n| n.trim().to_string())))
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| id.rsplit('.').next().unwrap_or(&id).to_string());
            apps.push((id, name));
        }
    }
    apps.sort_by_key(|(_, name)| name.to_lowercase());
    apps
}

#[derive(Deserialize)]
struct SearchResponse {
    #[serde(default, deserialize_with = "super::each")]
    hits: Vec<Hit>,
}

#[derive(Deserialize)]
struct Hit {
    app_id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    summary: String,
    icon: Option<String>,
    developer_name: Option<String>,
    project_license: Option<String>,
    installs_last_month: Option<u64>,
    /// What it is filed under: its main category (one, or several, in lower case) and
    /// its narrower ones ("Player").
    #[serde(default)]
    main_categories: serde_json::Value,
    #[serde(default)]
    sub_categories: Vec<String>,
    /// The developer has proved to Flathub that the app is theirs.
    #[serde(default)]
    verification_verified: bool,
    /// Flathub's own trend score. Its scale is not documented, so only its sign is used:
    /// above zero means the app is being installed more than it was.
    trending: Option<f64>,
    /// The processors it is built for.
    #[serde(default)]
    arches: Vec<String>,
}

#[derive(Deserialize)]
struct Appstream {
    id: String,
    // (An add-on has `null` where an app has a list or a text: see `or_nothing`.)
    #[serde(default, deserialize_with = "super::or_nothing")]
    name: String,
    #[serde(default, deserialize_with = "super::or_nothing")]
    summary: String,
    #[serde(default, deserialize_with = "super::or_nothing")]
    description: String,
    developer_name: Option<String>,
    icon: Option<String>,
    project_license: Option<String>,
    /// For an add-on: the app it adds to.
    extends: Option<String>,
    /// What kind of thing it is, as desktops file apps: "AudioVideo", "Player".
    #[serde(default, deserialize_with = "super::or_nothing")]
    categories: Vec<String>,
    /// The words its makers expect it to be searched by: "Player", "DVD".
    #[serde(default)]
    keywords: Option<Vec<String>>,
    /// Flathub says it is at the end of its life: no more updates come.
    #[serde(default, deserialize_with = "super::or_nothing")]
    is_eol: bool,
    #[serde(default, deserialize_with = "super::or_nothing")]
    releases: Vec<AppRelease>,
    #[serde(default, deserialize_with = "super::or_nothing")]
    screenshots: Vec<Screenshot>,
    urls: Option<Urls>,
    /// Extra facts Flathub adds, among them whether the developer is verified.
    metadata: Option<serde_json::Value>,
    /// The app's own statement of what is in it, worked out by Flathub into a
    /// youngest suitable age, per language.
    content_rating_details: Option<serde_json::Value>,
}

impl Appstream {
    /// For people of 18 or over, by the app's own content rating.
    fn adult(&self) -> bool {
        let Some(details) = self.content_rating_details.as_ref().and_then(|d| d.as_object()) else { return false };
        details.values().any(|language| language["minimumAge"].as_u64().is_some_and(|age| age >= 18))
    }

    /// The youngest age it is for, by its own content rating: the oldest of the ages
    /// Flathub works out for each language's rating system, to be on the safe side.
    fn min_age(&self) -> Option<u8> {
        let details = self.content_rating_details.as_ref().and_then(|d| d.as_object())?;
        details.values().filter_map(|language| language["minimumAge"].as_u64()).max().map(|age| age.min(18) as u8)
    }

    fn verified(&self) -> bool {
        let value = self.metadata.as_ref().map(|m| &m["flathub::verification::verified"]);
        value.is_some_and(|v| v.as_bool() == Some(true) || v.as_str() == Some("true"))
    }
}

#[derive(Deserialize)]
struct Stats {
    installs_total: Option<u64>,
    installs_last_month: Option<u64>,
}

#[derive(Deserialize)]
struct AppRelease {
    version: Option<String>,
    /// Seconds since 1970, as a number or as text depending on the entry.
    timestamp: Option<serde_json::Value>,
    description: Option<String>,
}

#[derive(Deserialize)]
struct Screenshot {
    #[serde(default, deserialize_with = "super::or_nothing")]
    sizes: Vec<ScreenshotSize>,
}

#[derive(Deserialize)]
struct ScreenshotSize {
    src: Option<String>,
    /// Width in pixels, as a number or as text.
    width: Option<serde_json::Value>,
}

#[derive(Deserialize)]
struct Urls {
    homepage: Option<String>,
    bugtracker: Option<String>,
    donation: Option<String>,
    vcs_browser: Option<String>,
    help: Option<String>,
}

#[derive(Deserialize)]
struct Summary {
    download_size: Option<u64>,
    /// How much room it takes once installed.
    #[serde(default)]
    installed_size: Option<u64>,
    #[serde(default)]
    arches: Vec<String>,
    #[serde(default)]
    metadata: Option<Metadata>,
}

#[derive(Deserialize, Default)]
struct Metadata {
    #[serde(default)]
    permissions: Permissions,
}

/// What the app asks to reach outside its sandbox. Only the two lists Crumpet Store reads.
#[derive(Deserialize, Default)]
struct Permissions {
    #[serde(default)]
    filesystems: Vec<String>,
    #[serde(default)]
    devices: Vec<String>,
    #[serde(default)]
    shared: Vec<String>,
}

/// Flathub serves pictures from its own media host; nothing else is ever fetched.
fn own_media(url: Option<String>) -> Option<String> {
    url.filter(|u| u.starts_with("https://dl.flathub.org/") || u.starts_with("https://flathub.org/"))
}

fn number(value: &Option<serde_json::Value>) -> Option<u64> {
    match value.as_ref()? {
        serde_json::Value::Number(n) => n.as_u64(),
        serde_json::Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

impl Flathub {
    fn summary_from(&self, id: String, name: String, summary: String, developer: Option<String>) -> AppSummary {
        AppSummary {
            name: if name.is_empty() { id.rsplit('.').next().unwrap_or(&id).to_string() } else { name },
            author: developer.unwrap_or_default(),
            summary,
            popularity: None,
            homepage: format!("https://flathub.org/apps/{id}"),
            license: None,
            categories: Vec::new(),
            game_kind: None,
            version: None,
            install_label: Some(Format::FlathubApp.label().to_string()),
            warning: None,
            origin: None,
            installed_version: self.installed(&id).then(|| "installed".to_string()),
            installed_size: None,
            links: Vec::new(),
            agreements: Vec::new(),
            rating: None,
            icon_url: None,
            downloads: None,
            verified: false,
            momentum: None,
            price: None,
            discount: None,
            controls: Default::default(),
            adult: false,
            min_age: None,
            restricted: false,
            space: None,
            id: AppId::new(SourceKind::Flathub, id),
        }
    }

    fn appstream(&self, key: &str) -> Result<Appstream> {
        if !valid_key(SourceKind::Flathub, key) {
            return Err(Error::NotFound(format!("\"{key}\" is not a Flathub app id")));
        }
        Ok(serde_json::from_str(&self.http.get(&match self.locale.as_str() {
            "en" => format!("{}/appstream/{key}", self.api),
            locale => format!("{}/appstream/{key}?locale={locale}", self.api),
        })?)?)
    }

    /// Up to four screenshot addresses for an app, each the size nearest to what a page shows.
    pub fn screenshots(&self, key: &str) -> Vec<String> {
        let Ok(app) = self.appstream(key) else { return Vec::new() };
        app.screenshots
            .into_iter()
            .filter_map(|shot| {
                let mut sizes: Vec<(u64, String)> =
                    shot.sizes.into_iter().filter_map(|s| Some((number(&s.width)?, own_media(s.src)?))).collect();
                // The smallest that is still at least 600 wide; else the largest there is.
                sizes.sort_by_key(|(width, _)| *width);
                // Wide enough to stay sharp when shown large (on a TV a picture fills
                // the screen): the first of about 1,200 pixels or more, else the widest.
                let pick = sizes.iter().find(|(width, _)| *width >= 1200).or(sizes.last()).cloned();
                pick.map(|(_, src)| src)
            })
            .filter(|src| {
                let path = src.split('?').next().unwrap_or(src).to_ascii_lowercase();
                path.ends_with(".png") || path.ends_with(".jpg") || path.ends_with(".jpeg")
            })
            .take(crate::screenshots::MAX_PICTURES)
            .collect()
    }
}

impl Flathub {
    fn summaries_of(&self, hits: Vec<Hit>) -> Vec<AppSummary> {
        hits.into_iter()
            .filter(|h| valid_key(SourceKind::Flathub, &h.app_id))
            // Not built for this processor: Flatpak would not install it here.
            .filter(|h| h.arches.is_empty() || self.arch.is_none_or(|arch| h.arches.iter().any(|a| a == arch)))
            .map(|h| {
                let mut app = self.summary_from(h.app_id, h.name, h.summary, h.developer_name);
                app.popularity = h.installs_last_month;
                app.license = h.project_license;
                app.icon_url = own_media(h.icon);
                app.verified = h.verification_verified;
                app.momentum = h.trending.map(|t| if t > 0.0 { 0.75 } else { 0.25 });
                let main: Vec<String> = match &h.main_categories {
                    serde_json::Value::String(one) => vec![one.clone()],
                    serde_json::Value::Array(all) => {
                        all.iter().filter_map(|v| v.as_str().map(str::to_string)).collect()
                    }
                    _ => Vec::new(),
                };
                let names: Vec<&String> = main.iter().chain(&h.sub_categories).collect();
                crate::categories::map::file_freedesktop(&mut app, &names);
                app
            })
            .collect()
    }
}

const LISTS: [(&str, &str); 3] = [
    ("Popular on Flathub", "popular"),
    ("Trending on Flathub", "trending"),
    ("New and updated on Flathub", "recently-updated"),
];
// Flathub files every app under what it is for. Those lists, most used first,
// fill the home page's rows of the same kind: the row is then everything of
// that kind worth having, not only the handful the store names itself.
const KINDS: [(&str, &[&str]); 7] = [
    ("Web browsers", &["category/Network/subcategories?subcategory=WebBrowser&"]),
    ("Music and video", &["category/AudioVideo?"]),
    (
        "Chat and social",
        &["category/Network/subcategories?subcategory=Chat&subcategory=InstantMessaging&subcategory=Email&subcategory=VideoConference&"],
    ),
    ("Games", &["category/Game?"]),
    ("Work and create", &["category/Office?", "category/Graphics?"]),
    ("Utilities", &["category/Utility?"]),
    ("Developer tools", &["category/Development?"]),
];

impl Source for Flathub {
    fn kind(&self) -> SourceKind {
        SourceKind::Flathub
    }

    /// Wherever Flatpak is set up.
    fn available_on(&self, platform: &Platform) -> bool {
        platform.os == Os::Linux && platform.linux.as_ref().is_some_and(|l| l.flatpak)
    }

    fn search(&self, query: &str, limit: usize) -> Result<Vec<AppSummary>> {
        let body = serde_json::json!({ "query": query, "hits_per_page": limit.clamp(1, 50), "page": 1 }).to_string();
        let resp: SearchResponse =
            serde_json::from_str(&self.http.post_json(&format!("{}/search?locale={}", self.api, self.locale), &body)?)?;
        Ok(self.summaries_of(resp.hits))
    }

    fn tags(&self, key: &str) -> Vec<String> {
        let Ok(app) = self.appstream(key) else { return Vec::new() };
        app.categories.into_iter().chain(app.keywords.unwrap_or_default()).collect()
    }

    /// Flathub lists an app's add-ons by id (each twice over: once is kept), and has
    /// for each what it has for an app. One it cannot describe is left out.
    /// [Read from the real answers for Steam on 2026-12-04: six add-ons.]
    fn add_ons(&self, key: &str) -> Vec<AppSummary> {
        // (More than any app has: Steam, with the most seen, has six.)
        let limit = 40;
        if !valid_key(SourceKind::Flathub, key) {
            return Vec::new();
        }
        let Ok(body) = self.http.get(&format!("{}/addon/{key}", self.api)) else { return Vec::new() };
        let mut ids: Vec<String> = serde_json::from_str(&body).unwrap_or_default();
        ids.retain(|id| valid_key(SourceKind::Flathub, id) && id != key);
        ids.sort();
        ids.dedup();
        ids.truncate(limit);
        let mut found: Vec<AppSummary> = ids
            .iter()
            .filter_map(|id| {
                // (Under the id that was asked for and checked, whatever the answer
                // calls itself.)
                let a = self.appstream(id).ok()?;
                let mut app = self.summary_from(id.clone(), a.name, a.summary, a.developer_name);
                app.icon_url = own_media(a.icon);
                Some(app)
            })
            .collect();
        found.sort_by_key(|app| app.name.to_lowercase());
        found
    }

    /// An add-on says which app it extends.
    fn add_on_to(&self, key: &str) -> Option<AppSummary> {
        let extends = self.appstream(key).ok()?.extends.filter(|id| id != key)?;
        let a = self.appstream(&extends).ok()?;
        let mut app = self.summary_from(extends, a.name, a.summary, a.developer_name);
        app.icon_url = own_media(a.icon);
        Some(app)
    }

    /// What Flathub files under the same kind as this app, most installed first:
    /// its narrowest kind where it names one ("Player"), else its broad one.
    /// [Run against flathub.org for VLC: Spotify, FreeTube, Kodi and mpv came back.]
    fn similar(&self, key: &str, limit: usize) -> Vec<AppSummary> {
        const BROAD: [&str; 11] = [
            "AudioVideo",
            "Development",
            "Education",
            "Game",
            "Graphics",
            "Network",
            "Office",
            "Science",
            "System",
            "Utility",
            "HealthFitness",
        ]; // (not shown)
        let Ok(app) = self.appstream(key) else { return Vec::new() };
        let plain = |name: &&String| !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric());
        let Some(broad) = app.categories.iter().filter(plain).find(|name| BROAD.contains(&name.as_str())) else {
            return Vec::new();
        };
        let narrow = app.categories.iter().filter(plain).find(|name| !BROAD.contains(&name.as_str()));
        let path = match narrow {
            Some(narrow) => format!("category/{broad}/subcategories?subcategory={narrow}&"),
            None => format!("category/{broad}?"),
        };
        let url = format!(
            "{}/collection/{path}page=1&per_page={}&locale={}",
            self.api,
            (limit + 1).clamp(2, 50),
            self.locale
        );
        let hits = self.http.get(&url).ok().and_then(|text| serde_json::from_str::<SearchResponse>(&text).ok());
        let mut apps = hits.map(|resp| self.summaries_of(resp.hits)).unwrap_or_default();
        apps.retain(|other| other.id.key != key);
        apps.truncate(limit);
        apps
    }

    /// Flathub's own lists, for a home page with more on it than the bundled few.
    fn collections(&self, limit: usize) -> Vec<(String, Vec<AppSummary>)> {
        let fetch = |path: &str| -> Result<Vec<AppSummary>> {
            let url =
                format!("{}/collection/{path}?page=1&per_page={}&locale={}", self.api, limit.clamp(1, 50), self.locale);
            let resp: SearchResponse = serde_json::from_str(&self.http.get(&url)?)?;
            Ok(self.summaries_of(resp.hits))
        };
        let of_kind = |paths: &[&str]| -> Result<Vec<AppSummary>> {
            let per_list = (limit * 2 / paths.len()).clamp(1, 50);
            let mut lists = Vec::new();
            for path in paths {
                let url = format!("{}/collection/{path}page=1&per_page={per_list}&locale={}", self.api, self.locale);
                let resp: SearchResponse = serde_json::from_str(&self.http.get(&url)?)?;
                lists.push(self.summaries_of(resp.hits).into_iter());
            }
            // Two lists for one row (documents, pictures) take turns.
            let mut apps = Vec::new();
            while lists.iter().any(|list| list.len() > 0) {
                apps.extend(lists.iter_mut().filter_map(Iterator::next));
            }
            Ok(apps)
        };
        // Asked all at once: the page waits as long as the slowest list, not their sum.
        // A list that cannot be fetched is left out; the rest does not wait on it.
        let (kinds, lists) = std::thread::scope(|scope| {
            let kinds: Vec<_> = KINDS.iter().map(|(title, paths)| (title, scope.spawn(|| of_kind(paths)))).collect();
            let lists: Vec<_> = LISTS.iter().map(|(title, path)| (title, scope.spawn(|| fetch(path)))).collect();
            let done = |all: Vec<(&&str, std::thread::ScopedJoinHandle<Result<Vec<AppSummary>>>)>| {
                all.into_iter()
                    .filter_map(|(title, list)| Some((title.to_string(), list.join().ok()?.ok()?)))
                    .filter(|(_, apps)| !apps.is_empty())
                    .collect::<Vec<_>>()
            };
            (done(kinds), done(lists))
        });
        kinds.into_iter().chain(lists).collect()
    }

    /// One list in full: page after page of it, until there is enough or no more.
    fn collection(&self, title: &str, limit: usize) -> Vec<AppSummary> {
        let kind = KINDS.iter().find(|(name, _)| *name == title).map(|(_, paths)| paths.to_vec());
        let list = LISTS.iter().find(|(name, _)| *name == title).map(|(_, path)| vec![format!("{path}?")]);
        // (A category of Crumpet Store's is `browse`'s.)
        let Some(paths) = kind.map(|paths| paths.iter().map(|p| p.to_string()).collect::<Vec<_>>()).or(list) else {
            return Vec::new();
        };
        self.pages_of(&paths, limit)
    }

    fn lists_kind(&self, key: &str) -> bool {
        crate::categories::by_key(key).is_some_and(|category| !category.flathub.is_empty())
    }

    fn browse(&self, key: &str, game: Option<&str>, limit: usize) -> Option<super::Browsed> {
        let paths: Vec<String> = match game {
            Some(kind) => {
                let names = game_subcategories(kind);
                if names.is_empty() {
                    return None;
                }
                let asked: Vec<String> = names.iter().map(|name| format!("subcategory={name}&")).collect();
                vec![format!("category/Game/subcategories?{}", asked.concat())]
            }
            None => crate::categories::by_key(key)?.flathub.iter().map(|path| path.to_string()).collect(),
        };
        let apps = if paths.is_empty() { Vec::new() } else { self.pages_of(&paths, limit) };
        if !apps.is_empty() {
            // Flathub orders a category by how many installed it in the last month.
            return Some(super::Browsed { order: "Most installed on Flathub".to_string(), apps });
        }
        // When Flathub's service does not answer (or has no list of this kind), the copy
        // of its catalog Flatpak keeps on this computer still says what there is. It
        // has no order of its own, so it comes A to Z, and only as the second choice.
        let apps = self.on_disk(key, game, limit);
        (!apps.is_empty())
            .then(|| super::Browsed { order: "Flathub's catalog on this computer, A to Z".to_string(), apps })
    }

    fn summary(&self, key: &str) -> Result<AppSummary> {
        let a = self.appstream(key)?;
        let verified = a.verified();
        let adult = a.adult();
        let min_age = a.min_age();
        let ended = a.is_eol;
        let filed = a.categories.clone();
        let mut app = self.summary_from(a.id, a.name, a.summary, a.developer_name);
        crate::categories::map::file_freedesktop(&mut app, &filed);
        app.verified = verified;
        app.adult = adult;
        app.min_age = min_age;
        if ended {
            app.warning = Some("Flathub says this app is at the end of its life. It gets no more updates.".to_string());
        }
        // How much it is installed comes from a separate small document. Without it the
        // page simply has no such figures.
        let stats = self.http.get(&format!("{}/stats/{key}", self.api)).ok();
        if let Some(stats) = stats.and_then(|text| serde_json::from_str::<Stats>(&text).ok()) {
            app.popularity = stats.installs_last_month;
            app.downloads = stats.installs_total;
        }
        // And the room it takes, from another. [Run against flathub.org for Krita:
        // 642954752, about 643 MB.]
        let summary = self.http.get(&format!("{}/summary/{key}", self.api)).ok();
        app.space = summary.and_then(|text| serde_json::from_str::<Summary>(&text).ok()).and_then(|s| s.installed_size);
        app.license = a.project_license;
        app.icon_url = own_media(a.icon);
        if let Some(urls) = a.urls {
            let safe = |url: Option<String>| url.filter(|u| u.starts_with("https://") && u.len() < 400);
            if let Some(homepage) = safe(urls.homepage) {
                app.homepage = homepage;
            }
            // The other pages its makers name, for whoever wants to say something is
            // broken, give something, read the code, or read how it is used.
            let named = [
                ("bugs", urls.bugtracker),    // (not shown)
                ("donate", urls.donation),    // (not shown)
                ("source", urls.vcs_browser), // (not shown)
                ("help", urls.help),          // (not shown)
            ];
            for (kind, url) in named {
                if let Some(url) = safe(url) {
                    app.links.push((kind, url));
                }
            }
        }
        Ok(app)
    }

    fn releases(&self, key: &str) -> Result<Vec<Release>> {
        let app = self.appstream(key)?;
        // Size and processors come from a second, small document. Without it the app is
        // still listed, just with no size.
        let summary: Option<Summary> = self
            .http
            .get(&format!("{}/summary/{key}", self.api))
            .ok()
            .and_then(|body| serde_json::from_str(&body).ok());
        let (size, arches) = summary.map(|s| (s.download_size.unwrap_or(0), s.arches)).unwrap_or_default();
        let latest = app.releases.first();
        let published = latest
            .and_then(|r| number(&r.timestamp))
            .map(|secs| crate::model::date_from_unix(secs as i64))
            .unwrap_or_default();
        // Many releases say nothing about what changed. Then there is no "What's new":
        // repeating the app's description under that heading would be untrue.
        let notes = strip_html(latest.and_then(|r| r.description.as_deref()).unwrap_or(""));
        // The versions before it, by name and day only: Flathub installs the newest,
        // but when the others came out says how often the app is worked on.
        let earlier: Vec<Release> = app
            .releases
            .iter()
            .skip(1)
            .take(12)
            .filter_map(|r| {
                Some(Release {
                    version: r.version.clone()?,
                    published: crate::model::date_from_unix(number(&r.timestamp)? as i64),
                    prerelease: false,
                    downloads: None,
                    notes: String::new(),
                    assets: Vec::new(),
                })
            })
            .collect();
        let mut releases = vec![Release {
            version: latest.and_then(|r| r.version.clone()).unwrap_or_else(|| "latest".to_string()),
            published,
            prerelease: false,
            downloads: None,
            notes,
            assets: vec![Asset {
                name: key.to_string(),
                size,
                url: String::new(),
                digest: None,
                info: Some(AssetInfo {
                    format: Format::FlathubApp,
                    os: TargetOs::Known(Os::Linux),
                    arch: arch_for(&arches),
                    libc: None,
                    tv: false,
                    debug: false,
                }),
            }],
        }];
        releases.extend(earlier);
        Ok(releases)
    }

    fn about(&self, key: &str) -> Result<Option<String>> {
        Ok(self.appstream(key).ok().map(|a| strip_html(&a.description)).filter(|text| !text.is_empty()))
    }

    fn pictures(&self, key: &str) -> Vec<String> {
        self.screenshots(key)
    }

    fn safety(&self, key: &str) -> Vec<crate::safety::Fact> {
        let summary: Option<Summary> = self
            .http
            .get(&format!("{}/summary/{key}", self.api))
            .ok()
            .and_then(|body| serde_json::from_str(&body).ok());
        // Nothing is said of an app whose permissions could not be read.
        let Some(asked) = summary.and_then(|summary| summary.metadata).map(|metadata| metadata.permissions) else {
            return Vec::new();
        };
        crate::safety::of_flatpak(&asked.filesystems, &asked.devices, &asked.shared)
    }

    fn search_hits_are_final(&self) -> Option<&'static str> {
        Some(Format::FlathubApp.label())
    }
}

/// Which processors the app is built for. When Flathub lists none, it is not second-guessed.
fn arch_for(arches: &[String]) -> TargetArch {
    use crate::platform::Arch;
    let known: Vec<Arch> = arches
        .iter()
        .filter_map(|a| match a.as_str() {
            "x86_64" => Some(Arch::X86_64),
            "aarch64" => Some(Arch::Aarch64),
            _ => None,
        })
        .collect();
    match known.as_slice() {
        [only] => TargetArch::One(*only),
        _ => TargetArch::Any,
    }
}

/// AppStream descriptions are a small subset of HTML: paragraphs and lists.
pub fn strip_html(html: &str) -> String {
    let mut out = String::new();
    let mut rest = html;
    while let Some(open) = rest.find('<') {
        out.push_str(&rest[..open]);
        let Some(close) = rest[open..].find('>') else {
            rest = "";
            break;
        };
        let tag = rest[open + 1..open + close].trim().to_ascii_lowercase();
        match tag.as_str() {
            "li" => out.push_str("\n•  "),
            "/p" | "/ul" | "/ol" | "br" | "br/" => out.push('\n'),
            "p" => out.push('\n'),
            _ => {}
        }
        rest = &rest[open + close + 1..];
    }
    out.push_str(rest);
    let text = decode_entities(&out);
    let mut lines: Vec<String> = Vec::new();
    for line in text.lines() {
        // Spaces run together as a browser runs them (GOG pads with `&nbsp;`), all
        // but the room kept after a list's bullet.
        let words = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
        let line = match line.trim_start().strip_prefix('•') {
            Some(item) => format!("•  {}", words(item)),
            None => words(line),
        };
        // One blank line between paragraphs at most.
        if line.is_empty() && lines.last().is_none_or(|l| l.is_empty()) {
            continue;
        }
        lines.push(line);
    }
    lines.join("\n").trim().to_string()
}

/// HTML's character references as the characters they stand for: the named ones
/// stores use (`&nbsp;`, `&amp;`, `&mdash;`) and numbered ones (`&#39;`, `&#x1F430;`).
/// In one pass, so `&amp;nbsp;` stays the text "&nbsp;". One not known is left as it is.
pub fn decode_entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let end = rest[1..].find(';').map(|i| i + 1).filter(|&i| i <= 10);
        let decoded = end.and_then(|end| {
            let name = &rest[1..end];
            let character = match name {
                "nbsp" => Some('\u{a0}'),
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                "mdash" => Some('—'),
                "ndash" => Some('–'),
                "hellip" => Some('…'),
                "lsquo" => Some('‘'),
                "rsquo" => Some('’'),
                "ldquo" => Some('“'),
                "rdquo" => Some('”'),
                "copy" => Some('©'),
                "reg" => Some('®'),
                "trade" => Some('™'),
                _ => {
                    let number = name.strip_prefix('#')?;
                    let code = match number.strip_prefix(['x', 'X']) {
                        Some(hex) => u32::from_str_radix(hex, 16).ok(),
                        None => number.parse().ok(),
                    };
                    code.and_then(char::from_u32)
                }
            }?;
            Some((character, end))
        });
        match decoded {
            Some((character, end)) => {
                out.push(character);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flatpakref_from_flathub_names_its_app() {
        let gimp = "[Flatpak Ref]\nName=org.gimp.GIMP\nBranch=stable\nTitle=org.gimp.GIMP from flathub\nIsRuntime=false\nUrl=https://dl.flathub.org/repo/\nSuggestRemoteName=flathub\nGPGKey=mQINBFlD\n";
        assert_eq!(app_of_flatpakref(gimp).as_deref(), Some("org.gimp.GIMP"));
        let elsewhere = gimp.replace("https://dl.flathub.org/repo/", "https://example.org/repo/");
        assert_eq!(app_of_flatpakref(&elsewhere), None, "another repository is not Flathub's to vouch for");
        assert_eq!(app_of_flatpakref(&gimp.replace("IsRuntime=false", "IsRuntime=true")), None);
        assert_eq!(app_of_flatpakref("Name=org.gimp.GIMP\nUrl=https://dl.flathub.org/repo/"), None, "not a flatpakref");
    }

    #[test]
    fn a_description_shows_the_characters_its_html_stands_for() {
        // As GOG writes them: padding, a rabbit by number, an ampersand.
        let gog = "<p>A&nbsp;&nbsp;&nbsp;game &amp; its comic &#x1F430; &#39;n&#39; more&hellip;</p>";
        assert_eq!(strip_html(gog), "A game & its comic 🐰 'n' more…");
        // Decoded once: what was written as "&amp;nbsp;" is the text "&nbsp;".
        assert_eq!(decode_entities("&amp;nbsp; &unknown; & ; &#xZZ;"), "&nbsp; &unknown; & ; &#xZZ;");
    }

    #[test]
    fn descriptions_lose_their_markup_and_keep_their_shape() {
        let html = "<p>A &amp; B make notes.</p><p>Features:</p><ul><li>Fast</li><li>Works &lt;offline&gt;</li></ul><p>Enjoy</p>";
        assert_eq!(strip_html(html), "A & B make notes.\n\nFeatures:\n\n•  Fast\n•  Works <offline>\n\nEnjoy");
        assert_eq!(strip_html("plain"), "plain");
        assert_eq!(strip_html("broken <p"), "broken");
        assert_eq!(strip_html(""), "");
    }

    /// An app's add-ons are listed once each, by name, and an add-on's own details
    /// are read though Flathub sends nothing where an app has lists.
    #[test]
    fn an_apps_add_ons_are_listed_and_can_be_read() {
        struct Flathubs;
        impl Http for Flathubs {
            fn get(&self, url: &str) -> crate::error::Result<String> {
                // As Flathub answered for Steam: every id twice.
                let answer = match url.rsplit_once("/api/v2/").map_or("", |(_, path)| path) {
                    "addon/com.example.Game" => {
                        r#"["com.example.Game.Tool.Zed","com.example.Game.Tool.Ay","../x","com.example.Game.Tool.Zed","com.example.Game.Tool.Ay","com.example.Game.Gone"]"#
                    }
                    "appstream/com.example.Game.Tool.Zed" => {
                        r#"{"id":"com.example.Game.Tool.Zed","name":"Zed tool","summary":"Does zed","type":"addon","extends":"com.example.Game","categories":null,"icon":null,"icons":null,"releases":[],"screenshots":null,"description":null,"developer_name":null}"#
                    }
                    "appstream/com.example.Game.Tool.Ay" => {
                        r#"{"id":"com.example.Game.Tool.Ay","name":"Ay tool","summary":"Does ay","type":"addon","extends":"com.example.Base","categories":null,"releases":null}"#
                    }
                    "appstream/com.example.Base" => {
                        r#"{"id":"com.example.Base","name":"Ay tool's game","summary":"A game"}"#
                    }
                    "addon/com.example.Plain" => "[]",
                    _ => return Err(crate::error::Error::NotFound(url.to_string())),
                };
                Ok(answer.to_string())
            }
            fn download(
                &self,
                url: &str,
                _: &std::path::Path,
                _: &mut dyn FnMut(u64, Option<u64>) -> bool,
            ) -> crate::error::Result<String> {
                Err(crate::error::Error::NotFound(url.to_string()))
            }
        }
        let root = std::env::temp_dir().join(format!("bilby-flathub-addons-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("runtime").join("com.example.Game.Tool.Zed")).unwrap();
        let flathub = Flathub::new(Arc::new(Flathubs), vec![root.clone()]);
        let found = flathub.add_ons("com.example.Game");
        let names: Vec<&str> = found.iter().map(|app| app.name.as_str()).collect();
        assert_eq!(names, ["Ay tool", "Zed tool"]);
        assert_eq!(found[1].id, AppId::new(SourceKind::Flathub, "com.example.Game.Tool.Zed"));
        // An add-on is kept among the runtimes: the one that is there is known to be.
        assert!(is_installed(std::slice::from_ref(&root), "com.example.Game.Tool.Zed"));
        assert!(!is_installed(std::slice::from_ref(&root), "com.example.Game.Tool.Ay"));
        // There to be used by its app: nothing of its own to start.
        assert!(!can_be_started(std::slice::from_ref(&root), "com.example.Game.Tool.Zed"));
        // Its own page can be made of what Flathub has for it.
        assert_eq!(flathub.summary("com.example.Game.Tool.Zed").unwrap().name, "Zed tool");
        assert_eq!(flathub.releases("com.example.Game.Tool.Zed").unwrap().len(), 1);
        assert!(flathub.add_ons("com.example.Plain").is_empty());
        assert!(flathub.add_ons("com.example.Unknown").is_empty());
        assert!(flathub.add_ons("../x").is_empty());
        // An add-on names the app it is for; one that names none, or one Flathub
        // does not have, has none.
        assert_eq!(
            flathub.add_on_to("com.example.Game.Tool.Ay").map(|app| app.name).as_deref(),
            Some("Ay tool's game")
        );
        assert!(flathub.add_on_to("com.example.Game.Tool.Zed").is_none());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_search_keeps_to_what_is_built_for_this_processor() {
        struct Nowhere;
        impl Http for Nowhere {
            fn get(&self, url: &str) -> crate::error::Result<String> {
                Err(crate::error::Error::NotFound(url.to_string()))
            }
            fn download(
                &self,
                url: &str,
                _: &std::path::Path,
                _: &mut dyn FnMut(u64, Option<u64>) -> bool,
            ) -> crate::error::Result<String> {
                Err(crate::error::Error::NotFound(url.to_string()))
            }
        }
        // As Flathub answered a search for "spotify": its own client is x86_64 only.
        let answer = r#"{"hits": [
            {"app_id": "com.spotify.Client", "name": "Spotify", "arches": ["x86_64"]},
            {"app_id": "io.github.hrkfdn.ncspot", "name": "ncspot", "arches": ["aarch64", "x86_64"]},
            {"app_id": "org.example.Old", "name": "Old"}]}"#;
        let names = |arch| {
            let found: SearchResponse = serde_json::from_str(answer).unwrap();
            let flathub = Flathub::new(Arc::new(Nowhere), Vec::new()).for_arch(arch);
            flathub.summaries_of(found.hits).into_iter().map(|app| app.name).collect::<Vec<_>>()
        };
        use crate::platform::Arch;
        assert_eq!(
            names(Arch::Aarch64),
            ["ncspot", "Old"],
            "not built for arm64: left out (and one that does not say, kept)"
        );
        assert_eq!(names(Arch::X86_64), ["Spotify", "ncspot", "Old"]);
    }

    #[test]
    fn processors_are_only_narrowed_when_flathub_names_exactly_one() {
        assert_eq!(arch_for(&["x86_64".into()]), TargetArch::One(crate::platform::Arch::X86_64));
        assert_eq!(arch_for(&["x86_64".into(), "aarch64".into()]), TargetArch::Any);
        assert_eq!(arch_for(&[]), TargetArch::Any);
    }

    #[test]
    fn pictures_come_only_from_flathubs_own_host() {
        assert!(own_media(Some("https://dl.flathub.org/media/a/icon.png".into())).is_some());
        assert!(own_media(Some("https://evil.example/icon.png".into())).is_none());
        assert!(own_media(Some("http://dl.flathub.org/a.png".into())).is_none());
        assert!(own_media(None).is_none());
    }
}
