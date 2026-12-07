//! What comes with a GOG game the person owns: its soundtrack, manual, artbook and
//! the like, listed on its page and each downloaded with a press (see
//! `bilby_core::gog_account::Extra`).

use crate::{App, AppWindow, ExtraRow, Store};
use bilby_core::gog_account::Extra;
use bilby_core::model::{AppId, SourceKind};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use std::sync::atomic::Ordering;
use std::sync::Arc;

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
                let answer = app.catalog().http().get(&bilby_core::gog_account::product_url(game))?;
                bilby_core::gog_account::extras(game, &answer)
            },
            move |app, ui, found: bilby_core::Result<Vec<Extra>>| {
                if !ui.global::<Store>().get_app().id.as_str().eq_ignore_ascii_case(&id) {
                    return;
                }
                if let Ok(list) = found {
                    app.show_extras(ui, game, &list);
                }
            },
        );
    }

    /// What comes with the game, on its page: each with what kind it is and how big.
    pub fn show_extras(&self, ui: &AppWindow, game: u64, list: &[Extra]) {
        let rows: Vec<ExtraRow> = list
            .iter()
            .map(|extra| {
                // GOG's own words, which it writes in small letters.
                let mut name: Vec<char> = extra.name.chars().collect();
                if let Some(first) = name.first_mut() {
                    *first = first.to_uppercase().next().unwrap_or(*first);
                }
                let mut about = vec![extra.kind.clone()];
                if extra.count > 1 {
                    about.push(crate::i18n::trn("{n} file", "{n} files", extra.count as usize));
                }
                about.push(bilby_core::model::human_size(extra.total_size));
                about.retain(|part| !part.trim().is_empty());
                ExtraRow {
                    name: name.into_iter().collect::<String>().into(),
                    about: about.join("  ·  ").into(),
                    state: SharedString::new(),
                    busy: false,
                }
            })
            .collect();
        *self.extras_shown.lock().unwrap() = list.iter().map(|extra| (game, extra.id)).collect();
        ui.global::<Store>().set_extras(ModelRc::new(VecModel::from(rows)));
    }

    /// Download one of what comes with the game into the person's downloads folder,
    /// beside the game's installers, and show it there.
    pub fn download_extra(self: &Arc<Self>, ui: &AppWindow, index: i32) {
        let Some((game, extra)) = self.extras_shown.lock().unwrap().get(index as usize).copied() else { return };
        let say = move |ui: &AppWindow, state: SharedString, busy: bool| {
            let rows = ui.global::<Store>().get_extras();
            if let Some(mut row) = rows.row_data(index as usize) {
                row.state = state;
                row.busy = busy;
                rows.set_row_data(index as usize, row);
            }
        };
        if ui.global::<Store>().get_extras().row_data(index as usize).is_some_and(|row| row.busy) {
            return;
        }
        say(ui, crate::l("Downloading…"), true);
        self.hidden_downloads.fetch_add(1, Ordering::SeqCst);
        let page = ui.global::<Store>().get_app().id.to_string();
        self.job(
            move |app| {
                app.lend_gog_key()?;
                let saved = bilby_core::install::gog::save_extra(
                    app.catalog().http().as_ref(),
                    &app.dirs_with(None),
                    game,
                    extra,
                    app.opener.as_ref(),
                    &mut |_, _| true,
                );
                bilby_core::gog_account::take_back();
                saved
            },
            move |app, ui, saved: bilby_core::Result<std::path::PathBuf>| {
                app.hidden_downloads.fetch_sub(1, Ordering::SeqCst);
                // Said on the page only where it still shows the same game's list.
                let here = ui.global::<Store>().get_app().id.as_str().eq_ignore_ascii_case(&page)
                    && app.extras_shown.lock().unwrap().get(index as usize) == Some(&(game, extra));
                match saved {
                    Ok(folder) => {
                        let said = format!("Saved to {}", folder.display());
                        if here {
                            say(ui, crate::l(&said), false);
                        }
                        app.toast(ui, &said, false);
                    }
                    Err(e) => {
                        let said = format!("Could not download it: {e}");
                        if here {
                            say(ui, crate::l(&said), false);
                        }
                        app.toast(ui, &said, true);
                    }
                }
            },
        );
    }
}
