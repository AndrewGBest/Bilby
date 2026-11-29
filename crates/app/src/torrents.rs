//! Torrents the person brings to the store: a pasted magnet link, or a `.torrent`
//! file given by its place on the computer or its address. Each gets a page; a
//! torrent client does the downloading.

use crate::{App, AppWindow, Store};
use bilby_core::install::Dirs;
use bilby_core::model::{AppId, SourceKind};
use bilby_core::torrent;
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;

/// The most a `.torrent` file is read up to. They are small; one that is not is
/// something else with that ending.
const LARGEST: u64 = 8 * 1024 * 1024;

/// Where the search plugins the person added are kept.
pub(crate) fn plugins_folder(dirs: &Dirs) -> PathBuf {
    dirs.config.join("torrent-plugins")
}

/// Does this look like a `.torrent` file's place or address, not search words?
pub(crate) fn names_a_file(input: &str) -> bool {
    let input = input.trim();
    let path = input.split(['?', '#']).next().unwrap_or(input);
    !input.is_empty() && path.to_ascii_lowercase().ends_with(".torrent") // (not shown)
}

impl App {
    /// Read the `.torrent` file `input` names, away from the interface, and open the
    /// page of the torrent it describes.
    pub(crate) fn open_torrent_file(self: &Arc<Self>, ui: &AppWindow, input: &str) {
        let _ = ui;
        let input = input.trim().to_string();
        self.job(
            move |app| -> Result<AppId, String> {
                let local = Path::new(input.strip_prefix("file://").unwrap_or(&input)).to_path_buf();
                let file = if input.starts_with("https://") || input.starts_with("http://") {
                    let kept = app.dirs.cache.join("torrents").join("fetched.torrent");
                    if let Some(folder) = kept.parent() {
                        std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
                    }
                    // Stopped as soon as it is larger than any torrent file is.
                    app.catalog()
                        .http()
                        .download(&input, &kept, &mut |done, _| done <= LARGEST)
                        .map_err(|e| e.to_string())?;
                    kept
                } else {
                    local
                };
                let size = std::fs::metadata(&file).map_err(|e| e.to_string())?.len();
                if size > LARGEST {
                    return Err("That is not a torrent file.".to_string());
                }
                let found =
                    torrent::from_file(&std::fs::read(&file).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
                let id = AppId::new(SourceKind::Torrent, found.hash.clone());
                torrent::remember(found);
                Ok(id)
            },
            move |app, ui, found| match found {
                Ok(id) => app.open(ui, &id.to_string()),
                Err(e) => app.toast(ui, &format!("Couldn't read that torrent file: {e}"), true),
            },
        );
    }

    /// Write down the torrents the person has brought, so their pages are still
    /// there the next time the store is opened.
    pub(crate) fn keep_torrents(&self, ui: &AppWindow) {
        let known = torrent::all_remembered();
        if self.state().torrents != known {
            self.update_state(ui, |state| state.torrents = known);
        }
    }

    /// A torrent a search found by the address of its file is not known until that
    /// file is read: do that, and show the torrent it really is. True when this was
    /// such a one, and its page is on the way.
    pub(crate) fn reads_torrent_first(self: &Arc<Self>, ui: &AppWindow, id: &str) -> bool {
        let unread = id
            .strip_prefix("torrent:")
            .and_then(torrent::remembered)
            .map(|found| found.file)
            .filter(|file| !file.is_empty());
        match unread {
            Some(file) => {
                self.open_torrent_file(ui, &file);
                true
            }
            None => false,
        }
    }

    /// Show in Settings which search plugins there are, and whether they can run.
    pub(crate) fn show_torrent_plugins(&self, ui: &AppWindow) {
        let store = ui.global::<Store>();
        let names: Vec<SharedString> = bilby_core::torrent_search::plugins(&plugins_folder(&self.dirs))
            .into_iter()
            .map(SharedString::from)
            .collect();
        store.set_torrent_plugins(ModelRc::new(VecModel::from(names)));
        store.set_torrent_search_ready(bilby_core::torrent_search::python().is_some());
    }

    /// Keep a search plugin the person chose: a file on the computer, or the address
    /// of one. It is fetched and looked at away from the interface.
    pub fn add_torrent_plugin(self: &Arc<Self>, ui: &AppWindow, from: &str) {
        let _ = ui;
        let from = from.trim().to_string();
        if from.is_empty() {
            return;
        }
        self.job(
            move |app| -> Result<String, String> {
                let text = if from.starts_with("https://") || from.starts_with("http://") {
                    app.catalog().http().get(&from).map_err(|e| e.to_string())?
                } else {
                    let file = Path::new(from.strip_prefix("file://").unwrap_or(&from));
                    std::fs::read_to_string(file).map_err(|e| e.to_string())?
                };
                bilby_core::torrent_search::add(&plugins_folder(&app.dirs), &from, &text).map_err(|e| e.to_string())
            },
            |app, ui, added| {
                match added {
                    Ok(name) => {
                        app.toast(ui, &format!("{name} added. Torrents it finds now show when you search."), false)
                    }
                    Err(e) => app.toast(ui, &format!("Couldn't add that plugin: {e}"), true),
                }
                app.show_torrent_plugins(ui);
            },
        );
    }

    pub fn remove_torrent_plugin(&self, ui: &AppWindow, name: &str) {
        bilby_core::torrent_search::remove(&plugins_folder(&self.dirs), name);
        self.show_torrent_plugins(ui);
    }
}
