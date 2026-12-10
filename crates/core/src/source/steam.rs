//! Steam, through the storefront's public JSON.
//!
//! * `GET https://store.steampowered.com/api/storesearch/?term=...`
//! * `GET https://store.steampowered.com/api/appdetails?appids=...`
//!
//! The store does not install anything from Steam itself. It hands over to the Steam
//! app with Steam's own links (`steam://install/620`, `steam://rungameid/620`), and
//! Steam does the rest: signing in, payment, downloading, running. What is installed is
//! read from the files Steam keeps beside its library.

use super::Source;
use crate::asset::{AssetInfo, Format, TargetArch, TargetOs};
use crate::error::{Error, Result};
use crate::http::{url_encode, Http};
use crate::model::{AppId, AppSummary, Asset, Controls, Discount, Rating, Release, SourceKind, Video};
use crate::platform::{FormFactor, Os, Platform};
use serde::Deserialize;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const STEAM_API: &str = "https://store.steampowered.com/api";

/// A language of Crumpet Store's (`de`) as Steam names it (`german`): `None` for one Steam
/// has nothing in. \[Each asked of the real service on 2026-12-05; it has none in
/// Arabic or Hindi.\]
pub fn language_name(code: &str) -> Option<&'static str> {
    Some(match code {
        "en" => "english",   // (not shown)
        "es" => "spanish",   // (not shown)
        "fr" => "french",    // (not shown)
        "de" => "german",    // (not shown)
        "pt" => "brazilian", // (not shown)
        "it" => "italian",   // (not shown)
        "ru" => "russian",   // (not shown)
        "zh" => "schinese",  // (not shown)
        "ja" => "japanese",  // (not shown)
        "ko" => "koreana",   // (not shown)
        _ => return None,
    })
}

pub struct Steam {
    http: Arc<dyn Http>,
    api: String,
    /// Where Steam answers questions about many apps at once.
    browse: String,
    protondb: String,
    store: String,
    /// Whose prices to ask for.
    country: String,
    /// Family mode is on with an age: a game's rating is then looked for harder, and
    /// one that cannot be learnt is not shown. Shared with the catalog, which sets it.
    ages_matter: std::sync::Arc<std::sync::atomic::AtomicBool>,
    os: Os,
    /// This machine's processor: Steam's games are built for x86 processors.
    arch: crate::platform::Arch,
    /// Steam's `steamapps` folders on this machine.
    libraries: Vec<PathBuf>,
    /// Whether the Steam app is there to hand over to.
    present: bool,
}

/// The folders the Steam app itself may live in, for the person running the store:
/// those of them that are Steam's.
pub fn roots(os: Os) -> Vec<PathBuf> {
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from);
    let mut roots: Vec<PathBuf> = match (os, home) {
        (Os::Linux, Some(home)) => vec![
            home.join(".local/share/Steam"),
            home.join(".steam/steam"),
            // Steam installed as a Flatpak.
            home.join(".var/app/com.valvesoftware.Steam/.local/share/Steam"),
        ],
        (Os::MacOs, Some(home)) => vec![home.join("Library/Application Support/Steam")],
        (Os::Windows, _) => {
            vec![PathBuf::from(r"C:\Program Files (x86)\Steam"), PathBuf::from(r"C:\Program Files\Steam")]
        }
        _ => Vec::new(),
    };
    // Only where Steam keeps games. The folder alone is not Steam: Proton, fetched to
    // run a Windows program, puts its files in a folder of the same name.
    roots.retain(|root| root.join("steamapps").is_dir()); // (not shown)
    roots
}

/// Where Steam keeps its library, for the person running the store.
pub fn default_libraries(os: Os) -> Vec<PathBuf> {
    let mut libraries: Vec<PathBuf> = Vec::new();
    for root in &roots(os) {
        libraries.push(root.join("steamapps"));
        // Games on other drives: each is a "path" line in this file.
        let listed = std::fs::read_to_string(root.join("steamapps").join("libraryfolders.vdf")).unwrap_or_default();
        libraries.extend(other_libraries(&listed));
    }
    libraries.dedup();
    libraries
}

/// The `"path"  "D:\\Games"` lines of Steam's list of library folders.
fn other_libraries(vdf: &str) -> Vec<PathBuf> {
    vdf.lines()
        .filter_map(|line| {
            let mut quoted = line.split('"').skip(1).step_by(2);
            (quoted.next()? == "path").then(|| quoted.next())?
        })
        .map(|path| PathBuf::from(path.replace("\\\\", "\\")).join("steamapps"))
        .collect()
}

/// Steam writes `appmanifest_<id>.acf` for everything it has installed.
pub fn is_installed(libraries: &[PathBuf], id: &str) -> bool {
    crate::model::valid_key(SourceKind::Steam, id)
        && libraries.iter().any(|library| library.join(format!("appmanifest_{id}.acf")).is_file())
}

/// Everything Steam has installed: its number at Steam and its name, read from the
/// files Steam keeps beside its library. Steam's own tools and runtimes are left out.
pub fn installed_games(libraries: &[PathBuf]) -> Vec<(String, String)> {
    let quoted = |text: &str, key: &str| -> Option<String> {
        text.lines().find_map(|line| {
            let mut parts = line.split('"').skip(1).step_by(2);
            (parts.next()? == key).then(|| parts.next().map(str::to_string))?
        })
    };
    let mut games: Vec<(String, String)> = Vec::new();
    for library in libraries {
        let Ok(entries) = std::fs::read_dir(library) else { continue };
        for entry in entries.flatten() {
            let file = entry.file_name().to_string_lossy().to_string();
            let Some(id) = file.strip_prefix("appmanifest_").and_then(|rest| rest.strip_suffix(".acf")) else {
                continue;
            };
            if !crate::model::valid_key(SourceKind::Steam, id) || games.iter().any(|(seen, _)| seen == id) {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(entry.path()) else { continue };
            let Some(name) = quoted(&text, "name").filter(|n| !n.is_empty()) else { continue };
            let lower = name.to_lowercase();
            // Names of Steam's own tools, not of games.
            let tools = ["steam linux runtime", "proton ", "steamworks common"]; // (not shown)
            if tools.iter().any(|tool| lower.starts_with(tool)) {
                continue;
            }
            games.push((id.to_string(), name));
        }
    }
    games.sort_by_key(|(_, name)| name.to_lowercase());
    games
}

impl Steam {
    pub fn new(http: Arc<dyn Http>, platform: &Platform) -> Steam {
        let libraries = default_libraries(platform.os);
        // A library folder means Steam is installed, however it was installed.
        let present = !libraries.is_empty();
        Steam::with_api(http, STEAM_API, platform, libraries, present)
    }

    pub fn with_api(
        http: Arc<dyn Http>,
        api: &str,
        platform: &Platform,
        libraries: Vec<PathBuf>,
        present: bool,
    ) -> Steam {
        let api = api.trim_end_matches('/').to_string();
        // The lookup of descriptors lives on another of Steam's addresses.
        let browse =
            if api == STEAM_API { "https://api.steampowered.com".to_string() } else { format!("{api}/browse") };
        // What players report about Windows games on Linux is kept by ProtonDB.
        let protondb =
            if api == STEAM_API { "https://www.protondb.com/api/v1".to_string() } else { format!("{api}/protondb") };
        // What Valve found when it tested a game on SteamOS is on the store's own address.
        let store =
            if api == STEAM_API { "https://store.steampowered.com".to_string() } else { format!("{api}/store") };
        Steam {
            http,
            api,
            browse,
            protondb,
            store,
            country: "US".to_string(),
            ages_matter: Default::default(),
            os: platform.os,
            arch: platform.arch,
            libraries,
            present,
        }
    }

    /// Ask for the prices of this country (two letters, as in `CA`); anything that is
    /// not a country code leaves it as it was.
    pub fn in_country(mut self, code: &str) -> Self {
        if let Some(country) = crate::region::country(code) {
            self.country = country;
        }
        self
    }

    /// Share the catalog's word on whether ages matter (see `ages_matter`).
    pub fn rating_for(mut self, ages_matter: std::sync::Arc<std::sync::atomic::AtomicBool>) -> Self {
        self.ages_matter = ages_matter;
        self
    }

    /// What Steam says of each of these apps' age: whether it is for adults only, and
    /// the youngest age its rating in the person's country is for. One request for the
    /// lot; if it fails, nothing is marked, and each is still checked when its page is
    /// opened. [Run against Steam with GB, US, DE, AU and BR on 2026-12-03.]
    fn rated_among(&self, ids: &[u64]) -> std::collections::HashMap<u64, Rated> {
        if ids.is_empty() {
            return Default::default();
        }
        let ages_matter = self.ages_matter.load(std::sync::atomic::Ordering::Relaxed);
        // The country decides whose rating it is (PEGI, ESRB, USK...).
        let country: String = self.country.chars().filter(char::is_ascii_alphabetic).take(2).collect();
        let Some(mut rated) = self.rated_in(ids, &country) else {
            // Steam did not say. Where Family mode goes by age, what cannot be
            // vouched for is taken to be for adults, not waved through.
            return match ages_matter {
                true => ids.iter().map(|id| (*id, Rated { adult: false, age: Some(18) })).collect(),
                false => Default::default(),
            };
        };
        // Many games have no rating in many countries; Germany's are required by law,
        // so where ages matter, the ones left over are asked for there. [Checked
        // 2026-12-03: of eight well-known games the US rated four and Germany all.]
        if ages_matter && !country.eq_ignore_ascii_case(FALLBACK_RATINGS) {
            let unrated: Vec<u64> =
                ids.iter().copied().filter(|id| rated.get(id).is_none_or(|r| r.age.is_none())).collect();
            if !unrated.is_empty() {
                match self.rated_in(&unrated, FALLBACK_RATINGS) {
                    Some(elsewhere) => {
                        for (id, there) in elsewhere {
                            rated.entry(id).or_default().age = there.age;
                        }
                    }
                    // No answer there either: not vouched for, as above.
                    None => {
                        for id in unrated {
                            rated.entry(id).or_default().age = Some(18);
                        }
                    }
                }
            }
        }
        rated
    }

    /// The same, as one country rates them. `None` where Steam gave no answer.
    fn rated_in(&self, ids: &[u64], country: &str) -> Option<std::collections::HashMap<u64, Rated>> {
        #[derive(Deserialize, Default)]
        #[serde(default)]
        struct Items {
            #[serde(deserialize_with = "super::each")]
            store_items: Vec<Item>,
        }
        #[derive(Deserialize, Default)]
        #[serde(default)]
        struct Item {
            appid: u64,
            content_descriptorids: Vec<u32>,
            game_rating: Option<GameRating>,
        }
        // (Each field on its own: one odd value must not lose the rating beside it.)
        #[derive(Deserialize, Default)]
        #[serde(default)]
        struct GameRating {
            rating: Option<serde_json::Value>,
            agency: Option<serde_json::Value>,
            required_age: Option<serde_json::Value>,
        }
        #[derive(Deserialize)]
        struct Answer {
            response: Items,
        }
        let wanted: Vec<String> = ids.iter().map(|id| format!("{{\"appid\":{id}}}")).collect();
        let input = format!(
            "{{\"ids\":[{}],\"context\":{{\"language\":\"english\",\"country_code\":\"{}\"}},\"data_request\":{{\"include_basic_info\":true,\"include_ratings\":true}}}}",
            wanted.join(","),
            country.to_ascii_uppercase()
        );
        let url = format!("{}/IStoreBrowseService/GetItems/v1?input_json={}", self.browse, url_encode(&input));
        let text = self.http.get(&url).ok()?;
        let answer = serde_json::from_str::<Answer>(&text).ok()?;
        let number = |value: &Option<serde_json::Value>| value.as_ref().and_then(serde_json::Value::as_u64);
        Some(
            answer
                .response
                .store_items
                .into_iter()
                .map(|item| {
                    let rating = item.game_rating.unwrap_or_default();
                    let agency = number(&rating.agency).unwrap_or(0) as u32;
                    let rated = rating
                        .rating
                        .as_ref()
                        .and_then(serde_json::Value::as_str)
                        .and_then(|said| crate::parental::age_of_rating(agency, said));
                    let required = number(&rating.required_age).filter(|age| *age > 0).map(|age| age.min(18) as u8);
                    (item.appid, Rated { adult: adult_only(&item.content_descriptorids), age: rated.max(required) })
                })
                .collect(),
        )
    }

    /// Mark an app as Steam rates it, where it does.
    fn mark_rated(app: &mut AppSummary, id: u64, rated: &std::collections::HashMap<u64, Rated>) {
        if let Some(rated) = rated.get(&id) {
            app.adult = rated.adult;
            app.min_age = rated.age;
        }
    }

    fn details(&self, key: &str) -> Result<Details> {
        if !crate::model::valid_key(SourceKind::Steam, key) {
            return Err(Error::NotFound(format!("\"{key}\" is not a Steam app number")));
        }
        let text = self.http.get(&format!("{}/appdetails?appids={key}&l=english&cc={}", self.api, self.country))?;
        let mut answer: std::collections::HashMap<String, Envelope> = serde_json::from_str(&text)?;
        answer
            .remove(key)
            .filter(|envelope| envelope.success)
            .and_then(|envelope| envelope.data)
            .ok_or_else(|| Error::NotFound(format!("Steam has nothing under number {key}.")))
    }

    /// How well a Windows game runs on Linux through Proton, as players report it at
    /// ProtonDB (`GET /reports/summaries/<id>.json`: a tier, and how many reports it
    /// rests on). One sentence for the page, or nothing when ProtonDB has too little
    /// to say or cannot be reached: the page then says only that Proton is used.
    /// ProtonDB does not document this for others; it is read loosely and never needed.
    fn on_linux(&self, id: u64) -> Option<[String; 2]> {
        #[derive(serde::Deserialize)]
        struct Reports {
            #[serde(default)]
            tier: String,
            #[serde(default)]
            total: u64,
        }
        let text = self.http.get(&format!("{}/reports/summaries/{id}.json", self.protondb)).ok()?;
        let reports: Reports = serde_json::from_str(&text).ok()?;
        let verdict = match reports.tier.as_str() {
            "native" | "platinum" => PROTON[0],
            "gold" => PROTON[1],
            "silver" => PROTON[2],
            "bronze" => PROTON[3],
            "borked" => PROTON[4],
            _ => return None,
        };
        (reports.total >= 5).then(|| [verdict.to_string(), format!("{}{REPORTED}", reports.total)])
    }

    /// What Valve found when it tested the game on SteamOS, its own Linux: that it
    /// works, that its anti-cheat refuses Linux, or that it does not work. Valve's word
    /// comes before players' (`advice::runs_line`): it is a test, made by those who make
    /// Proton. Nothing when Valve has not tested it or cannot be reached.
    /// (`GET /saleaction/ajaxgetdeckappcompatibilityreport`: undocumented, the address
    /// Steam's own store page and other launchers read; read loosely and never needed.)
    fn by_valve(&self, id: u64) -> Option<&'static str> {
        #[derive(serde::Deserialize, Default)]
        #[serde(default)]
        struct Answer {
            results: Report,
        }
        #[derive(serde::Deserialize, Default)]
        #[serde(default)]
        struct Report {
            steamos_resolved_category: u8,
            steamos_resolved_items: Vec<Item>,
        }
        #[derive(serde::Deserialize, Default)]
        #[serde(default)]
        struct Item {
            loc_token: String,
        }
        let address = format!("{}/saleaction/ajaxgetdeckappcompatibilityreport?nAppID={id}&l=english", self.store);
        let answer: Answer = serde_json::from_str(&self.http.get(&address).ok()?).ok()?;
        let report = answer.results;
        let anticheat = report.steamos_resolved_items.iter().any(|item| item.loc_token.contains("AntiCheat")); // (not shown)
        match (report.steamos_resolved_category, anticheat) {
            (2, _) => Some(VALVE[0]),
            (1, true) => Some(VALVE[1]),
            (1, false) => Some(VALVE[2]),
            _ => None,
        }
    }

    /// Does Steam run it on this system? Windows games run on Linux through Proton.
    fn runs_here(&self, on: &Platforms) -> Option<bool> {
        match self.os {
            Os::Windows => on.windows.then_some(true),
            Os::MacOs => on.mac.then_some(true),
            // Steam's games for Linux and for Windows alike are built for x86 processors.
            // On another (arm64), only a Steam that is installed there can run them, by
            // translating them as it goes, so none is offered without one.
            Os::Linux if self.arch != crate::platform::Arch::X86_64 && !self.present => None,
            // `true` is native; `false` is "through Proton".
            Os::Linux => (on.linux || on.windows).then_some(on.linux),
            _ => None,
        }
    }

    /// An app's summary from the details Steam gave for it.
    fn summary_from(&self, key: &str, d: Details) -> Result<AppSummary> {
        let mut app = AppSummary::new(AppId::new(SourceKind::Steam, d.steam_appid.to_string()), d.name.clone());
        app.author = d.developers.first().cloned().unwrap_or_default();
        app.summary = super::flathub::strip_html(d.short_description.as_deref().unwrap_or(""));
        app.homepage = format!("https://store.steampowered.com/app/{}", d.steam_appid);
        app.popularity = d.recommendations.as_ref().map(|r| r.total).filter(|n| *n > 0);
        app.rating = self.verdict(key);
        app.price = price_text(d.price_overview.as_ref(), d.is_free);
        app.discount = discount_of(d.price_overview.as_ref());
        app.controls = controls_of(d.controller_support.as_deref());
        app.space = space_asked(&d);
        app.icon_url = own_picture(d.header_image.clone());
        app.adult = adult_only(&d.content_descriptors.ids);
        // Its age in the person's country (the page's own details give every country's).
        if let Some(rated) = self.rated_among(&[d.steam_appid]).get(&d.steam_appid) {
            app.adult |= rated.adult;
            app.min_age = rated.age;
        }
        // A game's kind, or what kind of software it is, from its genres.
        crate::categories::map::file(
            &mut app,
            d.genres.iter().map(|genre| crate::categories::map::steam(&genre.description)),
        );
        // What the person should know before pressing the button, most important first.
        let mut notices: Vec<String> = Vec::new();
        if d.release_date.as_ref().is_some_and(|r| r.coming_soon) {
            notices.push("Not released yet.".to_string());
        }
        if !self.present {
            notices.push("Steam is not installed on this device.".to_string());
        }
        if self.runs_here(&d.platforms) == Some(false) {
            notices.extend(self.by_valve(d.steam_appid).map(str::to_string));
            match self.on_linux(d.steam_appid) {
                Some(reported) => notices.extend(reported),
                None => notices.push(PROTON[5].to_string()),
            }
        }
        // An account at another company, or another launcher, that the game needs as
        // well as Steam ("EA Account", "Ubisoft Connect launcher"), as Steam says it.
        if let Some(needs) = d.ext_user_account_notice.as_deref().map(account_named).filter(|n| !n.is_empty()) {
            notices.push(format!("Steam says it also needs: {needs}."));
        }
        if !notices.is_empty() {
            app.warning = Some(notices.join(" "));
        }
        Ok(self.mark_installed(app))
    }

    fn mark_installed(&self, mut app: AppSummary) -> AppSummary {
        if is_installed(&self.libraries, &app.id.key) {
            app.installed_version = Some("installed".to_string());
        }
        app
    }
}

/// What Steam's search page says players think of each game on it: by the game's
/// number, how many in a hundred liked it and how many reviewed it. The page is made
/// for people, so this reads only the one sentence it needs ("89% of the 405,495
/// user reviews", asked for in English) and gives nothing for a game whose entry
/// does not have it. [Run against store.steampowered.com on 2026-11-29.]
fn reviewed(html: &str) -> std::collections::HashMap<u64, (u32, u32)> {
    const SENTENCE: &str = "% of the "; // (not shown)
    let mut found = std::collections::HashMap::new();
    // Each result begins with its number; what follows, up to the next, is its own.
    for entry in html.split("data-ds-appid=\"").skip(1) {
        let Some(id) = entry.split('"').next().and_then(|id| id.parse::<u64>().ok()) else { continue };
        let Some(at) = entry.find(SENTENCE) else { continue };
        let liked: String =
            entry[..at].chars().rev().take_while(char::is_ascii_digit).collect::<Vec<_>>().into_iter().rev().collect();
        let count: String = entry[at + SENTENCE.len()..]
            .chars()
            .take_while(|c| c.is_ascii_digit() || *c == ',')
            .filter(char::is_ascii_digit)
            .collect();
        if let (Ok(liked), Ok(count)) = (liked.parse::<u32>(), count.parse::<u32>()) {
            found.insert(id, (liked, count));
        }
    }
    found
}

/// Steam's tag for a kind of game (its numbers, from `tagdata/populartags`; Steam
/// filters on one tag at a time here, so each kind is its plainest tag).
fn tag_of_kind(kind: &str) -> Option<u32> {
    Some(match kind {
        "action" => 19,
        "adventure" => 21,
        "arcade" => 1773,
        "puzzle" => 1664,
        "board" => 1770,
        "rpg" => 122,
        "shooter" => 1774,
        "strategy" => 9,
        "simulation" => 599,
        "racing" => 699,
        "sports" => 701,
        "kids" => 5350,
        _ => return None,
    })
}

/// A game on a page of Steam's search: number, name, the systems it is made for, its
/// wide picture, and its tags, the weightiest first.
type ListedGame = (u64, String, Platforms, Option<String>, Vec<u32>);

/// The games on a page of Steam's search, in its order. A bundle (several numbers)
/// is left out.
fn listed_in(html: &str) -> Vec<ListedGame> {
    let mut found: Vec<ListedGame> = Vec::new();
    for entry in html.split("data-ds-appid=\"").skip(1) {
        let Some(id) = entry.split('"').next().and_then(|id| id.parse::<u64>().ok()) else { continue };
        let entry = entry.split("</a>").next().unwrap_or(entry);
        let Some(name) = entry
            .split("<span class=\"title\">")
            .nth(1)
            .and_then(|rest| rest.split('<').next())
            .map(|name| super::flathub::strip_html(name).trim().to_string())
            .filter(|name| !name.is_empty())
        else {
            continue;
        };
        let on = Platforms {
            windows: entry.contains("platform_img win"), // (not shown)
            mac: entry.contains("platform_img mac"),     // (not shown)
            linux: entry.contains("platform_img linux"), // (not shown)
        };
        // The page names one of Steam's picture hosts, as it pleases; the same picture
        // is on the one Crumpet Store takes most of Steam's pictures from (tried on
        // 2026-12-02). Any other of its own hosts is taken as it is (see
        // `own_picture`): on 2026-12-07 a list came back with a picture Crumpet Store passed
        // over.
        let picture = entry.split("<img src=\"").nth(1).and_then(|rest| rest.split('"').next()).map(|url| {
            match url.strip_prefix("https://shared.fastly.steamstatic.com/") {
                Some(path) => format!("https://shared.akamai.steamstatic.com/{path}"),
                None => url.to_string(),
            }
        });
        let tags: Vec<u32> = entry
            .split("data-ds-tagids=\"[")
            .nth(1)
            .and_then(|rest| rest.split(']').next())
            .map(|list| list.split(',').filter_map(|tag| tag.trim().parse().ok()).collect())
            .unwrap_or_default();
        if !found.iter().any(|(seen, ..)| *seen == id) {
            found.push((id, name, on, picture, tags));
        }
    }
    found
}

/// The same page inside the Steam app, for a link to one player's review of a game
/// as this store builds it (`https://steamcommunity.com/profiles/<number>/recommended/<number>/`),
/// or to one of a game's announcements:
/// someone with Steam installed is signed in there, and can answer or rate the
/// review. `None` for any other address, which is opened as it is.
pub fn in_steam(url: &str) -> Option<String> {
    let number = |text: &str| (1..=20).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_digit());
    // An announcement of a game's makers, as `news` builds its address.
    if let Some(rest) = url.strip_prefix("https://store.steampowered.com/news/app/") {
        let (game, post) = rest.split_once("/view/")?;
        return (number(game) && number(post)).then(|| format!("steam://openurl/{url}"));
    }
    let rest = url.strip_prefix("https://steamcommunity.com/profiles/")?;
    let (profile, rest) = rest.split_once("/recommended/")?;
    let game = rest.trim_end_matches('/');
    (number(profile) && number(game)).then(|| format!("steam://openurl/{url}"))
}

/// Put a game's page in Steam ahead of "Install with Steam", for a game that costs
/// money and is not known to be the person's. Asked to install a game its account
/// does not own, Steam only answers with an error; its page there is where the
/// game is bought, and says "Play" or "Install" for one that is owned after all.
/// A free game, and one known to be owned, are installed straight away as before.
pub fn lead_with_its_page(details: &mut crate::model::AppDetails, owned: bool) {
    let app = &details.summary;
    let free = app.price.as_deref() == Some("Free");
    if app.id.source != SourceKind::Steam || owned || free || app.installed_version.is_some() {
        return;
    }
    let reorder = |release: &mut crate::model::ResolvedRelease| {
        if let Some(at) = release.options.iter().position(|option| option.asset.url.starts_with("steam://store/")) {
            let page = release.options.remove(at);
            release.options.insert(0, page);
        }
    };
    details.release.iter_mut().for_each(reorder);
    details.versions.iter_mut().for_each(reorder);
}

/// What is said of a Windows game on Linux, by how well players say Steam's Proton
/// runs it: perfectly, well, with small problems, badly, not at all; and last,
/// what is said when nobody has reported on it. A page shows these as its answer
/// to "will it run here?" (see `advice::runs_here`).
pub const PROTON: [&str; 6] = [
    "Runs perfectly on Linux, players say. It is made for Windows, and Steam runs it through Proton.",
    "Runs well on Linux, players say. It is made for Windows, and Steam runs it through Proton.",
    "Runs on Linux with small problems, players say. It is made for Windows, and Steam runs it through Proton.",
    "Runs badly on Linux, players say. It is made for Windows, and Steam runs it through Proton.",
    "Does not run on Linux, players say. It is made for Windows, and Steam's Proton does not manage it.",
    "Made for Windows. On Linux, Steam runs it through Proton, which works for most games but not all.",
];

/// What Valve found when it tested a Windows game on SteamOS, its own Linux: it works;
/// its anti-cheat is not supported; it does not work. Valve's word leads the answer to
/// "will it run here?" (see `advice::runs_line`).
pub const VALVE: [&str; 3] = [
    "Valve tested it on SteamOS, its own Linux, and found that it works.",
    "Valve reports that it does not work on SteamOS or Linux because its anti-cheat is not supported.",
    "Valve tested it on SteamOS, its own Linux, and found that it does not work.",
];

/// How the count of reports those rest on is worded, after the number.
pub const REPORTED: &str = " players reported on it at ProtonDB."; // (not shown)

#[derive(Deserialize)]
struct Found {
    #[serde(default, deserialize_with = "super::each")]
    items: Vec<Hit>,
}

#[derive(Deserialize)]
struct Hit {
    #[serde(rename = "type", default)]
    kind: String,
    name: String,
    id: u64,
    price: Option<Price>,
    #[serde(default)]
    platforms: Platforms,
    tiny_image: Option<String>,
    /// A critics' score out of 100, as text; empty when there is none. (Steam also
    /// writes it as a bare number for some entries, and one entry must not cost the
    /// whole search.)
    #[serde(default, deserialize_with = "text_or_number")]
    metascore: Option<String>,
    /// "full" or "partial", when the game says it works with a controller.
    #[serde(default)]
    controller_support: Option<String>,
}

/// A value Steam writes sometimes as text and sometimes as a number, as text.
fn text_or_number<'de, D: serde::Deserializer<'de>>(to: D) -> std::result::Result<Option<String>, D::Error> {
    Ok(match Value::deserialize(to)? {
        Value::String(text) => Some(text),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    })
}

#[derive(Deserialize, Default, Clone, Copy)]
struct Platforms {
    #[serde(default)]
    windows: bool,
    #[serde(default)]
    mac: bool,
    #[serde(default)]
    linux: bool,
}

#[derive(Deserialize)]
struct Price {
    #[serde(default)]
    currency: String,
    #[serde(rename = "final", default)]
    amount: u64,
    final_formatted: Option<String>,
    /// The usual price, where this one is a sale's.
    #[serde(default)]
    initial: u64,
    #[serde(default)]
    discount_percent: u8,
    initial_formatted: Option<String>,
}

#[derive(Deserialize)]
struct Envelope {
    #[serde(default)]
    success: bool,
    data: Option<Details>,
}

#[derive(Deserialize)]
struct Details {
    name: String,
    steam_appid: u64,
    #[serde(default)]
    is_free: bool,
    short_description: Option<String>,
    /// What the game is, at length, as its page on Steam says it (HTML).
    #[serde(default)]
    about_the_game: Option<String>,
    #[serde(default)]
    developers: Vec<String>,
    #[serde(default)]
    platforms: Platforms,
    price_overview: Option<Price>,
    release_date: Option<ReleaseDate>,
    header_image: Option<String>,
    /// "full" or "partial", when the game says it works with a controller.
    #[serde(default)]
    controller_support: Option<String>,
    #[serde(default)]
    movies: Vec<Movie>,
    recommendations: Option<Recommendations>,
    /// Steam's own notes on what is in it; see [`adult_only`].
    #[serde(default)]
    content_descriptors: Descriptors,
    #[serde(default)]
    screenshots: Vec<Screenshot>,
    /// What kind of game it is, in Steam's words: "RPG", "Simulation".
    #[serde(default)]
    genres: Vec<Genre>,
    /// The numbers of what is sold to add to it.
    #[serde(default)]
    dlc: Vec<u64>,
    /// The game this is an add-on to, when it is one.
    #[serde(default)]
    fullgame: Option<FullGame>,
    /// Another account or launcher the game needs: "EA Account (Supports Linking to
    /// Steam Account)".
    #[serde(default)]
    ext_user_account_notice: Option<String>,
    /// What it needs to run, on Windows and on Linux, as HTML; Steam writes `[]`
    /// for a system it says nothing of, hence read loosely.
    #[serde(default)]
    pc_requirements: serde_json::Value,
    #[serde(default)]
    linux_requirements: serde_json::Value,
}

/// The disk space a game's requirements ask for, in bytes: their "Storage:" (or,
/// on older pages, "Hard Drive:") line, the minimum's first. The Linux version's
/// where the page has one, else Windows', which is what Proton runs.
/// [Run against store.steampowered.com for Portal 2: "8 GB available space".]
fn space_asked(d: &Details) -> Option<u64> {
    let said = |of: &serde_json::Value| -> Option<u64> {
        let html = of.get("minimum").or_else(|| of.get("recommended"))?.as_str()?;
        let rest = ["Storage:", "Hard Drive:", "Hard Disk Space:"] // (not shown)
            .iter()
            .find_map(|label| html.split_once(label).map(|(_, rest)| rest))?;
        // What follows the label, its tags left out: "8 GB available space".
        let text: String =
            rest.split("<br").next()?.split('>').map(|part| part.split('<').next().unwrap_or("")).collect();
        let mut words = text.split_whitespace();
        let number: f64 = words.next()?.replace(',', ".").parse().ok()?;
        let unit = match words.next()?.to_ascii_uppercase().as_str() {
            "MB" => 1e6,
            "GB" => 1e9,
            "TB" => 1e12,
            _ => return None,
        };
        Some((number * unit) as u64).filter(|bytes| *bytes > 0)
    };
    said(&d.linux_requirements).or_else(|| said(&d.pc_requirements))
}

/// The account a notice names, without Steam's remarks in brackets, on one short line.
fn account_named(notice: &str) -> String {
    let name = notice.split(" (").next().unwrap_or("");
    name.chars().filter(|c| !c.is_control()).take(60).collect::<String>().trim().to_string()
}

#[derive(Deserialize)]
struct FullGame {
    /// Steam writes this number in quotes.
    #[serde(default)]
    appid: Value,
    #[serde(default)]
    name: String,
}

/// How many of a game's add-ons are shown: some games sell hundreds.
const ADD_ONS: usize = 12;

#[derive(Deserialize)]
struct Genre {
    description: String,
}

#[derive(Deserialize, Default)]
struct Descriptors {
    #[serde(default)]
    ids: Vec<u32>,
}

/// Steam marks what is in a game with numbered descriptors. 3 is "adult only sexual
/// content" and 4 "gratuitous sexual content"; either makes it something for people of
/// 18 or over. The others (nudity, violence, mature themes in general) do not: they
/// cover half the catalog. [The meanings are from the SteamDatabase project's reading
/// of Steam's own definitions, not a page Valve publishes. Checked 2026-11-21 against
/// three games: Portal 2 has none, Cyberpunk 2077 has 1, 2 and 5, and an adult-only
/// title has all five.]
pub fn adult_only(descriptors: &[u32]) -> bool {
    descriptors.iter().any(|id| matches!(id, 3 | 4))
}

#[derive(Deserialize)]
struct ReleaseDate {
    #[serde(default)]
    coming_soon: bool,
    /// In words, as Steam shows it in English: "26 Feb, 2016" or "Feb 26, 2016".
    #[serde(default)]
    date: String,
}

/// The day a game came out, as `YYYY-MM-DD`, from Steam's words for it. Empty for
/// what is not a day ("Q1 2027", "Coming soon", a year alone).
fn day_of(words: &str) -> String {
    const MONTHS: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"]; // (not shown)
    let parts: Vec<String> = words.replace(',', " ").split_whitespace().map(str::to_lowercase).collect();
    let [a, b, year] = parts.as_slice() else { return String::new() };
    let month_of = |word: &str| MONTHS.iter().position(|m| word.len() >= 3 && word.starts_with(m)).map(|at| at + 1);
    let (day, month) = match (a.parse::<u32>(), month_of(b), month_of(a), b.parse::<u32>()) {
        (Ok(day), Some(month), _, _) => (day, month),
        (_, _, Some(month), Ok(day)) => (day, month),
        _ => return String::new(),
    };
    match year.parse::<u32>() {
        Ok(year) if (1980..=2100).contains(&year) && (1..=31).contains(&day) => {
            format!("{year:04}-{month:02}-{day:02}")
        }
        _ => String::new(),
    }
}

#[derive(Deserialize)]
struct Recommendations {
    #[serde(default)]
    total: u64,
}

#[derive(Deserialize)]
struct Screenshot {
    path_full: Option<String>,
}

/// "$9.99", from Steam's own wording where it gives one.
fn price_text(price: Option<&Price>, free: bool) -> Option<String> {
    match price {
        Some(p) if p.amount == 0 => Some("Free".to_string()),
        Some(p) => Some(
            p.final_formatted
                .clone()
                .filter(|t| !t.is_empty())
                .unwrap_or_else(|| crate::region::money(p.amount, &p.currency)),
        ),
        None if free => Some("Free".to_string()),
        None => None,
    }
}

/// A trailer. Steam has given these as files, and now gives them as streams.
#[derive(Deserialize)]
struct Movie {
    #[serde(default)]
    name: String,
    thumbnail: Option<String>,
    hls_h264: Option<String>,
    dash_h264: Option<String>,
    mp4: Option<Sizes>,
}

#[derive(Deserialize)]
struct Sizes {
    max: Option<String>,
}

/// Only videos Steam itself serves.
fn own_video(url: Option<String>) -> Option<String> {
    url.map(|u| u.replacen("http://", "https://", 1)).filter(|u| {
        u.strip_prefix("https://")
            .and_then(|rest| rest.split('/').next())
            .is_some_and(|host| host == "video.akamai.steamstatic.com" || host == "cdn.akamai.steamstatic.com")
    })
}

/// A game Steam says plays fully with a controller is known to work with a gamepad.
fn controls_of(support: Option<&str>) -> Controls {
    Controls { remote: false, gamepad: support == Some("full") }
}

/// What is off the price right now, where Steam says it is on sale.
fn discount_of(price: Option<&Price>) -> Option<Discount> {
    let p = price?;
    let was = p
        .initial_formatted
        .clone()
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| crate::region::money(p.initial, &p.currency));
    Discount::between(p.initial, p.amount, p.discount_percent, was)
}

/// The country whose ratings fill in where the person's own has none.
const FALLBACK_RATINGS: &str = "DE"; // (not shown)

/// Whether a game is for adults only, and the youngest age its rating is for.
#[derive(Debug, Clone, Copy, Default)]
struct Rated {
    adult: bool,
    age: Option<u8>,
}

/// One of the games Steam has on sale or has just brought out, as its front page lists them.
#[derive(Deserialize)]
struct Special {
    id: u64,
    name: String,
    /// 0 for a game; a bundle or a package of several is another number.
    #[serde(default, rename = "type")]
    kind: u8,
    #[serde(default)]
    discount_percent: u8,
    #[serde(default)]
    original_price: Option<u64>,
    #[serde(default)]
    final_price: u64,
    #[serde(default)]
    currency: String,
    #[serde(default)]
    windows_available: bool,
    #[serde(default)]
    mac_available: bool,
    #[serde(default)]
    linux_available: bool,
    header_image: Option<String>,
}

/// Only pictures Steam itself serves.
/// The opening of a long review: up to 700 letters, ending where a sentence or a
/// paragraph does when one ends in the last part of that, and not mid-word.
fn opening(whole: &str) -> String {
    let cut: String = whole.chars().take(700).collect();
    let mut ends =
        cut.char_indices().filter(|(_, c)| matches!(c, '.' | '!' | '?' | '\n')).map(|(at, c)| at + c.len_utf8());
    let kept = match ends.rfind(|at| *at >= cut.len() / 2) {
        Some(at) => &cut[..at],
        None => cut.rsplit_once(char::is_whitespace).map_or(cut.as_str(), |(before, _)| before),
    };
    format!("{} …", kept.trim_end())
}

fn own_picture(url: Option<String>) -> Option<String> {
    url.filter(|u| {
        let Some(rest) = u.strip_prefix("https://") else { return false };
        let host = rest.split(['/', '?', '#']).next().unwrap_or("");
        // One of Steam's own picture hosts, named plainly: nothing before an "@" or
        // after a ":" that could make the address lead somewhere else.
        rest.contains('/')
            && host.ends_with(".steamstatic.com")
            && host.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
    })
}

impl Steam {
    /// What players make of a game, all told. Steam asks each only whether they
    /// recommend it, so the share who do is put on the five-star scale every other
    /// store uses (nine in ten is four and a half stars), with how many answered.
    /// [Read from the same answer the written reviews come from; seen for one game.]
    fn verdict(&self, key: &str) -> Option<Rating> {
        #[derive(Deserialize)]
        struct Answer {
            query_summary: Summary,
        }
        #[derive(Deserialize)]
        struct Summary {
            #[serde(default)]
            total_positive: u32,
            #[serde(default)]
            total_negative: u32,
        }
        if !crate::model::valid_key(SourceKind::Steam, key) {
            return None;
        }
        let store = self.api.trim_end_matches("/api"); // (not shown)
        let url =
            format!("{store}/ajaxappreviews/{key}?json=1&language=all&num_per_page=0&filter=all&purchase_type=all");
        let answer: Answer = serde_json::from_str(&self.http.get(&url).ok()?).ok()?;
        let (yes, no) = (answer.query_summary.total_positive, answer.query_summary.total_negative);
        let all = yes.checked_add(no).filter(|all| *all >= 5)?;
        // No spread: "five stars" and "one star" are not what players were asked.
        let _ = no;
        Some(Rating { stars: 5.0 * yes as f32 / all as f32, count: all, spread: [0; 5] })
    }
}

impl Source for Steam {
    fn kind(&self) -> SourceKind {
        SourceKind::Steam
    }

    /// Computers, including one used as a TV. Steam has no phone store to hand over to.
    fn available_on(&self, platform: &Platform) -> bool {
        matches!(platform.os, Os::Windows | Os::MacOs | Os::Linux) && platform.form_factor != FormFactor::Mobile
    }

    fn search(&self, query: &str, limit: usize) -> Result<Vec<AppSummary>> {
        if query.trim().chars().count() < 2 {
            return Ok(Vec::new());
        }
        let url = format!("{}/storesearch/?term={}&l=english&cc={}", self.api, url_encode(query.trim()), self.country);
        let found: Found = serde_json::from_str(&self.http.get(&url)?)?;
        let hits: Vec<_> = found
            .items
            .into_iter()
            .filter(|hit| hit.kind == "app" && self.runs_here(&hit.platforms).is_some())
            .take(limit)
            .collect();
        let rated = self.rated_among(&hits.iter().map(|hit| hit.id).collect::<Vec<u64>>());
        // How many players reviewed each, and how many of them liked it: the search
        // above does not say, and without it a game a million people play would be
        // placed below one from another store that three hundred reviewed. Steam's
        // own search page says it for every result in one answer. Not needed: a
        // search without it is still a search.
        // (The store's pages are beside its services: `…/api` without the last part.)
        let page = format!(
            "{}/search/results/?term={}&infinite=1&count=25&start=0&cc={}&l=english&category1=998",
            self.api.strip_suffix("/api").unwrap_or(&self.api),
            url_encode(query.trim()),
            self.country
        );
        #[derive(Deserialize)]
        struct Page {
            #[serde(default)]
            results_html: String,
        }
        let thought: std::collections::HashMap<u64, (u32, u32)> = self
            .http
            .get(&page)
            .ok()
            .and_then(|text| serde_json::from_str::<Page>(&text).ok())
            .map(|page| reviewed(&page.results_html))
            .unwrap_or_default();
        Ok(hits
            .into_iter()
            .map(|hit| {
                let mut app = AppSummary::new(AppId::new(SourceKind::Steam, hit.id.to_string()), hit.name);
                Self::mark_rated(&mut app, hit.id, &rated);
                app.homepage = format!("https://store.steampowered.com/app/{}", hit.id);
                // A search hit's price being absent means free to play.
                app.price = price_text(hit.price.as_ref(), true);
                app.discount = discount_of(hit.price.as_ref());
                app.controls = controls_of(hit.controller_support.as_deref());
                app.icon_url = own_picture(hit.tiny_image);
                if let Some((liked, count)) = thought.get(&hit.id).copied().filter(|(_, count)| *count > 0) {
                    app.popularity = Some(u64::from(count));
                    app.rating = Some(Rating { stars: 5.0 * liked.min(100) as f32 / 100.0, count, spread: [0; 5] });
                }
                // What the search itself says about it, so its tile is not blank.
                let mut on: Vec<&str> = Vec::new();
                if hit.platforms.windows {
                    on.push("Windows");
                }
                if hit.platforms.mac {
                    on.push("macOS");
                }
                if hit.platforms.linux {
                    on.push("Linux");
                }
                let mut says = vec![format!("On Steam for {}.", on.join(", "))];
                if let Some(score) = hit.metascore.as_deref().filter(|s| !s.is_empty() && *s != "0") {
                    says.push(format!("Metascore {score}."));
                }
                match hit.controller_support.as_deref() {
                    Some("full") => says.push("Plays fully with a controller.".to_string()),
                    Some("partial") => says.push("Plays partly with a controller.".to_string()),
                    _ => {}
                }
                app.summary = says.join(" ");
                app.author = "Steam".to_string();
                self.mark_installed(app)
            })
            .collect())
    }

    /// [Run against store.steampowered.com for Cyberpunk 2077, whose three add-ons
    /// it lists, and for Phantom Liberty, which names the game it is for.]
    fn add_ons(&self, key: &str) -> Vec<AppSummary> {
        let Ok(game) = self.details(key) else { return Vec::new() };
        // Each is asked about by itself: Steam answers for one game at a time.
        game.dlc
            .iter()
            .take(ADD_ONS)
            .filter_map(|id| {
                let d = self.details(&id.to_string()).ok()?;
                let mut app = AppSummary::new(AppId::new(SourceKind::Steam, d.steam_appid.to_string()), d.name);
                app.summary = d.short_description.unwrap_or_default();
                app.price = price_text(d.price_overview.as_ref(), d.is_free);
                app.discount = discount_of(d.price_overview.as_ref());
                app.icon_url = own_picture(d.header_image);
                app.homepage = format!("https://store.steampowered.com/app/{}", d.steam_appid);
                app.categories = vec!["games"];
                Some(self.mark_installed(app))
            })
            .collect()
    }

    fn add_on_to(&self, key: &str) -> Option<AppSummary> {
        let full = self.details(key).ok()?.fullgame?;
        let id = match &full.appid {
            Value::String(text) => text.parse::<u64>().ok()?,
            other => other.as_u64()?,
        };
        (!full.name.trim().is_empty()).then(|| {
            let mut app = AppSummary::new(AppId::new(SourceKind::Steam, id.to_string()), full.name.trim().to_string());
            app.homepage = format!("https://store.steampowered.com/app/{id}");
            self.mark_installed(app)
        })
    }

    /// The game's own announcements: what its makers posted for its players, and
    /// not what the press wrote about it, which the same feed also carries.
    /// [Run against api.steampowered.com for Stardew Valley, with no key.]
    fn news(&self, key: &str) -> Vec<crate::model::News> {
        #[derive(Deserialize)]
        struct Answer {
            appnews: Feed,
        }
        #[derive(Deserialize)]
        struct Feed {
            #[serde(default)]
            newsitems: Vec<Item>,
        }
        #[derive(Deserialize)]
        struct Item {
            #[serde(default)]
            gid: String,
            #[serde(default)]
            title: String,
            #[serde(default)]
            author: String,
            #[serde(default)]
            contents: String,
            #[serde(default)]
            date: i64,
        }
        if key.is_empty() || !key.bytes().all(|b| b.is_ascii_digit()) {
            return Vec::new();
        }
        let url = format!(
            "{}/ISteamNews/GetNewsForApp/v2/?appid={key}&count=5&maxlength=700&feeds=steam_community_announcements&format=json",
            self.browse
        );
        let Some(answer) = self.http.get(&url).ok().and_then(|text| serde_json::from_str::<Answer>(&text).ok()) else {
            return Vec::new();
        };
        answer
            .appnews
            .newsitems
            .into_iter()
            .filter(|item| {
                !item.title.trim().is_empty() && item.gid.bytes().all(|b| b.is_ascii_digit()) && !item.gid.is_empty()
            })
            .map(|item| crate::model::News {
                title: item.title.trim().to_string(),
                date: crate::model::date_from_unix(item.date),
                by: item.author.trim().to_string(),
                // Written with BBCode, and now and then with HTML.
                text: crate::bbcode::plain(&super::flathub::strip_html(&item.contents)),
                link: format!("https://store.steampowered.com/news/app/{key}/view/{}", item.gid),
            })
            .collect()
    }

    fn tags(&self, key: &str) -> Vec<String> {
        self.details(key).map(|d| d.genres.into_iter().map(|genre| genre.description).collect()).unwrap_or_default()
    }

    /// Steam's own "more like this": the games its players tagged most alike. Read
    /// from the page Steam shows for it, which lists them by number; each is then
    /// asked for by that number. One that does not run here is left out.
    /// [Run against store.steampowered.com for Stardew Valley. The page is made
    /// for people, not programs, and may change: then there are simply none.]
    fn similar(&self, key: &str, limit: usize) -> Vec<AppSummary> {
        if key.is_empty() || !key.chars().all(|c| c.is_ascii_digit()) {
            return Vec::new();
        }
        let store = self.api.trim_end_matches("/api"); // (not shown)
        let Ok(page) = self.http.get(&format!("{store}/recommended/morelike/app/{key}/")) else { return Vec::new() };
        let mark = "data-ds-appid=\""; // (not shown)
        let mut ids: Vec<String> = Vec::new();
        for piece in page.split(mark).skip(1) {
            let id: String = piece.chars().take_while(char::is_ascii_digit).collect();
            if !id.is_empty() && id != key && id.len() <= 10 && !ids.contains(&id) {
                ids.push(id);
            }
            if ids.len() >= limit + 2 {
                break;
            }
        }
        // One that does not run here is left out: the details asked for once serve both.
        let found: Vec<AppSummary> = std::thread::scope(|scope| {
            let asked: Vec<_> = ids
                .iter()
                .map(|id| {
                    scope.spawn(move || {
                        let d = self.details(id).ok()?;
                        self.runs_here(&d.platforms)?;
                        self.summary_from(id, d).ok()
                    })
                })
                .collect();
            asked.into_iter().filter_map(|answer| answer.join().ok().flatten()).collect()
        });
        found.into_iter().take(limit).collect()
    }

    fn summary(&self, key: &str) -> Result<AppSummary> {
        let d = self.details(key)?;
        self.summary_from(key, d)
    }

    /// Fifty at a time: Steam answers for many games at once when asked only for
    /// prices. A free game is answered with no price, and one Steam does not know
    /// with `success: false`; an answer of `null` (as when it asks for a pause) is no
    /// answer for any. [Run against store.steampowered.com on 2026-12-06 with five
    /// numbers, one free and one unknown.]
    fn prices(&self, keys: &[String]) -> Vec<(String, Option<String>, Option<Discount>)> {
        #[derive(Deserialize)]
        struct Priced {
            success: bool,
            #[serde(default)]
            data: serde_json::Value,
        }
        let keys: Vec<&String> = keys.iter().filter(|key| crate::model::valid_key(SourceKind::Steam, key)).collect();
        let mut found = Vec::new();
        for some in keys.chunks(50) {
            let numbers = some.iter().map(|key| key.as_str()).collect::<Vec<_>>().join(",");
            let asked = format!("{}/appdetails?appids={numbers}&filters=price_overview&cc={}", self.api, self.country);
            let Ok(text) = self.http.get(&asked) else { continue };
            let Ok(answer) = serde_json::from_str::<std::collections::HashMap<String, Priced>>(&text) else { continue };
            for key in some {
                let Some(priced) = answer.get(key.as_str()).filter(|priced| priced.success) else { continue };
                let price: Option<Price> =
                    priced.data.get("price_overview").and_then(|price| serde_json::from_value(price.clone()).ok());
                found.push(((*key).clone(), price_text(price.as_ref(), false), discount_of(price.as_ref())));
            }
        }
        found
    }

    /// Many at once, from the same place Steam's ratings come from.
    fn names(&self, keys: &[String]) -> Vec<(String, String)> {
        #[derive(Deserialize, Default)]
        #[serde(default)]
        struct Items {
            #[serde(deserialize_with = "super::each")]
            store_items: Vec<Item>,
        }
        #[derive(Deserialize, Default)]
        #[serde(default)]
        struct Item {
            appid: u64,
            name: String,
        }
        #[derive(Deserialize)]
        struct Answer {
            response: Items,
        }
        let keys: Vec<&String> = keys.iter().filter(|key| crate::model::valid_key(SourceKind::Steam, key)).collect();
        let mut found = Vec::new();
        for some in keys.chunks(50) {
            let wanted: Vec<String> = some.iter().map(|key| format!("{{\"appid\":{key}}}")).collect();
            let input = format!(
                "{{\"ids\":[{}],\"context\":{{\"language\":\"english\",\"country_code\":\"{}\"}},\"data_request\":{{\"include_basic_info\":true}}}}",
                wanted.join(","),
                self.country.to_ascii_uppercase()
            );
            let url = format!("{}/IStoreBrowseService/GetItems/v1?input_json={}", self.browse, url_encode(&input));
            let Ok(answer) = self.http.get(&url).map(|text| serde_json::from_str::<Answer>(&text)) else { continue };
            for item in answer.map(|answer| answer.response.store_items).unwrap_or_default() {
                let key = item.appid.to_string();
                if some.iter().any(|asked| **asked == key) && !item.name.trim().is_empty() {
                    found.push((key, item.name));
                }
            }
        }
        found
    }

    fn lists_kind(&self, key: &str) -> bool {
        key == "games"
    }

    /// Steam's top sellers that run here, of a kind of game (by its tag) or of every
    /// kind, from its own search page. [Run against store.steampowered.com:
    /// `search/results/?tags=9&filter=topsellers` answered with 2,510 games.]
    fn browse(&self, key: &str, game: Option<&str>, limit: usize) -> Option<super::Browsed> {
        if key != "games" {
            return None;
        }
        let tag = game.map(tag_of_kind);
        if tag == Some(None) {
            return None;
        }
        let tag = tag.flatten();
        let asked = tag.map(|tag| format!("&tags={tag}")).unwrap_or_default();
        // Some do not run here, and some are only a little of the kind, so more are
        // asked for than are wanted.
        let page = format!(
            "{}/search/results/?infinite=1&count={}&start=0&cc={}&l=english&category1=998&filter=topsellers{asked}",
            self.api.strip_suffix("/api").unwrap_or(&self.api),
            (limit * 4).clamp(10, 100),
            self.country
        );
        #[derive(Deserialize)]
        struct Page {
            #[serde(default)]
            results_html: String,
        }
        let html = self.http.get(&page).ok().and_then(|text| serde_json::from_str::<Page>(&text).ok())?.results_html;
        let thought = reviewed(&html);
        // Players tag games, and a tag far down a game's list says little: Counter-Strike
        // is tagged "Strategy". A game is of the kind when the tag is among its first
        // three, as the page lists them (by weight).
        let telling = |tags: &[u32]| tag.is_none_or(|tag| tags.iter().take(3).any(|t| *t == tag));
        let listed: Vec<(u64, String, Platforms, Option<String>)> = listed_in(&html)
            .into_iter()
            .filter(|(_, _, on, _, tags)| self.runs_here(on).is_some() && telling(tags))
            .map(|(id, name, on, picture, _)| (id, name, on, picture))
            .take(limit)
            .collect();
        let rated = self.rated_among(&listed.iter().map(|(id, ..)| *id).collect::<Vec<u64>>());
        let apps: Vec<AppSummary> = listed
            .into_iter()
            .map(|(id, name, _, picture)| {
                let mut app = AppSummary::new(AppId::new(SourceKind::Steam, id.to_string()), name);
                Self::mark_rated(&mut app, id, &rated);
                app.homepage = format!("https://store.steampowered.com/app/{id}");
                app.icon_url = own_picture(picture);
                app.categories = vec!["games"];
                app.game_kind =
                    game.and_then(|kind| crate::categories::GAME_KINDS.iter().find(|k| k.key == kind)).map(|k| k.key);
                if let Some((liked, count)) = thought.get(&id).copied().filter(|(_, count)| *count > 0) {
                    app.popularity = Some(u64::from(count));
                    app.rating = Some(Rating { stars: 5.0 * liked.min(100) as f32 / 100.0, count, spread: [0; 5] });
                }
                self.mark_installed(app)
            })
            .collect();
        (!apps.is_empty()).then(|| super::Browsed { order: "Top sellers on Steam".to_string(), apps })
    }

    /// What Steam has on sale today, and its new games, that run here: from its own
    /// front page, one request for both.
    fn collections(&self, limit: usize) -> Vec<(String, Vec<AppSummary>)> {
        #[derive(Deserialize, Default)]
        #[serde(default)]
        struct Featured {
            specials: Specials,
            new_releases: Specials,
        }
        #[derive(Deserialize, Default)]
        #[serde(default)]
        struct Specials {
            #[serde(deserialize_with = "super::each")]
            items: Vec<Special>,
        }
        let url = format!("{}/featuredcategories?l=english&cc={}", self.api, self.country);
        let Ok(text) = self.http.get(&url) else { return Vec::new() };
        let Ok(featured) = serde_json::from_str::<Featured>(&text) else { return Vec::new() };
        // Games only (a bundle is another kind of thing), and only what runs here.
        let runs_here = |items: Vec<Special>| -> Vec<Special> {
            items
                .into_iter()
                .filter(|special| special.kind == 0)
                .filter(|special| {
                    let on = Platforms {
                        windows: special.windows_available,
                        mac: special.mac_available,
                        linux: special.linux_available,
                    };
                    self.runs_here(&on).is_some()
                })
                .take(limit)
                .collect()
        };
        let (on_sale, new) = (runs_here(featured.specials.items), runs_here(featured.new_releases.items));
        let ids: Vec<u64> = on_sale.iter().chain(&new).map(|special| special.id).collect();
        let rated = self.rated_among(&ids);
        let game = |special: Special, discount: Option<Discount>| {
            let mut app = AppSummary::new(AppId::new(SourceKind::Steam, special.id.to_string()), special.name);
            app.price = Some(match special.final_price {
                0 => "Free".to_string(), // (not shown)
                cost => crate::region::money(cost, &special.currency),
            });
            app.discount = discount;
            Self::mark_rated(&mut app, special.id, &rated);
            app.homepage = format!("https://store.steampowered.com/app/{}", special.id);
            app.icon_url = own_picture(special.header_image);
            app.author = "Steam".to_string(); // (not shown)
            app.categories = vec!["games"]; // (not shown)
            self.mark_installed(app)
        };
        let sale_of = |special: &Special| {
            let usual = special.original_price?;
            let was = crate::region::money(usual, &special.currency);
            Discount::between(usual, special.final_price, special.discount_percent, was)
        };
        let on_sale: Vec<AppSummary> = on_sale
            .into_iter()
            .filter_map(|special| {
                let discount = sale_of(&special)?;
                Some(game(special, Some(discount)))
            })
            .collect();
        let new: Vec<AppSummary> = new
            .into_iter()
            .map(|special| {
                let discount = sale_of(&special);
                game(special, discount)
            })
            .collect();
        [("On sale", on_sale), ("New on Steam", new)]
            .into_iter()
            .filter(|(_, apps)| !apps.is_empty())
            .map(|(title, apps)| (title.to_string(), apps))
            .collect()
    }

    fn search_hits_are_final(&self) -> Option<&'static str> {
        Some("Steam")
    }

    fn videos(&self, key: &str) -> Vec<Video> {
        let Ok(d) = self.details(key) else { return Vec::new() };
        d.movies
            .into_iter()
            .filter_map(|movie| {
                // A file plays anywhere; of the streams, HLS is the one most players read.
                let url = own_video(movie.mp4.and_then(|sizes| sizes.max))
                    .or_else(|| own_video(movie.hls_h264))
                    .or_else(|| own_video(movie.dash_h264))?;
                Some(Video { name: movie.name, thumbnail: own_picture(movie.thumbnail)?, url })
            })
            .take(4)
            .collect()
    }

    /// What people who own the game wrote of it. Steam has no stars: a review either
    /// recommends the game or does not, which is its title here.
    fn reviews(&self, key: &str) -> Vec<crate::ratings::Review> {
        self.reviews_spoken(key, "en")
    }

    fn reviews_in(&self, key: &str, language: &str) -> Vec<crate::ratings::Review> {
        crate::ratings::own_language_first(language, |code| self.reviews_spoken(key, code))
    }

    /// The game's own description, from the answer its page is already made of.
    fn about(&self, key: &str) -> Result<Option<String>> {
        let d = self.details(key)?;
        let text = super::flathub::strip_html(d.about_the_game.as_deref().unwrap_or(""));
        let text = text.trim();
        // Not the short line over again.
        let short = super::flathub::strip_html(d.short_description.as_deref().unwrap_or(""));
        Ok((text.chars().count() > short.trim().chars().count() + 40).then(|| text.to_string()))
    }

    fn pictures(&self, key: &str) -> Vec<String> {
        let Ok(d) = self.details(key) else { return Vec::new() };
        d.screenshots
            .into_iter()
            .filter_map(|s| own_picture(s.path_full))
            // The size is a query on the address; the file itself is a JPEG.
            .filter(|url| url.split('?').next().is_some_and(|path| path.ends_with(".jpg")))
            .take(crate::screenshots::MAX_PICTURES)
            .collect()
    }

    fn releases(&self, key: &str) -> Result<Vec<Release>> {
        let d = self.details(key)?;
        if self.runs_here(&d.platforms).is_none() {
            return Ok(Vec::new());
        }
        let id = d.steam_appid;
        let link = |name: &str, url: String| Asset {
            name: name.to_string(),
            size: 0,
            url,
            digest: None,
            info: Some(AssetInfo {
                format: Format::StoreApp,
                os: TargetOs::Known(self.os),
                arch: TargetArch::Unknown,
                libc: None,
                tv: false,
                debug: false,
            }),
        };
        // With Steam here, ask it to install; its store page is the second choice.
        // Without it, the page on the web says how to get Steam.
        let assets = if self.present {
            vec![
                link("Install with Steam", format!("steam://install/{id}")),
                link("Its page in Steam", format!("steam://store/{id}")),
            ]
        } else {
            vec![link("Its page on Steam's website", format!("https://store.steampowered.com/app/{id}"))]
        };
        // Steam keeps games up to date itself and publishes no version here. The
        // day is the one the game came out, not the day it last changed.
        Ok(vec![Release {
            version: String::new(),
            published: d.release_date.as_ref().map(|r| day_of(&r.date)).unwrap_or_default(),
            prerelease: false,
            downloads: None,
            notes: String::new(),
            assets,
        }])
    }
}

/// Where this device would get the Steam app itself from, among the sources it has.
pub fn steam_itself(platform: &Platform, sources: &[SourceKind]) -> Option<AppId> {
    use crate::platform::LinuxFamily;
    let has = |kind: SourceKind| sources.contains(&kind);
    let id = match platform.os {
        Os::Windows if has(SourceKind::Winget) => AppId::new(SourceKind::Winget, "Valve.Steam"),
        Os::MacOs if has(SourceKind::Homebrew) => AppId::new(SourceKind::Homebrew, "steam"),
        Os::Linux if has(SourceKind::Flathub) => AppId::new(SourceKind::Flathub, "com.valvesoftware.Steam"),
        Os::Linux if has(SourceKind::Pacman) => AppId::new(SourceKind::Pacman, "steam"),
        Os::Linux if has(SourceKind::Apt) => AppId::new(SourceKind::Apt, "steam-installer"),
        Os::Linux if has(SourceKind::Dnf) || has(SourceKind::Zypper) => {
            let suse = platform.linux.as_ref().is_some_and(|l| l.family == LinuxFamily::Suse);
            AppId::new(if suse { SourceKind::Zypper } else { SourceKind::Dnf }, "steam")
        }
        _ => return None,
    };
    Some(id)
}

/// The link that asks Steam to start something.
pub fn run_link(id: &str) -> Option<PathBuf> {
    crate::model::valid_key(SourceKind::Steam, id).then(|| Path::new(&format!("steam://rungameid/{id}")).to_path_buf())
}

impl Steam {
    /// The game's reviews written in one language (one of Crumpet Store's, by its code). None
    /// for a language Steam has no reviews in.
    fn reviews_spoken(&self, key: &str, code: &str) -> Vec<crate::ratings::Review> {
        #[derive(Deserialize)]
        struct Answer {
            #[serde(default)]
            reviews: Vec<Written>,
        }
        #[derive(Deserialize)]
        struct Written {
            #[serde(default)]
            review: String,
            #[serde(default)]
            voted_up: bool,
            #[serde(default)]
            timestamp_created: i64,
            #[serde(default)]
            author: Player,
        }
        #[derive(Deserialize, Default)]
        struct Player {
            /// Who wrote it, as Steam numbers its accounts.
            #[serde(default)]
            steamid: String,
            /// Minutes played, all told.
            #[serde(default)]
            playtime_forever: u64,
        }
        if !crate::model::valid_key(SourceKind::Steam, key) {
            return Vec::new();
        }
        // Beside the store's other answers, not under "/api".
        let store = self.api.trim_end_matches("/api"); // (not shown)

        let Some(said) = language_name(code) else { return Vec::new() };
        let url = format!("{store}/ajaxappreviews/{key}?json=1&language={said}&num_per_page=20&filter=all");
        let answer: Option<Answer> = self.http.get(&url).ok().and_then(|body| serde_json::from_str(&body).ok());
        answer
            .map(|answer| answer.reviews)
            .unwrap_or_default()
            .into_iter()
            .filter(|written| !written.review.trim().is_empty())
            .map(|written| {
                let hours = written.author.playtime_forever / 60;
                // Written with BBCode marks ([h1], [list], [spoiler]): read as plain text.
                let whole = crate::bbcode::plain(&written.review);
                let whole = whole.as_str();
                // People write at length on Steam: the opening of a long one is
                // shown, with the way to the whole of it on Steam's own page.
                let long = whole.chars().count() > 700;
                let account = &written.author.steamid;
                let numbered = !account.is_empty() && account.bytes().all(|b| b.is_ascii_digit());
                crate::ratings::Review {
                    stars: 0,
                    title: if written.voted_up { "Recommended" } else { "Not recommended" }.to_string(),
                    text: match long {
                        true => opening(whole),
                        false => whole.to_string(),
                    },
                    author: match hours {
                        0 => String::new(),
                        1 => "1 hour played".to_string(),
                        hours => format!("{hours} hours played"),
                    },
                    date: crate::model::date_from_unix(written.timestamp_created),
                    version: String::new(),
                    // Each review has a page of its own on Steam, long or short.
                    link: match numbered {
                        true => format!("https://steamcommunity.com/profiles/{account}/recommended/{key}/"),
                        false => String::new(),
                    },
                    cut: long && numbered,
                    language: code.to_string(),
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_games_size_is_the_space_its_requirements_ask_for() {
        // As Steam wrote Portal 2's, the Linux version's on a page that has one.
        let details = |pc: &str, linux: serde_json::Value| -> Details {
            serde_json::from_value(serde_json::json!({
                "name": "Game", "steam_appid": 620,
                "pc_requirements": { "minimum": pc },
                "linux_requirements": linux,
            }))
            .unwrap()
        };
        let line = |storage: &str| {
            format!("<ul><li><strong>DirectX:</strong> Version 9.0c<br></li><li><strong>{storage}</strong> 8 GB available space<br></li></ul>")
        };
        assert_eq!(space_asked(&details(&line("Storage:"), serde_json::json!([]))), Some(8_000_000_000));
        assert_eq!(space_asked(&details(&line("Hard Drive:"), serde_json::json!([]))), Some(8_000_000_000));
        let linux = serde_json::json!({ "minimum": "<li><strong>Storage:</strong> 500 MB available space<br></li>" });
        assert_eq!(space_asked(&details(&line("Storage:"), linux)), Some(500_000_000));
        assert_eq!(space_asked(&details("<li>Nothing about disks</li>", serde_json::json!([]))), None);
    }

    #[test]
    fn a_page_of_steams_search_gives_each_games_number_name_systems_picture_and_tags() {
        let html = r#"<a href="x" data-ds-appid="281990" data-ds-tagids="[9,1676,1685]" class="search_result_row">
            <div class="search_capsule"><img src="https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/281990/capsule_231x87.jpg?t=1" ></div>
            <span class="title">Stellaris &amp; more</span><span class="platform_img win"></span><span class="platform_img linux"></span></a>
            <a href="y" data-ds-appid="1,2" data-ds-tagids="[9]"><span class="title">A bundle</span></a>
            <a href="z" data-ds-appid="730" data-ds-tagids="[1663,1774,3859,9]"><span class="title">Counter-Strike 2</span><span class="platform_img win"></span></a>"#;
        let found = listed_in(html);
        assert_eq!(found.len(), 2, "the bundle is left out");
        let (id, name, on, picture, tags) = &found[0];
        assert_eq!((*id, name.as_str(), on.windows, on.mac, on.linux), (281990, "Stellaris & more", true, false, true));
        assert_eq!(
            picture.as_deref(),
            Some("https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/281990/capsule_231x87.jpg?t=1"),
            "on the host Crumpet Store takes Steam's pictures from"
        );
        assert_eq!(tags, &[9, 1676, 1685]);
        assert_eq!(found[1].4.iter().position(|t| *t == 9), Some(3), "Strategy, but far down");
        // Steam's other picture hosts are its own too; another site's is not.
        for (url, kept) in [
            ("https://cdn.cloudflare.steamstatic.com/steam/apps/1/capsule.jpg", true),
            ("https://shared.akamai.steamstatic.com/a.jpg", true),
            ("https://steamstatic.com.example.org/a.jpg", false),
            ("https://evil.example/x.steamstatic.com/a.jpg", false),
            ("https://user@x.steamstatic.com/a.jpg", false),
            ("http://cdn.akamai.steamstatic.com/a.jpg", false),
            ("https://cdn.akamai.steamstatic.com", false),
        ] {
            assert_eq!(own_picture(Some(url.into())).is_some(), kept, "{url}");
        }
        assert_eq!(tag_of_kind("strategy"), Some(9));
        assert_eq!(tag_of_kind("launchers"), None, "not a kind Steam tags");
    }

    /// Each review leads to its own page on Steam, long or short; only a long one
    /// is cut, and says so.
    #[test]
    fn a_review_leads_to_its_own_page_on_steam() {
        struct Reviews;
        impl Http for Reviews {
            fn get(&self, url: &str) -> Result<String> {
                if !url.contains("/ajaxappreviews/620?") {
                    return Err(Error::NotFound(url.to_string()));
                }
                let long = "A long one. ".repeat(100);
                Ok(format!(
                    r#"{{"reviews":[
                        {{"review":"Short and good","voted_up":true,"timestamp_created":1700000000,"author":{{"steamid":"76561198000000001","playtime_forever":600}}}},
                        {{"review":"{long}","voted_up":false,"timestamp_created":1700000000,"author":{{"steamid":"76561198000000002","playtime_forever":60}}}},
                        {{"review":"By nobody known","voted_up":true,"timestamp_created":1700000000,"author":{{"steamid":"../x"}}}}]}}"#
                ))
            }
            fn download(&self, url: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
                Err(Error::NotFound(url.to_string()))
            }
        }
        let linux = Platform::preset("linux-x64-arch").unwrap();
        let reviews = Steam::new(Arc::new(Reviews), &linux).reviews("620");
        assert_eq!(reviews.len(), 3);
        assert_eq!(reviews[0].link, "https://steamcommunity.com/profiles/76561198000000001/recommended/620/");
        assert!(!reviews[0].cut && reviews[0].text == "Short and good");
        assert_eq!(reviews[1].link, "https://steamcommunity.com/profiles/76561198000000002/recommended/620/");
        assert!(reviews[1].cut && reviews[1].text.chars().count() < 1200);
        // An account that is not a number makes no address.
        assert!(reviews[2].link.is_empty() && !reviews[2].cut);
        // Each says which language it is in: the one that was asked for.
        assert!(reviews.iter().all(|r| r.language == "en"));
        // A language Steam has no reviews in is not asked for.
        let steam = Steam::new(Arc::new(Reviews), &linux);
        assert!(steam.reviews_spoken("620", "hi").is_empty());
        // Someone who reads Hindi gets the English ones.
        assert_eq!(steam.reviews_in("620", "hi").len(), 3);
    }

    #[test]
    fn steams_front_page_gives_its_sale_and_its_new_games_that_run_here() {
        struct Front;
        impl Http for Front {
            fn get(&self, url: &str) -> Result<String> {
                let item = |id: u64, name: &str, kind: u8, usual: u64, now: u64, linux: bool| {
                    format!(
                        r#"{{"id":{id},"type":{kind},"name":"{name}","discounted":{},"discount_percent":0,"original_price":{usual},"final_price":{now},"currency":"USD","windows_available":true,"mac_available":false,"linux_available":{linux},"header_image":"https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/{id}/header.jpg"}}"#,
                        now < usual
                    )
                };
                if url.contains("featuredcategories") {
                    return Ok(format!(
                        r#"{{"specials":{{"id":"cat_specials","name":"Specials","items":[{},{}]}},
                            "new_releases":{{"id":"cat_newreleases","name":"New Releases","items":[{},{},{},{}]}},
                            "top_sellers":{{"items":[]}},"genres":{{"items":[]}}}}"#,
                        item(10, "Sale Game", 0, 1999, 999, true),
                        item(11, "Full Price", 0, 1999, 1999, true),
                        item(20, "Brand New", 0, 5999, 5999, true),
                        item(21, "New And Cheaper", 0, 499, 399, true),
                        item(22, "A Bundle", 2, 9406, 7655, true),
                        item(23, "Free New", 0, 0, 0, true),
                    ));
                }
                Err(Error::NotFound(url.to_string()))
            }
            fn download(&self, url: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
                Err(Error::NotFound(url.to_string()))
            }
        }
        let linux = Platform::preset("linux-x64-arch").unwrap();
        let steam = Steam::with_api(Arc::new(Front), STEAM_API, &linux, Vec::new(), false);
        let lists = steam.collections(10);
        let names = |title: &str| -> Vec<String> {
            lists
                .iter()
                .find(|(t, _)| t == title)
                .map(|(_, apps)| apps.iter().map(|a| a.name.clone()).collect())
                .unwrap_or_default()
        };
        assert_eq!(names("On sale"), ["Sale Game"], "only what is cheaper than usual");
        assert_eq!(names("New on Steam"), ["Brand New", "New And Cheaper", "Free New"], "games, not a bundle");
        let new = &lists[1].1;
        assert_eq!(new[0].price.as_deref(), Some("$59.99"));
        assert!(new[0].discount.is_none() && new[1].discount.is_some(), "a new game on sale says so");
        assert_eq!(new[2].price.as_deref(), Some("Free"));
        assert_eq!(new[0].id.to_string(), "steam:20");
    }

    #[test]
    fn a_games_age_is_its_rating_in_the_persons_country() {
        struct Ratings;
        impl Http for Ratings {
            fn get(&self, url: &str) -> Result<String> {
                // As Steam answered for the UK and the US, shortened.
                let uk = url.contains("%22GB%22");
                if !url.contains("GetItems") || !url.contains("include_ratings") || url.contains("%22XX%22") {
                    return Err(Error::NotFound(url.to_string()));
                }
                if url.contains("%22DE%22") {
                    return Ok(r#"{"response":{"store_items":[{"appid":1145360,"game_rating":{"rating":"12","agency":4,"required_age":"0"}}]}}"#.to_string());
                }
                Ok(if uk {
                    r#"{"response":{"store_items":[
                        {"appid":1174180,"content_descriptorids":[5],"game_rating":{"rating":"18","agency":2,"required_age":0}},
                        {"appid":413150,"game_rating":{"rating":"12","agency":2,"required_age":0}},
                        {"appid":1145360},
                        {"appid":99,"content_descriptorids":[3,4]}]}}"#
                } else {
                    r#"{"response":{"store_items":[
                        {"appid":1174180,"content_descriptorids":[5],"game_rating":{"rating":"m","agency":1,"required_age":17}},
                        {"appid":413150,"game_rating":{"rating":"e10","agency":1,"required_age":0}}]}}"#
                }
                .to_string())
            }
            fn download(&self, url: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
                Err(Error::NotFound(url.to_string()))
            }
        }
        let linux = Platform::preset("linux-x64-arch").unwrap();
        let mut steam = Steam::with_api(Arc::new(Ratings), STEAM_API, &linux, Vec::new(), false);
        steam.country = "gb".to_string();
        let uk = steam.rated_among(&[1174180, 413150, 1145360, 99]);
        assert_eq!(uk[&1174180].age, Some(18));
        assert_eq!(uk[&413150].age, Some(12));
        assert_eq!(uk[&1145360].age, None, "no rating given");
        assert!(uk[&99].adult && !uk[&413150].adult);
        steam.country = "US".to_string();
        let us = steam.rated_among(&[1174180, 413150]);
        assert_eq!((us[&1174180].age, us[&413150].age), (Some(17), Some(10)), "the ESRB's M and E10+");
        // Where Family mode goes by age: a game its own country does not rate is asked
        // about in Germany, and when Steam does not answer at all, nothing is waved through.
        steam.ages_matter.store(true, std::sync::atomic::Ordering::Relaxed);
        steam.country = "gb".to_string();
        assert_eq!(steam.rated_among(&[1174180, 413150, 1145360, 99])[&1145360].age, Some(12), "Germany's USK 12");
        steam.country = "xx".to_string();
        assert_eq!(steam.rated_among(&[5])[&5].age, Some(18), "no answer: taken to be for adults");
    }

    #[test]
    fn many_names_are_asked_for_at_once() {
        struct Names;
        impl Http for Names {
            fn get(&self, url: &str) -> Result<String> {
                if !url.contains("GetItems") || !url.contains("include_basic_info") {
                    return Err(Error::NotFound(url.to_string()));
                }
                // As Steam answered for Portal 2 and Team Fortress 2, shortened; and
                // with one it did not ask about, and one with no name.
                Ok(r#"{"response":{"store_items":[{"appid":620,"name":"Portal 2"},{"appid":440,"name":"Team Fortress 2"},
                    {"appid":1,"name":"Not asked"},{"appid":10,"success":2}]}}"#
                    .to_string())
            }
            fn download(&self, url: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
                Err(Error::NotFound(url.to_string()))
            }
        }
        let linux = Platform::preset("linux-x64-arch").unwrap();
        let steam = Steam::with_api(Arc::new(Names), STEAM_API, &linux, Vec::new(), false);
        let asked: Vec<String> = ["620", "440", "10", "not a number"].map(String::from).to_vec();
        assert_eq!(
            steam.names(&asked),
            [("620".to_string(), "Portal 2".to_string()), ("440".to_string(), "Team Fortress 2".to_string())]
        );
    }

    #[test]
    fn on_an_arm_computer_a_game_runs_only_through_a_steam_installed_there() {
        struct Nowhere;
        impl Http for Nowhere {
            fn get(&self, url: &str) -> Result<String> {
                Err(Error::NotFound(url.to_string()))
            }
            fn download(&self, url: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
                Err(Error::NotFound(url.to_string()))
            }
        }
        let arm = Platform::preset("linux-arm64-debian").unwrap();
        let both = Platforms { windows: true, mac: false, linux: true };
        let without = Steam::with_api(Arc::new(Nowhere), STEAM_API, &arm, Vec::new(), false);
        assert_eq!(without.runs_here(&both), None, "its games are built for x86: none is offered");
        let with = Steam::with_api(Arc::new(Nowhere), STEAM_API, &arm, Vec::new(), true);
        assert_eq!(with.runs_here(&both), Some(true), "Steam on the machine runs them");
        let x86 = Platform::preset("linux-x64-arch").unwrap();
        let usual = Steam::with_api(Arc::new(Nowhere), STEAM_API, &x86, Vec::new(), false);
        assert_eq!(
            usual.runs_here(&Platforms { windows: true, mac: false, linux: false }),
            Some(false),
            "through Proton"
        );
    }

    #[test]
    fn a_search_answer_with_a_number_where_text_was_expected_is_still_read() {
        let found: Found = serde_json::from_str(
            r#"{"total":2,"items":[
              {"type":"app","name":"A","id":1,"metascore":"86","platforms":{"windows":true}},
              {"type":"sub","name":"B","id":2,"metascore":0,"platforms":{"windows":true}}]}"#,
        )
        .unwrap();
        let scores: Vec<Option<String>> = found.items.into_iter().map(|hit| hit.metascore).collect();
        assert_eq!(scores, [Some("86".to_string()), Some("0".to_string())]);
    }

    #[test]
    fn what_players_think_is_read_from_steams_search_page() {
        let page = r#"<a href="https://store.steampowered.com/app/1091500/" data-ds-appid="1091500" class="search_result_row">
            <span class="title">Cyberpunk 2077</span>
            <span class="search_review_summary positive" data-tooltip-html="Very Positive&lt;br&gt;89% of the 405,495 user reviews for this game are positive."></span></a>
          <a data-ds-appid="3014650" class="search_result_row"><span class="title">Not reviewed yet</span></a>
          <a data-ds-appid="447530" class="search_result_row"><span class="title">99% of the fun</span>
            <span data-tooltip-html="Overwhelmingly Positive&lt;br&gt;96% of the 12,115 user reviews"></span></a>
          <a data-ds-appid="1,2" class="search_result_row"><span data-tooltip-html="50% of the 10 user reviews"></span></a>"#;
        let thought = reviewed(page);
        assert_eq!(thought.get(&1091500), Some(&(89, 405_495)));
        assert_eq!(thought.get(&3014650), None);
        // A title that happens to read like the sentence gives no count, and is not one.
        assert_eq!(thought.get(&447530), None);
        assert_eq!(thought.len(), 1, "a bundle of several numbers is not a game");
    }

    #[test]
    fn a_long_review_is_cut_where_a_sentence_ends() {
        let long = format!("{} The end is far off. {}", "Good game.".repeat(60), "word ".repeat(40));
        let cut = opening(&long);
        assert!(cut.ends_with(". …"), "{cut}");
        assert!(cut.chars().count() <= 702);
        // Without a sentence to end on, it ends between two words.
        let cut = opening(&"word ".repeat(300));
        assert!(cut.ends_with("word …"), "{cut}");
    }

    #[test]
    fn library_folders_on_other_drives_are_read() {
        let vdf = "\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"/home/me/.local/share/Steam\"\n\t\t\"label\"\t\t\"\"\n\t}\n\t\"1\"\n\t{\n\t\t\"path\"\t\t\"D:\\\\Games\"\n\t}\n}\n";
        assert_eq!(
            other_libraries(vdf),
            [PathBuf::from("/home/me/.local/share/Steam/steamapps"), PathBuf::from("D:\\Games").join("steamapps")]
        );
        assert!(other_libraries("").is_empty());
    }

    #[test]
    fn installed_is_what_steam_has_a_manifest_for() {
        let root = std::env::temp_dir().join(format!("bilby-steam-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("appmanifest_620.acf"), "\"AppState\"{}").unwrap();
        assert!(is_installed(std::slice::from_ref(&root), "620"));
        assert!(!is_installed(std::slice::from_ref(&root), "400"));
        assert!(!is_installed(&[root], "../620"), "only numbers are looked up");
        assert_eq!(run_link("620").unwrap().to_str(), Some("steam://rungameid/620"));
        assert_eq!(run_link("620; rm"), None);
    }

    #[test]
    fn trailers_are_read_whichever_way_steam_gives_them() {
        // As now: streams. A file, as before, is preferred where there is one.
        let stream: Movie = serde_json::from_str(
            r#"{"name":"Launch","thumbnail":"https://shared.akamai.steamstatic.com/a/movie_600x337.jpg?t=1",
                "hls_h264":"https://video.akamai.steamstatic.com/store_trailers/1/hls_264_master.m3u8?t=1",
                "dash_h264":"https://video.akamai.steamstatic.com/store_trailers/1/dash_h264.mpd?t=1"}"#,
        )
        .unwrap();
        assert_eq!(
            own_video(stream.hls_h264).as_deref(),
            Some("https://video.akamai.steamstatic.com/store_trailers/1/hls_264_master.m3u8?t=1")
        );
        let file: Movie = serde_json::from_str(
            r#"{"name":"Old","thumbnail":"x","mp4":{"480":"a","max":"http://cdn.akamai.steamstatic.com/steam/apps/1/movie_max.mp4"}}"#,
        )
        .unwrap();
        assert_eq!(
            own_video(file.mp4.and_then(|sizes| sizes.max)).as_deref(),
            Some("https://cdn.akamai.steamstatic.com/steam/apps/1/movie_max.mp4"),
            "asked for safely"
        );
        // Nothing from anywhere else is handed to a player.
        assert_eq!(own_video(Some("https://video.akamai.steamstatic.com.evil.example/x.m3u8".into())), None);
        assert_eq!(own_video(Some("file:///etc/passwd".into())), None);
        assert!(
            controls_of(Some("full")).gamepad && !controls_of(Some("partial")).gamepad && !controls_of(None).gamepad
        );
    }

    #[test]
    fn a_players_review_opens_inside_steam_and_nothing_else_does() {
        let review = "https://steamcommunity.com/profiles/76561198000000001/recommended/413150/";
        assert_eq!(in_steam(review), Some(format!("steam://openurl/{review}")));
        let post = "https://store.steampowered.com/news/app/413150/view/1849827110433709";
        assert_eq!(in_steam(post), Some(format!("steam://openurl/{post}")));
        for other in [
            "https://steamcommunity.com/profiles/someone/recommended/413150/",
            "https://steamcommunity.com/profiles/7656/recommended/413150/../x",
            "https://example.com/profiles/7656/recommended/413150/",
            "https://store.steampowered.com/app/413150",
        ] {
            assert_eq!(in_steam(other), None, "{other}");
        }
    }

    #[test]
    fn a_game_that_costs_money_and_is_not_owned_leads_with_its_page_in_steam() {
        use crate::model::{AppDetails, AppId, AppSummary, Asset, InstallOption, ResolvedRelease};
        let option = |url: &str| {
            let info = crate::asset::AssetInfo {
                format: Format::StoreApp,
                os: TargetOs::Known(Os::Linux),
                arch: TargetArch::Unknown,
                libc: None,
                tv: false,
                debug: false,
            };
            let asset =
                Asset { name: url.to_string(), size: 0, url: url.to_string(), digest: None, info: Some(info.clone()) };
            let platform = crate::platform::Platform::preset("linux-x64-arch").unwrap();
            let plan = crate::install::plan(&asset, &info, &platform);
            let verdict = crate::compat::evaluate(&info, &platform);
            InstallOption { asset, info, verdict, plan }
        };
        let game = |price: Option<&str>| {
            let mut summary = AppSummary::new(AppId::parse("steam:413150").unwrap(), "Stardew Valley");
            summary.price = price.map(str::to_string);
            let release = ResolvedRelease {
                version: String::new(),
                published: String::new(),
                prerelease: false,
                notes: String::new(),
                options: vec![option("steam://install/413150"), option("steam://store/413150")],
                hidden: Vec::new(),
            };
            AppDetails {
                summary,
                release: Some(release.clone()),
                unavailable_reason: None,
                versions: vec![release],
                history: Vec::new(),
            }
        };
        let first = |details: &AppDetails| details.release.as_ref().unwrap().options[0].plan.verb.clone();
        // Not known to be owned, and it costs money: its page, where it is bought.
        let mut paid = game(Some("$14.99"));
        lead_with_its_page(&mut paid, false);
        assert_eq!(first(&paid), "See it in Steam");
        assert_eq!(paid.versions[0].options[1].plan.verb, "Install with Steam", "still there, second");
        // Owned, or free: installed straight away.
        let mut owned = game(Some("$14.99"));
        lead_with_its_page(&mut owned, true);
        assert_eq!(first(&owned), "Install with Steam");
        let mut free = game(Some("Free"));
        lead_with_its_page(&mut free, false);
        assert_eq!(first(&free), "Install with Steam");
    }

    #[test]
    fn the_day_a_game_came_out_is_read_from_steams_words() {
        assert_eq!(day_of("26 Feb, 2016"), "2016-02-26");
        assert_eq!(day_of("Feb 26, 2016"), "2016-02-26");
        assert_eq!(day_of("9 December, 2020"), "2020-12-09");
        for none in ["", "Coming soon", "Q1 2027", "2027", "To be announced", "40 Feb, 2016", "Feb 2016"] {
            assert_eq!(day_of(none), "", "{none}");
        }
    }

    #[test]
    fn a_sale_is_read_from_a_price_and_from_the_front_page() {
        let on_sale: Price =
            serde_json::from_str(r#"{"currency":"USD","initial":5999,"final":1799,"discount_percent":70}"#).unwrap();
        assert_eq!(discount_of(Some(&on_sale)), Some(Discount { percent: 70, was: "$59.99".into() }));
        // A search hit gives the two prices and no figure: it is worked out.
        let hit: Price = serde_json::from_str(r#"{"currency":"USD","initial":2000,"final":1500}"#).unwrap();
        assert_eq!(discount_of(Some(&hit)).map(|d| d.percent), Some(25));
        let usual: Price = serde_json::from_str(r#"{"currency":"USD","initial":999,"final":999}"#).unwrap();
        assert_eq!(discount_of(Some(&usual)), None);
        assert_eq!(discount_of(None), None);
    }

    #[test]
    fn prices_read_as_steam_words_them() {
        let price = |amount, formatted: Option<&str>| Price {
            currency: "USD".into(),
            amount,
            final_formatted: formatted.map(String::from),
            initial: 0,
            discount_percent: 0,
            initial_formatted: None,
        };
        assert_eq!(price_text(Some(&price(999, Some("$9.99"))), false).as_deref(), Some("$9.99"));
        assert_eq!(price_text(Some(&price(999, None)), false).as_deref(), Some("$9.99"));
        assert_eq!(price_text(Some(&price(0, None)), false).as_deref(), Some("Free"));
        assert_eq!(price_text(None, true).as_deref(), Some("Free"));
        assert_eq!(price_text(None, false), None, "no price given and not free: say nothing");
    }
}
