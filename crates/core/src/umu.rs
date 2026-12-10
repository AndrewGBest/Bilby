//! Which game a Windows game is, to the fixes Proton shares with Lutris and Heroic.
//!
//! Proton carries fixes for particular games (a library put in first, a setting, a
//! launcher skipped), and finds a game's by its number in the "umu database", which
//! the people behind the launcher Crumpet Store uses keep. A game bought on Steam has that
//! number already; one from another store has to be looked up, by the store and
//! the store's own number for it. Looked up, a game set up from the person's GOG
//! library runs with the fixes people have already worked out for it, with no run
//! recipe written for it here.
//!
//! One question is sent, to the database's own address: the store's name and the
//! game's number there. Nothing of the person or the device.
//!
//! [Asked of the real service on 2026-12-05: it knows 209 games from GOG, each by
//! GOG's product number, and answers `[]` for one it does not know. A game from a
//! real GOG library that it knows was set up the same day, and Proton's own log
//! named the game by what was looked up here.]

use crate::http::Http;

/// The database's public address for one question.
const ASK: &str = "https://umu.openwinecomponents.org/umu_api.php"; // (not shown)

/// A game's number in the database as it is written there: `umu-61500`,
/// `umu-starcitizen`. Checked, since it is put into a file a shell reads.
pub fn id_ok(id: &str) -> bool {
    id.strip_prefix("umu-").is_some_and(|rest| {
        (1..=48).contains(&rest.len())
            && rest.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    })
}

/// A store as the database names it: `gog`, `egs`, `amazon`.
pub fn store_ok(store: &str) -> bool {
    (1..=24).contains(&store.len()) && store.chars().all(|c| c.is_ascii_lowercase())
}

/// The game's number in the database, from the database's answer: the first entry
/// that has a usable one.
pub fn id_in(answer: &str) -> Option<String> {
    let entries: Vec<serde_json::Value> = serde_json::from_str(answer).ok()?;
    entries.iter().filter_map(|entry| entry["umu_id"].as_str()).find(|id| id_ok(id)).map(str::to_string)
}

/// Ask the database for a game by its store and the store's own number or name for
/// it. `Ok(None)` when it does not know the game, which then runs as any program
/// does. An error when it could not be asked or gave no answer that can be read:
/// that is not "unknown", and whoever asks must not forget a game over it.
pub fn lookup(http: &dyn Http, store: &str, codename: &str) -> crate::error::Result<Option<String>> {
    let plain = (1..=64).contains(&codename.len()) && codename.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    if !store_ok(store) || !plain {
        return Ok(None);
    }
    let answer = http.get(&format!("{ASK}?store={store}&codename={codename}"))?;
    // (Its answer is always a list, empty for a game it does not know.)
    serde_json::from_str::<Vec<serde_json::Value>>(&answer)?;
    Ok(id_in(&answer))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_databases_answer_is_read_and_checked() {
        // As the database answered for a real game.
        let answer = r#"[{"title":"Age of Wonders","umu_id":"umu-61500","acronym":"aow","codename":"1207658883","store":"gog","exe_string":null,"notes":null}]"#;
        assert_eq!(id_in(answer).as_deref(), Some("umu-61500"));
        assert_eq!(id_in("[]"), None);
        assert_eq!(id_in("<html>down</html>"), None);
        // A number that is not one, or that would mean something to a shell, is not taken.
        assert_eq!(id_in(r#"[{"umu_id":"61500"},{"umu_id":"umu-x'; rm -rf ~"},{"umu_id":null}]"#), None);
        assert_eq!(
            id_in(r#"[{"umu_id":"umu-$(x)"},{"umu_id":"umu-starcitizen"}]"#).as_deref(),
            Some("umu-starcitizen")
        );
        assert!(
            id_ok("umu-default") && !id_ok("umu-") && !id_ok("default") && !id_ok(&format!("umu-{}", "a".repeat(49)))
        );
        assert!(store_ok("gog") && !store_ok("GOG") && !store_ok("") && !store_ok("g&x=1"));
    }

    #[test]
    fn one_question_is_asked_and_only_of_what_can_be_asked() {
        use std::sync::Mutex;
        struct Database(Mutex<Vec<String>>);
        impl Http for Database {
            fn get(&self, url: &str) -> crate::error::Result<String> {
                self.0.lock().unwrap().push(url.to_string());
                if url.ends_with("codename=500") {
                    return Ok("<html>Service unavailable</html>".to_string());
                }
                if url.ends_with("codename=404") {
                    return Err(crate::error::Error::NotFound(url.to_string()));
                }
                Ok(match url.ends_with("codename=1207658883") {
                    true => r#"[{"umu_id":"umu-61500","store":"gog"}]"#.to_string(),
                    false => "[]".to_string(),
                })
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
        let database = Database(Mutex::default());
        assert_eq!(lookup(&database, "gog", "1207658883").unwrap().as_deref(), Some("umu-61500"));
        assert_eq!(lookup(&database, "gog", "7").unwrap(), None);
        // Out of reach, or answering with something that is no answer: not "unknown".
        assert!(lookup(&database, "gog", "500").is_err() && lookup(&database, "gog", "404").is_err());
        database.0.lock().unwrap().truncate(2);
        // Nothing that could add to the question is sent at all.
        for (store, codename) in [("gog", "7&store=egs"), ("gog", ""), ("go g", "7"), ("gog", "../7")] {
            assert_eq!(lookup(&database, store, codename).unwrap(), None);
        }
        assert_eq!(
            *database.0.lock().unwrap(),
            [
                "https://umu.openwinecomponents.org/umu_api.php?store=gog&codename=1207658883",
                "https://umu.openwinecomponents.org/umu_api.php?store=gog&codename=7",
            ]
        );
    }
}
