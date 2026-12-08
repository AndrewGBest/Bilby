//! How long a GOG game was played, as GOG has it.
//!
//! GOG keeps, for an account, how long each game has run when it was started
//! through GOG's own program (Galaxy) or a launcher that tells GOG, such as Heroic.
//! It is asked for one game at a time, with the account's working key. Games only
//! ever started some other way have nothing there.
//!
//! The store tells GOG the same way, at the same address, how long a GOG game it
//! started ran (see [`tell`]), as Galaxy and Heroic do.
//!
//! \[The address and the answer's `time_sum`, in minutes, are as Heroic reads them
//! (`getGOGPlaytime`), and what is sent is what Heroic sends (`postPlaytimeSession`):
//! when the time began, in seconds since 1970, and how long, in whole minutes. GOG
//! says nothing there of when a game was last played. Telling was tried once with a
//! real account: three minutes of a game, sent this way, were then in its `time_sum`.\]

use crate::error::{Error, Result};
use crate::http::Http;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// GOG's address for what it knows of one account's time in one game.
pub fn url(game: u64, user: &str) -> String {
    format!("https://gameplay.gog.com/games/{game}/users/{user}/sessions")
}

/// An account's number, as GOG gives it: digits only, so that nothing else is ever
/// put into an address.
fn is_account_number(user: &str) -> bool {
    !user.is_empty() && user.len() <= 30 && user.bytes().all(|b| b.is_ascii_digit())
}

fn not_an_account() -> Error {
    Error::Unsupported("That is not a GOG account's number.".to_string())
}

/// How long the account has played the game, in seconds; nothing where GOG knows
/// of no time at all. The account's number is sent only as the digits it is.
pub fn of(http: &dyn Http, access: &str, user: &str, game: u64) -> Result<Option<u64>> {
    if !is_account_number(user) {
        return Err(not_an_account());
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

/// One time a GOG game the store started was played: on whose account, which game,
/// when it began (seconds since 1970) and how long it has run, in seconds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Session {
    pub user: String,
    pub game: u64,
    pub started: u64,
    pub seconds: u64,
}

impl Session {
    /// The same time played, however long it has run so far.
    pub fn same(&self, other: &Session) -> bool {
        self.user == other.user && self.game == other.game && self.started == other.started
    }
}

/// The most times played kept waiting to be told: beyond it, the oldest go. (A
/// device kept offline for months loses the oldest of them, not its disk.)
pub const MOST_WAITING: usize = 200;

/// What came of telling GOG of a time played.
#[derive(Debug, PartialEq, Eq)]
pub enum Told {
    /// GOG has it.
    Taken,
    /// Never to be told: under a minute, which GOG counts in whole minutes, or one
    /// GOG refused as it is and always will.
    Dropped,
}

/// Tell GOG that the account played the game for this long, with the account's
/// working key. An error is a time to try again later: GOG could not be reached, or
/// did not say.
///
/// \[Whether GOG takes the same time twice, where the store was closed after GOG
/// took it and before it was let go of, has not been tried.\]
pub fn tell(http: &dyn Http, access: &str, session: &Session) -> Result<Told> {
    if !is_account_number(&session.user) {
        return Err(not_an_account());
    }
    let minutes = session.seconds / 60;
    if minutes == 0 {
        return Ok(Told::Dropped);
    }
    let said = serde_json::json!({ "session_date": session.started, "time": minutes }).to_string();
    match http.post_signed(&url(session.game, &session.user), &format!("Bearer {access}"), &said) {
        Ok(_) => Ok(Told::Taken),
        // A key GOG no longer takes or will not have, or being asked to wait: likely
        // true of every time waiting, which waits for next time rather than going.
        Err(e @ Error::Status { code: 401 | 403 | 408 | 429, .. }) => Err(e),
        // Refused for what it is, and asking again would not change that: a game
        // GOG does not know, a time it will not have. Let go of, so that it does
        // not hold up those after it.
        Err(Error::Status { code: 400..=499, .. }) | Err(Error::NotFound(_)) => Ok(Told::Dropped),
        Err(e) => Err(e),
    }
}

/// Put a time played among those waiting to be told, in place of what was written of
/// it before (it has run longer since), the newest last.
pub fn note(waiting: &mut Vec<Session>, session: Session) {
    waiting.retain(|kept| !kept.same(&session));
    waiting.push(session);
    let over = waiting.len().saturating_sub(MOST_WAITING);
    waiting.drain(..over);
}

/// The times played waiting to be told, kept in a file of the store's own on this
/// device: nothing where there is no such file, or it is not ours.
pub fn waiting(file: &Path) -> Vec<Session> {
    let mut kept: Vec<Session> =
        std::fs::read_to_string(file).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default();
    kept.retain(|session| is_account_number(&session.user));
    let over = kept.len().saturating_sub(MOST_WAITING);
    kept.drain(..over);
    kept
}

/// Keep these times played waiting to be told; with none, no file at all.
pub fn keep_waiting(file: &Path, waiting: &[Session]) -> Result<()> {
    if waiting.is_empty() {
        return match std::fs::remove_file(file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        };
    }
    // For the person alone to read, as the settings are: what someone plays and
    // when is theirs.
    crate::state::write_private(file, serde_json::to_string(waiting)?.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use std::sync::Mutex;

    #[derive(Default)]
    struct Gog {
        asked: Mutex<Vec<(String, String)>>,
        sent: Mutex<Vec<(String, String, String)>>,
    }

    impl Http for Gog {
        fn post_signed(&self, url: &str, authorization: &str, body: &str) -> Result<String> {
            self.sent.lock().unwrap().push((url.to_string(), authorization.to_string(), body.to_string()));
            match url.rsplit('/').nth(3) {
                Some("7") => Ok(String::new()),
                Some("9") => Err(Error::Status { code: 404, url: url.to_string() }),
                Some("10") => Err(Error::Status { code: 400, url: url.to_string() }),
                Some("13") => Err(Error::Status { code: 403, url: url.to_string() }),
                Some("14") => Err(Error::Status { code: 401, url: url.to_string() }),
                Some("15") => Err(Error::Status { code: 429, url: url.to_string() }),
                Some("11") => Err(Error::Network("no network".to_string())),
                _ => Err(Error::Status { code: 503, url: url.to_string() }),
            }
        }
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

    fn session(game: u64, seconds: u64) -> Session {
        Session { user: "48628349957132247".to_string(), game, started: 1_765_000_000, seconds }
    }

    #[test]
    fn gog_is_told_when_a_game_was_played_and_for_how_many_whole_minutes() {
        let gog = Gog::default();
        assert_eq!(tell(&gog, "WORKING", &session(7, 3 * 60 + 59)).unwrap(), Told::Taken);
        let sent = gog.sent.lock().unwrap()[0].clone();
        assert_eq!(sent.0, "https://gameplay.gog.com/games/7/users/48628349957132247/sessions");
        assert_eq!(sent.1, "Bearer WORKING");
        let said: serde_json::Value = serde_json::from_str(&sent.2).unwrap();
        assert_eq!(said, serde_json::json!({ "session_date": 1_765_000_000u64, "time": 3 }));
    }

    #[test]
    fn what_gog_will_never_take_is_dropped_and_the_rest_tried_again() {
        let gog = Gog::default();
        // Under a minute: not even asked.
        assert_eq!(tell(&gog, "WORKING", &session(7, 59)).unwrap(), Told::Dropped);
        assert!(gog.sent.lock().unwrap().is_empty());
        // A game GOG does not know, or a time it will not have.
        assert_eq!(tell(&gog, "WORKING", &session(9, 600)).unwrap(), Told::Dropped);
        assert_eq!(tell(&gog, "WORKING", &session(10, 600)).unwrap(), Told::Dropped);
        // A key GOG no longer takes or will not have, being asked to wait, no
        // network, or GOG not answering as it should: later.
        assert!(tell(&gog, "WORKING", &session(13, 600)).is_err());
        assert!(tell(&gog, "WORKING", &session(14, 600)).is_err());
        assert!(tell(&gog, "WORKING", &session(15, 600)).is_err());
        assert!(tell(&gog, "WORKING", &session(11, 600)).is_err());
        assert!(tell(&gog, "WORKING", &session(12, 600)).is_err());
        // An account's number that is not one is never put into an address.
        let before = gog.sent.lock().unwrap().len();
        let odd = Session { user: "1/../2".to_string(), ..session(7, 600) };
        assert!(tell(&gog, "WORKING", &odd).is_err());
        assert_eq!(gog.sent.lock().unwrap().len(), before);
    }

    #[test]
    fn a_time_played_is_written_down_once_however_often_it_grows() {
        let mut waiting = Vec::new();
        note(&mut waiting, session(7, 300));
        note(&mut waiting, session(8, 60));
        note(&mut waiting, session(7, 600));
        assert_eq!(waiting, vec![session(8, 60), session(7, 600)]);
        // Another time the same game was played is another session.
        note(&mut waiting, Session { started: 1_765_100_000, ..session(7, 60) });
        assert_eq!(waiting.len(), 3);
        // Only so many: the oldest go.
        for n in 0..MOST_WAITING as u64 {
            note(&mut waiting, Session { started: n, ..session(1, 60) });
        }
        assert_eq!(waiting.len(), MOST_WAITING);
        assert_eq!(waiting[0].started, 0);
    }

    #[test]
    fn times_waiting_are_kept_privately_and_nothing_is_left_once_all_are_told() {
        let folder = std::env::temp_dir().join(format!("bilby-gog-sessions-{}", std::process::id()));
        let file = folder.join("gog-sessions.json");
        let _ = std::fs::remove_dir_all(&folder);
        assert!(waiting(&file).is_empty());
        keep_waiting(&file, &[session(7, 600), Session { user: "x".to_string(), ..session(8, 60) }]).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o077, 0);
        }
        // What is not an account's number is not read back as one.
        assert_eq!(waiting(&file), vec![session(7, 600)]);
        keep_waiting(&file, &[]).unwrap();
        assert!(!file.exists());
        keep_waiting(&file, &[]).unwrap();
        std::fs::write(&file, "not ours").unwrap();
        assert!(waiting(&file).is_empty());
        let _ = std::fs::remove_dir_all(&folder);
    }
}
