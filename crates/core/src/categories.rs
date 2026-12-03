//! The kinds of app there are, as a store's list of categories has them.
//!
//! The home page's rows are recommendations: what was made for this device, the names
//! everyone knows, what is popular at a source this week. A list of categories is a
//! different thing. It answers "what is there to watch" or "show me the games", so
//! each entry is a plain kind of app under the name other stores give it (Flathub's
//! Games and Audio & Video, the Video, Music, Games and Shopping of a TV's own store),
//! and choosing one shows everything of that kind: the hand-kept names first, then
//! all that the sources file under it.

use crate::essentials;
use crate::model::{AppSummary, SourceKind};
use crate::platform::{FormFactor, Platform};
use crate::source::web;

pub struct Category {
    /// Its name, as shown.
    pub title: &'static str,
    /// What the hand-kept lists call it (see [`essentials::Essential::shelf`]).
    pub key: &'static str,
    /// Flathub's lists of it, as paths under its `collection/`.
    pub flathub: &'static [&'static str],
    /// Offered on a TV. Nobody writes code from the sofa.
    tv: bool,
}

/// Every category, in the order they are shown: what people watch, hear and play
/// first, then what they do, then what they work with.
pub const ALL: [Category; 14] = [
    Category {
        title: "Video",
        key: "video",
        flathub: &["category/AudioVideo/subcategories?subcategory=Video&subcategory=TV&"],
        tv: true,
    },
    Category {
        title: "Music",
        key: "music",
        flathub: &["category/AudioVideo/subcategories?subcategory=Audio&subcategory=Music&"],
        tv: true,
    },
    Category { title: "Games", key: "games", flathub: &["category/Game?"], tv: true },
    Category {
        title: "Chat and social",
        key: "chat",
        flathub: &["category/Network/subcategories?subcategory=Chat&subcategory=InstantMessaging&subcategory=Email&subcategory=VideoConference&"],
        tv: true,
    },
    Category { title: "News and reading", key: "reading", flathub: &[], tv: true },
    Category { title: "Shopping", key: "shopping", flathub: &[], tv: true },
    Category {
        title: "Web browsers",
        key: "browsers",
        flathub: &["category/Network/subcategories?subcategory=WebBrowser&"],
        tv: true,
    },
    Category { title: "Office", key: "office", flathub: &["category/Office?"], tv: true },
    Category { title: "Photos and graphics", key: "graphics", flathub: &["category/Graphics?"], tv: true },
    Category {
        title: "Education and science",
        key: "learning",
        flathub: &["category/Education?", "category/Science?"],
        tv: true,
    },
    // Exercise, sleep, medication and the like: freedesktop's HealthFitness, and a
    // category at Snap, F-Droid, Google Play, Apple and Microsoft. Mostly filled on a
    // phone; hidden where nothing fills it.
    Category { title: "Health and fitness", key: "health", flathub: &[], tv: false },
    Category { title: "Developer tools", key: "develop", flathub: &["category/Development?"], tv: false },
    Category { title: "Utilities", key: "utilities", flathub: &["category/Utility?", "category/System?"], tv: true },
    // Whole systems to put on a computer, which their makers give away as images:
    // filled by recipes, and fetched by torrent from the makers' own sites.
    Category { title: "Operating systems", key: "systems", flathub: &[], tv: false },
];

pub mod map;

/// A kind of game: the one category with a second level, because every store has one
/// for games and they agree closely (freedesktop's game categories, Apple's 16,
/// Google's 17, Microsoft's 20 genres, F-Droid's game kinds, GOG's genres, Steam's
/// genre tags). Launchers and game tools stand apart from the games they start.
pub struct GameKind {
    pub title: &'static str,
    pub key: &'static str,
}

pub const GAME_KINDS: [GameKind; 13] = [
    GameKind { title: "Action", key: "action" },
    GameKind { title: "Adventure", key: "adventure" },
    GameKind { title: "Arcade and platform", key: "arcade" },
    GameKind { title: "Puzzle and word", key: "puzzle" },
    GameKind { title: "Board and card", key: "board" },
    GameKind { title: "Role-playing", key: "rpg" },
    GameKind { title: "Shooter", key: "shooter" },
    GameKind { title: "Strategy", key: "strategy" },
    GameKind { title: "Simulation", key: "simulation" },
    GameKind { title: "Racing", key: "racing" },
    GameKind { title: "Sports", key: "sports" },
    GameKind { title: "Kids and family", key: "kids" },
    GameKind { title: "Launchers and game tools", key: "launchers" },
];

/// The home page's rows of kinds, each a named group of categories: "Music and video"
/// is two of them. A row and a category that mean the same have the same name.
pub const ROWS: [(&str, &[&str]); 7] = [
    ("Web browsers", &["browsers"]),
    ("Music and video", &["video", "music"]),
    ("Chat and social", &["chat"]),
    ("Games", &["games"]),
    ("Work and create", &["office", "graphics"]),
    ("Utilities", &["utilities"]),
    ("Developer tools", &["develop"]),
];

/// The categories a home row (or the bundled index, which files apps by row) holds.
pub fn row_keys(row: &str) -> &'static [&'static str] {
    ROWS.iter().find(|(title, _)| *title == row).map(|(_, keys)| *keys).unwrap_or(&[])
}

/// The category with this key.
pub fn by_key(key: &str) -> Option<&'static Category> {
    ALL.iter().find(|category| category.key == key)
}

/// Every key a hand-kept list may file an app under.
pub fn keys() -> Vec<&'static str> {
    ALL.iter().map(|category| category.key).collect()
}

pub fn find(title: &str) -> Option<&'static Category> {
    ALL.iter().find(|category| category.title == title)
}

/// The category a listed website belongs in, by what the site is for.
pub(crate) fn key_of_site(site: &web::Site) -> &'static str {
    match site.kind.as_str() {
        "watch" => "video",
        "listen" => "music",
        "play" => "games",
        "social" => "chat",
        "read" => "reading",
        "shop" => "shopping",
        _ => "utilities",
    }
}

impl Category {
    /// Is it offered on this kind of device at all?
    pub fn suits(&self, platform: &Platform) -> bool {
        self.tv || platform.form_factor != FormFactor::Tv
    }

    /// The names everyone knows of this kind, in the version this device can use, and
    /// then the listed websites of the kind. Costs no network requests.
    pub fn known(&self, sources: &[SourceKind], platform: &Platform) -> Vec<AppSummary> {
        let list = essentials::all();
        let mut apps: Vec<AppSummary> = list
            .iter()
            .filter(|app| app.suits_device(platform) && app.shelf() == self.key)
            .filter_map(|app| app.here(sources, platform))
            .collect();
        if sources.contains(&SourceKind::Web) {
            // A site the list names is already there, as whatever suits this device best.
            let named: std::collections::HashSet<&str> =
                list.iter().flat_map(|app| &app.ids).filter_map(|id| id.strip_prefix("web:")).collect();
            apps.extend(
                web::sites()
                    .iter()
                    .filter(|site| !site.adult && !named.contains(site.host.as_str()) && key_of_site(site) == self.key)
                    .map(|site| web::summary_of(&site.host)),
            );
        }
        let mut seen = std::collections::HashSet::new();
        apps.retain(|app| seen.insert(app.id.to_string()));
        apps
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn health_and_the_kinds_of_game_are_kept_apart_from_the_rest() {
        assert!(find("Health and fitness").is_some_and(|c| c.key == "health" && by_key("health").is_some()));
        let keys: Vec<&str> = GAME_KINDS.iter().map(|k| k.key).collect();
        let mut once = keys.clone();
        once.sort_unstable();
        once.dedup();
        assert_eq!(once.len(), keys.len());
        assert!(keys.iter().all(|key| by_key(key).is_none()), "a kind of game is not a category");
    }

    #[test]
    fn every_category_is_one_plain_kind_of_app() {
        let titles: Vec<&str> = ALL.iter().map(|c| c.title).collect();
        let mut once = titles.clone();
        once.sort_unstable();
        once.dedup();
        assert_eq!(once.len(), titles.len());
        // Not the home page's recommendations, and not where an app comes from.
        for not_a_kind in ["Essentials", "Made for TV", "Web apps", "Popular on Flathub", "Arch User Repository"] {
            assert!(find(not_a_kind).is_none(), "{not_a_kind}");
        }
        for wanted in ["Video", "Music", "Games", "Office"] {
            assert!(find(wanted).is_some(), "{wanted}");
        }
    }

    #[test]
    fn the_names_everyone_knows_are_each_in_the_category_people_would_look_in() {
        let desktop = Platform::preset("linux-x64-debian").unwrap();
        let sources = [SourceKind::Flathub, SourceKind::Web];
        let names = |title: &str| -> Vec<String> {
            find(title).unwrap().known(&sources, &desktop).into_iter().map(|app| app.name).collect()
        };
        let has = |title: &str, name: &str| names(title).iter().any(|n| n == name);
        assert!(has("Video", "Netflix") && has("Video", "VLC") && has("Video", "Sportsnet"));
        assert!(has("Music", "Spotify") && has("Music", "Bandcamp") && !has("Video", "Spotify"));
        assert!(has("Games", "Steam") && has("Games", "Lichess"));
        assert!(has("Chat and social", "Discord") && has("Chat and social", "Mastodon"));
        assert!(has("News and reading", "Wikipedia") && has("News and reading", "Reuters"));
        assert!(has("Shopping", "Amazon") && has("Shopping", "eBay"));
        assert!(has("Web browsers", "Firefox"));
        assert!(has("Office", "LibreOffice") && !has("Office", "GIMP"));
        assert!(has("Photos and graphics", "GIMP"));
        assert!(has("Developer tools", "Visual Studio Code"));
        assert!(has("Utilities", "Flatseal") && !has("Utilities", "Amazon"));
        // Nothing is in two categories.
        let mut all: Vec<String> = ALL.iter().flat_map(|c| names(c.title)).collect();
        let count = all.len();
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), count);

        // A TV is offered what suits a TV: no office suite among its names, no code.
        let mut tv = desktop.clone();
        tv.form_factor = FormFactor::Tv;
        assert!(!find("Developer tools").unwrap().suits(&tv) && find("Developer tools").unwrap().suits(&desktop));
        assert!(find("Office").unwrap().known(&sources, &tv).is_empty());
        assert!(find("Video").unwrap().known(&sources, &tv).len() > 10);
    }
}
