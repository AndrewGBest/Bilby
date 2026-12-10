//! The room the store's own things take on the device, and what was left behind.
//!
//! Only what the store put there itself is counted: its downloads folder, the
//! apps it placed as one file, the Windows apps it set up, and its cache. What a
//! system's package manager or Flatpak installed is theirs to account for, and
//! each such app's page says its size where its source gives one.
//!
//! "Left behind" means one thing here, the only one the store can be sure of: an
//! installer still lying in the downloads folder after the app it installed is in
//! the library from somewhere else on the disk. Nothing else is ever offered for
//! removal, and nothing is removed without being asked for.

use crate::install::Dirs;
use crate::state::InstalledApp;
use std::path::{Path, PathBuf};

/// One thing that takes room: what it is, how much, and where.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Room {
    pub what: &'static str,
    pub bytes: u64,
    pub place: PathBuf,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    pub rooms: Vec<Room>,
    /// The apps the store placed itself, largest first, by name.
    pub largest: Vec<(String, u64)>,
    /// Installers of apps that are installed, still in the downloads folder.
    pub leftovers: Vec<(PathBuf, u64)>,
}

/// How many files a folder is looked through at most: a count that is a little
/// low is better than a store that hangs on somebody's whole disk.
const MOST: usize = 200_000;

/// The size of a file, or of everything under a folder. Links are not followed.
pub fn size_of(path: &Path) -> u64 {
    let mut total = 0;
    let mut seen = 0;
    let mut waiting = vec![path.to_path_buf()];
    while let Some(next) = waiting.pop() {
        let Ok(meta) = std::fs::symlink_metadata(&next) else { continue };
        if meta.is_file() {
            total += meta.len();
        } else if meta.is_dir() {
            let Ok(entries) = std::fs::read_dir(&next) else { continue };
            waiting.extend(entries.flatten().map(|entry| entry.path()));
        }
        seen += 1;
        if seen >= MOST {
            break;
        }
    }
    total
}

/// Measure it all. `downloads` is the folder downloads go to now, which the
/// person may have chosen.
pub fn measure(dirs: &Dirs, downloads: &Path, library: &[InstalledApp]) -> Report {
    let mut report = Report::default();
    let mut room = |what: &'static str, place: PathBuf| {
        let bytes = size_of(&place);
        if bytes > 0 {
            report.rooms.push(Room { what, bytes, place });
        }
    };
    room("Downloads", downloads.to_path_buf());
    room("Windows apps", crate::winrun::root(dirs));
    room("Crumpet Store's cache", dirs.cache.clone());
    // The apps placed as one file, each by its own size.
    let mut placed = 0;
    for app in library.iter().filter(|app| app.store_managed) {
        let Some(path) = app.path.as_deref().map(Path::new) else { continue };
        // (One kept in the downloads folder is counted there already.)
        let bytes = size_of(path);
        if bytes > 0 {
            report.largest.push((app.name.clone(), bytes));
            if !path.starts_with(downloads) {
                placed += bytes;
            }
        }
    }
    report.largest.sort_by_key(|(_, bytes)| std::cmp::Reverse(*bytes));
    report.largest.truncate(8);
    if placed > 0 {
        report.rooms.push(Room { what: "Apps that run as one file", bytes: placed, place: dirs.applications.clone() });
    }
    report.rooms.sort_by_key(|room| std::cmp::Reverse(room.bytes));
    // An installer by the name the library has for an app's file, lying in the
    // downloads folder, while the app itself is somewhere else (or handed to the
    // system, which keeps its own copy).
    for app in library {
        if app.file.is_empty() || app.file.contains(['/', '\\']) {
            continue;
        }
        let lying = downloads.join(&app.file);
        let is_the_app = app.path.as_deref().is_some_and(|path| Path::new(path) == lying)
            || (!app.found_at.is_empty() && Path::new(&app.found_at) == lying);
        if is_the_app || !lying.is_file() {
            continue;
        }
        if !report.leftovers.iter().any(|(known, _)| *known == lying) {
            let bytes = size_of(&lying);
            report.leftovers.push((lying, bytes));
        }
    }
    // Parts of downloads that were never finished and that nothing will carry on: a
    // paused one is forgotten when Crumpet Store closes, and a newer version has another
    // address. (A day old, so that one going on or paused just now is left alone.)
    if let Ok(entries) = std::fs::read_dir(downloads) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            let stale = entry.metadata().ok().and_then(|m| m.modified().ok()).and_then(|at| at.elapsed().ok());
            if name.starts_with('.')
                && name.ends_with(".download.part")
                && stale.is_some_and(|age| age.as_secs() > UNFINISHED_FOR)
            {
                let path = entry.path();
                let bytes = size_of(&path);
                report.leftovers.push((path, bytes));
            }
        }
    }
    report
}

/// How long an unfinished part lies before it counts as left behind, in seconds.
const UNFINISHED_FOR: u64 = 24 * 60 * 60;

/// Remove the installers [`measure`] found left behind: those files and no others.
/// How many went and how much room that gave back.
pub fn remove_leftovers(leftovers: &[(PathBuf, u64)]) -> (usize, u64) {
    let mut gone = (0, 0);
    for (file, bytes) in leftovers {
        if file.is_file() && std::fs::remove_file(file).is_ok() {
            gone = (gone.0 + 1, gone.1 + bytes);
        }
    }
    gone
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{AppId, AppSummary};

    fn installed(id: &str, file: &str) -> InstalledApp {
        let summary = AppSummary::new(AppId::parse(id).unwrap(), id.rsplit('/').next().unwrap());
        InstalledApp::new(&summary, "1.0", "", file, 1)
    }

    #[test]
    fn what_takes_room_is_measured_and_only_spent_installers_are_called_left_behind() {
        let root = std::env::temp_dir().join(format!("bilby-storage-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let mut dirs = Dirs::for_current_user();
        dirs.downloads = root.join("Downloads");
        dirs.applications = root.join("Applications");
        dirs.cache = root.join("cache");
        dirs.config = root.join("config");
        for dir in [&dirs.downloads, &dirs.applications, &dirs.cache] {
            std::fs::create_dir_all(dir.join("deeper")).unwrap();
        }
        let write = |path: PathBuf, bytes: usize| std::fs::write(path, vec![0u8; bytes]).unwrap();
        write(dirs.downloads.join("harbor_2.1_amd64.deb"), 5_000);
        write(dirs.downloads.join("glacier.tar.gz"), 3_000);
        write(dirs.downloads.join("holiday.jpg"), 700);
        write(dirs.applications.join("Tidewave.AppImage"), 9_000);
        write(dirs.cache.join("deeper").join("answers"), 400);

        // A package handed to the system: its installer is spent.
        let harbor = installed("github:harbor/harbor", "harbor_2.1_amd64.deb");
        // An archive the person keeps where it was saved: it is the app.
        let mut glacier = installed("github:glacier-tools/glacier", "glacier.tar.gz");
        glacier.path = Some(dirs.downloads.join("glacier.tar.gz").display().to_string());
        // An AppImage the store placed.
        let mut tidewave = installed("github:tidewave/tidewave", "Tidewave.AppImage");
        tidewave.path = Some(dirs.applications.join("Tidewave.AppImage").display().to_string());
        tidewave.store_managed = true;
        let library = [harbor, glacier, tidewave];

        let report = measure(&dirs, &dirs.downloads, &library);
        let rooms: Vec<(&str, u64)> = report.rooms.iter().map(|room| (room.what, room.bytes)).collect();
        assert_eq!(rooms, [("Apps that run as one file", 9_000), ("Downloads", 8_700), ("Crumpet Store's cache", 400)]);
        assert_eq!(report.largest, [("tidewave".to_string(), 9_000)]);
        assert_eq!(report.leftovers, [(dirs.downloads.join("harbor_2.1_amd64.deb"), 5_000)]);

        // Removing them takes those files and nothing else.
        assert_eq!(remove_leftovers(&report.leftovers), (1, 5_000));
        assert!(!dirs.downloads.join("harbor_2.1_amd64.deb").exists());
        assert!(dirs.downloads.join("glacier.tar.gz").exists() && dirs.downloads.join("holiday.jpg").exists());
        assert!(measure(&dirs, &dirs.downloads, &library).leftovers.is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }
}
