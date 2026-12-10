//! What each source calls a kind of app, as Crumpet Store's categories (and, for games, their
//! kinds). Every store files apps under a list of its own; Crumpet Store regroups them, as
//! GNOME Software regroups freedesktop's, and asks no one to file again.
//!
//! The lists were read from each store's published list on 2026-12-03: freedesktop's
//! menu specification, Snap's `/v2/snaps/categories`, F-Droid's `categories.yml`,
//! Microsoft's category and genre tables, Google Play's and Apple's lists, GOG's
//! catalogue genres, Steam's genres. A name not here files nothing: it stays a tag,
//! for "similar apps".

/// Where a source's own word for a kind of app puts it: a category's key, and for a
/// game, its kind (a key of `GAME_KINDS`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Filed {
    pub category: Option<&'static str>,
    pub game: Option<&'static str>,
}

const fn category(key: &'static str) -> Filed {
    Filed { category: Some(key), game: None }
}

const fn game(kind: &'static str) -> Filed {
    Filed { category: Some("games"), game: Some(kind) }
}

const NOTHING: Filed = Filed { category: None, game: None };

/// Lower case, and "&", "+" and "and" all the same, so that "Photo & Video",
/// "Photo + video" and "photo-and-video" read alike.
fn plain(name: &str) -> String {
    let lower = name.trim().to_lowercase().replace(['-', '_'], " ");
    lower.replace(" & ", " and ").replace(" + ", " and ").split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The kind of a game, from any store's word for it: genres and game tags read much
/// the same everywhere ("Role Playing", "Role-playing", "RPG", "GAME_ROLE_PLAYING").
pub fn game_kind(name: &str) -> Option<&'static str> {
    let word = plain(name);
    let word = word.strip_prefix("game ").unwrap_or(&word);
    let word = word.strip_suffix(" game").unwrap_or(word);
    Some(match word {
        "action" | "fighting" | "action and adventure" | "hack and slash" | "beat em up" | "survival" => "action",
        "adventure" | "visual novel" | "point and click" | "interactive fiction" => "adventure",
        "arcade" | "casual" | "platformer" | "classics" | "music" | "rhythm" => "arcade",
        "puzzle" | "logic" | "blocks" | "word" | "trivia" | "puzzle and trivia" => "puzzle",
        "board" | "card" | "dice" | "party" | "card and board" | "board game" | "card game" => "board",
        "role playing" | "role playing game" | "rpg" | "roleplaying" | "jrpg" => "rpg",
        "shooter" | "fps" | "first person shooter" | "shoot em up" => "shooter",
        "strategy" | "tactical" | "turn based" | "real time" | "rts" | "multi player online battle arena" | "moba" => {
            "strategy"
        }
        "simulation" | "building" | "managerial" | "city builder" => "simulation",
        "racing" | "racing and flying" | "driving" => "racing",
        "sports" | "sport" => "sports",
        "kids" | "family" | "educational" | "family and kids" | "kidsgame" => "kids",
        "tools" | "helper" | "launcherstore" | "gametool" => "launchers",
        _ => return None,
    })
}

/// freedesktop's categories (`.desktop` files, AppStream: Flathub and the system's
/// packages) as up to two of Crumpet Store's, the most telling first: a narrow category
/// ("WebBrowser") says more than a main one ("Network"). A game also gets its kind.
pub fn freedesktop<S: AsRef<str>>(names: &[S]) -> (Vec<&'static str>, Option<&'static str>) {
    let narrow = |name: &str| -> Option<&'static str> {
        Some(match name {
            "webbrowser" => "browsers",
            "chat" | "instantmessaging" | "email" | "videoconference" | "ircclient" | "telephony" => "chat",
            "news" | "feed" | "literature" => "reading",
            "music" | "midi" | "mixer" | "sequencer" | "tuner" | "audio" => "music",
            "video" | "tv" => "video",
            "2dgraphics" | "vectorgraphics" | "rastergraphics" | "3dgraphics" | "scanning" | "ocr" | "photography"
            | "publishing" => "graphics",
            "wordprocessor" | "spreadsheet" | "presentation" | "calendar" | "contactmanagement" | "finance"
            | "flowchart" | "projectmanagement" | "chart" => "office",
            "math" | "astronomy" | "biology" | "chemistry" | "geography" | "geology" | "physics" | "languages"
            | "dictionary" => "learning",
            "ide" | "debugger" | "guidesigner" | "profiling" | "revisioncontrol" | "translation" | "building"
            | "webdevelopment" => "develop",
            "filemanager" | "archiving" | "compression" | "terminalemulator" | "monitor" | "security"
            | "accessibility" | "calculator" | "clock" | "discburning" | "packagemanager" => "utilities",
            "exercise" | "medication" | "mindfulness" | "nutrition" | "sleep" | "careprovider" => "health",
            _ => return None,
        })
    };
    let main = |name: &str| -> Option<&'static str> {
        Some(match name {
            "audiovideo" => "video",
            "development" => "develop",
            "education" | "science" => "learning",
            "game" => "games",
            "graphics" => "graphics",
            "network" | "utility" | "system" | "settings" => "utilities",
            "office" => "office",
            "healthfitness" => "health",
            _ => return None,
        })
    };
    // Flathub's search writes them in lower case ("audiovideo"), the rest as the
    // specification does ("AudioVideo").
    let names: Vec<String> = names.iter().map(|name| name.as_ref().to_lowercase()).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let is_game = names.contains(&"game");
    let mut found: Vec<&'static str> = Vec::new();
    // A game is a game first, whatever else it is filed under.
    if is_game {
        found.push("games");
    }
    for name in &names {
        if let Some(key) = narrow(name).filter(|key| !found.contains(key)) {
            found.push(key);
        }
    }
    if found.is_empty() {
        for name in &names {
            if let Some(key) = main(name).filter(|key| !found.contains(key)) {
                found.push(key);
            }
        }
    }
    found.truncate(2);
    let kind = if is_game {
        names.iter().find_map(|name| match *name {
            "actiongame" => Some("action"),
            "adventuregame" => Some("adventure"),
            "arcadegame" => Some("arcade"),
            "boardgame" | "cardgame" => Some("board"),
            "blocksgame" | "logicgame" => Some("puzzle"),
            "kidsgame" => Some("kids"),
            "roleplaying" => Some("rpg"),
            "shooter" => Some("shooter"),
            "simulation" => Some("simulation"),
            "sportsgame" => Some("sports"),
            "strategygame" => Some("strategy"),
            "launcherstore" | "gametool" => Some("launchers"),
            _ => None,
        })
    } else {
        None
    };
    (found, kind)
}

/// The Snap Store's 20 categories.
pub fn snap(name: &str) -> Filed {
    match name {
        "art-and-design" | "photo-and-video" => category("graphics"),
        "books-and-reference" | "news-and-weather" => category("reading"),
        "development" | "server-and-cloud" => category("develop"),
        "education" | "science" => category("learning"),
        "entertainment" => category("video"),
        "finance" | "productivity" => category("office"),
        "games" => category("games"),
        "health-and-fitness" => category("health"),
        "music-and-audio" => category("music"),
        "social" => category("chat"),
        "devices-and-iot" | "personalisation" | "security" | "utilities" => category("utilities"),
        // "featured" is the store's own pick, not a kind of app.
        _ => NOTHING,
    }
}

/// F-Droid's categories (117 since May 2026, `config/categories.yml` in fdroiddata).
pub fn fdroid(name: &str) -> Filed {
    if let Some(kind) = game_kind(name) {
        // Its game kinds are named "Action Game", "Puzzle Game" and so on.
        if plain(name).ends_with(" game") || ["Dice", "Visual Novel"].contains(&name) {
            return game(kind);
        }
    }
    match name {
        "Emulator" => category("games"),
        "Game Helper" => game("launchers"),
        "Browser" => category("browsers"),
        "Email" | "Forum" | "Messaging" | "Phone & SMS" | "Social Network" | "Voice & Video Chat" => category("chat"),
        "Audiobook" | "Ebook Reader" | "News" | "Reading" | "Religion" | "Weather" => category("reading"),
        "Ambient Sound" | "Lyrics" | "Music Practice Tool" | "Podcast" | "Radio" | "Recorder" => category("music"),
        "Cast" | "Local Media Player" | "Multimedia" | "Online Media Player" => category("video"),
        "Camera" | "Draw" | "Gallery" | "Graphics" | "OCR" => category("graphics"),
        "Calendar & Agenda" | "Contact" | "Finance Manager" | "Inventory" | "Note" | "Schedule" | "Task"
        | "Text Editor" | "Time Tracker" | "Wallet" | "Writing" => category("office"),
        "Science & Education" | "Translation & Dictionary" => category("learning"),
        "Code & Forge" | "Development" => category("develop"),
        "Covid" | "Diet" | "Digital Wellbeing" | "Habit Tracker" | "Health Manager" | "Medication" | "Meditation"
        | "Mental Health" | "Sports & Health" | "Workout" => category("health"),
        "Market & Price" | "Shopping List" => category("shopping"),
        "AI Chat"
        | "Alarm Clock"
        | "App Manager"
        | "App Store & Updater"
        | "Battery"
        | "Bookmark"
        | "Calculator"
        | "Clock"
        | "Cloud Storage & File Sync"
        | "Connectivity"
        | "DNS & Hosts"
        | "Download"
        | "Emergency Action"
        | "File Encryption & Vault"
        | "File Manager"
        | "File Transfer"
        | "Firewall"
        | "Flashlight"
        | "Icon Pack"
        | "Internet"
        | "Keyboard & IME"
        | "Launcher"
        | "Location Tracker & Sharer"
        | "Navigation"
        | "Network Analyzer"
        | "Notification"
        | "Pass Wallet"
        | "Password & 2FA"
        | "Public Transport"
        | "Push"
        | "Recipe Manager"
        | "Remote Access"
        | "Remote Controller"
        | "Security"
        | "Speech Recognizer"
        | "Stopwatch"
        | "System"
        | "Text Encryption"
        | "Text to Speech"
        | "Theming"
        | "Timer"
        | "Unit Convertor"
        | "Volume"
        | "VPN & Proxy"
        | "Wallpaper" => category("utilities"),
        _ => NOTHING,
    }
}

/// Google Play's 32 app and 17 game categories, by the ids in its addresses
/// (`/store/apps/category/VIDEO_PLAYERS`).
pub fn play(id: &str) -> Filed {
    if let Some(genre) = id.strip_prefix("GAME_") {
        // Casino games are gambling, which Crumpet Store never recommends.
        return match genre {
            "CASINO" => NOTHING,
            other => game_kind(other).map(game).unwrap_or(category("games")),
        };
    }
    match id {
        "GAME" => category("games"),
        "ART_AND_DESIGN" | "PHOTOGRAPHY" => category("graphics"),
        "BOOKS_AND_REFERENCE" | "COMICS" | "NEWS_AND_MAGAZINES" | "WEATHER" => category("reading"),
        "BUSINESS" | "FINANCE" | "PRODUCTIVITY" => category("office"),
        "COMMUNICATION" | "DATING" | "SOCIAL" => category("chat"),
        "EDUCATION" => category("learning"),
        "ENTERTAINMENT" | "VIDEO_PLAYERS" => category("video"),
        "HEALTH_AND_FITNESS" | "MEDICAL" => category("health"),
        "LIBRARIES_AND_DEMO" => category("develop"),
        "MUSIC_AND_AUDIO" => category("music"),
        "SHOPPING" => category("shopping"),
        "AUTO_AND_VEHICLES" | "MAPS_AND_NAVIGATION" | "PERSONALIZATION" | "TOOLS" => category("utilities"),
        // Beauty, events, food, home, lifestyle, parenting, sports and travel: kinds
        // Crumpet Store has no category for yet.
        _ => NOTHING,
    }
}

/// Apple's categories and game subcategories, by name, as its lookup gives them
/// ("Graphics & Design").
pub fn apple(name: &str) -> Filed {
    match plain(name).as_str() {
        "games" => category("games"),
        "books" | "magazines and newspapers" | "news" | "reference" | "weather" => category("reading"),
        "business" | "finance" | "productivity" => category("office"),
        "developer tools" => category("develop"),
        "education" => category("learning"),
        "entertainment" => category("video"),
        "graphics and design" | "photo and video" => category("graphics"),
        "health and fitness" | "medical" => category("health"),
        "music" => category("music"),
        "navigation" | "utilities" => category("utilities"),
        "safari extensions" => category("browsers"),
        "shopping" => category("shopping"),
        "social networking" => category("chat"),
        "casino" => NOTHING,
        other => game_kind(other).map(game).unwrap_or(NOTHING),
    }
}

/// The Microsoft Store's categories and game genres, by name ("Photo + video").
pub fn msstore(name: &str) -> Filed {
    match plain(name).as_str() {
        "games" | "gaming" => category("games"),
        "books and reference" | "news and weather" => category("reading"),
        "business" | "personal finance" | "productivity" => category("office"),
        "developer tools" => category("develop"),
        "education" => category("learning"),
        "entertainment" => category("video"),
        "health and fitness" | "medical" => category("health"),
        "multimedia design" | "photo and video" => category("graphics"),
        "music" => category("music"),
        "navigation and maps" | "personalization" | "security" | "utilities and tools" => category("utilities"),
        "shopping" => category("shopping"),
        "social" => category("chat"),
        "casino" | "other" => NOTHING,
        other => game_kind(other).map(game).unwrap_or(NOTHING),
    }
}

/// Steam's genres: games by kind, and the software Steam sells by category.
pub fn steam(genre: &str) -> Filed {
    match plain(genre).as_str() {
        "animation and modeling" | "design and illustration" | "photo editing" => category("graphics"),
        "audio production" => category("music"),
        "video production" => category("video"),
        "education" | "software training" => category("learning"),
        "game development" | "web publishing" => category("develop"),
        "utilities" => category("utilities"),
        "accounting" => category("office"),
        other => game_kind(other).map(game).unwrap_or(NOTHING),
    }
}

/// GOG's genres (all games): their kind.
pub fn gog(genre: &str) -> Filed {
    game_kind(genre).map(game).unwrap_or(category("games"))
}

/// A tag or topic someone typed for their own app (winget's tags, GitHub's topics, the
/// AUR's keywords): only the few that plainly name a kind. Anything else is noise for
/// filing, however useful for "similar apps".
pub fn word(tag: &str) -> Filed {
    match plain(tag).as_str() {
        "browser" | "web browser" => category("browsers"),
        "video player" | "media player" | "video" | "streaming" => category("video"),
        "music player" | "audio player" | "music" | "podcast" | "podcasts" => category("music"),
        "game" | "games" | "gaming" => category("games"),
        "messenger" | "chat" | "email client" | "irc" | "matrix client" | "xmpp" => category("chat"),
        "office" | "spreadsheet" | "word processor" | "notes" | "note taking" => category("office"),
        "image editor" | "photo editor" | "graphics" | "drawing" | "painting" => category("graphics"),
        "ide" | "code editor" | "development" | "devtools" | "developer tools" => category("develop"),
        "file manager" | "system monitor" | "backup" | "utility" | "utilities" => category("utilities"),
        "ebook reader" | "rss reader" | "feed reader" | "news" => category("reading"),
        "education" | "learning" => category("learning"),
        "fitness" | "health" => category("health"),
        _ => NOTHING,
    }
}

/// Does what a source said put an app under this category, and, when `game` is
/// named, under this kind of game?
pub fn holds(filed: Filed, key: &str, game: Option<&str>) -> bool {
    filed.category == Some(key) && game.is_none_or(|kind| filed.game == Some(kind))
}

/// Of a store's own names for kinds of app, those that `file` puts under this
/// category (and kind of game): what to ask that store for to fill a category page.
pub fn names_under<'a>(names: &[&'a str], file: impl Fn(&str) -> Filed, key: &str, game: Option<&str>) -> Vec<&'a str> {
    names.iter().copied().filter(|name| holds(file(name), key, game)).collect()
}

/// Do these freedesktop categories put an app under this category (and kind of game)?
pub fn freedesktop_holds<S: AsRef<str>>(names: &[S], key: &str, game: Option<&str>) -> bool {
    let (keys, kind) = freedesktop(names);
    keys.contains(&key) && game.is_none_or(|wanted| kind == Some(wanted))
}

/// The Snap Store's 20 categories, as `/v2/snaps/categories` listed them on 2026-12-03.
pub const SNAP: [&str; 20] = [
    "art-and-design",
    "books-and-reference",
    "development",
    "devices-and-iot",
    "education",
    "entertainment",
    "featured",
    "finance",
    "games",
    "health-and-fitness",
    "music-and-audio",
    "news-and-weather",
    "personalisation",
    "photo-and-video",
    "productivity",
    "science",
    "security",
    "server-and-cloud",
    "social",
    "utilities",
];

/// F-Droid's 117 categories, as `config/categories.yml` in fdroiddata names them.
pub fn fdroid_names() -> Vec<&'static str> {
    include_str!("map/fdroid-categories.txt").lines().filter(|name| !name.is_empty()).collect()
}

/// Google Play's 32 app and 17 game categories and "GAME", as the ids in its addresses.
pub const PLAY: [&str; 50] = [
    "ART_AND_DESIGN",
    "AUTO_AND_VEHICLES",
    "BEAUTY",
    "BOOKS_AND_REFERENCE",
    "BUSINESS",
    "COMICS",
    "COMMUNICATION",
    "DATING",
    "EDUCATION",
    "ENTERTAINMENT",
    "EVENTS",
    "FINANCE",
    "FOOD_AND_DRINK",
    "HEALTH_AND_FITNESS",
    "HOUSE_AND_HOME",
    "LIBRARIES_AND_DEMO",
    "LIFESTYLE",
    "MAPS_AND_NAVIGATION",
    "MEDICAL",
    "MUSIC_AND_AUDIO",
    "NEWS_AND_MAGAZINES",
    "PARENTING",
    "PERSONALIZATION",
    "PHOTOGRAPHY",
    "PRODUCTIVITY",
    "SHOPPING",
    "SOCIAL",
    "SPORTS",
    "TOOLS",
    "TRAVEL_AND_LOCAL",
    "VIDEO_PLAYERS",
    "WEATHER",
    "GAME",
    "GAME_ACTION",
    "GAME_ADVENTURE",
    "GAME_ARCADE",
    "GAME_BOARD",
    "GAME_CARD",
    "GAME_CASINO",
    "GAME_CASUAL",
    "GAME_EDUCATIONAL",
    "GAME_MUSIC",
    "GAME_PUZZLE",
    "GAME_RACING",
    "GAME_ROLE_PLAYING",
    "GAME_SIMULATION",
    "GAME_SPORTS",
    "GAME_STRATEGY",
    "GAME_TRIVIA",
    "GAME_WORD",
];

/// File `app` from what its source says of it: its kinds (the first two, without
/// repeats) and, for a game, its kind.
pub fn file(app: &mut crate::model::AppSummary, said: impl IntoIterator<Item = Filed>) {
    for filed in said {
        if let Some(key) = filed.category.filter(|key| !app.categories.contains(key)) {
            if app.categories.len() < 2 {
                app.categories.push(key);
            }
        }
        if app.game_kind.is_none() {
            app.game_kind = filed.game;
        }
    }
}

/// The same, from freedesktop's categories.
pub fn file_freedesktop<S: AsRef<str>>(app: &mut crate::model::AppSummary, names: &[S]) {
    let (keys, kind) = freedesktop(names);
    file(app, keys.into_iter().map(|key| Filed { category: Some(key), game: None }));
    if app.game_kind.is_none() {
        app.game_kind = kind;
    }
}

#[cfg(test)]
mod tests;
