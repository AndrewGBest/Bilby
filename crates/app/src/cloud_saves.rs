//! Saved games in GOG's cloud, for GOG games set up to run through Proton.
//!
//! What is moved, and when, is decided in the core (`crumpet_fetch_install::gog_saves`): files
//! are compared by what is in them, nothing is ever removed, a copy is put aside
//! before anything here is replaced, and where both sides changed the person is
//! asked. Here: finding the game's folders, its client at GOG, and the key for its
//! saves (asked for with the person's GOG sign-in, one at a time with the key's
//! other uses); bringing saves from the cloud before a game starts and sending them
//! after it ends; and saying how things stand on the game's page.
//!
//! [Tried for real on 2026-12-06 with a real account, for Tyrian 2000: looked at,
//! one file sent, removed here, brought back the same.]

use crate::i18n::trn;
use crate::text::l;
use crate::{App, AppWindow, Store};
use crumpet_fetch::model::{AppId, SourceKind};
use crumpet_fetch::Error;
use crumpet_fetch_install::gog_saves::{self, Client, Cloud, Keep, Setup, Synced};
use crumpet_fetch_install::install;
use slint::{ComponentHandle, SharedString};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::Arc;

/// How a game's saves stand, to be said on its page: the words, and whether both
/// sides changed (the person then chooses which to keep).
type Said = (String, bool);

/// A game's client at GOG, and its save folders here by GOG's names for them.
type Places = (Client, Vec<(String, PathBuf)>);

impl App {
    /// Where cloud saves' own files are kept for one game: what both sides last held,
    /// and the copies put aside.
    fn cloud_folder(&self, game: u64) -> PathBuf {
        self.dirs.config.join("cloud-saves").join(game.to_string()) // (not shown)
    }

    /// The GOG game an id names, where the person owns it and it is set up here to
    /// run through Proton.
    fn gog_game_through_proton(&self, id: &str) -> Option<u64> {
        let app = AppId::parse(id).filter(|app| app.source == SourceKind::Gog && self.owns(app))?;
        let game: u64 = app.key.parse().ok()?;
        let folder = crumpet_fetch_install::winrun::folder_for(&self.dirs, &install::gog::name_of(game, "windows"));
        gog_saves::install_folder(&folder.join("prefix"), game).map(|_| game)
    }

    /// The game's save folders on this device, by GOG's names for them: `None` where
    /// the game has no cloud saves, or is not set up here through Proton.
    fn gog_save_places(&self, game: u64) -> crumpet_fetch::Result<Option<Places>> {
        let folder = crumpet_fetch_install::winrun::folder_for(&self.dirs, &install::gog::name_of(game, "windows"));
        let prefix = folder.join("prefix");
        let Some(install) = gog_saves::install_folder(&prefix, game) else { return Ok(None) };
        let known = self.dirs.cache.join("gog-saves").join(format!("{game}.json"));
        let setup: Setup = match std::fs::read_to_string(&known).ok().and_then(|text| serde_json::from_str(&text).ok())
        {
            Some(setup) => setup,
            None => {
                let http = self.catalog().http();
                let client = gog_saves::client_of(http.as_ref(), &self.dirs.cache.join("gog-saves"), game)?;
                let locations = match &client {
                    Some(client) => gog_saves::locations(http.as_ref(), client)?,
                    None => None,
                };
                let setup = Setup { client, locations };
                if let Ok(text) = serde_json::to_string(&setup) {
                    let _ = std::fs::write(&known, text);
                }
                setup
            }
        };
        let (Some(client), Some(locations)) = (setup.client, setup.locations) else { return Ok(None) };
        let user = gog_saves::windows_user(&prefix);
        let places: Vec<(String, PathBuf)> = locations
            .iter()
            .filter_map(|location| Some((location.name.clone(), gog_saves::resolve(&location.path, &install, &user)?)))
            .collect();
        Ok((!places.is_empty()).then_some((client, places)))
    }

    /// The key for one game's saves, asked for with the person's lasting GOG key: one
    /// at a time with GOG's other keys, as they are swapped (see `gog_working_key`).
    pub(crate) fn gog_saves_key(&self, client: &Client) -> crumpet_fetch::Result<Cloud> {
        let _one_at_a_time = self.gog_renewing.lock().unwrap_or_else(|e| e.into_inner());
        let signed_out = || Error::Unsupported("Sign in to GOG in Settings to keep your saves in GOG's cloud.".into());
        let lasting = self.keeper.take(crumpet_fetch_accounts::secrets::GOG).ok_or_else(signed_out)?;
        let (access, user) = gog_saves::game_key(self.catalog().http().as_ref(), client, &lasting)?;
        Ok(Cloud { access, user, client: client.clone() })
    }

    /// Look at, or bring into step, a game's saves on this device and in GOG's cloud
    /// (`keep` is `None` to look only). Nothing where the game has no cloud saves.
    fn saves_now(&self, game: u64, keep: Option<Keep>) -> crumpet_fetch::Result<Option<Said>> {
        // One sync of a game at a time: before it starts, after it ends, and the
        // person's own choice could otherwise each write what both sides agreed.
        let lock = self.saves_locks.lock().unwrap().entry(game).or_default().clone();
        let _one_at_a_time = lock.lock().unwrap_or_else(|e| e.into_inner());
        let Some((client, places)) = self.gog_save_places(game)? else { return Ok(None) };
        let cloud = self.gog_saves_key(&client)?;
        let http = self.catalog().http();
        let folder = self.cloud_folder(game);
        let agreed = folder.join("agreed.json"); // (not shown)
        let differ =
            || "Your saves changed here and in GOG's cloud since they were last in step. Choose which to keep.";
        let said = match keep {
            None => {
                let looked = gog_saves::look(http.as_ref(), &cloud, &places, &agreed)?;
                let changes = &looked.changes;
                let in_step = || {
                    trn(
                        "In step with GOG's cloud: {n} saved file.",
                        "In step with GOG's cloud: {n} saved files.",
                        looked.here,
                    )
                };
                match (changes.here.is_empty(), changes.there.is_empty(), changes.both.is_empty()) {
                    (_, _, false) => (differ().to_string(), true),
                    (true, true, true) => (in_step(), false),
                    (false, true, true) => {
                        ("Saved here since: sent to GOG's cloud after the game's next start.".to_string(), false)
                    }
                    (true, false, true) => {
                        ("Newer saves in GOG's cloud: brought here before the game next starts.".to_string(), false)
                    }
                    (false, false, true) => (
                        "Saved here and in GOG's cloud since: each goes to the other before the game next starts."
                            .to_string(),
                        false,
                    ),
                }
            }
            Some(keep) => {
                let now = gog_saves::utc_time(crumpet_fetch::state::now_unix());
                match gog_saves::sync(http.as_ref(), &cloud, &places, &agreed, &folder.join("aside"), keep, &now)? {
                    Synced::BothChanged { .. } => (differ().to_string(), true),
                    Synced::Moved { sent, fetched, kept_aside } => {
                        let mut said: Vec<String> = Vec::new();
                        if sent > 0 {
                            said.push(trn(
                                "{n} saved file sent to GOG's cloud.",
                                "{n} saved files sent to GOG's cloud.",
                                sent,
                            ));
                        }
                        if fetched > 0 {
                            said.push(trn(
                                "{n} saved file brought from GOG's cloud.",
                                "{n} saved files brought from GOG's cloud.",
                                fetched,
                            ));
                        }
                        if kept_aside.is_some() {
                            said.push(l("What was replaced is kept on this device.").to_string());
                        }
                        if said.is_empty() {
                            said.push(l("In step with GOG's cloud.").to_string());
                        }
                        (said.join(" "), false)
                    }
                }
            }
        };
        Ok(Some(said))
    }

    /// Say on the game's page, if it is the one open, how its saves stand.
    fn show_saves(&self, ui: &AppWindow, id: &str, said: crumpet_fetch::Result<Option<Said>>) {
        let store = ui.global::<Store>();
        if !store.get_app().id.as_str().eq_ignore_ascii_case(id) {
            return;
        }
        let (text, differ) = match said {
            Ok(Some((text, differ))) => (l(text), differ),
            Ok(None) => (SharedString::new(), false),
            Err(e) => (l(format!("Your saves in GOG's cloud could not be looked at: {e}")), false),
        };
        store.set_cloud_saves(text);
        store.set_cloud_saves_differ(differ);
    }

    /// Look at, or bring into step, a GOG game's saves on this device and in GOG's
    /// cloud: `keep` is `None` to look only. Said on the game's page when done.
    pub fn cloud_saves(self: &Arc<Self>, ui: &AppWindow, id: &str, keep: Option<Keep>) {
        let Some(game) = self.gog_game_through_proton(id) else { return };
        // A choice of which to keep, while the game runs: not now. Its files could be
        // replaced under it, or it could write over what was brought.
        if matches!(keep, Some(Keep::ThisDevice | Keep::TheCloud)) && self.playing.lock().unwrap().contains(id) {
            ui.global::<Store>().set_cloud_saves(l("Close the game first, then choose which saves to keep."));
            return;
        }
        let generation = self.gog_generation.load(Ordering::SeqCst);
        let shown = id.to_string();
        let store = ui.global::<Store>();
        if store.get_app().id.as_str().eq_ignore_ascii_case(id) {
            store.set_cloud_saves(l(if keep.is_some() {
                "Bringing your saves into step with GOG's cloud…"
            } else {
                "Looking at your saves in GOG's cloud…"
            }));
        }
        self.job(
            move |app| app.saves_now(game, keep),
            move |app, ui, said| {
                if app.gog_generation.load(Ordering::SeqCst) == generation {
                    app.show_saves(ui, &shown, said);
                }
            },
        );
    }

    /// A game's page was opened: how its saves stand in GOG's cloud, for a GOG game
    /// set up here through Proton; and, for one installed in its Linux version, that
    /// GOG keeps no saves for that version.
    pub(crate) fn saves_on_open(self: &Arc<Self>, ui: &AppWindow, id: &str) {
        let store = ui.global::<Store>();
        store.set_cloud_saves(SharedString::new());
        store.set_cloud_saves_differ(false);
        if self.gog_game_through_proton(id).is_some() {
            return self.cloud_saves(ui, id, None);
        }
        let native = AppId::parse(id).is_some_and(|app| app.source == SourceKind::Gog)
            && self
                .state()
                .installed(id)
                .and_then(|entry| entry.path.clone())
                .is_some_and(|path| install::gog::folder_of(&self.dirs, std::path::Path::new(&path)).is_some());
        if native {
            store.set_cloud_saves(l("GOG keeps saves in its cloud for the Windows and Mac versions of games, not for this one's Linux version."));
        }
    }

    /// Before a GOG game set up through Proton starts (on its own thread): its saves
    /// brought from GOG's cloud where they are newer there. Where both sides changed,
    /// it does not start, and its page asks which to keep. Where the cloud cannot be
    /// reached, it starts all the same, with its page saying so.
    pub(crate) fn saves_before_play(self: &Arc<Self>, id: &str) -> crumpet_fetch::Result<()> {
        let Some(game) = self.gog_game_through_proton(id) else { return Ok(()) };
        let said = self.saves_now(game, Some(Keep::Ask));
        let differ = matches!(said, Ok(Some((_, true))));
        let (app, shown) = (self.clone(), id.to_string());
        let message = match &said {
            Ok(Some((text, _))) => text.clone(),
            _ => String::new(),
        };
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(ui) = app.ui.upgrade() {
                app.show_saves(&ui, &shown, said);
            }
        });
        if differ {
            return Err(Error::Unsupported(message));
        }
        Ok(())
    }
}
