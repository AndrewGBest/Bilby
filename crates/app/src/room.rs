//! How much room is left on the device, and how much the person's apps take: for
//! Home's "Room on this device", a way in to removing what is no longer wanted.
//!
//! What an app takes is what is on disk of its own: a Flatpak app's own folder (not
//! the runtimes it shares with others), what Crumpet Store put in place for it, and the size
//! Steam records for a game it installed.

use std::path::{Path, PathBuf};

/// The room left for the person on the disk that holds `path`, in bytes: what an
/// ordinary user may still write, not what only the system may.
#[cfg(any(target_os = "linux", target_os = "android", target_os = "macos"))]
pub fn free_space(path: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    let name = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut said: libc::statvfs = unsafe { std::mem::zeroed() };
    // SAFETY: `name` is a valid C string and `said` a place the call fills in.
    if unsafe { libc::statvfs(name.as_ptr(), &mut said) } != 0 {
        return None;
    }
    #[allow(clippy::unnecessary_cast)] // (the fields' types differ between systems)
    Some(said.f_bavail as u64 * said.f_frsize as u64)
}

/// The same on Windows. [Not run on Windows here: written from the documented call,
/// `GetDiskFreeSpaceExW`, and left to CI's Windows build and tests.]
#[cfg(windows)]
pub fn free_space(path: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    extern "system" {
        fn GetDiskFreeSpaceExW(
            directory: *const u16,
            free_to_caller: *mut u64,
            total: *mut u64,
            free_in_all: *mut u64,
        ) -> i32;
    }
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    let (mut free, mut total, mut all) = (0u64, 0u64, 0u64);
    // SAFETY: `wide` ends in a zero, and the three numbers are places the call fills in.
    let done = unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &mut free, &mut total, &mut all) };
    (done != 0).then_some(free)
}

#[cfg(not(any(target_os = "linux", target_os = "android", target_os = "macos", windows)))]
pub fn free_space(_path: &Path) -> Option<u64> {
    None
}

/// What the files under `path` take, or the file's own size: links are not followed,
/// so nothing is counted twice or outside it. A very large tree is cut short rather
/// than read for long: the answer is then a little under the truth.
pub fn size_on_disk(path: &Path) -> u64 {
    const MOST_ENTRIES: usize = 200_000;
    let Ok(first) = std::fs::symlink_metadata(path) else { return 0 };
    if !first.is_dir() {
        return first.len();
    }
    let mut total = 0u64;
    let mut seen = 0usize;
    let mut waiting: Vec<PathBuf> = vec![path.to_path_buf()];
    while let Some(folder) = waiting.pop() {
        let Ok(entries) = std::fs::read_dir(&folder) else { continue };
        for entry in entries.flatten() {
            seen += 1;
            if seen > MOST_ENTRIES {
                return total;
            }
            let Ok(meta) = entry.metadata() else { continue };
            if meta.is_dir() {
                waiting.push(entry.path());
            } else if meta.is_file() {
                total += meta.len();
            }
        }
    }
    total
}

/// What a Flatpak app's own folder takes, in the first of `roots` (the system's and
/// the person's) that has it.
pub fn flatpak_app_size(roots: &[PathBuf], id: &str) -> Option<u64> {
    if id.is_empty() || id.contains(['/', '\\']) || id.starts_with('.') {
        return None;
    }
    roots
        .iter()
        .map(|root| root.join("app").join(id).join("current").join("active").join("files"))
        .find(|files| files.is_dir())
        .map(|files| size_on_disk(&files))
        .filter(|bytes| *bytes > 0)
}

/// What Steam records each installed game as taking (its `SizeOnDisk`), by its
/// number at Steam.
pub fn steam_game_sizes(libraries: &[PathBuf]) -> Vec<(String, u64)> {
    let mut found: Vec<(String, u64)> = Vec::new();
    for library in libraries {
        let Ok(entries) = std::fs::read_dir(library) else { continue };
        for entry in entries.flatten() {
            let file = entry.file_name().to_string_lossy().to_string();
            let Some(id) = file.strip_prefix("appmanifest_").and_then(|rest| rest.strip_suffix(".acf")) else {
                continue;
            };
            if found.iter().any(|(seen, _)| seen == id) {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(entry.path()) else { continue };
            let size = text.lines().find_map(|line| {
                let mut parts = line.split('"').skip(1).step_by(2);
                (parts.next()? == "SizeOnDisk").then(|| parts.next()?.parse::<u64>().ok())?
            });
            if let Some(size) = size.filter(|bytes| *bytes > 0) {
                found.push((id.to_string(), size));
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_an_app_takes_is_what_is_on_disk_of_its_own() {
        let root = std::env::temp_dir().join(format!("bilby-room-{}", std::process::id()));
        let files = root.join("app").join("org.example.App").join("current").join("active").join("files");
        std::fs::create_dir_all(files.join("bin")).unwrap();
        std::fs::write(files.join("bin").join("app"), vec![0u8; 3000]).unwrap();
        std::fs::write(files.join("data"), vec![0u8; 1000]).unwrap();
        assert_eq!(flatpak_app_size(&[PathBuf::from("/nowhere"), root.clone()], "org.example.App"), Some(4000));
        assert_eq!(flatpak_app_size(std::slice::from_ref(&root), "../etc"), None);
        // Steam's record of a game, as it writes it.
        let steam = root.join("steamapps");
        std::fs::create_dir_all(&steam).unwrap();
        std::fs::write(
            steam.join("appmanifest_620.acf"),
            "\"AppState\"\n{\n\t\"appid\"\t\t\"620\"\n\t\"SizeOnDisk\"\t\t\"12945235093\"\n}\n",
        )
        .unwrap();
        assert_eq!(steam_game_sizes(&[steam]), [("620".to_string(), 12_945_235_093)]);
        assert!(free_space(&root).is_some_and(|bytes| bytes > 0));
        std::fs::remove_dir_all(&root).unwrap();
    }
}
