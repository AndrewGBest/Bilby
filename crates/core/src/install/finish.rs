//! What an install that went through comes to: whether it is the store's to keep in
//! its library, the entry it keeps, what is to be done on disk (a menu entry, the
//! version it replaces taken away), what the person is told, and whether an update is
//! still to come. Worked out here, from what is known, so that every case can be
//! tested; the interface only carries it out and shows it.

use super::{Action, Outcome};
use crate::catalog::UpdateStatus;
use crate::model::AppSummary;
use crate::state::InstalledApp;
use std::path::PathBuf;

/// Whose the installed thing is now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keeper {
    /// Nothing was installed here: a command for the person to run, another store
    /// taking over, a torrent client fetching it.
    Nobody,
    /// The system's package manager (a package, a build from the AUR) keeps track of it.
    System,
    /// The store placed it, and keeps it in its own library.
    Library,
}

/// Who keeps what an install of this kind puts on the device.
pub fn keeper(action: &Action) -> Keeper {
    match action {
        Action::ShowCommand | Action::OpenStore | Action::Torrent => Keeper::Nobody,
        Action::RunCommand | Action::BuildFromAur => Keeper::System,
        _ => Keeper::Library,
    }
}

/// Something to do on disk, which needs what only the interface has (the store's own
/// icon) or is best done where the result is shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// A newer copy of Crumpet Store itself: its menu entry is pointed at this file.
    BecomeStore(PathBuf),
    /// Started from the app menu like anything else installed: an entry for it.
    MenuEntry { id: String, name: String, file: PathBuf },
    /// The version this replaces was another file: it goes.
    RemoveOld(PathBuf),
}

/// What is known when an install has gone through.
pub struct Done<'a> {
    pub summary: &'a AppSummary,
    /// Its name as the person saw it (its page's), which the library keeps.
    pub name: &'a str,
    pub version: &'a str,
    /// The option chosen, as the page put it ("AppImage · x86_64").
    pub label: &'a str,
    /// The file's name as published.
    pub file_name: &'a str,
    pub outcome: &'a Outcome,
    /// The library's entry for it before this install, if it had one.
    pub before: Option<&'a InstalledApp>,
    /// This is Crumpet Store itself.
    pub is_bilby: bool,
    /// The app was found on the computer, and its new version went where the person
    /// keeps it (see `found`): that place.
    pub kept_at: Option<PathBuf>,
    /// Who published it and what its build did, as of this install.
    pub seen: Option<crate::guard::Seen>,
    /// The version the store would offer, and how ("AppImage"): an older one installed
    /// on purpose leaves that update to come.
    pub offered: Option<(&'a str, String)>,
    pub now: u64,
}

/// The library's entry, what to do on disk, what to say, and its update status.
#[derive(Debug, Clone)]
pub struct Finished {
    pub entry: InstalledApp,
    pub steps: Vec<Step>,
    /// What the page says, in place of the install's own message; `None` keeps it.
    pub message: Option<String>,
    pub update: UpdateStatus,
}

/// Work out what an install that went through comes to (for one the library keeps:
/// see `keeper`).
pub fn finish(done: Done) -> Finished {
    let mut entry = InstalledApp::new(done.summary, done.version, done.label, done.file_name, done.now);
    entry.name = done.name.to_string();
    entry.path = done.outcome.file.as_ref().map(|path| path.display().to_string());
    entry.store_managed = done.outcome.store_managed;
    entry.flatpak = done.outcome.flatpak_app.clone().unwrap_or_default();
    let mut steps = Vec::new();
    let mut message = None;
    // The file of the version before, where the store placed it and this one is another.
    let old = |file: &PathBuf| {
        done.before
            .filter(|before| before.store_managed)
            .and_then(|before| before.path.as_ref())
            .map(PathBuf::from)
            .filter(|old| old != file)
    };
    match (&done.kept_at, done.outcome.file.as_ref()) {
        // A newer copy of the store itself: its own menu entry, not a second one.
        (_, Some(file)) if done.is_bilby && done.outcome.store_managed => {
            steps.push(Step::BecomeStore(file.clone()));
            steps.extend(old(file).map(Step::RemoveOld));
            message = Some(format!(
                "Crumpet Store {} is on this device. Press Open to restart into it; it also starts next time you open Crumpet Store from your app menu.",
                done.version
            ));
        }
        // An app found on the computer: its new version went where the person keeps it.
        (Some(kept), _) => {
            entry.path = Some(kept.display().to_string());
            entry.found_at = kept.display().to_string();
            entry.store_managed = false;
            message = Some(format!("Updated where you keep it: {}", kept.display()));
        }
        (None, Some(file)) if done.outcome.store_managed => {
            steps.push(Step::MenuEntry { id: entry.id.clone(), name: entry.name.clone(), file: file.clone() });
            // (The install's message ends in where the file is, with no full stop.)
            message = Some(format!("{}. It is in your app menu.", done.outcome.message.trim_end_matches('.')));
            steps.extend(old(file).map(Step::RemoveOld));
        }
        _ => {}
    }
    // Where nothing could be found out this time, the last word stands: a change of
    // hands must still be noticed at the next install.
    entry.seen = done.seen.or_else(|| done.before.and_then(|before| before.seen.clone()));
    // Installing an older version on purpose leaves an update to come: against the
    // version the store would offer, not the newest listed (which may be a nightly).
    let update = match done.offered {
        Some((newest, label)) if !newest.is_empty() && crate::version::is_newer(newest, done.version) => {
            UpdateStatus::Available { version: newest.to_string(), label }
        }
        _ => UpdateStatus::UpToDate,
    };
    Finished { entry, steps, message, update }
}

#[cfg(test)]
mod tests;
