//! Keeping one's apps the same across one's devices without any server: a folder the
//! person keeps in sync themselves (Syncthing, Nextcloud, Dropbox, a USB stick) holds
//! each device's list of apps, one file each (`bilby-<device>.json`, as Crumpet Store saves a
//! list). Each device writes its own, and brings in the apps on the others' it does not
//! have: as favourites here, each as this device has it (see `bundle`), to install
//! with one press or "Install them all". Nothing leaves the device but into that folder.

use crate::bundle::{self, Wanted};
use crate::model::SourceKind;
use crate::platform::Platform;
use crate::state::{Favourite, State};
use std::path::{Path, PathBuf};

/// The most a list of apps in the folder may weigh to be read.
const LARGEST_LIST: u64 = 4 << 20;

/// This device's file in the folder.
pub fn own_file(folder: &Path, device_id: &str) -> PathBuf {
    folder.join(format!("bilby-{device_id}.json"))
}

/// A device's name for its file, made up once: random, so two devices never share one.
pub fn new_device_id() -> String {
    let mut bytes = [0u8; 6];
    if getrandom::fill(&mut bytes).is_err() {
        // (Without the system's randomness, the time is unlike any other device's.)
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        return format!("{:x}", now & 0xffff_ffff_ffff);
    }
    crate::http::hex(&bytes)
}

/// Write this device's list into the folder (written beside and renamed, so another
/// device never reads half of it).
///
/// The folder has to be there: one that has gone (a stick pulled out, a share not
/// mounted) is not made again, or the list would be written under the empty place
/// where it was, on this device's own disk.
pub fn write(folder: &Path, device_id: &str, state: &State) -> crate::Result<()> {
    if !folder.is_dir() {
        return Err(crate::Error::NotFound(format!("{} is not there", folder.display())));
    }
    let file = own_file(folder, device_id);
    let part = file.with_extension("json.part");
    std::fs::write(&part, state.backup_json()?)?;
    std::fs::rename(&part, &file)?;
    Ok(())
}

/// The apps on the other devices' lists in the folder.
pub fn others(folder: &Path, device_id: &str) -> Vec<Wanted> {
    let own = format!("bilby-{device_id}.json");
    let Ok(entries) = std::fs::read_dir(folder) else { return Vec::new() };
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            name.starts_with("bilby-") && name.ends_with(".json") && name != own
        })
        .collect();
    files.sort();
    files
        .iter()
        // A list of apps is small: anything else by that name is not read.
        .filter(|file| std::fs::metadata(file).is_ok_and(|m| m.is_file() && m.len() <= LARGEST_LIST))
        .filter_map(|file| std::fs::read_to_string(file).ok())
        .filter_map(|text| bundle::read(&text))
        .flatten()
        .collect()
}

/// What the other devices have that this one has not yet been offered: each as this
/// device has it, not installed here, not a favourite here, and never brought in
/// before. With the ids (as the other devices name them) to remember as brought in:
/// only those this device has a version of now, so that one it cannot have yet (its
/// store switched off here) is offered once it can.
pub fn new_here(
    state: &State,
    others: Vec<Wanted>,
    sources: &[SourceKind],
    platform: &Platform,
) -> (Vec<Favourite>, Vec<String>) {
    let fresh: Vec<Wanted> = others
        .into_iter()
        .filter(|wanted| !state.synced.iter().any(|seen| seen.eq_ignore_ascii_case(&wanted.id)))
        .collect();
    let (mut apps, mut seen): (Vec<Favourite>, Vec<String>) = (Vec::new(), Vec::new());
    for wanted in fresh {
        let id = wanted.id.clone();
        let Some(app) = bundle::for_here(vec![wanted], sources, platform).apps.pop() else { continue };
        seen.push(id);
        let known = |id: &str| apps.iter().any(|other: &Favourite| other.id.eq_ignore_ascii_case(id));
        if state.installed(&app.id).is_none() && !state.is_favourite(&app.id) && !known(&app.id) {
            apps.push(app);
        }
    }
    (apps, seen)
}

#[cfg(test)]
mod tests;
