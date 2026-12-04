use super::*;

const WINGET_EXPORT: &str = r#"{
  "$schema" : "https://aka.ms/winget-packages.schema.2.0.json",
  "CreationDate" : "2026-12-03T10:00:00.000-00:00",
  "Sources" : [{
    "Packages" : [
      { "PackageIdentifier" : "Mozilla.Firefox" },
      { "PackageIdentifier" : "VideoLAN.VLC" },
      { "PackageIdentifier" : "Some.WindowsOnlyTool" },
      { "PackageIdentifier" : "../not a name" }
    ],
    "SourceDetails" : { "Argument" : "https://cdn.winget.microsoft.com/cache", "Identifier" : "Microsoft.Winget.Source_8wekyb3d8bbwe", "Name" : "winget", "Type" : "Microsoft.PreIndexed.Package" }
  }],
  "WinGetVersion" : "1.9.25200"
}"#;

#[test]
fn a_windows_export_is_read_and_each_app_found_as_this_device_has_it() {
    let wanted = read(WINGET_EXPORT).expect("winget's export");
    let ids: Vec<&str> = wanted.iter().map(|w| w.id.as_str()).collect();
    assert_eq!(
        ids,
        ["winget:Mozilla.Firefox", "winget:VideoLAN.VLC", "winget:Some.WindowsOnlyTool"],
        "not a name is left out"
    );
    assert_eq!(wanted[0].name, "Firefox");

    // On Linux, with Flathub: the well-known apps' own versions; the rest is missing.
    let linux = Platform::preset("linux-x64-arch").unwrap();
    let here = for_here(wanted.clone(), &[SourceKind::Flathub, SourceKind::GitHub], &linux);
    let found: Vec<&str> = here.apps.iter().map(|app| app.id.as_str()).collect();
    assert!(found.iter().all(|id| id.starts_with("flathub:")), "{found:?}");
    assert!(here.apps.iter().any(|app| app.name == "Firefox") && here.apps.iter().any(|app| app.name == "VLC"));
    assert_eq!(here.missing, ["WindowsOnlyTool"]);

    // On Windows, with winget: as it was.
    let windows = Platform::preset("windows-x64").unwrap();
    let here = for_here(wanted, &[SourceKind::Winget], &windows);
    assert_eq!(here.apps.len(), 3);
    assert!(here.missing.is_empty());
}

#[test]
fn bilbys_own_list_is_read_and_anything_else_is_not() {
    let mut state = crate::state::State::default();
    state.favourites.push(Favourite {
        id: "flathub:org.gimp.GIMP".into(),
        name: "GIMP".into(),
        author: String::new(),
        summary: String::new(),
        brought: false,
    });
    let text = state.backup_json().unwrap();
    let wanted = read(&text).unwrap();
    assert_eq!(wanted, [Wanted { id: "flathub:org.gimp.GIMP".into(), name: "GIMP".into() }]);
    assert!(read("{}").is_none() || read("{}").unwrap().is_empty());
    assert!(read("not a list").is_none());
}
