//! Torrents the person brings to the store: a pasted magnet link, or a `.torrent`
//! file given by its place on the computer or its address. Each gets a page; a
//! torrent client does the downloading.

use crate::{App, AppWindow};
use bilby_core::model::{AppId, SourceKind};
use bilby_core::torrent;
use std::path::Path;
use std::sync::Arc;

/// The most a `.torrent` file is read up to. They are small; one that is not is
/// something else with that ending.
const LARGEST: u64 = 8 * 1024 * 1024;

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
}
