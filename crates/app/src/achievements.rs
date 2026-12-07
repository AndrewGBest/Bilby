//! A game's achievements on its page: which the person has earned and when, and
//! how rare each of the others is (see `bilby_core::achievements`).

use crate::{App, AppWindow, Store};
use bilby_core::achievements::Achievement;
use bilby_core::model::{AppId, SourceKind};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use std::sync::atomic::Ordering;
use std::sync::Arc;

impl App {
    /// A game's page was opened: where it is a Steam game the person owns and Bilby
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
        let language = bilby_core::source::steam::language_name(crate::i18n::language()).unwrap_or("english"); // (not shown)
        let id = id.to_string();
        self.job(
            move |app| {
                let key = app.keeper.take(bilby_core::secrets::STEAM_KEY).ok_or(bilby_core::Error::Cancelled)?;
                let http = app.catalog().http();
                bilby_core::achievements::steam(http.as_ref(), &key, &steamid, game, language)
            },
            move |app, ui, found: bilby_core::Result<Option<Vec<Achievement>>>| {
                // Signed out, or in as someone else, meanwhile; or another page open.
                let store = ui.global::<Store>();
                if app.steam_generation.load(Ordering::SeqCst) != generation
                    || !store.get_app().id.as_str().eq_ignore_ascii_case(&id)
                {
                    return;
                }
                match found {
                    Ok(Some(list)) => app.show_achievements(ui, &list),
                    Ok(None) | Err(bilby_core::Error::Cancelled) => {}
                    // Said where problems are written down, without what was asked.
                    Err(e) => {
                        let why = match e {
                            bilby_core::Error::Status { code, .. } => format!("it answered {code}"), // (not shown)
                            bilby_core::Error::Network(_) => "the network".to_string(),              // (not shown)
                            _ => "an answer that could not be read".to_string(),                     // (not shown)
                        };
                        eprintln!("bilby: Steam did not say which achievements were earned: {why}");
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
            move |app| -> bilby_core::Result<Option<Vec<Achievement>>> {
                // The game's client, once a session: it is the same in every copy.
                let known = app.gog_clients.lock().unwrap().get(&game).cloned();
                let client = match known {
                    Some(client) => client,
                    None => {
                        let http = app.catalog().http();
                        let scratch = app.dirs.cache.join("gog-saves");
                        let client = bilby_core::gog_saves::client_of(http.as_ref(), &scratch, game)?;
                        app.gog_clients.lock().unwrap().insert(game, client.clone());
                        client
                    }
                };
                let Some(client) = client else { return Ok(None) };
                let cloud = app.gog_saves_key(&client)?;
                let http = app.catalog().http();
                bilby_core::achievements::gog(http.as_ref(), &cloud.access, &client.id, &cloud.user, locale)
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
                            bilby_core::Error::Status { code, .. } => format!("it answered {code}"), // (not shown)
                            bilby_core::Error::Network(_) => "the network".to_string(),              // (not shown)
                            _ => "an answer that could not be read".to_string(),                     // (not shown)
                        };
                        eprintln!("bilby: GOG did not say which achievements were earned: {why}");
                    }
                }
            },
        );
    }

    /// The achievements on the page: how many are earned, each that can be shown, and
    /// how many hidden ones are still to be found (neither named nor described).
    pub fn show_achievements(&self, ui: &AppWindow, list: &[Achievement]) {
        let store = ui.global::<Store>();
        let earned = list.iter().filter(|one| one.earned.is_some()).count();
        let total = list.len();
        let now = bilby_core::state::now_unix();
        let rows: Vec<crate::AchievementRow> = list
            .iter()
            .filter(|one| one.earned.is_some() || !one.hidden)
            .map(|one| {
                let when = match one.earned {
                    Some(0) => crate::l("Earned"),
                    Some(at) => {
                        let ago = bilby_core::model::age_label(&bilby_core::model::date_from_unix(at as i64), now);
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

/// No achievements on the page: another game's opened, or signed out of Steam, or
/// the key taken away.
pub(crate) fn clear_achievements(ui: &AppWindow) {
    let store = ui.global::<Store>();
    store.set_achievements(ModelRc::default());
    store.set_achievements_summary(SharedString::new());
    store.set_achievements_hidden(SharedString::new());
}

/// A language of Bilby's as GOG names it for its words (`de-DE`): English where GOG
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
