use super::*;
use crate::state::InstalledApp;

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("bilby-sync-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn each_device_keeps_its_list_in_the_folder_and_brings_in_the_others() {
    let folder = temp("folder");
    let summary = crate::model::AppSummary::new(crate::model::AppId::parse("flathub:org.gimp.GIMP").unwrap(), "GIMP");
    // A Linux computer with GIMP from Flathub.
    let mut computer = State::default();
    computer.record_install(InstalledApp::new(&summary, "3.0", "Flatpak", "", 1));
    write(&folder, "aaaa", &computer).unwrap();
    assert!(own_file(&folder, "aaaa").is_file());
    // A Windows computer, with Firefox from winget as a favourite.
    let mut windows = State::default();
    windows.favourites.push(Favourite {
        id: "winget:Mozilla.Firefox".into(),
        name: "Firefox".into(),
        author: String::new(),
        summary: String::new(),
        brought: false,
    });
    write(&folder, "bbbb", &windows).unwrap();

    // The Linux computer's view: only the other's apps, and Firefox as Flathub's.
    let theirs = others(&folder, "aaaa");
    assert_eq!(theirs.len(), 1);
    let linux = Platform::preset("linux-x64-arch").unwrap();
    let (apps, seen) = new_here(&computer, theirs.clone(), &[SourceKind::Flathub], &linux);
    assert_eq!(apps.iter().map(|app| app.id.as_str()).collect::<Vec<_>>(), ["flathub:org.mozilla.firefox"]);
    assert_eq!(seen, ["winget:Mozilla.Firefox"]);
    // Once brought in, not again, even if taken off the list here.
    computer.synced.extend(seen);
    assert!(new_here(&computer, theirs, &[SourceKind::Flathub], &linux).0.is_empty());
    // And what this device already has is not offered to it.
    let theirs = others(&folder, "bbbb");
    let windows_os = Platform::preset("windows-x64").unwrap();
    let (apps, _) = new_here(&windows, theirs, &[SourceKind::Flathub, SourceKind::Winget], &windows_os);
    assert!(apps.iter().any(|app| app.name == "GIMP"), "{apps:?}");
    assert_ne!(new_device_id(), new_device_id());
}

#[test]
fn what_cannot_be_had_yet_is_offered_later_and_a_folder_that_went_is_not_made_again() {
    let folder = temp("later");
    let mut windows = State::default();
    windows.favourites.push(Favourite {
        id: "winget:Mozilla.Firefox".into(),
        name: "Firefox".into(),
        author: String::new(),
        summary: String::new(),
        brought: false,
    });
    write(&folder, "bbbb", &windows).unwrap();
    let mut linux = State::default();
    let platform = Platform::preset("linux-x64-arch").unwrap();
    // With Flathub switched off there is no Firefox for this device: nothing comes,
    // and nothing is remembered as offered.
    let (apps, seen) = new_here(&linux, others(&folder, "aaaa"), &[SourceKind::Pacman], &platform);
    assert!(apps.is_empty() && seen.is_empty(), "{apps:?} {seen:?}");
    linux.synced.extend(seen);
    // Switched on, it is offered: as something that came by a list.
    let (apps, seen) = new_here(&linux, others(&folder, "aaaa"), &[SourceKind::Flathub], &platform);
    assert_eq!(apps.len(), 1);
    assert!(apps[0].brought);
    assert_eq!(seen, ["winget:Mozilla.Firefox"]);
    // The folder goes (a stick pulled out): writing fails, and does not make it again.
    std::fs::remove_dir_all(&folder).unwrap();
    assert!(write(&folder, "aaaa", &linux).is_err());
    assert!(!folder.exists());
}
