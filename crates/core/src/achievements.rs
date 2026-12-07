//! A game's achievements, as the person has them: which they have earned and when,
//! and how rare each is among everyone who plays it.
//!
//! Steam says, for an account and a game, with the account's own Steam Web API key
//! (see `steam_qr::owned_with_key`): which of the game's achievements it has, with
//! their names and descriptions in a language asked for; the game's list of them
//! says which are hidden until earned; and, to anyone, the share of its players
//! who have each. Nothing is written anywhere: it is asked again when the page is.
//!
//! GOG keeps them for an account and a game where the game was played through
//! GOG's own program (Galaxy) or a launcher that tells GOG: asked with a key for
//! that game (as its cloud saves are; see `gog_saves::game_key`), each with its
//! name, what earns it, whether it is shown before it is earned, when it was earned
//! and how rare it is, all in one answer.
//!
//! \[Steam's addresses and answers are as Steam documents its Web API
//! (`ISteamUserStats`); run against Steam with a Web API key on 2026-12-07. GOG's
//! are as the Galaxy-compatible launchers read them (comet, Heroic's gogdl); run
//! against GOG with a real account on 2026-12-07, in English (`en-US`): one game
//! answered with its 87 achievements, two with none. GOG's other locales, and
//! more than one page of answers (GOG gives up to a thousand at once), not tried.\]

use crate::error::{Error, Result};
use crate::http::Http;
use serde::Deserialize;

/// Where Steam says which achievements an account has in a game.
pub const STEAM_PLAYER_URL: &str = "https://api.steampowered.com/ISteamUserStats/GetPlayerAchievements/v1/";
/// Where Steam lists a game's achievements, with which are hidden.
pub const STEAM_SCHEMA_URL: &str = "https://api.steampowered.com/ISteamUserStats/GetSchemaForGame/v2/";
/// Where Steam says what share of a game's players have each.
pub const STEAM_GLOBAL_URL: &str =
    "https://api.steampowered.com/ISteamUserStats/GetGlobalAchievementPercentagesForApp/v2/";

/// GOG's address for one account's achievements in one game, by the game's client.
pub fn gog_url(client: &str, user: &str) -> String {
    format!("https://gameplay.gog.com/clients/{client}/users/{user}/achievements")
}

/// The most achievements taken from one game: far more than any game has.
const MOST: usize = 5_000;

/// One achievement, as the person has it.
#[derive(Debug, Clone, PartialEq)]
pub struct Achievement {
    pub name: String,
    /// What earns it. Empty where the game keeps that hidden until it is earned.
    pub about: String,
    /// When it was earned, in seconds since the Unix epoch; `None` while it is not.
    /// (0 where it was earned before the store noted when.)
    pub earned: Option<u64>,
    /// The share of the game's players who have it, in percent, where known.
    pub percent: Option<f32>,
    /// Hidden until earned: neither its name nor what earns it is shown until then.
    pub hidden: bool,
}

/// A game's achievements, earned first (latest first), then the rest, the most
/// commonly earned first: the next ones within reach.
pub fn in_order(mut list: Vec<Achievement>) -> Vec<Achievement> {
    list.sort_by(|a, b| match (a.earned, b.earned) {
        (Some(a), Some(b)) => b.cmp(&a),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => {
            b.percent.unwrap_or(-1.0).partial_cmp(&a.percent.unwrap_or(-1.0)).unwrap_or(std::cmp::Ordering::Equal)
        }
    });
    list
}

/// The account's achievements in one Steam game, asked with its own Web API key and
/// named in `language` (as Steam names languages: `german`). `None` where the game
/// has none. An error from here never repeats an address, because the key is in it.
pub fn steam(http: &dyn Http, key: &str, steamid: &str, game: u32, language: &str) -> Result<Option<Vec<Achievement>>> {
    let plain = |word: &str, most: usize| {
        !word.is_empty() && word.len() <= most && word.chars().all(|c| c.is_ascii_alphanumeric())
    };
    if !plain(key, 64) {
        return Err(Error::Unsupported("That is not a Steam Web API key.".into()));
    }
    if !plain(steamid, 20) || !plain(language, 20) {
        return Err(Error::Unsupported("That is not a Steam account's number.".into()));
    }
    let asked = format!("key={key}&steamid={steamid}&appid={game}&l={language}");
    let player = match http.get_private(&format!("{STEAM_PLAYER_URL}?{asked}")) {
        Ok(text) => text,
        // A game with no achievements (or none Steam shares): Steam answers 400.
        Err(Error::Status { code: 400, .. }) | Err(Error::NotFound(_)) => return Ok(None),
        Err(Error::Status { code, .. }) => return Err(Error::Status { code, url: STEAM_PLAYER_URL.to_string() }),
        Err(Error::Network(_)) => return Err(Error::Network("Steam could not be reached.".into())),
        Err(_) => return Err(Error::Parse("Steam's answer could not be read.".into())),
    };
    // Which are hidden, and how rare each is: worth having, not worth failing over.
    let schema = http.get_private(&format!("{STEAM_SCHEMA_URL}?key={key}&appid={game}&l={language}")).ok();
    let global = http.get(&format!("{STEAM_GLOBAL_URL}?gameid={game}")).ok();
    read_steam(&player, schema.as_deref(), global.as_deref())
        .ok_or_else(|| Error::Parse("Steam's answer could not be read.".into()))
}

/// The account's achievements in one GOG game, asked with a key for that game (its
/// client's) and named in `locale` (as GOG names them: `en-US`). `None` where the
/// game has none, or GOG keeps none for the account.
pub fn gog(http: &dyn Http, access: &str, client: &str, user: &str, locale: &str) -> Result<Option<Vec<Achievement>>> {
    let plain = |word: &str, most: usize| {
        !word.is_empty() && word.len() <= most && word.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    };
    if !plain(user, 30) {
        return Err(Error::Unsupported("That is not a GOG account's number.".into()));
    }
    if !plain(client, 128) || !plain(locale, 10) {
        return Err(Error::Unsupported("GOG's answer could not be read.".into()));
    }
    let answer = match http
        .get_signed(&format!("{}?locale={locale}", gog_url(client, user)), &format!("Bearer {access}"))
    {
        Ok(answer) => answer,
        Err(Error::NotFound(_)) | Err(Error::Status { code: 404, .. }) => return Ok(None),
        Err(Error::Status { code, .. }) => return Err(Error::Status { code, url: "https://gameplay.gog.com/".into() }),
        Err(e) => return Err(e),
    };
    read_gog(&answer).ok_or_else(|| Error::Parse("GOG's answer could not be read.".into()))
}

/// What GOG's answer says. `None` where it is not GOG's answer at all.
fn read_gog(text: &str) -> Option<Option<Vec<Achievement>>> {
    #[derive(Deserialize)]
    struct Answer {
        items: Vec<serde_json::Value>,
    }
    // Each field as it may come, `null` too: one odd field must not lose the rest.
    #[derive(Deserialize)]
    struct Item {
        #[serde(default)]
        achievement_key: Option<String>,
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        description: Option<String>,
        /// Shown before it is earned.
        #[serde(default)]
        visible: Option<bool>,
        #[serde(default)]
        date_unlocked: Option<String>,
        #[serde(default)]
        rarity: Option<f64>,
    }
    let answer: Answer = serde_json::from_str(text).ok()?;
    let short = |text: &str, most: usize| text.trim().chars().take(most).collect::<String>();
    let list: Vec<Achievement> = answer
        .items
        .into_iter()
        .filter_map(|one| serde_json::from_value::<Item>(one).ok())
        .take(MOST)
        .map(|item| {
            let name = item.name.filter(|name| !name.trim().is_empty()).or(item.achievement_key).unwrap_or_default();
            let earned = item
                .date_unlocked
                .as_deref()
                .filter(|date| !date.trim().is_empty())
                .map(|date| crate::indexers::unix_of_date(date).and_then(|at| u64::try_from(at).ok()).unwrap_or(0));
            Achievement {
                name: short(&name, 200),
                about: short(item.description.as_deref().unwrap_or_default(), 500),
                earned,
                percent: item.rarity.filter(|r| r.is_finite() && (0.0..=100.0).contains(r)).map(|r| r as f32),
                hidden: item.visible == Some(false),
            }
        })
        .collect();
    Some((!list.is_empty()).then(|| in_order(list)))
}

/// What Steam's three answers say together. `None` where the first is not Steam's
/// answer at all; `Some(None)` where the game has no achievements.
fn read_steam(player: &str, schema: Option<&str>, global: Option<&str>) -> Option<Option<Vec<Achievement>>> {
    #[derive(Deserialize)]
    struct Player {
        playerstats: Stats,
    }
    #[derive(Deserialize, Default)]
    #[serde(default)]
    struct Stats {
        success: bool,
        achievements: Vec<serde_json::Value>,
    }
    #[derive(Deserialize)]
    struct Got {
        apiname: String,
        #[serde(default)]
        achieved: u8,
        #[serde(default)]
        unlocktime: u64,
        #[serde(default)]
        name: String,
        #[serde(default)]
        description: String,
    }
    let stats = serde_json::from_str::<Player>(player).ok()?.playerstats;
    if !stats.success || stats.achievements.is_empty() {
        return Some(None);
    }
    // Which are hidden, by their names inside the game. Where the game's list did not
    // come (Steam busy), any not yet earned might be: none of those is shown, rather
    // than one spoilt.
    let hidden: Option<Vec<String>> = schema
        .and_then(|text| serde_json::from_str::<serde_json::Value>(text).ok())
        .and_then(|value| value.pointer("/game/availableGameStats/achievements").cloned())
        .and_then(|list| list.as_array().cloned())
        .map(|list| {
            list.iter()
                .filter(|one| one.get("hidden").and_then(|hidden| hidden.as_u64()) == Some(1))
                .filter_map(|one| one.get("name").and_then(|name| name.as_str()).map(str::to_string))
                .collect()
        });
    // How rare: Steam writes the share as a number, or as a number in a string.
    let shares: Vec<(String, f32)> = global
        .and_then(|text| serde_json::from_str::<serde_json::Value>(text).ok())
        .and_then(|value| value.pointer("/achievementpercentages/achievements").cloned())
        .and_then(|list| list.as_array().cloned())
        .unwrap_or_default()
        .iter()
        .filter_map(|one| {
            let name = one.get("name")?.as_str()?.to_string();
            let percent = match one.get("percent")? {
                serde_json::Value::Number(n) => n.as_f64()?,
                serde_json::Value::String(text) => text.trim().parse().ok()?,
                _ => return None,
            };
            (percent.is_finite() && (0.0..=100.0).contains(&percent)).then_some((name, percent as f32))
        })
        .collect();
    let short = |text: &str, most: usize| text.trim().chars().take(most).collect::<String>();
    let list: Vec<Achievement> = stats
        .achievements
        .into_iter()
        .filter_map(|one| serde_json::from_value::<Got>(one).ok())
        .take(MOST)
        .map(|got| {
            let name = if got.name.trim().is_empty() { got.apiname.clone() } else { got.name.clone() };
            Achievement {
                name: short(&name, 200),
                about: short(&got.description, 500),
                earned: (got.achieved == 1).then_some(got.unlocktime),
                percent: shares.iter().find(|(name, _)| *name == got.apiname).map(|(_, percent)| *percent),
                hidden: match &hidden {
                    Some(hidden) => hidden.contains(&got.apiname),
                    None => got.achieved != 1,
                },
            }
        })
        .collect();
    Some((!list.is_empty()).then(|| in_order(list)))
}

#[cfg(test)]
mod tests;
