//! A Steam Web API key for the person's own account, kept to keep their hours and
//! library up to date (see `crumpet_fetch_signin::apikey`).
//!
//! Offered once, after a sign-in in Crumpet Store's own window, and only taken on the
//! person's word: an existing key is read from Steam's page; where there is none,
//! the person accepts Steam's Web API terms here, Crumpet Store asks Steam for one, and they
//! approve it in the Steam app on their phone. The key is kept in the system's
//! keyring and nowhere else. Removed, or signed out, it is forgotten, and taken
//! away on Steam too where Crumpet Store made it.

use crate::text::l;
use crate::{App, AppWindow, Store};
use crumpet_fetch::Error;
use crumpet_fetch_accounts::secrets;
use slint::{ComponentHandle, SharedString};
use std::path::PathBuf;
use std::sync::Arc;

/// Steam's Web API terms, for the person to read before accepting them.
const TERMS: &str = "https://steamcommunity.com/dev/apiterms"; // (not shown)

/// What the key's window said: the key (and whether Crumpet Store made it), or one word.
enum Answer {
    Key { key: String, made: bool },
    Word(String),
}

fn answer_of(line: &str) -> Option<Answer> {
    let said: serde_json::Value = serde_json::from_str(line.trim()).ok()?;
    if let Some(key) = said.get("apikey").and_then(|key| key.as_str()) {
        let plain = key.len() == 32 && key.chars().all(|c| c.is_ascii_hexdigit());
        let made = said.get("made").and_then(|made| made.as_bool()).unwrap_or(false);
        return plain.then(|| Answer::Key { key: key.to_string(), made });
    }
    said.get("state").and_then(|state| state.as_str()).map(|word| Answer::Word(word.to_string()))
}

impl App {
    /// Where it is noted that a key is kept ("made" by Crumpet Store, or "read" from one the
    /// person had): never the key itself, which is in the keyring.
    pub(crate) fn steam_key_marker(&self) -> PathBuf {
        self.dirs.config.join("steam-key") // (not shown)
    }

    fn steam_key_declined(&self) -> PathBuf {
        self.dirs.config.join("steam-key-declined") // (not shown)
    }

    /// Is a key kept, and did Crumpet Store make it?
    pub(crate) fn steam_key_kept(&self) -> Option<bool> {
        std::fs::read_to_string(self.steam_key_marker()).ok().map(|said| said.starts_with("made"))
    }

    /// The account the kept key is for: a key is never used for another one.
    pub(crate) fn steam_key_account(&self) -> Option<String> {
        let said = std::fs::read_to_string(self.steam_key_marker()).ok()?;
        said.split_whitespace().nth(1).map(str::to_string)
    }

    /// Where it is noted that a key Crumpet Store made is still to be taken away on Steam
    /// (the store was closed, or Steam did not answer, when it was asked): tried
    /// again at the next start, and said in Settings until it is done.
    fn revoke_owed(&self) -> PathBuf {
        self.dirs.config.join("steam-key-revoke-owed") // (not shown)
    }

    /// After a sign-in in Crumpet Store's own window: offered, once, unless a key is kept or
    /// the person said not now.
    pub fn offer_steam_key(&self, ui: &AppWindow) {
        if self.steam_key_kept().is_none() && !self.steam_key_declined().exists() {
            ui.global::<Store>().set_steam_key_state(1);
        }
    }

    /// Said in Settings: `state` as `steam-key-state` has it, and the words for 5.
    fn say_steam_key(&self, ui: &AppWindow, state: i32, note: &str) {
        let store = ui.global::<Store>();
        store.set_steam_key_state(state);
        store.set_steam_key_note(if note.is_empty() { SharedString::new() } else { l(note) });
    }

    /// The person's answer in Settings: 1 yes (look for a key), 0 not now, 2 accept
    /// Steam's terms (ask Steam for a key), 3 stop or close, 4 remove the key, 5 read
    /// the terms.
    pub fn steam_key_answer(self: &Arc<Self>, ui: &AppWindow, answer: i32) {
        match answer {
            0 => {
                let _ = std::fs::write(self.steam_key_declined(), "");
                self.say_steam_key(ui, 0, "");
            }
            1 => {
                self.say_steam_key(ui, 5, "Looking for your key on Steam's page…");
                self.steam_key_task("steam-key-read"); // (not shown)
            }
            2 => {
                self.say_steam_key(ui, 3, "");
                self.steam_key_task("steam-key-make"); // (not shown)
            }
            3 => {
                if ui.global::<Store>().get_steam_key_state() == 3 {
                    crate::accounts::close_signin_window();
                }
                let kept = self.steam_key_kept().is_some();
                self.say_steam_key(ui, if kept { 4 } else { 0 }, "");
            }
            4 => self.remove_steam_key(ui, false),
            5 => {
                let _ = (self.browser)(TERMS);
            }
            _ => {}
        }
    }

    /// Run the key's window (unseen; it shows itself only where Steam's page is not
    /// as expected while a key is being made), and take what it says.
    fn steam_key_task(self: &Arc<Self>, task: &'static str) {
        let session = self.dirs.config.join("steam-session");
        self.job(
            move |app| (app.signin)(task, &session),
            move |app, ui, said: crumpet_fetch::Result<Option<String>>| {
                let said = match said {
                    Ok(Some(line)) => answer_of(&line),
                    Ok(None) => Some(Answer::Word("closed".into())),
                    Err(Error::Network(_)) => Some(Answer::Word("no-answer".into())),
                    Err(_) => None,
                };
                match said {
                    Some(Answer::Key { key, made }) => app.keep_steam_key(ui, &key, made),
                    Some(Answer::Word(word)) => {
                        let (state, note) = match word.as_str() {
                            "none" => (2, ""),
                            "needs-authenticator" => (5, "Steam makes a key only for accounts that use Steam Guard in the Steam app on a phone. Your hours are still brought up to date each day while Steam keeps you signed in here."),
                            "not-allowed" => (5, "Steam does not make a key for this account: it asks for a confirmed email address and some money spent on Steam. Your hours are still brought up to date each day while Steam keeps you signed in here."),
                            "signed-out" => (5, "Steam's page asked for a sign-in. Sign in to Steam again, then try once more."),
                            "refused" => (5, "Steam did not make a key. Try again later."),
                            "no-answer" if task == "steam-key-make" => (5, "It was not approved in time. Try again when you have your phone at hand."),
                            "closed" => (0, ""),
                            _ => (5, "Steam's page was not as Crumpet Store expected. Nothing was changed."),
                        };
                        app.say_steam_key(ui, state, note);
                    }
                    None => app.say_steam_key(ui, 5, "Steam's page was not as Crumpet Store expected. Nothing was changed."),
                }
            },
        );
    }

    /// Kept in the keyring, and noted (not the key) beside the settings. Then the
    /// hours and library are brought up to date with it at once.
    fn keep_steam_key(self: &Arc<Self>, ui: &AppWindow, key: &str, made: bool) {
        let Some(account) = self.steam.read().unwrap().as_ref().map(|account| account.steamid.clone()) else {
            return self.say_steam_key(ui, 0, "");
        };
        if let Err(e) = self.keeper.put(secrets::STEAM_KEY, key) {
            return self.say_steam_key(ui, 5, &format!("The key could not be kept: {e}"));
        }
        let _ = std::fs::write(self.steam_key_marker(), format!("{} {account}", if made { "made" } else { "read" }));
        // Where no keyring answered, it is in a file only the person can read, as their
        // other sign-ins are then: said, not hidden.
        let in_file = self.keeper.place() == secrets::Place::File;
        self.say_steam_key(
            ui,
            4,
            if in_file { "No system keyring answered here, so the key is in a file only you can read." } else { "" },
        );
        let _ = std::fs::remove_file(self.dirs.config.join("steam-refreshed"));
        self.refresh_steam_quietly(ui);
    }

    /// The key is forgotten here, and, where Crumpet Store made it, taken away on Steam too
    /// (in the window, signed in from before). `signing_out`: the window's own Steam
    /// session goes afterwards, once that is done.
    pub(crate) fn remove_steam_key(self: &Arc<Self>, ui: &AppWindow, signing_out: bool) {
        let made = self.steam_key_kept() == Some(true);
        self.keeper.forget(secrets::STEAM_KEY);
        let _ = std::fs::remove_file(self.steam_key_marker());
        if !signing_out {
            let _ = std::fs::write(self.steam_key_declined(), "");
        }
        self.say_steam_key(ui, 0, "");
        // What was shown with it goes with it.
        crate::achievements::clear_achievements_of(ui, "steam:"); // (not shown)
        let session = self.dirs.config.join("steam-session");
        if !made {
            if signing_out {
                let _ = std::fs::remove_dir_all(&session);
            }
            return;
        }
        // Noted first: closed before Steam has answered, it is asked again next time.
        let _ = std::fs::write(self.revoke_owed(), "");
        self.revoke_steam_key(ui, signing_out);
    }

    /// Ask Steam, in the window signed in from before, to take away the key Crumpet Store
    /// made. Only Steam's own word that it is gone counts as done; anything else is
    /// said, and the asking is owed. `signing_out`: the window's own Steam session goes
    /// afterwards, unless the person has signed in again meanwhile.
    fn revoke_steam_key(self: &Arc<Self>, ui: &AppWindow, signing_out: bool) {
        let session = self.dirs.config.join("steam-session");
        let generation = self.steam_generation.load(std::sync::atomic::Ordering::SeqCst);
        let _ = ui;
        self.job(
            move |app| (app.signin)("steam-key-revoke", &session), // (not shown)
            move |app, ui, said: crumpet_fetch::Result<Option<String>>| {
                let revoked = matches!(said.ok().flatten().and_then(|line| answer_of(&line)), Some(Answer::Word(word)) if word == "revoked");
                if revoked {
                    let _ = std::fs::remove_file(app.revoke_owed());
                }
                // Signed in again meanwhile: the window's session is the new sign-in's.
                let again = app.steam_generation.load(std::sync::atomic::Ordering::SeqCst) != generation;
                if signing_out && !again {
                    let _ = std::fs::remove_dir_all(app.dirs.config.join("steam-session"));
                }
                if !revoked {
                    let note = "The key Crumpet Store made could not be taken away on Steam just now. Crumpet Store asks again next time it starts, or you can remove it on Steam's own page for it.";
                    if signing_out {
                        app.toast(ui, note, true);
                    } else {
                        app.say_steam_key(ui, 5, note);
                    }
                }
            },
        );
    }

    /// At start: a key Crumpet Store made that is still to be taken away on Steam is asked
    /// for again, where the window's session is still there to ask with.
    pub fn settle_owed_revoke(self: &Arc<Self>, ui: &AppWindow) {
        if !self.revoke_owed().exists() {
            return;
        }
        if self.dirs.config.join("steam-session").is_dir() && self.steam_key_kept().is_none() {
            self.revoke_steam_key(ui, self.steam.read().unwrap().is_none());
        } else if self.steam_key_kept().is_none() {
            // Nothing left to ask with: said once, and no longer owed.
            let _ = std::fs::remove_file(self.revoke_owed());
            self.toast(ui, "A Steam Web API key Crumpet Store made may still be on your Steam account. You can remove it on Steam's own page for it.", true);
        }
    }

    /// A sign-in as another account than the kept key's: the key is not this one's.
    /// Forgotten here (it is never used for another account), and, where Crumpet Store made
    /// it, the person is told it may still be on the other account.
    pub(crate) fn key_for_another_account(self: &Arc<Self>, ui: &AppWindow, steamid: &str) {
        let Some(account) = self.steam_key_account() else { return };
        if account == steamid {
            return;
        }
        let made = self.steam_key_kept() == Some(true);
        self.keeper.forget(secrets::STEAM_KEY);
        let _ = std::fs::remove_file(self.steam_key_marker());
        // Said in Settings, beside the sign-in, where it stays to be read (the sign-in's
        // own word takes the place of a passing one).
        if made {
            self.say_steam_key(ui, 5, "The Steam Web API key Crumpet Store made for the account signed in before is forgotten here. You can remove it on that account's Steam page for it.");
        } else {
            self.say_steam_key(ui, 0, "");
        }
    }
}
