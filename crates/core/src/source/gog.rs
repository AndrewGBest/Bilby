//! GOG: games sold without copy protection, for Windows, macOS and Linux.
//!
//! * `GET https://catalog.gog.com/v1/catalog?query=like:...`   search, with price and rating
//! * `GET https://api.gog.com/products/<id>?expand=description,screenshots,downloads`
//! * `GET https://api.gog.com/products/<id>/prices?countryCode=US`
//! * `GET https://api.gog.com/v2/games/<id>`                    who made it
//! * `GET https://reviews.gog.com/v1/products/<id>/averageRating`
//! * `GET https://reviews.gog.com/v1/products/<id>/reviews`
//!
//! These are the services GOG's own website asks; they need no account. What is read
//! here was checked against the live services on 2026-11-23. A game is bought and
//! downloaded with the person's GOG account, so the store hands over to the game's
//! page on gog.com. Prices are those of the country the device is set to (see `region`).

use super::Source;
use crate::asset::{AssetInfo, Format, TargetArch, TargetOs};
use crate::error::{Error, Result};
use crate::http::{url_encode, Http};
use crate::model::{AppId, AppSummary, Asset, Rating, Release, SourceKind};
use crate::platform::{Os, Platform};
use crate::ratings::Review;
use serde::Deserialize;
use serde_json::Value;
use std::sync::Arc;

pub struct Gog {
    http: Arc<dyn Http>,
    os: Os,
    /// Whose prices to ask for.
    country: String,
    catalog: String,
    api: String,
    reviews: String,
    /// The games the person's account owns (see `Catalog::set_gog_owned`).
    owned: Arc<std::sync::RwLock<Vec<u64>>>,
}

/// What is said of a GOG game that is made for Windows only, on Linux. GOG has no
/// program of its own for Linux, so this names the ones people use.
pub const ON_LINUX: &str = "Made for Windows: GOG has no Linux version of it. Once bought, it runs on Linux through Proton, which works for most games but not all. Heroic Games Launcher and Lutris install and run GOG games that way.";

/// A game's page on gog.com, from the name GOG gives it in addresses.
pub fn store_page(slug: &str) -> String {
    format!("https://www.gog.com/en/game/{slug}")
}

/// A name as GOG writes them in addresses: small letters, digits and underscores.
pub fn slug_ok(slug: &str) -> bool {
    (1..=120).contains(&slug.len()) && slug.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// Only pictures GOG itself serves, with or without the "https:" in front.
fn own_picture(url: &str) -> Option<String> {
    let url = if url.starts_with("//") { format!("https:{url}") } else { url.to_string() };
    let host = url.strip_prefix("https://")?.split('/').next()?;
    let own = host == "images.gog.com"
        || host == "images.gog-statics.com"
        || (host.starts_with("images-") && host.ends_with(".gog-statics.com"));
    (own && !url.chars().any(|c| c.is_whitespace() || c.is_control() || c == '?')).then_some(url)
}

#[derive(Deserialize)]
struct Found {
    #[serde(default, deserialize_with = "super::each")]
    products: Vec<Listed>,
}

/// A game as the catalog lists it.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Listed {
    id: Value,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    developers: Option<Vec<String>>,
    #[serde(default)]
    publishers: Option<Vec<String>>,
    #[serde(default)]
    cover_vertical: Option<String>,
    #[serde(default)]
    price: Option<ListedPrice>,
    /// Out of fifty.
    #[serde(default)]
    reviews_rating: Option<f32>,
    #[serde(default)]
    reviews_count: Option<u32>,
    #[serde(default)]
    product_type: Option<String>,
    #[serde(default)]
    operating_systems: Option<Vec<String>>,
    /// What kind of game it is ("rpg") and what players say of it ("story-rich").
    #[serde(default)]
    genres: Vec<Filed>,
    #[serde(default)]
    tags: Vec<Filed>,
}

#[derive(Deserialize)]
struct Filed {
    slug: String,
}

#[derive(Deserialize)]
struct ListedPrice {
    #[serde(rename = "final", default)]
    now: Option<String>,
    /// The usual price, and "-20%" where this one is a sale's.
    #[serde(default)]
    base: Option<String>,
    #[serde(default)]
    discount: Option<String>,
}

/// What is off a listed price right now, where GOG says it is on sale.
fn listed_discount(price: &ListedPrice) -> Option<crate::model::Discount> {
    let percent: u8 =
        price.discount.as_deref()?.chars().filter(char::is_ascii_digit).collect::<String>().parse().ok()?;
    let was = price.base.as_deref().map(str::trim).filter(|base| !base.is_empty())?;
    (1..=100).contains(&percent).then(|| crate::model::Discount { percent, was: was.to_string() })
}

/// A game's own record.
#[derive(Deserialize)]
struct Product {
    id: u64,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    slug: Option<String>,
    #[serde(default)]
    content_system_compatibility: Option<Systems>,
    #[serde(default)]
    release_date: Option<String>,
    #[serde(default)]
    images: Option<Images>,
    #[serde(default)]
    description: Option<Description>,
    #[serde(default)]
    screenshots: Option<Vec<Screenshot>>,
    #[serde(default)]
    downloads: Option<Downloads>,
    /// `game`, `pack` or `dlc`, as GOG writes them.
    #[serde(default)]
    game_type: Option<String>,
}

#[derive(Deserialize, Default)]
struct Systems {
    #[serde(default)]
    windows: bool,
    #[serde(default)]
    osx: bool,
    #[serde(default)]
    linux: bool,
}

#[derive(Deserialize)]
struct Images {
    #[serde(default)]
    icon: Option<String>,
    #[serde(default)]
    logo2x: Option<String>,
}

#[derive(Deserialize)]
struct Description {
    #[serde(default)]
    lead: Option<String>,
    #[serde(default)]
    full: Option<String>,
}

#[derive(Deserialize)]
struct Screenshot {
    #[serde(default)]
    formatter_template_url: Option<String>,
}

#[derive(Deserialize)]
struct Downloads {
    #[serde(default)]
    installers: Vec<Installer>,
}

#[derive(Deserialize)]
struct Installer {
    #[serde(default)]
    os: String,
    #[serde(default)]
    language: String,
    #[serde(default)]
    version: Option<String>,
    #[serde(default)]
    total_size: u64,
}

#[derive(Deserialize)]
struct Average {
    #[serde(default)]
    value: f32,
    #[serde(default)]
    count: u32,
}

/// "$0.00" is free; anything else is shown as GOG wrote it.
fn price_text(price: &str) -> Option<String> {
    let price = price.trim();
    if price.is_empty() {
        return None;
    }
    let nothing = price.chars().filter(char::is_ascii_digit).all(|digit| digit == '0');
    Some(if nothing { "Free".to_string() } else { price.to_string() })
}

/// "1499 USD", as the prices service writes it, is $14.99. The country's own money
/// comes first in its answer, so that is the one read.
/// The price as shown, and the cut where it is on sale, from what GOG says it costs
/// and usually costs ("999 USD" and "149 USD" are cents and the money they are in).
fn price_and_cut(now: &str, usual: &str) -> (Option<String>, Option<crate::model::Discount>) {
    let cents = |text: &str| text.split(' ').next().and_then(|amount| amount.parse::<u64>().ok());
    let cut = (|| {
        let (now, usual, was) = (cents(now)?, cents(usual)?, cents_text(usual)?);
        (usual > now && usual > 0).then(|| {
            let percent = (((usual - now) * 100 + usual / 2) / usual).min(100) as u8;
            crate::model::Discount { percent, was }
        })
    })();
    (cents_text(now), cut)
}

fn cents_text(price: &str) -> Option<String> {
    let (amount, currency) = price.trim().split_once(' ')?;
    let cents: u64 = amount.parse().ok()?;
    let known = currency.len() == 3 && currency.chars().all(|c| c.is_ascii_uppercase());
    known.then(|| crate::region::money(cents, currency))
}

fn stars(out_of_five: f32, count: u32) -> Option<Rating> {
    (count >= 5 && out_of_five > 0.0).then_some(Rating { stars: out_of_five.min(5.0), count, spread: [0; 5] })
}

impl Listed {
    fn key(&self) -> Option<String> {
        let key = match &self.id {
            Value::String(text) => text.clone(),
            Value::Number(n) => n.to_string(),
            _ => return None,
        };
        crate::model::valid_key(SourceKind::Gog, &key).then_some(key)
    }

    fn summary(&self) -> Option<AppSummary> {
        let title = self.title.as_deref().map(str::trim).filter(|title| !title.is_empty())?;
        // Games and packs of them; an expansion needs its game and is found on its page.
        if self.product_type.as_deref().is_some_and(|kind| kind == "dlc" || kind == "extras") {
            return None;
        }
        let mut app = AppSummary::new(AppId::new(SourceKind::Gog, self.key()?), title.to_string());
        let first = |names: &Option<Vec<String>>| names.as_ref().and_then(|all| all.first().cloned());
        app.author = first(&self.developers).or_else(|| first(&self.publishers)).unwrap_or_default();
        app.price = self.price.as_ref().and_then(|price| price.now.as_deref()).and_then(price_text);
        app.discount = self.price.as_ref().and_then(listed_discount);
        app.icon_url = self.cover_vertical.as_deref().and_then(own_picture);
        app.homepage = "https://www.gog.com/".to_string();
        app.categories = vec!["games"];
        // Its kind, from the genres GOG files it under.
        app.game_kind = self.genres.iter().find_map(|genre| crate::categories::map::gog(&genre.slug).game);
        if let Some(rating) = stars(self.reviews_rating.unwrap_or(0.0) / 10.0, self.reviews_count.unwrap_or(0)) {
            app.rating = Some(rating);
            app.popularity = Some(rating.count as u64);
        }
        Some(app)
    }
}

impl Product {
    fn about(&self) -> Option<String> {
        let description = self.description.as_ref()?;
        let html = description.full.as_deref().or(description.lead.as_deref())?;
        let text = super::flathub::strip_html(html);
        (!text.trim().is_empty()).then(|| text.trim().to_string())
    }

    fn lead(&self) -> String {
        let html = self.description.as_ref().and_then(|d| d.lead.as_deref()).unwrap_or("");
        let text = super::flathub::strip_html(html);
        text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(160).collect()
    }

    fn systems(&self) -> Vec<Os> {
        let on = self.content_system_compatibility.as_ref();
        let mut systems = Vec::new();
        if on.is_some_and(|s| s.windows) {
            systems.push(Os::Windows);
        }
        if on.is_some_and(|s| s.osx) {
            systems.push(Os::MacOs);
        }
        if on.is_some_and(|s| s.linux) {
            systems.push(Os::Linux);
        }
        systems
    }
}

impl Gog {
    pub fn new(http: Arc<dyn Http>, platform: &Platform) -> Gog {
        let (catalog, api, reviews) =
            ("https://catalog.gog.com/v1", "https://api.gog.com", "https://reviews.gog.com/v1");
        Gog::with_apis(http, platform, catalog, api, reviews)
    }

    pub fn with_apis(http: Arc<dyn Http>, platform: &Platform, catalog: &str, api: &str, reviews: &str) -> Gog {
        let tidy = |address: &str| address.trim_end_matches('/').to_string();
        Gog {
            http,
            os: platform.os,
            country: "US".to_string(),
            catalog: tidy(catalog),
            api: tidy(api),
            reviews: tidy(reviews),
            owned: Default::default(),
        }
    }

    /// Share the catalog's list of the games the person's account owns.
    pub fn owned_by(mut self, owned: Arc<std::sync::RwLock<Vec<u64>>>) -> Self {
        self.owned = owned;
        self
    }

    /// Ask for the prices of this country (two letters, as in `CA`); anything that is
    /// not a country code leaves it as it was.
    pub fn in_country(mut self, code: &str) -> Self {
        if let Some(country) = crate::region::country(code) {
            self.country = country;
        }
        self
    }

    /// Is a game the catalog lists made for this system? One that does not say is kept.
    fn made_for_here(&self, listed: &Listed) -> bool {
        let named = match self.os {
            Os::Windows => "windows",
            Os::MacOs => "osx",
            _ => "linux",
        };
        listed.operating_systems.as_ref().is_none_or(|all| {
            all.is_empty()
                || all.iter().any(|os| os == named)
                // A Windows game is offered on Linux too, as Steam's are: once
                // bought it runs there through Proton (see `ON_LINUX`).
                || (self.os == Os::Linux && all.iter().any(|os| os == "windows"))
        })
    }

    /// The game as the catalog lists it, which is where its genres and tags are.
    /// The catalog cannot be asked for a game by its number, so it is asked for
    /// the game's title and the one with that number is picked out.
    fn listed(&self, key: &str) -> Option<Listed> {
        let title = self.lookup(key).ok()?.title?;
        let url = format!(
            "{}/catalog?limit=8&query=like:{}&order=desc:score&productType=in:game,pack&countryCode={}&locale=en-US&currencyCode={}",
            self.catalog,
            url_encode(title.trim()),
            self.country,
            crate::region::currency_of(&self.country)
        );
        let found: Found = serde_json::from_str(&self.http.get(&url).ok()?).ok()?;
        found.products.into_iter().find(|listed| listed.key().as_deref() == Some(key))
    }

    fn lookup(&self, key: &str) -> Result<Product> {
        if !crate::model::valid_key(SourceKind::Gog, key) {
            return Err(Error::NotFound(format!("\"{key}\" is not a GOG product number")));
        }
        let url = format!("{}/products/{key}?expand=description,screenshots,downloads", self.api);
        let nothing = || Error::NotFound(format!("GOG has nothing under number {key}."));
        let text = match self.http.get(&url) {
            Ok(text) => text,
            Err(Error::NotFound(_)) | Err(Error::Status { .. }) => return Err(nothing()),
            Err(e) => return Err(e),
        };
        let product: Product = serde_json::from_str(&text)?;
        (product.id.to_string() == key).then_some(product).ok_or_else(nothing)
    }
}

/// GOG's genres for a kind of game, by the slugs its catalogue filters on (its
/// top-level genres, and the narrower ones beneath them that answered on 2026-12-02).
fn genres_of_kind(kind: &str) -> &'static [&'static str] {
    match kind {
        "action" => &["action"],
        "adventure" => &["adventure"],
        "arcade" => &["arcade", "platformer"],
        "puzzle" => &["puzzle"],
        "board" => &["card-game"],
        "rpg" => &["rpg"],
        "shooter" => &["shooter"],
        "strategy" => &["strategy"],
        "simulation" => &["simulation", "managerial"],
        "racing" => &["racing"],
        "sports" => &["sports"],
        "kids" => &["educational"],
        _ => &[],
    }
}

impl Gog {
    /// GOG's best sellers that run here, in any of these genres (or all of them,
    /// with none named), leaving out the game `except`.
    fn bestselling(&self, genres: &[&str], except: Option<&str>, limit: usize) -> Vec<AppSummary> {
        let genres = if genres.is_empty() { String::new() } else { format!("&genres=in:{}", genres.join(",")) };
        let url = format!(
            "{}/catalog?limit={}{genres}&order=desc:bestselling&productType=in:game,pack&countryCode={}&locale=en-US&currencyCode={}",
            self.catalog,
            (limit * 3).clamp(3, 48),
            self.country,
            crate::region::currency_of(&self.country)
        );
        let found = self.http.get(&url).ok().and_then(|text| serde_json::from_str::<Found>(&text).ok());
        found
            .map(|found| found.products)
            .unwrap_or_default()
            .iter()
            .filter(|listed| self.made_for_here(listed) && (except.is_none() || listed.key().as_deref() != except))
            .filter_map(Listed::summary)
            .take(limit)
            .collect()
    }
}

impl Source for Gog {
    fn kind(&self) -> SourceKind {
        SourceKind::Gog
    }

    /// GOG sells for all three; each game says which of them it runs on.
    fn available_on(&self, platform: &Platform) -> bool {
        match platform.os {
            Os::Windows | Os::MacOs => true,
            // GOG's Linux games are built for x86_64, and its Windows games run through
            // Proton only on an x86 processor: on another (arm64) nothing of it runs.
            Os::Linux => platform.arch == crate::platform::Arch::X86_64,
            _ => false,
        }
    }

    fn search(&self, query: &str, limit: usize) -> Result<Vec<AppSummary>> {
        if query.trim().chars().count() < 2 {
            return Ok(Vec::new());
        }
        let url = format!(
            "{}/catalog?limit={}&query=like:{}&order=desc:score&productType=in:game,pack&countryCode={}&locale=en-US&currencyCode={}",
            self.catalog,
            limit.clamp(1, 48),
            url_encode(query.trim()),
            self.country,
            crate::region::currency_of(&self.country)
        );
        let found: Found = serde_json::from_str(&self.http.get(&url)?)?;
        // Only what is made for this system, as with Steam: a Windows game is not
        // offered where nothing here would run it.
        Ok(found
            .products
            .iter()
            .filter(|listed| self.made_for_here(listed))
            .filter_map(Listed::summary)
            .take(limit.max(1))
            .collect())
    }

    fn tags(&self, key: &str) -> Vec<String> {
        self.listed(key)
            .map(|game| game.genres.iter().chain(&game.tags).map(|f| f.slug.clone()).collect())
            .unwrap_or_default()
    }

    fn lists_kind(&self, key: &str) -> bool {
        key == "games"
    }

    /// GOG's best sellers that run here, of a kind of game (its genres) or of every
    /// kind. [Run against catalog.gog.com with `genres=in:racing`: 97 games.]
    fn browse(&self, key: &str, game: Option<&str>, limit: usize) -> Option<super::Browsed> {
        if key != "games" {
            return None;
        }
        let genres: &[&str] = match game {
            None => &[],
            Some(kind) => match genres_of_kind(kind) {
                [] => return None,
                genres => genres,
            },
        };
        let apps = self.bestselling(genres, None, limit);
        (!apps.is_empty()).then(|| super::Browsed { order: "Best sellers on GOG".to_string(), apps })
    }

    /// GOG's best-selling games of the same kind: the first two genres it files
    /// the game under. [Run against catalog.gog.com with `genres=in:rpg`.]
    fn similar(&self, key: &str, limit: usize) -> Vec<AppSummary> {
        let Some(game) = self.listed(key) else { return Vec::new() };
        let plain = |filed: &&Filed| {
            !filed.slug.is_empty() && filed.slug.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        };
        let genres: Vec<&str> = game.genres.iter().filter(plain).take(2).map(|f| f.slug.as_str()).collect();
        if genres.is_empty() {
            return Vec::new();
        }
        self.bestselling(&genres, Some(key), limit)
    }

    /// Fifty at a time: GOG lists the prices of many games in one answer, each with
    /// its number, and leaves out a number it sells nothing under. [Run against
    /// api.gog.com on 2026-12-06 with three numbers, one unknown.]
    fn prices(&self, keys: &[String]) -> Vec<(String, Option<String>, Option<crate::model::Discount>)> {
        let keys: Vec<&String> =
            keys.iter().filter(|key| !key.is_empty() && key.chars().all(|c| c.is_ascii_digit())).collect();
        let mut found = Vec::new();
        for some in keys.chunks(50) {
            let numbers = some.iter().map(|key| key.as_str()).collect::<Vec<_>>().join(",");
            let asked = format!("{}/products/prices?ids={numbers}&countryCode={}", self.api, self.country);
            let Ok(answer) = self.http.get(&asked).map(|text| serde_json::from_str::<Value>(&text)) else { continue };
            let Some(items) = answer.ok().and_then(|answer| answer.pointer("/_embedded/items").cloned()) else {
                continue;
            };
            for item in items.as_array().into_iter().flatten() {
                let Some(id) = item.pointer("/_embedded/product/id").and_then(Value::as_u64).map(|id| id.to_string())
                else {
                    continue;
                };
                if !some.iter().any(|key| **key == id) {
                    continue;
                }
                let price = item.pointer("/_embedded/prices/0");
                let said = |name: &str| price.and_then(|price| price.get(name)).and_then(Value::as_str).unwrap_or("");
                let (shown, cut) = price_and_cut(said("finalPrice"), said("basePrice"));
                found.push((id, shown, cut));
            }
        }
        found
    }

    fn summary(&self, key: &str) -> Result<AppSummary> {
        let product = self.lookup(key)?;
        let mut app = AppSummary::new(
            AppId::new(SourceKind::Gog, key),
            product.title.clone().unwrap_or_default().trim().to_string(),
        );
        app.summary = product.lead();
        app.categories = vec!["games"];
        let slug = product.slug.as_deref().filter(|slug| slug_ok(slug));
        app.homepage = slug.map(store_page).unwrap_or_else(|| "https://www.gog.com/".to_string());
        let images = product.images.as_ref();
        app.icon_url = images
            .and_then(|i| i.icon.as_deref().and_then(own_picture))
            .or_else(|| images.and_then(|i| i.logo2x.as_deref().and_then(own_picture)));
        app.version = product
            .downloads
            .as_ref()
            .and_then(|d| d.installers.iter().find_map(|i| i.version.clone()))
            .filter(|version| !version.trim().is_empty());
        let systems = product.systems();
        if self.os == Os::Linux && systems.contains(&Os::Windows) && !systems.contains(&Os::Linux) {
            app.warning = Some(ON_LINUX.to_string());
        }
        // Who made it, the price and what people think of it are kept elsewhere; a
        // page without them is still a page.
        #[derive(Deserialize)]
        struct Game {
            #[serde(rename = "_embedded")]
            embedded: Makers,
        }
        #[derive(Deserialize)]
        struct Makers {
            #[serde(default)]
            developers: Vec<Named>,
            #[serde(default)]
            publisher: Option<Named>,
        }
        #[derive(Deserialize)]
        struct Named {
            #[serde(default)]
            name: String,
        }
        let game = self.http.get(&format!("{}/v2/games/{key}", self.api));
        if let Some(makers) = game.ok().and_then(|text| serde_json::from_str::<Game>(&text).ok()) {
            let developer = makers.embedded.developers.into_iter().map(|d| d.name).find(|name| !name.trim().is_empty());
            app.author = developer.or_else(|| makers.embedded.publisher.map(|p| p.name)).unwrap_or_default();
        }
        #[derive(Deserialize)]
        struct Prices {
            #[serde(rename = "_embedded")]
            embedded: Embedded,
        }
        #[derive(Deserialize)]
        struct Embedded {
            #[serde(default)]
            prices: Vec<Price>,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Price {
            #[serde(default)]
            final_price: String,
            #[serde(default)]
            base_price: String,
        }
        let prices = self.http.get(&format!("{}/products/{key}/prices?countryCode={}", self.api, self.country));
        let price = prices
            .ok()
            .and_then(|text| serde_json::from_str::<Prices>(&text).ok())
            .and_then(|prices| prices.embedded.prices.into_iter().next());
        if let Some(price) = price {
            (app.price, app.discount) = price_and_cut(&price.final_price, &price.base_price);
        }
        let average = self.http.get(&format!("{}/products/{key}/averageRating", self.reviews));
        if let Some(average) = average.ok().and_then(|text| serde_json::from_str::<Average>(&text).ok()) {
            if let Some(rating) = stars(average.value, average.count) {
                app.rating = Some(rating);
                app.popularity = Some(rating.count as u64);
            }
        }
        Ok(app)
    }

    fn search_hits_are_final(&self) -> Option<&'static str> {
        Some("GOG")
    }

    /// The game a piece of extra content is for, to be opened from the content's page.
    fn add_on_to(&self, key: &str) -> Option<AppSummary> {
        if !crate::model::valid_key(SourceKind::Gog, key) {
            return None;
        }
        let game = self.game_needed(key)?.to_string();
        let product = self.lookup(&game).ok()?;
        let title = product.title.as_deref().map(str::trim).filter(|title| !title.is_empty())?;
        let mut app = AppSummary::new(AppId::new(SourceKind::Gog, game), title.to_string());
        app.categories = vec!["games"];
        app.homepage = product
            .slug
            .as_deref()
            .filter(|slug| slug_ok(slug))
            .map(store_page)
            .unwrap_or_else(|| "https://www.gog.com/".to_string());
        Some(app)
    }

    /// [Run against api.gog.com for Cyberpunk 2077 (1423049311), which lists
    /// Phantom Liberty among its add-ons.]
    fn add_ons(&self, key: &str) -> Vec<AppSummary> {
        #[derive(Deserialize)]
        struct WithAddOns {
            #[serde(default)]
            expanded_dlcs: Vec<AddOn>,
        }
        #[derive(Deserialize)]
        struct AddOn {
            id: u64,
            #[serde(default)]
            title: String,
            #[serde(default)]
            slug: Option<String>,
            #[serde(default)]
            images: Option<Images>,
        }
        #[derive(Deserialize)]
        struct Prices {
            #[serde(rename = "_embedded")]
            embedded: Embedded,
        }
        #[derive(Deserialize)]
        struct Embedded {
            #[serde(default)]
            prices: Vec<Price>,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Price {
            #[serde(default)]
            final_price: String,
        }
        if !crate::model::valid_key(SourceKind::Gog, key) {
            return Vec::new();
        }
        let asked = self.http.get(&format!("{}/products/{key}?expand=expanded_dlcs", self.api));
        let Some(game) = asked.ok().and_then(|text| serde_json::from_str::<WithAddOns>(&text).ok()) else {
            return Vec::new();
        };
        game.expanded_dlcs
            .into_iter()
            .filter(|add_on| !add_on.title.trim().is_empty())
            .take(12)
            .map(|add_on| {
                let mut app = AppSummary::new(
                    AppId::new(SourceKind::Gog, add_on.id.to_string()),
                    add_on.title.trim().to_string(),
                );
                app.categories = vec!["games"];
                app.homepage = add_on
                    .slug
                    .as_deref()
                    .filter(|slug| slug_ok(slug))
                    .map(store_page)
                    .unwrap_or_else(|| "https://www.gog.com/".to_string());
                let images = add_on.images.as_ref();
                app.icon_url = images
                    .and_then(|i| i.icon.as_deref().and_then(own_picture))
                    .or_else(|| images.and_then(|i| i.logo2x.as_deref().and_then(own_picture)));
                // Its price is kept elsewhere; an add-on without one is still listed.
                let prices =
                    self.http.get(&format!("{}/products/{}/prices?countryCode={}", self.api, add_on.id, self.country));
                app.price = prices
                    .ok()
                    .and_then(|text| serde_json::from_str::<Prices>(&text).ok())
                    .and_then(|prices| prices.embedded.prices.into_iter().next())
                    .and_then(|price| cents_text(&price.final_price));
                app
            })
            .collect()
    }

    fn about(&self, key: &str) -> Result<Option<String>> {
        Ok(self.lookup(key)?.about())
    }

    fn pictures(&self, key: &str) -> Vec<String> {
        let Ok(product) = self.lookup(key) else { return Vec::new() };
        product
            .screenshots
            .unwrap_or_default()
            .into_iter()
            .filter_map(|shot| shot.formatter_template_url)
            // A template: "..._{formatter}.png". This form is 1600 wide, a JPEG.
            .filter(|template| template.contains("_{formatter}."))
            .filter_map(|template| {
                let base = template.split("_{formatter}.").next().unwrap_or("");
                own_picture(&format!("{base}_ggvgl_2x.jpg"))
            })
            .take(crate::screenshots::MAX_PICTURES)
            .collect()
    }

    fn reviews(&self, key: &str) -> Vec<Review> {
        self.reviews_spoken(key, "en")
    }

    fn reviews_in(&self, key: &str, language: &str) -> Vec<Review> {
        crate::ratings::own_language_first(language, |code| self.reviews_spoken(key, code))
    }

    fn releases(&self, key: &str) -> Result<Vec<Release>> {
        let product = self.lookup(key)?;
        let slug = product
            .slug
            .clone()
            .filter(|slug| slug_ok(slug))
            .ok_or_else(|| Error::NotFound(format!("GOG has no page for number {key}.")))?;
        let installers = product.downloads.as_ref().map(|d| d.installers.as_slice()).unwrap_or(&[]);
        // One entry per system the game is made for: this device is offered its own.
        let mut systems = product.systems();
        // A game the person owns is also for every system GOG has an installer of it
        // for, whatever GOG says of where it runs: for a game it no longer sells it
        // says "nowhere", and still hands its owners the installers.
        // [Seen on a real account: Stargunner, with installers for all three.]
        let mine = self.owned.read().unwrap().binary_search(&product.id).is_ok();
        if mine {
            for (named, os) in [("windows", Os::Windows), ("mac", Os::MacOs), ("linux", Os::Linux)] {
                if !systems.contains(&os) && installers.iter().any(|i| i.os == named) {
                    systems.push(os);
                }
            }
        }
        // On Linux a game made for Windows only is offered all the same: what is
        // handed over to is its page at GOG, and it is run through Proton.
        let through_proton = self.os == Os::Linux && systems.contains(&Os::Windows) && !systems.contains(&Os::Linux);
        if through_proton {
            systems.push(Os::Linux);
        }
        // Extra content the person owns goes into the game it is for: which game
        // that is, GOG says in the content's other record.
        let add_on = product.game_type.as_deref() == Some("dlc");
        let game = (add_on && mine).then(|| self.game_needed(key)).flatten();
        // A game the person's account owns: its installer itself, fetched with their
        // sign-in, comes before GOG's page. (Where GOG lists an installer for that
        // system; a few games have none to download.)
        let assets = systems
            .into_iter()
            .flat_map(|os| {
                let named = match os {
                    Os::Windows => "windows",
                    Os::MacOs => "mac",
                    Os::Linux if through_proton => "windows",
                    _ => "linux",
                };
                let of_os = || installers.iter().filter(|i| i.os == named);
                let size = of_os().find(|i| i.language == "en").or_else(|| of_os().next()).map_or(0, |i| i.total_size);
                let asset = |name: &str, url: String, format: Format| Asset {
                    name: name.to_string(),
                    size,
                    url,
                    digest: None,
                    info: Some(AssetInfo {
                        format,
                        os: TargetOs::Known(os),
                        arch: TargetArch::Unknown,
                        libc: None,
                        tv: false,
                        debug: false,
                    }),
                };
                // Extra content is named with the game it is for; with no game known
                // for it there is nothing to put it into, and only its page is offered.
                let name = match (add_on, game) {
                    (false, _) => Some(crate::install::gog::name_of(product.id, named)),
                    (true, Some(game)) => Some(crate::install::gog::name_of_add_on(product.id, named, game)),
                    (true, None) => None,
                };
                let installer = name
                    .filter(|_| mine && of_os().next().is_some())
                    .map(|name| asset("GOG installer", name, Format::GogGame));
                installer.into_iter().chain([asset("Get it on GOG", store_page(&slug), Format::StoreApp)])
            })
            .collect();
        Ok(vec![Release {
            version: installers
                .iter()
                .find_map(|i| i.version.clone())
                .filter(|v| !v.trim().is_empty())
                .unwrap_or_else(|| "latest".to_string()),
            published: product.release_date.clone().unwrap_or_default().chars().take(10).collect(),
            prerelease: false,
            downloads: None,
            notes: String::new(),
            assets,
        }])
    }
}

impl Gog {
    /// The game a piece of extra content needs, by its number: of those GOG names
    /// (a game sold in several editions has several), the first the person owns,
    /// else the first.
    /// [Seen for a real one, 2026-12-05: `_links.requiresGames` holds one address,
    /// `https://api.gog.com/v2/games/1854689188?locale=en-US`.]
    fn game_needed(&self, key: &str) -> Option<u64> {
        let text = self.http.get(&format!("{}/v2/games/{key}", self.api)).ok()?;
        let record: Value = serde_json::from_str(&text).ok()?;
        let named: Vec<u64> = record
            .get("_links")?
            .get("requiresGames")?
            .as_array()?
            .iter()
            .take(50)
            .filter_map(|game| {
                let address = game.get("href")?.as_str()?;
                let number = address.strip_prefix("https://api.gog.com/v2/games/")?.split(['?', '#']).next()?;
                (number.len() <= 20 && number.bytes().all(|b| b.is_ascii_digit()))
                    .then(|| number.parse().ok())
                    .flatten()
            })
            .collect();
        let owned = self.owned.read().unwrap();
        named.iter().find(|game| owned.binary_search(game).is_ok()).or(named.first()).copied()
    }

    /// The game's reviews written in one language (one of Bilby's, by its code).
    fn reviews_spoken(&self, key: &str, code: &str) -> Vec<Review> {
        #[derive(Deserialize)]
        struct Page {
            #[serde(rename = "_embedded")]
            embedded: Items,
        }
        #[derive(Deserialize)]
        struct Items {
            #[serde(default)]
            items: Vec<Item>,
        }
        #[derive(Deserialize)]
        struct Item {
            content: Option<Content>,
            reviewer: Option<Reviewer>,
            date: Option<String>,
            rating: Option<Stars>,
        }
        #[derive(Deserialize)]
        struct Content {
            title: Option<String>,
            description: Option<String>,
        }
        #[derive(Deserialize)]
        struct Reviewer {
            username: Option<String>,
        }
        #[derive(Deserialize)]
        struct Stars {
            value: Option<f32>,
        }
        if !crate::model::valid_key(SourceKind::Gog, key) {
            return Vec::new();
        }
        // As GOG names languages. [Asked of the real service on 2026-12-05: these
        // answered with reviews in that language, or with none.]
        let said = match code {
            "en" => "en-US",   // (not shown)
            "es" => "es-ES",   // (not shown)
            "fr" => "fr-FR",   // (not shown)
            "de" => "de-DE",   // (not shown)
            "pt" => "pt-BR",   // (not shown)
            "it" => "it-IT",   // (not shown)
            "ru" => "ru-RU",   // (not shown)
            "zh" => "zh-Hans", // (not shown)
            "ja" => "ja-JP",   // (not shown)
            "ko" => "ko-KR",   // (not shown)
            _ => return Vec::new(),
        };
        let url = format!("{}/products/{key}/reviews?language=in:{said}&limit=20&order=desc:votes", self.reviews);
        // GOG gives a review no page of its own: they are read on the game's page.
        // (The game is already known from opening its page: no second asking.)
        let page_of_game = self
            .lookup(key)
            .ok()
            .and_then(|product| product.slug)
            .filter(|slug| slug_ok(slug))
            .map(|slug| store_page(&slug))
            .unwrap_or_default();
        let Some(page) = self.http.get(&url).ok().and_then(|text| serde_json::from_str::<Page>(&text).ok()) else {
            return Vec::new();
        };
        page.embedded
            .items
            .into_iter()
            .filter_map(|item| {
                let content = item.content?;
                let text = content.description.unwrap_or_default().trim().to_string();
                let stars = item.rating.and_then(|r| r.value).unwrap_or(0.0).round().clamp(0.0, 5.0) as u8;
                (!text.is_empty() && stars >= 1).then(|| Review {
                    stars,
                    title: content.title.unwrap_or_default().trim().to_string(),
                    text,
                    author: item.reviewer.and_then(|r| r.username).unwrap_or_default(),
                    date: item.date.unwrap_or_default().chars().take(10).collect(),
                    version: String::new(),
                    link: page_of_game.clone(),
                    cut: false,
                    language: code.to_string(),
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn on_an_arm_linux_computer_gog_has_nothing_that_runs() {
        let http: Arc<dyn Http> = Arc::new(crate::demo::DemoHttp);
        let x86 = Platform::preset("linux-x64-arch").unwrap();
        let arm = Platform::preset("linux-arm64-debian").unwrap();
        assert!(Gog::new(http.clone(), &x86).available_on(&x86));
        assert!(!Gog::new(http, &arm).available_on(&arm));
    }

    #[test]
    fn prices_are_read_in_both_the_ways_gog_writes_them() {
        assert_eq!(price_text("$14.99").as_deref(), Some("$14.99"));
        assert_eq!(price_text("$0.00").as_deref(), Some("Free"));
        assert_eq!(price_text(" "), None);
        assert_eq!(cents_text("1499 USD").as_deref(), Some("$14.99"));
        assert_eq!(cents_text("905 USD").as_deref(), Some("$9.05"));
        assert_eq!(cents_text("0 USD").as_deref(), Some("Free"));
        assert_eq!(cents_text("1499 PLN").as_deref(), Some("14.99 PLN"));
        assert_eq!(cents_text("1699 CAD").as_deref(), Some("$16.99"));
        assert_eq!(cents_text("1399 EUR").as_deref(), Some("€13.99"));
        assert_eq!(cents_text("1499 dollars"), None);
        assert_eq!(cents_text("free"), None);
    }

    #[test]
    fn only_gogs_own_pictures_and_pages_are_used() {
        assert_eq!(
            own_picture("//images-1.gog-statics.com/a.png").as_deref(),
            Some("https://images-1.gog-statics.com/a.png")
        );
        assert!(own_picture("https://images.gog-statics.com/a_b.jpg").is_some());
        assert!(own_picture("https://images.gog-statics.com.example.org/a.jpg").is_none());
        assert!(own_picture("http://images.gog.com/a.jpg").is_none());
        assert!(slug_ok("the_witcher_3_wild_hunt_game") && !slug_ok("../x") && !slug_ok("A") && !slug_ok(""));
    }
}
