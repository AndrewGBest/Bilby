//! What comes with a GOG game the person owns: its soundtrack, manual, artbook and
//! the like, listed on its page and each downloaded with a press (see
//! `crumpet_fetch_accounts::gog_account::Extra`).

use crate::{App, AppWindow, ExtraRow, Store};
use crumpet_fetch::model::{AppId, SourceKind};
use crumpet_fetch_accounts::gog_account::Extra;
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use std::sync::Arc;

/// How a row names the one it shows, to be found again when its download moves on:
/// the game's number and the extra's.
fn key_of(game: u64, extra: u64) -> SharedString {
    format!("{game}/{extra}").into() // (not shown)
}

/// Say on the page how one is coming along, where the page still lists it.
fn say(ui: &AppWindow, key: &str, state: SharedString, busy: bool) {
    let rows = ui.global::<Store>().get_extras();
    for index in 0..rows.row_count() {
        if let Some(mut row) = rows.row_data(index).filter(|row| row.key == key) {
            row.state = state.clone();
            row.busy = busy;
            rows.set_row_data(index, row);
        }
    }
}

/// GOG's word for a kind of extra, in the person's language where it is one of the
/// usual ones; else as GOG writes it.
fn kind_word(kind: &str) -> String {
    let said = match kind.trim().to_lowercase().as_str() {
        "audio" | "soundtrack" => "Music",       // (not shown)
        "manuals" | "manual" => "Manual",        // (not shown)
        "wallpapers" => "Wallpapers",            // (not shown)
        "artworks" | "artbook" => "Artwork",     // (not shown)
        "guides & reference" => "Guide",         // (not shown)
        "video" | "videos" => "Video",           // (not shown)
        "avatars" => "Avatars",                  // (not shown)
        "game add-ons" | "add-ons" => "Add-ons", // (not shown)
        _ => return kind.trim().to_string(),
    };
    crate::l(said).to_string()
}

impl App {
    /// A game's page was opened: where it is a GOG game the person owns, while signed
    /// in to GOG, what comes with it is listed. GOG says so to anyone; the files
    /// themselves are fetched with the person's sign-in.
    pub(crate) fn ask_extras(self: &Arc<Self>, ui: &AppWindow, id: &str) {
        ui.global::<Store>().set_extras(ModelRc::default());
        self.extras_shown.lock().unwrap().clear();
        let Some(app_id) = AppId::parse(id).filter(|app| app.source == SourceKind::Gog && self.owns(app)) else {
            return;
        };
        let Ok(game) = app_id.key.parse::<u64>() else { return };
        if self.gog.read().unwrap().is_none() {
            return;
        }
        let id = id.to_string();
        self.job(
            move |app| {
                let answer = app.catalog().http().get(&crumpet_fetch_accounts::gog_account::product_url(game))?;
                crumpet_fetch_accounts::gog_account::extras(game, &answer)
            },
            move |app, ui, found: crumpet_fetch::Result<Vec<Extra>>| {
                if !ui.global::<Store>().get_app().id.as_str().eq_ignore_ascii_case(&id) {
                    return;
                }
                if let Ok(list) = found {
                    app.show_extras(ui, game, &list);
                }
            },
        );
    }

    /// What comes with the game, on its page: each with what kind it is and how big,
    /// and those already on their way said to be.
    pub fn show_extras(&self, ui: &AppWindow, game: u64, list: &[Extra]) {
        let fetching = self.extras_fetching.lock().unwrap().clone();
        let rows: Vec<ExtraRow> = list
            .iter()
            .map(|extra| {
                // GOG's own words, which it writes in small letters.
                let mut name: Vec<char> = extra.name.chars().collect();
                if let Some(first) = name.first_mut() {
                    *first = first.to_uppercase().next().unwrap_or(*first);
                }
                let mut about = vec![kind_word(&extra.kind)];
                if extra.count > 1 {
                    about.push(crate::i18n::trn("{n} file", "{n} files", extra.count as usize));
                }
                about.push(crumpet_fetch::model::human_size(extra.total_size));
                about.retain(|part| !part.trim().is_empty());
                let busy = fetching.contains(&(game, extra.id));
                ExtraRow {
                    name: name.into_iter().collect::<String>().into(),
                    about: about.join("  ·  ").into(),
                    state: if busy { crate::l("Downloading…") } else { SharedString::new() },
                    busy,
                    key: key_of(game, extra.id),
                }
            })
            .collect();
        *self.extras_shown.lock().unwrap() = list.iter().map(|extra| (game, extra.id)).collect();
        ui.global::<Store>().set_extras(ModelRc::new(VecModel::from(rows)));
    }

    /// Download one of what comes with the game into the person's downloads folder,
    /// beside the game's installers, and show it there. One already on its way is
    /// not asked for again.
    pub fn download_extra(self: &Arc<Self>, ui: &AppWindow, index: i32) {
        let Some((game, extra)) =
            usize::try_from(index).ok().and_then(|index| self.extras_shown.lock().unwrap().get(index).copied())
        else {
            return;
        };
        if !self.extras_fetching.lock().unwrap().insert((game, extra)) {
            return;
        }
        let key = key_of(game, extra);
        say(ui, &key, crate::l("Downloading…"), true);
        let weak = ui.as_weak();
        self.job(
            {
                let key = key.clone();
                move |app| {
                    let access = app.gog_working_key(std::time::Duration::from_secs(45 * 60), false)?;
                    // How far it has come, on the page, as it comes: a soundtrack can be
                    // gigabytes.
                    let mut shown = 0u64;
                    let mut progress = |done: u64, of: Option<u64>| {
                        let percent = of.filter(|of| *of > 0).map_or(0, |of| done.saturating_mul(100) / of);
                        if percent != shown {
                            shown = percent;
                            let (weak, key) = (weak.clone(), key.clone());
                            let _ = slint::invoke_from_event_loop(move || {
                                if let Some(ui) = weak.upgrade() {
                                    say(&ui, &key, crate::l(format!("Downloading…  {percent}%")), true);
                                }
                            });
                        }
                        true
                    };
                    crumpet_fetch_install::install::gog::save_extra(
                        app.catalog().http().as_ref(),
                        &app.dirs_with(None),
                        game,
                        extra,
                        &access,
                        app.opener.as_ref(),
                        &mut progress,
                    )
                }
            },
            move |app, ui, saved: crumpet_fetch::Result<std::path::PathBuf>| {
                app.extras_fetching.lock().unwrap().remove(&(game, extra));
                match saved {
                    Ok(folder) => {
                        let said = format!("Saved to {}", folder.display());
                        say(ui, &key, crate::l(&said), false);
                        app.toast(ui, &said, false);
                    }
                    Err(e) => {
                        let said = format!("Could not download it: {e}");
                        say(ui, &key, crate::l(&said), false);
                        app.toast(ui, &said, true);
                    }
                }
                app.when_idle(ui);
            },
        );
    }
}
