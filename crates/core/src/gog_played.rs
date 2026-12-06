//! How long a GOG game was played, as GOG has it.
//!
//! GOG keeps, for an account, how long each game has run when it was started
//! through GOG's own program (Galaxy) or a launcher that tells GOG, such as Heroic.
//! It is asked for one game at a time, with the account's working key. Games only
//! ever started some other way have nothing there.
//!
//! \[The address and the answer's `time_sum`, in minutes, are as Heroic reads them
//! (`getGOGPlaytime`). GOG says nothing there of when a game was last played.\]

use crate::error::{Error, Result};
use crate::http::Http;

/// GOG's address for what it knows of one account's time in one game.
pub fn url(game: u64, user: &str) -> String {
    format!("https://gameplay.gog.com/games/{game}/users/{user}/sessions")
}

/// How long the account has played the game, in seconds; nothing where GOG knows
/// of no time at all. The account's number is sent only as the digits it is.
pub fn of(http: &dyn Http, access: &str, user: &str, game: u64) -> Result<Option<u64>> {
    if user.is_empty() || user.len() > 30 || !user.bytes().all(|b| b.is_ascii_digit()) {
        return Err(Error::Unsupported("That is not a GOG account's number.".to_string()));
    }
    let answer = match http.get_signed(&url(game, user), &format!("Bearer {access}")) {
        Ok(answer) => answer,
        // Never played through GOG: it has no such record.
        Err(Error::NotFound(_)) | Err(Error::Status { code: 404, .. }) => return Ok(None),
        Err(e) => return Err(e),
    };
    let said: serde_json::Value =
        serde_json::from_str(&answer).map_err(|_| Error::Parse("GOG's answer could not be read.".into()))?;
    // An answer that says nothing of a sum is not the one expected: an error, not
    // "never played".
    let sum = said.get("time_sum").ok_or_else(|| Error::Parse("GOG's answer could not be read.".into()))?;
    let minutes = sum.as_f64().filter(|sum| sum.is_finite() && *sum > 0.0);
    // More than a lifetime is not a time.
    Ok(minutes.map(|minutes| (minutes.min(60_000_000.0) * 60.0) as u64))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use std::sync::Mutex;

    #[derive(Default)]
    struct Gog {
        asked: Mutex<Vec<(String, String)>>,
    }

    impl Http for Gog {
        fn get(&self, url: &str) -> Result<String> {
            Err(Error::NotFound(url.to_string()))
        }
        fn download(&self, url: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
            Err(Error::NotFound(url.to_string()))
        }
        fn get_signed(&self, url: &str, authorization: &str) -> Result<String> {
            self.asked.lock().unwrap().push((url.to_string(), authorization.to_string()));
            match url.rsplit('/').nth(3) {
                Some("7") => Ok(r#"{"time_sum":125}"#.to_string()),
                Some("8") => Ok(r#"{"time_sum":0}"#.to_string()),
                Some("9") => Err(Error::Status { code: 404, url: url.to_string() }),
                Some("10") => Ok("<html>".to_string()),
                Some("13") => Ok(r#"{"sessions":[]}"#.to_string()),
                Some("11") => Ok(r#"{"time_sum":"a lot"}"#.to_string()),
                _ => Err(Error::Status { code: 401, url: url.to_string() }),
            }
        }
    }

    #[test]
    fn gog_is_asked_how_long_one_game_was_played() {
        let gog = Gog::default();
        assert_eq!(of(&gog, "WORKING", "48628349957132247", 7).unwrap(), Some(125 * 60));
        assert_eq!(
            gog.asked.lock().unwrap()[0],
            (
                "https://gameplay.gog.com/games/7/users/48628349957132247/sessions".to_string(),
                "Bearer WORKING".to_string()
            )
        );
        // No time, no record, and a made-up amount are all "nothing known".
        assert_eq!(of(&gog, "WORKING", "1", 8).unwrap(), None);
        assert_eq!(of(&gog, "WORKING", "1", 9).unwrap(), None);
        assert_eq!(of(&gog, "WORKING", "1", 11).unwrap(), None);
        // An answer that is not GOG's, or a refusal, is an error, not "never played".
        assert!(of(&gog, "WORKING", "1", 10).is_err());
        assert!(of(&gog, "WORKING", "1", 12).is_err());
        assert!(of(&gog, "WORKING", "1", 13).is_err(), "an answer of another shape");
        // An account's number that is not one is never put into an address.
        let before = gog.asked.lock().unwrap().len();
        for odd in ["", "1/../2", "x", "1?a=b"] {
            assert!(of(&gog, "WORKING", odd, 7).is_err(), "{odd}");
        }
        assert_eq!(gog.asked.lock().unwrap().len(), before);
    }
}
