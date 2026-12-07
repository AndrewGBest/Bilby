//! The names of what a GOG account owns.
//!
//! Signing in tells the store which products an account owns, as numbers (see
//! `gog_account`). To show them as a list of games, each number needs its name and
//! picture. GOG's public listing gives those for many products in one answer, to
//! anyone, with no key: so the person's sign-in is not used for this at all.
//!
//! What was learnt is kept in the cache folder, so each product is asked about
//! once. It can be thrown away: it is asked for again.
//!
//! [Run against api.gog.com on 2026-12-05: four products in one answer, each with
//! `id`, `title`, `game_type` and `images.logo2x`; sixty in one request were refused
//! (400), so they are asked for fifty at a time.]

use crate::http::Http;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;

/// How many products one request asks about.
const AT_A_TIME: usize = 50;

/// One product an account owns, as much of it as a list needs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Title {
    pub id: u64,
    /// Empty where GOG had nothing to say of the number (it no longer lists it).
    #[serde(default)]
    pub title: String,
    /// Its picture, at one of GOG's own picture addresses; empty with none.
    #[serde(default)]
    pub picture: String,
    /// `game`, `pack` or `dlc`, as GOG writes them.
    #[serde(default)]
    pub kind: String,
}

impl Title {
    /// Something to install and play by itself: not extra content for another game
    /// (found on that game's page), and not a number GOG says nothing of.
    pub fn is_a_game(&self) -> bool {
        !self.title.is_empty() && self.kind != "dlc"
    }
}

/// GOG's public address for what it says of several products at once.
pub fn url(ids: &[u64]) -> String {
    let ids: Vec<String> = ids.iter().map(u64::to_string).collect();
    format!("https://api.gog.com/products?ids={}", ids.join(","))
}

/// One of GOG's own picture addresses, as a full one; nothing for any other.
fn picture(address: &str) -> String {
    let full = if address.starts_with("//") { format!("https:{address}") } else { address.to_string() };
    let host = full.strip_prefix("https://").and_then(|rest| rest.split('/').next()).unwrap_or("");
    // A host is letters, digits, dots and dashes: nothing that could make the part
    // looked at here not be where the address leads (a name before an "@").
    let plain_host = host.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-');
    let own = plain_host
        && full.strip_prefix("https://").is_some_and(|rest| rest.contains('/'))
        && (host == "images.gog.com"
            || host == "images.gog-statics.com"
            || (host.starts_with("images-") && host.ends_with(".gog-statics.com")));
    let plain = !full.chars().any(|c| c.is_whitespace() || c.is_control() || matches!(c, '?' | '#' | '@' | '\\'));
    if own && plain && full.len() <= 300 {
        full
    } else {
        String::new()
    }
}

/// What one answer says of the products asked about. Only those asked about are
/// taken from it, each once. Nothing where the answer is not a list at all: that is
/// not GOG speaking (a sign-in page of the network's own, say), and says nothing of
/// what GOG knows.
fn read(answer: &str, asked: &[u64]) -> Option<Vec<Title>> {
    #[derive(Deserialize)]
    struct Product {
        id: u64,
        #[serde(default)]
        title: Option<String>,
        #[serde(default)]
        game_type: Option<String>,
        #[serde(default)]
        images: Option<Images>,
    }
    #[derive(Deserialize)]
    struct Images {
        #[serde(default)]
        logo2x: Option<String>,
    }
    let products: Vec<serde_json::Value> = serde_json::from_str(answer).ok()?;
    let mut found: Vec<Title> = Vec::new();
    for product in products.into_iter().filter_map(|one| serde_json::from_value::<Product>(one).ok()) {
        if !asked.contains(&product.id) || found.iter().any(|have| have.id == product.id) {
            continue;
        }
        let title: String = product.title.unwrap_or_default().trim().chars().take(200).collect();
        let kind = product.game_type.unwrap_or_default();
        found.push(Title {
            id: product.id,
            title,
            picture: product
                .images
                .and_then(|images| images.logo2x)
                .map(|address| picture(&address))
                .unwrap_or_default(),
            kind: if matches!(kind.as_str(), "game" | "pack" | "dlc") { kind } else { String::new() },
        });
    }
    Some(found)
}

/// What GOG calls these products, asked fifty at a time: each one it named. Nothing
/// is kept (they are not the account's own).
pub fn names(http: &dyn Http, ids: &[u64]) -> Vec<Title> {
    ids.chunks(AT_A_TIME)
        .filter_map(|some| read(&http.get(&url(some)).ok()?, some))
        .flatten()
        .filter(|title| !title.title.is_empty())
        .collect()
}

/// What is known of each product the account owns, in the order of their names:
/// read from `kept` (a file in the cache folder), and GOG asked about the rest,
/// fifty at a time, for as long as `going` says to. What GOG answered is kept,
/// also that it had nothing to say of a number; what it did not answer (no network)
/// is asked for again next time.
pub fn of(http: &dyn Http, kept: &Path, owned: &[u64], going: &dyn Fn() -> bool) -> Vec<Title> {
    let mut known: HashMap<u64, Title> = std::fs::read_to_string(kept)
        .ok()
        .and_then(|text| serde_json::from_str::<Vec<Title>>(&text).ok())
        .unwrap_or_default()
        .into_iter()
        .map(|title| (title.id, title))
        .collect();
    let missing: Vec<u64> = owned.iter().copied().filter(|id| !known.contains_key(id)).collect();
    let mut learnt = false;
    for some in missing.chunks(AT_A_TIME) {
        if !going() {
            break;
        }
        let Some(said) = http.get(&url(some)).ok().and_then(|answer| read(&answer, some)) else { break };
        for id in some {
            let title = said.iter().find(|title| title.id == *id).cloned();
            known.insert(
                *id,
                title.unwrap_or(Title { id: *id, title: String::new(), picture: String::new(), kind: String::new() }),
            );
        }
        learnt = true;
    }
    // Not written once told to stop: signed out meanwhile, nothing of the account is
    // to be kept.
    if learnt && going() {
        // Only what the account owns now is kept. Written beside and moved into
        // place, so that a half-written file is never read.
        let mut keep: Vec<&Title> = owned.iter().filter_map(|id| known.get(id)).collect();
        keep.sort_by_key(|title| title.id);
        if let (Some(folder), Ok(text)) = (kept.parent(), serde_json::to_string(&keep)) {
            let beside = kept.with_extension("writing");
            if std::fs::create_dir_all(folder).is_ok() && std::fs::write(&beside, text).is_ok() {
                let _ = std::fs::rename(&beside, kept);
            }
        }
    }
    let mut titles: Vec<Title> = owned.iter().filter_map(|id| known.get(id).cloned()).collect();
    titles.sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase()).then(a.id.cmp(&b.id)));
    titles.dedup_by_key(|title| title.id);
    titles
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::{Error, Result};
    use std::sync::Mutex;

    /// Answers as GOG does for the numbers it knows (odd ones here), and notes what
    /// it was asked.
    #[derive(Default)]
    struct Gog {
        asked: Mutex<Vec<String>>,
        down: Mutex<bool>,
        garbled: Mutex<bool>,
    }

    impl Http for Gog {
        fn get(&self, url: &str) -> Result<String> {
            self.asked.lock().unwrap().push(url.to_string());
            if *self.down.lock().unwrap() {
                return Err(Error::Network("no network".to_string()));
            }
            if *self.garbled.lock().unwrap() {
                return Ok("<html>Sign in to this network</html>".to_string());
            }
            let ids =
                url.strip_prefix("https://api.gog.com/products?ids=").ok_or_else(|| Error::NotFound(url.into()))?;
            let products: Vec<String> = ids
                .split(',')
                .filter_map(|id| id.parse::<u64>().ok())
                .filter(|id| id % 2 == 1)
                .map(|id| {
                    let kind = if id == 9 { "dlc" } else { "game" };
                    format!(
                        r#"{{"id":{id},"title":" Game {id} ","game_type":"{kind}","images":{{"logo2x":"//images-4.gog-statics.com/p{id}.jpg"}}}}"#
                    )
                })
                .collect();
            // And something nobody asked about, which is not to be taken.
            Ok(format!(r#"[{},{{"id":4242,"title":"Not asked for","game_type":"game"}}]"#, products.join(",")))
        }
        fn download(&self, url: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
            Err(Error::NotFound(url.to_string()))
        }
    }

    #[test]
    fn what_an_account_owns_is_named_once_and_kept() {
        let folder = std::env::temp_dir().join(format!("bilby-gog-titles-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let kept = folder.join("cache").join("gog-owned.json");
        let gog = Gog::default();
        let owned: Vec<u64> = (1..=120).collect();
        let titles = of(&gog, &kept, &owned, &|| true);
        // Asked fifty at a time, and nothing but numbers goes into the address.
        let asked = gog.asked.lock().unwrap().clone();
        assert_eq!(asked.len(), 3);
        assert!(asked[0].starts_with("https://api.gog.com/products?ids=1,2,3,") && asked[0].ends_with(",50"));
        assert_eq!(asked[2].matches(',').count(), 19);
        // All 120 are known of, the even ones as numbers GOG says nothing of.
        assert_eq!(titles.len(), 120);
        let games: Vec<&Title> = titles.iter().filter(|title| title.is_a_game()).collect();
        assert_eq!(games.len(), 59, "sixty odd numbers, one of them extra content");
        assert!(games.iter().all(|title| title.id % 2 == 1 && title.id != 9 && title.id != 4242));
        // By name, as people read them; trimmed; with a full picture address.
        assert_eq!(games[0].title, "Game 1");
        assert_eq!(games[1].title, "Game 101");
        assert_eq!(games[0].picture, "https://images-4.gog-statics.com/p1.jpg");
        // A second time nothing is asked: it is all in the file.
        assert_eq!(of(&gog, &kept, &owned, &|| true), titles);
        assert_eq!(gog.asked.lock().unwrap().len(), 3);
        // One more owned: only that one is asked about. One no longer owned is dropped.
        let mut now: Vec<u64> = (2..=121).collect();
        let more = of(&gog, &kept, &now, &|| true);
        assert_eq!(gog.asked.lock().unwrap().last().unwrap(), "https://api.gog.com/products?ids=121");
        assert!(more.iter().any(|title| title.id == 121) && !more.iter().any(|title| title.id == 1));
        // With no network, what is known is still shown, and the rest is asked for
        // again next time rather than written down as unknown.
        *gog.down.lock().unwrap() = true;
        now.push(123);
        let offline = of(&gog, &kept, &now, &|| true);
        assert_eq!(offline.len(), 120);
        *gog.down.lock().unwrap() = false;
        assert!(of(&gog, &kept, &now, &|| true).iter().any(|title| title.id == 123 && title.is_a_game()));
        // An answer that is not GOG's list (a network's own sign-in page) is not
        // taken for "GOG knows nothing of these": they are asked about again.
        *gog.garbled.lock().unwrap() = true;
        now.push(127);
        assert!(!of(&gog, &kept, &now, &|| true).iter().any(|title| title.id == 127));
        *gog.garbled.lock().unwrap() = false;
        assert!(of(&gog, &kept, &now, &|| true).iter().any(|title| title.id == 127 && title.is_a_game()));
        // Told to stop, nothing is asked.
        let before = gog.asked.lock().unwrap().len();
        now.push(125);
        of(&gog, &kept, &now, &|| false);
        assert_eq!(gog.asked.lock().unwrap().len(), before);
        // A file that is not ours is passed over, not trusted.
        std::fs::write(&kept, "not json").unwrap();
        assert_eq!(of(&gog, &kept, &[1, 3], &|| true).len(), 2);
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn only_gogs_own_pictures_and_kinds_are_taken() {
        assert_eq!(picture("//images-1.gog-statics.com/a.png"), "https://images-1.gog-statics.com/a.png");
        assert_eq!(picture("https://images.gog.com/a.png"), "https://images.gog.com/a.png");
        for not in [
            "https://images-@evil.org#.gog-statics.com",
            "https://images-x@evil.org/.gog-statics.com/a",
            "https://images.gog.com",
            "http://images.gog.com/a.png",
            "https://example.org/a.png",
            "//images-1.gog-statics.com.evil.org/a",
            "https://images.gog.com/a?b",
            "file:///etc/passwd",
            "",
        ] {
            assert_eq!(picture(not), "", "{not}");
        }
        let said = read(
            r#"[{"id":1,"title":"A","game_type":"script","images":{"logo2x":"https://example.org/x"}},{"id":1,"title":"Again"},{"no":"id"},7,{"id":2}]"#,
            &[1, 2],
        );
        let said = said.unwrap();
        assert_eq!(said.len(), 2);
        assert_eq!((said[0].title.as_str(), said[0].kind.as_str(), said[0].picture.as_str()), ("A", "", ""));
        assert!(!said[1].is_a_game());
        assert!(read("not json", &[1]).is_none() && read(r#"{"id":1}"#, &[1]).is_none());
        assert_eq!(read("[]", &[1]), Some(Vec::new()));
    }
}
