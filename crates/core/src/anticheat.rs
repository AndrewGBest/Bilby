//! Games whose anti-cheat keeps them from being played on Linux.
//!
//! Many online games watch for cheating with a program that runs beside them. Some
//! of those programs do not work through Proton, and some games' makers have chosen
//! to turn Linux away (Riot's Vanguard, for League of Legends and VALORANT): the game
//! installs, then will not start or is thrown out of its matches. Steam names a
//! kernel-level anti-cheat on a game's page, which says nothing of Linux, and players'
//! reports of a game that runs well alone can hide it. Valve tests Steam games on
//! SteamOS and says when anti-cheat is why one fails (`steam::VALVE`), and its word
//! comes first (`advice::runs_line`). AreWeAntiCheatYet keeps a list by hand of what
//! each such game does under Proton, at Steam and elsewhere: on Linux, Crumpet Store marks
//! the ones it lists as broken or denied, on tiles and where Valve has not tested.
//!
//! The list comes with Crumpet Store (`data/anticheat.json`, cut down to those two kinds; see
//! `data/SOURCES.md`) and is fetched again once a day (`load`), because games change
//! their minds, both ways.

use crate::http::Http;
use crate::model::{AppId, SourceKind};
use crate::platform::{Os, Platform};
use serde::Deserialize;
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, RwLock};
use std::time::{Duration, SystemTime};

/// Where the list is kept.
pub const LIST: &str = "https://raw.githubusercontent.com/AreWeAntiCheatYet/AreWeAntiCheatYet/HEAD/games.json";
/// Where people can read about one game, and correct the list.
pub const PAGE: &str = "https://areweanticheatyet.com/";
const MAX_AGE: Duration = Duration::from_secs(24 * 60 * 60);

/// What a game's anti-cheat does on Linux, where it keeps the game from being played.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Block {
    /// Its makers have turned Linux away on purpose.
    Denied,
    /// Its anti-cheat does not work through Proton (it could; nobody has made it).
    Broken,
}

/// A game the list says cannot be played here, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Blocked {
    /// The game's name on the list.
    pub game: String,
    pub block: Block,
    /// The anti-cheat programs it uses: "Vanguard", "Easy Anti-Cheat".
    pub anticheats: Vec<String>,
    /// The game's own page at AreWeAntiCheatYet: what the list says of it, and
    /// where each thing was said.
    pub page: Option<String>,
}

impl Blocked {
    /// The answer to "will it run here?" for this game, a sentence at a time (each is
    /// put into the person's language by itself).
    pub fn sentences(&self) -> Vec<String> {
        // Whose word it is comes first, then why, then what that means here.
        let names = self.anticheats.join(", ");
        let said = match (self.block, names.is_empty()) {
            (Block::Denied, false) => format!(
                "AreWeAntiCheatYet reports that it does not work on Linux because its makers have set its anti-cheat ({names}) to refuse Proton."
            ),
            (Block::Denied, true) => "AreWeAntiCheatYet reports that it does not work on Linux because its makers have set its anti-cheat to refuse Proton.".to_string(),
            (Block::Broken, false) => format!(
                "AreWeAntiCheatYet reports that it does not work on Linux because its anti-cheat ({names}) does not support Proton."
            ),
            (Block::Broken, true) => "AreWeAntiCheatYet reports that it does not work on Linux because its anti-cheat does not support Proton.".to_string(),
        };
        vec![said, "It will not start here, or cannot play online.".to_string()]
    }

    /// The same, in the few words a tile has room for.
    pub fn alert(&self) -> &'static str {
        match self.block {
            Block::Denied => "Blocked on Linux",
            Block::Broken => "Anti-cheat fails on Linux",
        }
    }
}

/// One game as the list writes it. Only what Crumpet Store uses is read.
#[derive(Deserialize)]
struct Entry {
    name: String,
    #[serde(default)]
    status: String,
    #[serde(default)]
    native: bool,
    #[serde(default)]
    anticheats: Vec<String>,
    #[serde(default, rename = "storeIds")]
    store_ids: StoreIds,
    /// The last part of the game's page's address there: `apex-legends`.
    #[serde(default)]
    slug: String,
}

#[derive(Deserialize, Default)]
struct StoreIds {
    #[serde(default)]
    steam: Option<String>,
}

/// The list, as Crumpet Store looks things up in it.
#[derive(Debug, Default)]
pub struct Known {
    by_steam: HashMap<String, Blocked>,
    by_name: HashMap<String, Blocked>,
}

impl Known {
    pub fn len(&self) -> usize {
        self.by_steam.len().max(self.by_name.len())
    }

    pub fn is_empty(&self) -> bool {
        self.by_steam.is_empty() && self.by_name.is_empty()
    }
}

/// Letters and digits only, in small letters: "VALORANT" and "Valorant", "Tom
/// Clancy's Rainbow Six® Siege" and "Tom Clancys Rainbow Six Siege" are one name.
fn squash(name: &str) -> String {
    name.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// Read the list, as published or as it came with Crumpet Store. `None` for anything that is
/// not one, or is empty: a broken download does not unmark every game.
pub fn parse(text: &str) -> Option<Known> {
    let entries: Vec<Entry> = serde_json::from_str(text).ok()?;
    let mut known = Known::default();
    for entry in entries {
        let block = match entry.status.as_str() {
            "Denied" => Block::Denied,
            "Broken" => Block::Broken,
            _ => continue,
        };
        // A game with a version made for Linux does not go through Proton.
        if entry.native {
            continue;
        }
        // Letters, digits and `-_.` ("me_ion", "skate.", "mission花札"), and nothing
        // that could lead out of the game's own page.
        let slug_ok = !entry.slug.is_empty()
            && !entry.slug.starts_with('.')
            && !entry.slug.contains("..")
            && entry.slug.chars().all(|c| c.is_alphanumeric() || "-_.".contains(c));
        let page = slug_ok.then(|| format!("{PAGE}game/{}", entry.slug)); // (not shown)
        let blocked = Blocked { game: entry.name.clone(), block, anticheats: entry.anticheats, page };
        if let Some(steam) = entry.store_ids.steam.filter(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()))
        {
            known.by_steam.insert(steam, blocked.clone());
        }
        // "Counter-Strike 2 (FACEIT)" is the game on someone else's servers, with their
        // anti-cheat: not the game as a store sells it.
        if !entry.name.contains('(') {
            known.by_name.insert(squash(&entry.name), blocked);
        }
    }
    (!known.is_empty()).then_some(known)
}

fn now() -> &'static RwLock<Option<Arc<Known>>> {
    static NOW: RwLock<Option<Arc<Known>>> = RwLock::new(None);
    &NOW
}

/// The list in use: the one fetched last, or the one that came with Crumpet Store.
fn known() -> Arc<Known> {
    if let Some(known) = now().read().unwrap().clone() {
        return known;
    }
    let bundled = Arc::new(parse(include_str!("../data/anticheat.json")).unwrap_or_default());
    now().write().unwrap().get_or_insert(bundled).clone()
}

/// Fetch the list again where the copy kept in `dir` is more than a day old, and use
/// it. False where nothing changed: no newer list could be had.
pub fn load(http: &dyn Http, dir: &Path) -> bool {
    let path = dir.join("anticheat.json");
    let fresh = std::fs::metadata(&path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| SystemTime::now().duration_since(t).ok())
        .is_some_and(|age| age < MAX_AGE);
    let kept = || std::fs::read_to_string(&path).ok().and_then(|text| parse(&text));
    let fetched = if fresh {
        None
    } else {
        http.get(LIST).ok().filter(|text| parse(text).is_some()).inspect(|text| {
            let _ = std::fs::create_dir_all(dir).and_then(|_| std::fs::write(&path, text));
        })
    };
    match fetched.as_deref().and_then(parse).or_else(kept) {
        Some(known) => {
            *now().write().unwrap() = Some(Arc::new(known));
            true
        }
        None => false,
    }
}

/// Programs at other sources that are games on the list, by their ids: Riot's
/// installers at winget are one for each region. An id that ends in a dot stands for
/// every id that begins with it.
const PROGRAMS: &[(&str, &str)] = &[
    ("winget:RiotGames.LeagueOfLegends.", "League of Legends"),
    ("winget:RiotGames.Valorant.", "Valorant"),
    ("winget:Roblox.Roblox", "Roblox"),
];

/// Is this a game whose anti-cheat keeps it from being played on this device? Only
/// on Linux, where Windows games run through Proton; a game is matched by its Steam
/// number, by its name at GOG (a shop of games only, where a name is a game's), or by
/// a program's id that is known to be one (`PROGRAMS`).
pub fn of(id: &AppId, name: &str, platform: &Platform) -> Option<Blocked> {
    if platform.os != Os::Linux {
        return None;
    }
    let known = known();
    match id.source {
        SourceKind::Steam => known.by_steam.get(&id.key).cloned(),
        SourceKind::Gog => known.by_name.get(&squash(name)).cloned(),
        SourceKind::Winget => {
            let text = id.to_string();
            let game = PROGRAMS.iter().find_map(|(known_id, game)| {
                let fits = if known_id.ends_with('.') {
                    text.len() > known_id.len()
                        && text.get(..known_id.len()).is_some_and(|start| start.eq_ignore_ascii_case(known_id))
                } else {
                    text.eq_ignore_ascii_case(known_id)
                };
                fits.then_some(*game)
            })?;
            known.by_name.get(&squash(game)).cloned()
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::Result;

    fn linux() -> Platform {
        Platform::preset("linux-x64-arch").unwrap()
    }

    fn id(text: &str) -> AppId {
        AppId::parse(text).unwrap()
    }

    #[test]
    fn riots_games_and_others_that_turn_linux_away_are_marked_on_linux_only() {
        let lol = of(&id("winget:RiotGames.LeagueOfLegends.EUW"), "League of Legends", &linux()).unwrap();
        assert_eq!((lol.block, lol.anticheats.as_slice()), (Block::Denied, ["Vanguard".to_string()].as_slice()));
        // Whose word it is, and why: the anti-cheat by name, and a page to read more.
        assert!(lol.sentences()[0].starts_with("AreWeAntiCheatYet reports"), "{:?}", lol.sentences());
        assert!(lol.sentences()[0].contains("Vanguard"), "{:?}", lol.sentences());
        assert_eq!(lol.page.as_deref(), Some("https://areweanticheatyet.com/game/league-of-legends"));
        assert_eq!(of(&id("winget:RiotGames.Valorant.NA"), "VALORANT", &linux()).unwrap().block, Block::Denied);
        // Apex Legends at Steam, by its number, whatever its name there.
        assert_eq!(of(&id("steam:1172470"), "Apex Legends™", &linux()).unwrap().game, "Apex Legends");
        // PUBG's anti-cheat does not work through Proton; nobody turned Linux away.
        assert_eq!(of(&id("steam:578080"), "PUBG", &linux()).unwrap().block, Block::Broken);
        // On Windows each runs as it was made to.
        let windows = Platform::preset("windows-x64").unwrap();
        assert!(of(&id("winget:RiotGames.LeagueOfLegends.EUW"), "League of Legends", &windows).is_none());
    }

    #[test]
    fn what_runs_and_what_only_shares_a_name_is_left_alone() {
        // Elden Ring's anti-cheat works through Proton; Counter-Strike 2 is made for Linux.
        assert!(of(&id("steam:1245620"), "ELDEN RING", &linux()).is_none());
        assert!(of(&id("steam:730"), "Counter-Strike 2", &linux()).is_none());
        // Rust the game is on the list. Rust the programming language is not a game.
        assert!(of(&id("steam:252490"), "Rust", &linux()).is_some());
        assert!(of(&id("winget:Rustlang.Rust.MSVC"), "Rust", &linux()).is_none());
        assert!(of(&id("flathub:org.rust.Rust"), "Rust", &linux()).is_none());
        // Roblox's player is blocked; its Studio, for making games, is not.
        assert!(of(&id("winget:Roblox.Roblox"), "Roblox", &linux()).is_some());
        assert!(of(&id("winget:Roblox.RobloxStudio"), "Roblox Studio", &linux()).is_none());
        // The game on someone else's servers is not the game as it is sold.
        let known = parse(
            r#"[{"name": "Dota 2 (FACEIT)", "status": "Broken", "anticheats": ["FACEIT"]},
                {"name": "Rust", "status": "Denied", "anticheats": ["Easy Anti-Cheat"]}]"#,
        )
        .unwrap();
        assert_eq!(known.by_name.keys().collect::<Vec<_>>(), ["rust"]);
        // An address the list did not mean is not made into a link.
        let odd = parse(r#"[{"name": "X", "slug": "../../evil.example", "status": "Denied"}]"#).unwrap();
        assert_eq!(odd.by_name["x"].page, None);
    }

    struct Answer(&'static str);
    impl Http for Answer {
        fn get(&self, url: &str) -> Result<String> {
            assert_eq!(url, LIST);
            match self.0 {
                "" => Err(crate::error::Error::Network("offline".into())),
                text => Ok(text.to_string()),
            }
        }
        fn download(&self, _: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
            unreachable!()
        }
    }

    #[test]
    fn a_list_that_is_not_one_does_not_unmark_anything() {
        assert!(parse("<html>rate limited</html>").is_none() && parse("[]").is_none());
        let dir = std::env::temp_dir().join(format!("bilby-anticheat-{}", std::process::id()));
        // Offline, with nothing kept: nothing changes, and the list that came along stays.
        assert!(!load(&Answer(""), &dir));
        assert!(!load(&Answer("{\"oops\": 1}"), &dir));
        assert!(known().len() > 300);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
