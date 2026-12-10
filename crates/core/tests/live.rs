//! The real stores, asked for real. Run by hand, or every day by the canary
//! (`.github/workflows/canary.yml`), which opens an issue when one fails: a store that
//! changes what it answers otherwise breaks Crumpet Store quietly, for everyone, while every
//! other test (which never touches the network) still passes.
//!
//!     cargo test -p crumpet-fetch --test live -- --ignored
//!
//! Each asks one store a search a person would make and checks that the answer holds
//! what Crumpet Store reads from it: the app looked for, with a name and something said of it.
#![cfg(feature = "net")]

use crumpet_fetch::http::{Http, NetHttp};
use crumpet_fetch::source::Source;
use crumpet_fetch::Platform;
use std::sync::Arc;

fn net() -> Arc<dyn Http> {
    // Signed in where the canary runs, so GitHub's allowance is not what fails.
    Arc::new(NetHttp::new(std::env::var("GITHUB_TOKEN").ok().filter(|t| !t.is_empty())))
}

fn linux() -> Platform {
    Platform::preset("linux-x64-arch").unwrap()
}

/// The store finds `wanted` among what it answers `query` with, every result named.
fn finds(source: &dyn Source, query: &str, wanted: &str) {
    let found =
        source.search(query, 20).unwrap_or_else(|e| panic!("{:?}: searching for {query:?}: {e}", source.kind()));
    assert!(!found.is_empty(), "{:?}: nothing for {query:?}", source.kind());
    assert!(found.iter().all(|app| !app.name.trim().is_empty()), "{:?}: a result without a name", source.kind());
    let hit = found.iter().find(|app| app.name.to_lowercase().contains(wanted));
    let names: Vec<&str> = found.iter().map(|app| app.name.as_str()).collect();
    let hit = hit.unwrap_or_else(|| panic!("{:?}: no {wanted:?} for {query:?} in {names:?}", source.kind()));
    // Its own page can be read too.
    let page =
        source.summary(&hit.id.key).unwrap_or_else(|e| panic!("{:?}: the page of {}: {e}", source.kind(), hit.id));
    assert!(!page.name.trim().is_empty(), "{:?}: {} has no name on its page", source.kind(), hit.id);
}

#[test]
#[ignore]
fn live_flathub() {
    finds(&crumpet_fetch::source::flathub::Flathub::new(net(), Vec::new()), "firefox", "firefox");
}

#[test]
#[ignore]
fn live_github() {
    finds(&crumpet_fetch::source::github::GitHub::new(net()), "ripgrep", "ripgrep");
}

#[test]
#[ignore]
fn live_aur() {
    finds(&crumpet_fetch::source::aur::Aur::new(net()), "yay", "yay");
}

#[test]
#[ignore]
fn live_snap() {
    finds(&crumpet_fetch::source::snap::SnapStore::new(net()), "firefox", "firefox");
}

#[test]
#[ignore]
fn live_fdroid() {
    finds(&crumpet_fetch::source::fdroid::FDroid::new(net()), "newpipe", "newpipe");
}

#[test]
#[ignore]
fn live_homebrew() {
    let mac = Platform::preset("macos-arm64").unwrap();
    finds(&crumpet_fetch::source::homebrew::Homebrew::new(net(), &mac), "firefox", "firefox");
}

#[test]
#[ignore]
fn live_steam() {
    finds(&crumpet_fetch::source::steam::Steam::new(net(), &linux()), "portal 2", "portal");
}

#[test]
#[ignore]
fn live_gog() {
    finds(&crumpet_fetch::source::gog::Gog::new(net(), &linux()), "witcher", "witcher");
}

#[test]
#[ignore]
fn live_mac_app_store() {
    finds(&crumpet_fetch::source::appstore::MacAppStore::new(net()), "pages", "pages");
}

#[test]
#[ignore]
fn live_microsoft_store() {
    finds(&crumpet_fetch::source::msstore::MicrosoftStore::new(net()), "whatsapp", "whatsapp");
}

/// Cisco still publishes the OpenH264 Crumpet Store fetches for trailers, and it is still the
/// file whose checksum Crumpet Store knows.
#[test]
#[ignore]
fn live_cisco_openh264() {
    let folder = std::env::temp_dir().join(format!("bilby-live-openh264-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let kept =
        crumpet_fetch::openh264::fetch(net().as_ref(), &folder).unwrap_or_else(|e| panic!("Cisco's OpenH264: {e}"));
    assert!(std::fs::metadata(&kept).unwrap().len() > 100_000);
    let _ = std::fs::remove_dir_all(&folder);
}

/// Each store still says what kind of app each is, as Crumpet Store files it.
#[test]
#[ignore]
fn live_categories() {
    use crumpet_fetch::source::Source;
    let kinds = |source: &dyn Source, query: &str, wanted: &str| {
        let found = source.search(query, 10).unwrap_or_else(|e| panic!("{:?}: {e}", source.kind()));
        let hit = found.iter().find(|app| app.name.to_lowercase().contains(wanted)).expect(wanted).clone();
        let page = source.summary(&hit.id.key).unwrap_or_else(|e| panic!("{:?}: {e}", source.kind()));
        (hit, page)
    };
    let (vlc, _) = kinds(&crumpet_fetch::source::flathub::Flathub::new(net(), Vec::new()), "vlc", "vlc");
    assert_eq!(vlc.categories, ["video"], "Flathub's VLC");
    let (_, portal) = kinds(&crumpet_fetch::source::steam::Steam::new(net(), &linux()), "portal 2", "portal");
    assert!(portal.categories.contains(&"games") && portal.game_kind.is_some(), "Steam: {portal:?}");
    let (witcher, _) = kinds(&crumpet_fetch::source::gog::Gog::new(net(), &linux()), "witcher", "witcher: enhanced");
    assert_eq!((witcher.categories.as_slice(), witcher.game_kind), (&["games"][..], Some("rpg")), "GOG");
    let (pages, _) = kinds(&crumpet_fetch::source::appstore::MacAppStore::new(net()), "pages", "pages");
    assert_eq!(pages.categories, ["office"], "Mac App Store's Pages");
    let snap = crumpet_fetch::source::snap::SnapStore::new(net());
    let found = snap.search("vlc", 5).unwrap();
    assert!(!found[0].categories.is_empty(), "Snap: {:?}", found[0].categories);
}

/// Each store still lists a kind of app as Crumpet Store asks for it, and what it lists is
/// filed under that kind.
#[test]
#[ignore]
fn live_category_lists() {
    use crumpet_fetch::source::Source;
    let lists = |source: &dyn Source, key: &str, game: Option<&str>, at_least: usize| {
        let browsed =
            source.browse(key, game, 20).unwrap_or_else(|| panic!("{:?}: nothing for {key} {game:?}", source.kind()));
        assert!(browsed.apps.len() >= at_least, "{:?} {key}: {}", source.kind(), browsed.apps.len());
        assert!(browsed.apps.iter().all(|app| !app.name.is_empty()), "{:?}", source.kind());
        browsed.apps
    };
    let flathub =
        lists(&crumpet_fetch::source::flathub::Flathub::new(net(), Vec::new()), "games", Some("strategy"), 10);
    assert!(flathub.iter().any(|app| app.game_kind == Some("strategy")), "Flathub's strategy games");
    lists(&crumpet_fetch::source::flathub::Flathub::new(net(), Vec::new()), "browsers", None, 5);
    let snap = lists(&crumpet_fetch::source::snap::SnapStore::new(net()), "health", None, 5);
    assert!(snap.iter().all(|app| app.categories.contains(&"health")), "Snap's health apps");
    let steam = lists(&crumpet_fetch::source::steam::Steam::new(net(), &linux()), "games", Some("racing"), 10);
    assert!(steam.iter().all(|app| app.icon_url.is_some()), "Steam's pictures");
    lists(&crumpet_fetch::source::gog::Gog::new(net(), &linux()), "games", Some("rpg"), 10);
    let fdroid = lists(&crumpet_fetch::source::fdroid::FDroid::new(net()), "video", None, 10);
    assert!(
        fdroid.iter().all(|app| app.icon_url.is_some() && app.categories.contains(&"video")),
        "F-Droid's video apps"
    );
    let microsoft = crumpet_fetch::source::msstore::MicrosoftStore::new(net());
    let games = lists(&microsoft, "games", None, 10);
    assert!(games.iter().all(|app| app.categories.contains(&"games")), "the Microsoft Store's games");
    assert!(microsoft.browse("games", Some("racing"), 10).is_none(), "it has no kinds of game to list");
    let play = lists(&crumpet_fetch::source::play::GooglePlay::new(net()), "games", Some("puzzle"), 10);
    assert!(play.iter().all(|app| app.icon_url.is_some()), "Google Play's pictures");
}

/// F-Droid's page still says which processor each build is for: VLC is built once per
/// processor, and an arm64 phone is offered the arm64 build.
#[test]
#[ignore]
fn live_fdroid_builds_per_processor() {
    use crumpet_fetch::source::Source;
    let source = crumpet_fetch::source::fdroid::FDroid::new(net());
    let releases = source.releases("org.videolan.vlc").unwrap();
    assert!(releases[0].assets.len() >= 2, "VLC's builds, one file each: {:?}", releases[0].assets);
    let catalog =
        crumpet_fetch::catalog::Catalog::demo(crumpet_fetch::platform::Platform::preset("android-arm64").unwrap());
    let options = catalog.resolve_release(&releases[0]).options;
    assert!(!options.is_empty(), "something for an arm64 phone");
    assert_eq!(options[0].info.arch, crumpet_fetch::asset::TargetArch::One(crumpet_fetch::platform::Arch::Aarch64));
    eprintln!("offered on arm64: {}", options[0].asset.name);
}
