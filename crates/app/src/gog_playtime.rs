//! Telling GOG how long the GOG games the store started were played, as GOG Galaxy
//! does, so that the time is in the person's GOG account wherever they look at it
//! (see `crumpet_fetch_accounts::gog_played`).
//!
//! Each time played is written down as it goes, and told when the game ends. One GOG
//! could not be told of (no network, GOG not answering), or one cut short because
//! the store was closed before the game, waits in a file of the store's own and is
//! told the next time a game ends, the store opens, or the person signs in to GOG.

use crate::App;
use crumpet_fetch::model::{AppId, SourceKind};
use crumpet_fetch_accounts::gog_played::{self, Session, Told};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, MutexGuard};

/// The times played that are still running, which are not told yet, and whether
/// GOG is being told of the others now. Held while the file is read or written, so
/// that a game's time is never written down while it is being told.
#[derive(Default)]
pub(crate) struct Playtime {
    running: HashSet<(String, u64, u64)>,
    telling: bool,
    /// Asked to tell while telling: a game ended meanwhile, and is told after.
    again: bool,
}

fn key(session: &Session) -> (String, u64, u64) {
    (session.user.clone(), session.game, session.started)
}

impl App {
    fn playtime(&self) -> MutexGuard<'_, Playtime> {
        self.gog_playtime.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn gog_sessions_file(&self) -> PathBuf {
        self.dirs.config.join("gog-sessions.json") // (not shown)
    }

    /// Who GOG is told of, where it is told at all: the account signed in to, unless
    /// the person switched this off.
    fn telling_gog_for(&self) -> Option<String> {
        if self.state.lock().unwrap().settings.leave_gog_playtime {
            return None;
        }
        self.gog.read().unwrap().as_ref().map(|account| account.user.clone())
    }

    /// A game is starting: where it is a GOG game the account owns, and GOG is
    /// told, the time it is played from now on. (Only on Linux, the one system where
    /// the store starts GOG games, and where the switch for it is shown.) A game the
    /// account does not own, installed under another, is not told: GOG would refuse it.
    pub(crate) fn gog_session_for(&self, id: &str) -> Option<Session> {
        if !cfg!(target_os = "linux") {
            return None;
        }
        let app = AppId::parse(id).filter(|app| app.source == SourceKind::Gog && self.owns(app))?;
        let game = app.key.parse().ok()?;
        let user = self.telling_gog_for()?;
        let session = Session { user, game, started: crumpet_fetch::state::now_unix(), seconds: 0 };
        self.playtime().running.insert(key(&session));
        Some(session)
    }

    /// The game ended at once, and is not timed: there is no time to tell.
    pub(crate) fn gog_session_over(&self, session: Option<&Session>) {
        if let Some(session) = session {
            self.playtime().running.remove(&key(session));
        }
    }

    /// The game has run `seconds` more: written down, so that a store closed before
    /// the game still has it to tell; and once it has ended, told. Where the person
    /// signed out of that account, or switched this off, meanwhile, nothing more is
    /// written down.
    pub(crate) fn gog_played_more(self: &Arc<Self>, session: &mut Session, seconds: u64, ended: bool) {
        session.seconds = session.seconds.saturating_add(seconds);
        {
            let mut playtime = self.playtime();
            if ended {
                playtime.running.remove(&key(session));
            }
            // Asked while holding it: switching off and signing out let go of the
            // file holding it too, so that this is never written down after.
            let still = self.telling_gog_for().as_deref() == Some(session.user.as_str());
            if still {
                let file = self.gog_sessions_file();
                let mut waiting = gog_played::waiting(&file);
                gog_played::note(&mut waiting, session.clone());
                if let Err(e) = gog_played::keep_waiting(&file, &waiting) {
                    eprintln!("crumpet-store: how long a GOG game was played could not be written down: {e}");
                }
            }
        }
        if ended {
            self.tell_gog_playtime();
        }
    }

    /// Tell GOG of the times played that are waiting, the account's own: one ask at a
    /// time; what GOG took, or will never take, is let go of, and the rest waits for
    /// next time. Quietly: GOG has no answer the person needs to see.
    pub(crate) fn tell_gog_playtime(self: &Arc<Self>) {
        let Some(user) = self.telling_gog_for() else { return };
        let file = self.gog_sessions_file();
        let waiting: Vec<Session> = {
            let mut playtime = self.playtime();
            if playtime.telling {
                playtime.again = true;
                return;
            }
            let waiting: Vec<Session> = gog_played::waiting(&file)
                .into_iter()
                .filter(|session| session.user == user && !playtime.running.contains(&key(session)))
                .collect();
            if waiting.is_empty() {
                return;
            }
            playtime.telling = true;
            waiting
        };
        self.job(
            move |app| {
                let told = app.tell_gog(&waiting);
                let mut playtime = app.playtime();
                playtime.telling = false;
                let again = std::mem::take(&mut playtime.again);
                let (done, failed) = told;
                // Signed out, or switched off, meanwhile: what was waiting is gone
                // already, and is not written down again.
                let still = app.telling_gog_for().as_deref() == Some(user.as_str());
                if still && !done.is_empty() {
                    let mut kept = gog_played::waiting(&file);
                    kept.retain(|session| !done.contains(&key(session)));
                    let _ = gog_played::keep_waiting(&file, &kept);
                }
                (done.into_iter().map(|(_, game, _)| game).collect::<HashSet<u64>>(), failed, again)
            },
            |app, _, (told, failed, again): (HashSet<u64>, Option<crumpet_fetch::error::Error>, bool)| {
                // What GOG says of these games' time is asked again on their pages.
                app.store_played.lock().unwrap().retain(|id, _| {
                    !id.strip_prefix("gog:").and_then(|game| game.parse().ok()).is_some_and(|game| told.contains(&game))
                });
                // Said where problems are written down, without the address, which
                // holds the account's number.
                if let Some(e) = failed {
                    let why = match e {
                        crumpet_fetch::error::Error::Status { code, .. } => format!("it answered {code}"), // (not shown)
                        crumpet_fetch::error::Error::Network(_) => "the network".to_string(), // (not shown)
                        _ => "something else".to_string(),                                    // (not shown)
                    };
                    eprintln!(
                        "crumpet-store: GOG was not told how long a game was played, and is told next time: {why}"
                    );
                } else if again {
                    // (After a failure, a game that ended meanwhile waits with the
                    // rest for next time: asking again now would most likely fail too.)
                    app.tell_gog_playtime();
                }
            },
        );
    }

    /// Tell GOG of each in turn, stopping at the first that fails (the next would
    /// most likely fail too). Says which are done with, and why it stopped.
    fn tell_gog(&self, waiting: &[Session]) -> (HashSet<(String, u64, u64)>, Option<crumpet_fetch::error::Error>) {
        let mut done = HashSet::new();
        // Only what will be sent needs GOG's key.
        if waiting.iter().all(|session| session.seconds < 60) {
            return (waiting.iter().map(key).collect(), None);
        }
        let access = match self.gog_working_key(std::time::Duration::from_secs(30 * 60), false) {
            Ok(access) => access,
            Err(e) => return (done, Some(e)),
        };
        let http = self.catalog().http();
        for session in waiting {
            // Signed out, or switched off, meanwhile: nothing more is told.
            if self.telling_gog_for().as_deref() != Some(session.user.as_str()) {
                return (done, None);
            }
            match gog_played::tell(http.as_ref(), &access, session) {
                Ok(Told::Taken) | Ok(Told::Dropped) => {
                    done.insert(key(session));
                }
                Err(e) => return (done, Some(e)),
            }
        }
        (done, None)
    }

    /// Signed out of GOG, or GOG is no longer to be told: what was waiting to be told
    /// is let go of. (A game still running is not written down again: see
    /// [`gog_played_more`](Self::gog_played_more).)
    pub(crate) fn forget_gog_playtime(&self) {
        let _playtime = self.playtime();
        let _ = gog_played::keep_waiting(&self.gog_sessions_file(), &[]);
    }
}
