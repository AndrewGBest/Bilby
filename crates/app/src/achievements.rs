//! A game's achievements on its page: which the person has earned and when, and
//! how rare each of the others is (see `crumpet_fetch::achievements`).

use crate::{App, AppWindow, Store};
use crumpet_fetch::achievements::Achievement;
use crumpet_fetch::model::{AppId, SourceKind};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use std::sync::atomic::Ordering;
use std::sync::Arc;

impl App {
    /// A game's page was opened: where it is a Steam game the person owns and Crumpet Store
    /// keeps a Steam Web API key for their account, Steam is asked which of its
    /// achievements they have. Asked each time the page is opened, so that one
    /// earned meanwhile is there.
    pub(crate) fn ask_achievements(self: &Arc<Self>, ui: &AppWindow, id: &str) {
        clear_achievements(ui);
        if AppId::parse(id).is_some_and(|app| app.source == SourceKind::Gog) {
            return self.ask_gog_achievements(id);
        }
        let Some(app_id) = AppId::parse(id).filter(|app| app.source == SourceKind::Steam && self.owns(app)) else {
            return;
        };
        let Ok(game) = app_id.key.parse::<u32>() else { return };
        let Some(steamid) = self.steam.read().unwrap().as_ref().map(|account| account.steamid.clone()) else {
            return;
        };
        // Only with a key kept for this very account.
        if self.steam_key_kept().is_none() || self.steam_key_account().as_deref() != Some(steamid.as_str()) {
            return;
        }
        let generation = self.steam_generation.load(Ordering::SeqCst);
        let language = crumpet_fetch::source::steam::language_name(crate::i18n::language()).unwrap_or("english"); // (not shown)
        let id = id.to_string();
        self.job(
            move |app| {
                let key = app
                    .keeper
                    .take(crumpet_fetch_accounts::secrets::STEAM_KEY)
                    .ok_or(crumpet_fetch::Error::Cancelled)?;
                let http = app.catalog().http();
                crumpet_fetch::achievements::steam(http.as_ref(), &key, &steamid, game, language)
            },
            move |app, ui, found: crumpet_fetch::Result<Option<Vec<Achievement>>>| {
                // Signed out, or in as someone else, meanwhile; or another page open.
                let store = ui.global::<Store>();
                if app.steam_generation.load(Ordering::SeqCst) != generation
                    || !store.get_app().id.as_str().eq_ignore_ascii_case(&id)
                {
                    return;
                }
                match found {
                    Ok(Some(list)) => app.show_achievements(ui, &list),
                    Ok(None) | Err(crumpet_fetch::Error::Cancelled) => {}
                    // Said where problems are written down, without what was asked.
                    Err(e) => {
                        let why = match e {
                            crumpet_fetch::Error::Status { code, .. } => format!("it answered {code}"), // (not shown)
                            crumpet_fetch::Error::Network(_) => "the network".to_string(),              // (not shown)
                            _ => "an answer that could not be read".to_string(),                        // (not shown)
                        };
                        eprintln!("crumpet-store: Steam did not say which achievements were earned: {why}");
                    }
                }
            },
        );
    }

    /// The same for a GOG game the person owns, while signed in to GOG: asked with a
    /// key for that game, as its cloud saves are. GOG keeps achievements only for
    /// games played through its own program or a launcher that tells it.
    fn ask_gog_achievements(self: &Arc<Self>, id: &str) {
        let Some(app_id) = AppId::parse(id).filter(|app| self.owns(app)) else { return };
        let Ok(game) = app_id.key.parse::<u64>() else { return };
        if self.gog.read().unwrap().is_none() {
            return;
        }
        let generation = self.gog_generation.load(Ordering::SeqCst);
        let locale = gog_locale(crate::i18n::language());
        let id = id.to_string();
        self.job(
            move |app| -> crumpet_fetch::Result<Option<Vec<Achievement>>> {
                let Some(client) = app.gog_client_of(game)? else { return Ok(None) };
                let (access, user) = app.gog_game_access(&client, generation)?;
                let http = app.catalog().http();
                match crumpet_fetch::achievements::gog(http.as_ref(), &access, &client.id, &user, locale) {
                    // A language GOG does not take: in English, then.
                    Err(crumpet_fetch::Error::Status { code: 400, .. }) if locale != "en-US" => {
                        crumpet_fetch::achievements::gog(http.as_ref(), &access, &client.id, &user, "en-US")
                        // (not shown)
                    }
                    other => other,
                }
            },
            move |app, ui, found| {
                let store = ui.global::<Store>();
                if app.gog_generation.load(Ordering::SeqCst) != generation
                    || !store.get_app().id.as_str().eq_ignore_ascii_case(&id)
                {
                    return;
                }
                match found {
                    Ok(Some(list)) => app.show_achievements(ui, &list),
                    Ok(None) => {}
                    Err(e) => {
                        let why = match e {
                            crumpet_fetch::Error::Status { code, .. } => format!("it answered {code}"), // (not shown)
                            crumpet_fetch::Error::Network(_) => "the network".to_string(),              // (not shown)
                            _ => "an answer that could not be read".to_string(),                        // (not shown)
                        };
                        eprintln!("crumpet-store: GOG did not say which achievements were earned: {why}");
                    }
                }
            },
        );
    }

    /// A GOG game's own client (`None` for a game GOG lists no build for Windows of,
    /// which is where GOG names it): learnt once a session, from what its cloud saves
    /// noted where they did, else from GOG. One look at a time at a game, with its
    /// saves': both unpack the same file.
    fn gog_client_of(&self, game: u64) -> crumpet_fetch::Result<Option<crumpet_fetch_install::gog_saves::Client>> {
        if let Some(known) = self.gog_clients.lock().unwrap().get(&game).cloned() {
            return Ok(known);
        }
        let lock = self.saves_locks.lock().unwrap().entry(game).or_default().clone();
        let _one_at_a_time = lock.lock().unwrap_or_else(|e| e.into_inner());
        let folder = self.dirs.cache.join("gog-saves");
        let noted: Option<crumpet_fetch_install::gog_saves::Setup> =
            std::fs::read_to_string(folder.join(format!("{game}.json")))
                .ok()
                .and_then(|text| serde_json::from_str(&text).ok());
        let client = match noted {
            Some(setup) => setup.client,
            None => crumpet_fetch_install::gog_saves::client_of(self.catalog().http().as_ref(), &folder, game)?,
        };
        self.gog_clients.lock().unwrap().insert(game, client.clone());
        Ok(client)
    }

    /// A key for one GOG game, and the account's number: kept for most of the hour
    /// GOG's keys last, for the sign-in it was had with, so that opening game after
    /// game does not ask GOG each time.
    fn gog_game_access(
        &self,
        client: &crumpet_fetch_install::gog_saves::Client,
        generation: u64,
    ) -> crumpet_fetch::Result<(String, String)> {
        const FOR: std::time::Duration = std::time::Duration::from_secs(45 * 60);
        if let Some((access, user, had, of)) = self.gog_game_keys.lock().unwrap().get(&client.id) {
            if *of == generation && had.elapsed() < FOR {
                return Ok((access.clone(), user.clone()));
            }
        }
        let cloud = self.gog_saves_key(client)?;
        self.gog_game_keys.lock().unwrap().insert(
            client.id.clone(),
            (cloud.access.clone(), cloud.user.clone(), std::time::Instant::now(), generation),
        );
        Ok((cloud.access, cloud.user))
    }

    /// The achievements on the page: how many are earned, each that can be shown, and
    /// how many hidden ones are still to be found (neither named nor described).
    pub fn show_achievements(&self, ui: &AppWindow, list: &[Achievement]) {
        let store = ui.global::<Store>();
        let earned = list.iter().filter(|one| one.earned.is_some()).count();
        let total = list.len();
        let now = crate::state::now_unix();
        let rows: Vec<crate::AchievementRow> = list
            .iter()
            .filter(|one| one.earned.is_some() || !one.hidden)
            .map(|one| {
                let when = match one.earned {
                    Some(0) => crate::l("Earned"),
                    Some(at) => {
                        let ago =
                            crumpet_fetch::model::age_label(&crumpet_fetch::model::date_from_unix(at as i64), now);
                        // "3 days ago" is put into the person's language first, as in
                        // `played_text`.
                        crate::l(format!("Earned {}", crate::l(ago)))
                    }
                    None => SharedString::new(),
                };
                let rarity = match one.percent {
                    Some(percent) => crate::l(format!("{} of players have it", share(percent))),
                    None => SharedString::new(),
                };
                crate::AchievementRow {
                    name: one.name.clone().into(),
                    about: one.about.clone().into(),
                    earned: one.earned.is_some(),
                    when,
                    rarity,
                }
            })
            .collect();
        let hidden = list.iter().filter(|one| one.earned.is_none() && one.hidden).count();
        store.set_achievements(ModelRc::new(VecModel::from(rows)));
        store.set_achievements_summary(crate::l(format!("Achievements earned: {earned} of {total}")));
        // When the newest of them was earned, where the store says when.
        let newest = list.iter().filter_map(|one| one.earned).filter(|at| *at > 0).max();
        store.set_achievements_last(match newest {
            Some(at) => {
                let ago = crumpet_fetch::model::age_label(&crumpet_fetch::model::date_from_unix(at as i64), now);
                crate::l(format!("Last one {}", crate::l(ago)))
            }
            None => SharedString::new(),
        });
        store.set_achievements_share(if total == 0 { 0.0 } else { earned as f32 / total as f32 });
        store.set_achievements_hidden(if hidden == 0 {
            SharedString::new()
        } else {
            crate::i18n::trn(
                "{n} hidden achievement is left to find.",
                "{n} hidden achievements are left to find.",
                hidden,
            )
            .into()
        });
    }
}

/// No achievements on the page where it is one of this store's games (`steam:`,
/// `gog:`): signed out of it, or its key taken away.
pub(crate) fn clear_achievements_of(ui: &AppWindow, store: &str) {
    if ui.global::<Store>().get_app().id.to_lowercase().starts_with(store) {
        clear_achievements(ui);
    }
}

/// No achievements on the page: another game's opened.
pub(crate) fn clear_achievements(ui: &AppWindow) {
    let store = ui.global::<Store>();
    store.set_achievements(ModelRc::default());
    store.set_achievements_summary(SharedString::new());
    store.set_achievements_last(SharedString::new());
    store.set_achievements_hidden(SharedString::new());
}

/// A language of Crumpet Store's as GOG names it for its words (`de-DE`): English where GOG
/// has none of its own.
fn gog_locale(code: &str) -> &'static str {
    match code {
        "de" => "de-DE",   // (not shown)
        "fr" => "fr-FR",   // (not shown)
        "es" => "es-ES",   // (not shown)
        "pt" => "pt-BR",   // (not shown)
        "it" => "it-IT",   // (not shown)
        "ru" => "ru-RU",   // (not shown)
        "zh" => "zh-Hans", // (not shown)
        "ja" => "ja-JP",   // (not shown)
        "ko" => "ko-KR",   // (not shown)
        _ => "en-US",      // (not shown)
    }
}

/// A share of players as it is said: "12%", "2.5%", "0.3%".
fn share(percent: f32) -> String {
    if percent >= 10.0 {
        format!("{percent:.0}%")
    } else {
        format!("{percent:.1}%")
    }
}
