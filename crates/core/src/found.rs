//! Apps already on the computer that the store did not put there: finding them, and
//! finding out where each one's updates come from.
//!
//! An AppImage can say for itself where newer copies of it are published. Its maker
//! writes that into the file ("update information"), in one of a few forms:
//!
//! ```text
//! gh-releases-zsync|<owner>|<repository>|latest|<file pattern>
//! zsync|https://github.com/<owner>/<repository>/releases/...
//! ```
//!
//! Only an app that says so is offered: without it the store would be guessing from
//! a file's name which project it belongs to, and could "update" it to something else.
//!
//! [Programs on Windows are not looked for yet. Tried against real AppImages on
//! Linux only.]

use crate::model::{AppId, SourceKind};
use std::io::Read;
use std::path::{Path, PathBuf};

/// The update information sits in the small program at the start of the file, ahead
/// of the app itself. This much of the file is read to find it.
const HEAD: u64 = 2 * 1024 * 1024;
/// How far below each folder to look.
const DEPTH: usize = 3;

/// An app found on the computer.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub path: PathBuf,
    /// From the file's name: "Lumen" for `Lumen-0.19.2-x86_64.AppImage`.
    pub name: String,
    /// From the file's name too, and empty where it gives none.
    pub version: String,
    /// Where its updates are published, when the file says. `None`: nothing to go by.
    pub id: Option<AppId>,
}

/// Every AppImage in these folders and a little way below them. Hidden folders are
/// passed over, and so is anything that cannot be read.
pub fn appimages(folders: &[PathBuf]) -> Vec<Found> {
    let mut files = Vec::new();
    for folder in folders {
        walk(folder, DEPTH, &mut files);
    }
    files.sort();
    files.dedup();
    files
        .into_iter()
        .filter(|path| is_appimage(path))
        .map(|path| {
            let (name, version) = name_and_version(&path);
            Found { id: update_source(&path), name, version, path }
        })
        .collect()
}

fn walk(folder: &Path, depth: usize, files: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(folder) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        let hidden = entry.file_name().to_string_lossy().starts_with('.');
        // A link is not followed: it may lead anywhere, or back here.
        let Ok(kind) = entry.file_type() else { continue };
        if kind.is_dir() && !hidden && depth > 0 {
            walk(&path, depth - 1, files);
        } else if kind.is_file() && path.extension().is_some_and(|e| e.eq_ignore_ascii_case("appimage")) {
            files.push(path);
        }
    }
}

/// An AppImage marks itself in its first bytes, whatever the file is called.
fn is_appimage(path: &Path) -> bool {
    let mut start = [0u8; 11];
    let read = std::fs::File::open(path).and_then(|mut file| file.read_exact(&mut start));
    read.is_ok() && &start[..4] == b"\x7fELF" && &start[8..10] == b"AI"
}

/// Where the file says its updates are, as an app the store can look up.
pub fn update_source(path: &Path) -> Option<AppId> {
    let mut head = Vec::new();
    std::fs::File::open(path).ok()?.take(HEAD).read_to_end(&mut head).ok()?;
    source_in(&head)
}

fn source_in(head: &[u8]) -> Option<AppId> {
    let text_at = |at: usize| -> String {
        let rest = &head[at..];
        let end = rest.iter().position(|b| *b == 0 || *b == b'\n').unwrap_or(rest.len()).min(400);
        String::from_utf8_lossy(&rest[..end]).into_owned()
    };
    let find = |mark: &[u8]| head.windows(mark.len()).position(|window| window == mark);
    if let Some(at) = find(b"gh-releases-zsync|") {
        let said = text_at(at);
        let mut parts = said.split('|').skip(1);
        let (owner, repository) = (parts.next()?.trim(), parts.next()?.trim());
        return github(owner, repository);
    }
    if let Some(at) = find(b"zsync|https://github.com/") {
        let said = text_at(at);
        let mut parts = said.trim_start_matches("zsync|https://github.com/").split('/');
        let (owner, repository) = (parts.next()?, parts.next()?);
        return github(owner, repository);
    }
    None
}

fn github(owner: &str, repository: &str) -> Option<AppId> {
    let key = format!("{owner}/{repository}");
    let plain = |part: &str| !part.is_empty() && part.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c));
    (plain(owner) && plain(repository) && crate::model::valid_key(SourceKind::GitHub, &key))
        .then(|| AppId::new(SourceKind::GitHub, key))
}

/// "Lumen" and "0.19.2" from `Lumen-0.19.2-x86_64.AppImage`. The version is the first
/// part that starts with a digit and has a dot in it; the name is what comes before.
fn name_and_version(path: &Path) -> (String, String) {
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let parts: Vec<&str> = stem.split(['-', '_']).collect();
    let is_version = |part: &&str| {
        let part = part.trim_start_matches('v');
        part.starts_with(|c: char| c.is_ascii_digit()) && part.contains('.')
    };
    let at = parts.iter().position(is_version);
    let name = match at {
        Some(0) | None => parts.first().copied().unwrap_or_default().to_string(),
        Some(at) => parts[..at].join(" "),
    };
    let version = at.map(|at| parts[at].trim_start_matches('v').to_string()).unwrap_or_default();
    (name, version)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn appimage(folder: &Path, name: &str, said: &str) -> PathBuf {
        let mut bytes = b"\x7fELF\x02\x01\x01\x00AI\x02".to_vec();
        bytes.extend(vec![0u8; 4000]);
        bytes.extend(said.as_bytes());
        bytes.extend(vec![0u8; 100]);
        let path = folder.join(name);
        std::fs::create_dir_all(folder).unwrap();
        std::fs::write(&path, bytes).unwrap();
        path
    }

    #[test]
    fn appimages_are_found_with_where_their_updates_come_from() {
        let home = std::env::temp_dir().join(format!("bilby-found-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let lumen = appimage(
            &home.join("Applications"),
            "Lumen-0.19.2-x86_64.AppImage",
            "gh-releases-zsync|lumen-labs|lumen|latest|Lumen-*x86_64.AppImage.zsync",
        );
        appimage(
            &home.join("Downloads/old"),
            "tide_v2.1.appimage",
            "zsync|https://github.com/tidepool/tide/releases/x.zsync",
        );
        // Says nothing about updates: found, with nothing to go by.
        appimage(&home.join("Downloads"), "Mystery.AppImage", "");
        // Named like one, but not one; and one in a hidden folder.
        std::fs::write(home.join("Downloads/notes.AppImage"), "just text").unwrap();
        appimage(&home.join(".cache"), "Hidden-1.0.AppImage", "gh-releases-zsync|a|b|latest|x");

        let found = appimages(&[home.clone(), home.join("Applications")]);
        let said: Vec<(String, String, Option<String>)> =
            found.iter().map(|f| (f.name.clone(), f.version.clone(), f.id.as_ref().map(|id| id.to_string()))).collect();
        assert_eq!(
            said,
            [
                ("Lumen".to_string(), "0.19.2".to_string(), Some("github:lumen-labs/lumen".to_string())),
                ("Mystery".to_string(), String::new(), None),
                ("tide".to_string(), "2.1".to_string(), Some("github:tidepool/tide".to_string())),
            ],
            "each once, though one folder was given twice"
        );
        assert_eq!(found[0].path, lumen);
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn what_a_file_says_is_not_taken_on_trust() {
        assert_eq!(source_in(b"gh-releases-zsync|../..|x|latest|y"), None);
        assert_eq!(source_in(b"gh-releases-zsync|owner"), None);
        assert_eq!(source_in(b"nothing here"), None);
    }
}
