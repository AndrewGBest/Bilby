//! The Library: what is installed, favourites, and taking things off.

use super::*;

#[test]
fn packages_are_recorded_but_never_deleted_by_the_store() {
    let s = start("linux-x64-debian", Shell::Desktop);
    s.click("Lumen");
    s.click("Install Debian package · x86_64");
    assert_eq!(s.store().get_install_state(), 2);
    let saved = s.saved();
    assert!(!saved.library[0].store_managed);
    let downloaded = PathBuf::from(saved.library[0].path.clone().unwrap());
    assert!(downloaded.is_file());
    assert_eq!(*s.opened.lock().unwrap(), vec![downloaded.clone()], "the .deb was handed to the system, once");
    assert!(s.store().get_install_message().contains("Opened"));
    s.app.remove_from_library(&s.ui, "github:lumen-labs/lumen");
    assert!(downloaded.is_file(), "a package handed to the system is not ours to delete");
    assert_eq!(s.store().get_toast(), "Lumen removed from your library");
}

#[test]
fn how_long_something_was_played_is_said_in_the_library_and_on_its_page() {
    let s = start("linux-x64-debian", Shell::Desktop);
    s.click("Lumen");
    s.click("Install Debian package · x86_64");
    let id = "github:lumen-labs/lumen";
    // Never started from here: nothing is said.
    assert_eq!(s.store().get_played(), "");
    // Started, and it has run for a while since: told as it goes, a minute at a time.
    s.app.note_played(&s.ui, id, 0);
    assert_eq!(s.store().get_played(), "Last played today");
    for _ in 0..80 {
        s.app.note_played(&s.ui, id, 60);
    }
    s.app.note_played(&s.ui, id, 15);
    assert_eq!(s.store().get_played(), "1 h 20 min played  ·  Last played today");
    s.click("Manage");
    assert!(s.has("1 h 20 min played  ·  Last played today"));
    let saved = s.saved();
    assert_eq!(saved.library[0].played, 80 * 60 + 15);
    assert!(saved.library[0].last_played > 0);
    // In the Library its row says so too.
    s.store().set_details_open(false);
    s.store().set_page(2);
    s.app.note_played(&s.ui, id, 0);
    let row = s.store().get_library().row_data(0).unwrap();
    assert!(row.detail.ends_with("  ·  1 h 20 min played  ·  Last played today"), "{}", row.detail);
    // Something that is not in the library is not kept track of, and another page
    // does not show this one's time.
    s.app.note_played(&s.ui, "github:nobody/nothing", 600);
    assert_eq!(s.saved().shared.library.len(), 1);
    s.app.open(&s.ui, "github:kestrel-sh/kestrel");
    assert_eq!(s.store().get_played(), "");
}

#[test]
fn the_tv_says_how_long_something_was_played() {
    let s = start("linux-x64-debian", Shell::Tv);
    s.app.open(&s.ui, "github:lumen-labs/lumen");
    s.store().invoke_install(0);
    s.app.note_played(&s.ui, "github:lumen-labs/lumen", 25 * 60);
    assert_eq!(s.store().get_played(), "25 min played  ·  Last played today");
}

#[test]
fn a_favourite_on_sale_shows_its_cut_and_the_person_is_told() {
    use crumpet_fetch::model::Discount;
    use crumpet_fetch_accounts::price_watch::Price;
    let seed = r#"{"settings":{"welcomed":true},"favourites":[
        {"id":"steam:620","name":"Portal 2"},{"id":"gog:7","name":"Messiah"}]}"#;
    let s = start_with("linux-x64-debian", Shell::Desktop, Some(seed));
    let price = |id: &str, name: &str, percent: u8| Price {
        id: id.into(),
        name: name.into(),
        price: "$4.99".into(),
        discount: (percent > 0).then(|| Discount { percent, was: "$9.99".into() }),
    };
    let new = vec![price("steam:620", "Portal 2", 50)];
    s.app.show_prices(&s.ui, vec![new[0].clone(), price("gog:7", "Messiah", 0)], new);
    assert_eq!(s.store().get_toast(), "Portal 2 is on sale: −50%, now $4.99.");
    let cards: Vec<_> = s.store().get_favourites().iter().collect();
    let portal = cards.iter().find(|card| card.id == "steam:620").unwrap();
    assert_eq!((portal.discount.as_str(), portal.was.as_str(), portal.price.as_str()), ("−50%", "$9.99", "$4.99"));
    let messiah = cards.iter().find(|card| card.id == "gog:7").unwrap();
    assert_eq!((messiah.discount.as_str(), messiah.price.as_str()), ("", "$4.99"));
    // Several at once: one notice for them all.
    s.app.show_prices(&s.ui, Vec::new(), vec![price("steam:620", "Portal 2", 50), price("gog:7", "Messiah", 20)]);
    assert_eq!(s.store().get_toast(), "2 of your favourites are on sale.");
}

#[test]
fn the_games_played_last_are_first_on_home() {
    // Two games played, one game never played, and an app (not a game) used today.
    let seed = r#"{"settings":{"welcomed":true},"library":[
        {"id":"gog:1207658924","name":"Starfall Tactics","version":"1.0","played":5400,"last_played":1700000000},
        {"id":"gog:1495134320","name":"Lanternlight","version":"1.0","played":600,"last_played":1700500000},
        {"id":"gog:7","name":"Never Played","version":"1.0"},
        {"id":"github:lumen-labs/lumen","name":"Lumen","version":"1.0","played":60,"last_played":1700900000}]}"#;
    for shell in [Shell::Desktop, Shell::Tv] {
        let s = start_with("linux-x64-debian", shell, Some(seed));
        // (On a TV, under today's picks and the device's own first row: across a room
        // the shop window comes first, and what was being played next.)
        let under = if shell == Shell::Tv { 2 } else { 0 };
        let rows = if shell == Shell::Tv { s.store().get_tv_rows() } else { s.store().get_sections() };
        let first = rows.row_data(under).expect("no rows");
        assert_eq!(first.title, "Continue playing", "{shell:?}");
        let games: Vec<String> = first.apps.iter().map(|card| card.id.to_string()).collect();
        assert_eq!(games, ["gog:1495134320", "gog:1207658924"], "newest first, games only, played only");
        assert!(first.apps.row_data(1).unwrap().summary.starts_with("1 h 30 min played"));
        // Played again: first.
        s.app.note_played(&s.ui, "gog:1207658924", 0);
        let rows = if shell == Shell::Tv { s.store().get_tv_rows() } else { s.store().get_sections() };
        assert_eq!(rows.row_data(under).unwrap().apps.row_data(0).unwrap().id, "gog:1207658924");
    }
    // A game for adults is kept off it, as off the rest of the home page; with ten
    // and more games, "Show all" shows them all.
    let mut many = String::from(r#"{"settings":{"welcomed":true},"library":["#);
    many.push_str(r#"{"id":"gog:3","name":"For Adults","version":"1","adult":true,"last_played":1800000000}"#);
    for n in 0..12 {
        many.push_str(&format!(
            r#",{{"id":"gog:{}","name":"Game {n}","version":"1","last_played":{}}}"#,
            100 + n,
            1_700_000_000 + n
        ));
    }
    many.push_str("]}");
    let s = start_with("linux-x64-debian", Shell::Desktop, Some(&many));
    let row = s.store().get_sections().row_data(0).unwrap();
    assert!(row.apps.iter().all(|card| card.id != "gog:3"), "adult game on Home");
    assert_eq!(row.apps.row_count(), 10);
    s.store().set_category("Continue playing".into());
    s.store().invoke_browse_category("Continue playing".into());
    assert_eq!(s.store().get_category(), "Continue playing", "Show all leads somewhere");
    // Nothing played: no such row.
    let s = start("linux-x64-debian", Shell::Desktop);
    assert!(s.store().get_sections().iter().all(|row| row.title != "Continue playing"));
}

#[test]
fn what_the_person_saved_and_has_not_installed_is_near_the_top_of_home() {
    // Saved: one not installed, one installed, one only a Windows computer has, and
    // Crumpet Store itself, which is on every device that shows this.
    let seed = r#"{"settings":{"welcomed":true},"favourites":[
        {"id":"github:lumen-labs/lumen","name":"Lumen"},
        {"id":"github:quill-editor/quill","name":"Quill"},
        {"id":"winget:Notepad++.Notepad++","name":"Notepad++"},
        {"id":"github:andrewgbest/bilby","name":"Crumpet Store"}],
        "library":[{"id":"github:quill-editor/quill","name":"Quill","version":"1.0"}]}"#;
    // A TV recommends only what belongs on a TV, even of the person's own: Lumen is a
    // tool for a computer.
    let tv = start_with("linux-x64-debian", Shell::Tv, Some(seed));
    assert!(tv.store().get_tv_rows().iter().all(|row| row.title != "Yours, not on this device"));
    {
        let shell = Shell::Desktop;
        let s = start_with("linux-x64-debian", shell, Some(seed));
        let rows = s.store().get_sections();
        let row = rows.iter().find(|row| row.title == "Yours, not on this device").expect("no row of them");
        let ids: Vec<String> = row.apps.iter().map(|card| card.id.to_string()).collect();
        assert_eq!(ids, ["github:lumen-labs/lumen"], "{shell:?}");
        // A card like any other row's: its own words, and what its source says of it
        // (who makes it, what it costs), though a favourite keeps only its name.
        let card = row.apps.row_data(0).unwrap();
        assert!(!card.summary.is_empty(), "{shell:?}: no words on the card");
        assert!(!card.author.is_empty(), "{shell:?}: the source was not asked");
        assert!(!card.stat.is_empty(), "{shell:?}: nothing said of what it costs or what people think");
        assert_eq!(row.note, "Bought or saved, and not installed here yet");
    }
    // In family mode, whoever is using the device did not choose them.
    let family = seed.replace(r#""welcomed":true"#, r#""welcomed":true,"family_mode":true"#);
    let s = start_with("linux-x64-debian", Shell::Desktop, Some(&family));
    assert!(s.store().get_sections().iter().all(|row| row.title != "Yours, not on this device"));
}

#[test]
fn home_sets_apps_that_do_the_same_job_beside_one_the_person_has() {
    let seed = r#"{"settings":{"welcomed":true},
        "library":[{"id":"flathub:org.mozilla.firefox","name":"Firefox","version":"1.0"}]}"#;
    for shell in [Shell::Desktop, Shell::Mobile] {
        let s = start_with("linux-x64-debian", shell, Some(seed));
        let rows = s.store().get_sections();
        let row = rows.iter().find(|row| row.title == "Like Firefox, side by side").expect("no table");
        assert_eq!(row.look, 5);
        assert_eq!(row.note, "Apps that do the same job as one you have");
        // The one the person has first, then at least two to weigh against it.
        let cards: Vec<crumpet_store::AppCard> = row.apps.iter().collect();
        assert!(cards.len() >= 3, "{shell:?}: {}", cards.len());
        assert_eq!(cards[0].name, "Firefox");
        assert!(cards[0].installed, "{shell:?}");
        assert!(cards[1..].iter().all(|card| card.id != cards[0].id), "{shell:?}: listed against itself");
    }
    // On a TV only something to watch or play is set beside others: not a browser.
    let s = start_with("linux-x64-debian", Shell::Tv, Some(seed));
    assert!(s.store().get_tv_rows().iter().all(|row| row.look != 5));
    // In family mode, Home shows none of what is worked out from the person's apps.
    let family = seed.replace(r#""welcomed":true"#, r#""welcomed":true,"family_mode":true"#);
    let s = start_with("linux-x64-debian", Shell::Desktop, Some(&family));
    assert!(s.store().get_sections().iter().all(|row| row.look != 5));
}

#[test]
fn favourites_are_kept_in_the_library_without_installing() {
    let s = start_with("linux-x64-debian", Shell::Desktop, Some(r#"{"settings":{"welcomed":true}}"#));
    s.app.open(&s.ui, "github:lumen-labs/lumen");
    assert!(!s.store().get_is_favourite());
    s.click("Add to favourites");
    assert!(s.store().get_is_favourite());
    assert_eq!(s.saved().shared.favourites[0].id, "github:lumen-labs/lumen");
    assert_eq!(s.saved().shared.favourites[0].name, "Lumen");
    assert!(s.saved().shared.library.is_empty(), "a favourite is not an install");

    // The library page lists it even though nothing is installed, and it opens from there.
    s.store().set_details_open(false);
    s.store().set_page(2);
    assert!(s.has("Favourites"));
    assert!(!s.has("Your library is empty"));
    s.activate("Lumen");
    assert!(s.store().get_details_open());
    assert!(s.store().get_is_favourite(), "the page remembers");
    s.click("Remove from favourites");
    assert!(s.saved().shared.favourites.is_empty());
    assert!(!s.store().get_is_favourite());
}

#[test]
fn the_desktop_library_lists_apps_the_store_did_not_install_and_opens_their_pages() {
    let s = start("linux-x64-arch", Shell::Desktop);
    let flatpak = s.dirs.flatpak_roots[0].join("app/org.example.Paint/current/active/export/share/applications");
    std::fs::create_dir_all(&flatpak).unwrap();
    std::fs::write(flatpak.join("org.example.Paint.desktop"), "[Desktop Entry]\nName=Paint Box\n").unwrap();
    s.app.scan_installed(&s.ui);
    s.store().set_page(2);
    let listed: Vec<(String, String)> =
        s.store().get_also_installed().iter().map(|card| (card.id.to_string(), card.source.to_string())).collect();
    assert!(listed.contains(&("flathub:org.example.Paint".to_string(), "Flathub".to_string())), "{listed:?}");
    assert!(listed.iter().any(|(id, _)| id.starts_with("pacman:")), "the system's own packages too: {listed:?}");
    assert!(s.has("Paint Box"), "in the one list of apps");

    // Its page is where it is started, updated or removed, like any other app's.
    s.activate("Details of Paint Box");
    assert_eq!(s.store().get_app().id, "flathub:org.example.Paint");
    assert!(s.store().get_can_uninstall() && !s.store().get_in_library());

    // Something the store installed itself is in its own list, not in this one.
    let package = s.store().get_also_installed().iter().find(|card| card.id.starts_with("pacman:")).unwrap();
    s.app.open(&s.ui, package.id.as_str());
    assert!(s.store().get_can_uninstall(), "a system package is removed with the system's own tools");
}

#[test]
#[cfg(unix)]
fn apps_the_store_did_not_install_can_be_uninstalled() {
    // A package pacman installed: the page offers to uninstall it, asked twice.
    let s = start("linux-x64-arch", Shell::Desktop);
    s.app.open(&s.ui, "pacman:harbor");
    let name = s.store().get_app().name.to_string();
    assert!(s.store().get_can_uninstall() && !s.store().get_in_library());
    let log = s.dirs.elevate.with_extension("log");
    s.click("Manage");
    s.click(&format!("Uninstall {name}"));
    assert!(!log.exists(), "nothing happens until it is confirmed");
    // Left alone, it stops asking: a press much later does not uninstall.
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_secs(6));
    assert!(s.has(&format!("Uninstall {name}")) && !s.has(&format!("Confirm uninstalling {name}")));
    // Nor does one on another app's page.
    s.click(&format!("Uninstall {name}"));
    // (Each page drawn before the next is opened, as a person sees it.)
    let a_moment = || i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(100));
    s.app.open(&s.ui, "github:tidewave/tidewave");
    a_moment();
    s.app.open(&s.ui, "pacman:harbor");
    a_moment();
    assert!(!s.has(&format!("Confirm uninstalling {name}")), "asked about one app, not the next");
    s.click(&format!("Uninstall {name}"));
    s.click(&format!("Confirm uninstalling {name}"));
    let asked = std::fs::read_to_string(&log).unwrap();
    assert_eq!(asked.trim(), "pacman -R --noconfirm harbor", "pacman, with the system's password");
    assert_eq!(s.store().get_toast(), format!("{name} uninstalled"));
    assert_eq!(s.store().get_installed_version(), "");
    // What is not on the device, and what no tool here looks after, has no such button.
    s.app.open(&s.ui, "pacman:swiftkernel");
    assert!(!s.store().get_can_uninstall());
    s.app.open(&s.ui, "github:lumen-labs/lumen");
    assert!(!s.store().get_can_uninstall());

    // A Flatpak from somewhere else, on a TV: its page has Uninstall, and Flatpak is asked.
    let s = start("linux-tv", Shell::Tv);
    let flatpak = s.dirs.flatpak_roots[0].join("app/org.example.Paint/current/active/export/share/applications");
    std::fs::create_dir_all(&flatpak).unwrap();
    std::fs::write(flatpak.join("org.example.Paint.desktop"), "[Desktop Entry]\nName=Paint Box\n").unwrap();
    s.app.scan_installed(&s.ui);
    s.app.open(&s.ui, "flathub:org.example.Paint");
    assert!(s.store().get_can_uninstall() && !s.store().get_in_library());
    s.app.remove_from_library(&s.ui, "flathub:org.example.Paint");
    let ran = s.web_opened.lock().unwrap().clone();
    assert!(ran.iter().any(|(_, args)| args == "uninstall --noninteractive --assumeyes org.example.Paint"), "{ran:?}");
    assert!(s.store().get_toast().starts_with("Uninstalling"));
    let left: Vec<String> = s.store().get_also_installed().iter().map(|card| card.name.to_string()).collect();
    assert!(!left.contains(&"Paint Box".to_string()), "and it leaves the library's list: {left:?}");
}

#[test]
fn the_library_shows_the_device_the_store_and_what_was_installed_some_other_way() {
    let s = start("linux-tv", Shell::Tv);
    // A Flatpak and a Steam game that Crumpet Store had no part in.
    let flatpak = s.dirs.flatpak_roots[0].join("app/org.example.Paint/current/active/export/share/applications");
    std::fs::create_dir_all(&flatpak).unwrap();
    std::fs::write(flatpak.join("org.example.Paint.desktop"), "[Desktop Entry]\nName=Paint Box\n").unwrap();
    s.app.scan_installed(&s.ui);
    let rows: Vec<(String, Vec<String>)> = s
        .store()
        .get_tv_library_rows()
        .iter()
        .map(|row| (row.title.to_string(), row.apps.iter().map(|c| c.name.to_string()).collect()))
        .collect();
    let also = rows.iter().find(|(title, _)| title == "Installed").expect("a row for what came from elsewhere");
    // With it, what the system's own package manager installed.
    assert_eq!(also.1, ["Paint Box", "harbor"]);
    // The same app is marked installed wherever the store shows it.
    assert!(s.app.card(&AppSummary::new(AppId::parse("flathub:org.example.Paint").unwrap(), "Paint Box")).installed);

    // The device's card opens its page; the store's own card opens the store's.
    s.store().set_page(2);
    s.store().invoke_open("crumpet:this-device".into());
    assert_eq!(s.store().get_page(), 4);
    assert!(!s.store().get_details_open());

    // The store is in its own library, and asking for a newer one always answers.
    let own = start_as_store("linux-x64-debian", "github:kestrel-sh/kestrel");
    let own_id = "github:kestrel-sh/kestrel";
    let running = format!("v{}", env!("CARGO_PKG_VERSION"));
    let noted =
        own.saved().shared.library.into_iter().find(|a| a.id == own_id).expect("the store is in its own library");
    assert_eq!((noted.name.as_str(), noted.version.as_str()), ("Crumpet Store", running.as_str()));
    assert!(own.store().get_library().iter().any(|row| row.card.id == own_id), "listed on the Library page");
    assert!(own.store().get_tv_library_rows().iter().any(|row| row.apps.iter().any(|c| c.id == own_id)));
    // It is marked installed wherever it is shown, and cannot be removed from its own library.
    own.app.open(&own.ui, own_id);
    assert!(own.store().get_in_library());
    own.store().invoke_remove_from_library(own_id.into());
    assert!(own.saved().shared.library.iter().any(|a| a.id == own_id));
    assert!(own.store().get_toast().contains("Crumpet Store itself"), "{}", own.store().get_toast());
    own.store().invoke_check_store_update();
    assert!(own.store().get_toast().contains("Crumpet Store"), "{}", own.store().get_toast());
}

#[cfg(target_os = "linux")]
#[test]
fn an_appimage_found_on_the_computer_joins_the_library_and_is_updated_where_it_is() {
    let s = start("linux-x64-debian", Shell::Desktop);
    // An old Tidewave in Downloads, which says where its updates are; and one that
    // says nothing, which is left alone.
    let appimage = |name: &str, said: &str| {
        let mut bytes = b"\x7fELF\x02\x01\x01\x00AI\x02".to_vec();
        bytes.extend(vec![0u8; 2000]);
        bytes.extend(said.as_bytes());
        bytes.extend(vec![0u8; 64]);
        std::fs::create_dir_all(&s.dirs.downloads).unwrap();
        let path = s.dirs.downloads.join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    };
    let old = appimage(
        "Tidewave-3.0.0-x86_64.AppImage",
        "gh-releases-zsync|tidewave|tidewave|latest|Tidewave-*.AppImage.zsync",
    );
    let silent = appimage("Mystery.AppImage", "");
    let before = std::fs::read(&old).unwrap();

    s.store().set_page(3);
    s.store().set_settings_section(5);
    s.click("Find apps already on this computer");
    assert_eq!(s.store().get_toast(), "1 app added to your library from this computer.");
    let entry = s.saved().shared.library.into_iter().find(|a| a.id == "github:tidewave/tidewave").expect("taken on");
    assert_eq!((entry.version.as_str(), entry.found_at.as_str()), ("3.0.0", old.to_str().unwrap()));
    assert_eq!(s.saved().shared.library.len(), 1, "the one that says nothing is not guessed at");
    // Looking again adds nothing twice.
    s.app.find_apps(&s.ui);
    assert_eq!(s.saved().shared.library.len(), 1);

    // It has an update, like anything else in the library, and can be opened where it is.
    assert_eq!(s.store().get_updates_count(), 1);
    s.app.open(&s.ui, "github:tidewave/tidewave");
    assert!(s.store().get_can_open());
    s.app.update_app(&s.ui, "github:tidewave/tidewave");
    let entry = s.saved().shared.library.into_iter().find(|a| a.id == "github:tidewave/tidewave").unwrap();
    assert_eq!(entry.version, "v3.4.0");
    assert_eq!(entry.found_at, old.to_str().unwrap(), "still the person's own file");
    assert_ne!(std::fs::read(&old).unwrap(), before, "written over with the new version");
    let left: Vec<_> = std::fs::read_dir(&s.dirs.applications).map(|d| d.flatten().collect()).unwrap_or_default();
    assert!(left.iter().all(|f| !f.file_name().to_string_lossy().contains("AppImage")), "no second copy: {left:?}");
    assert!(silent.is_file());
}

#[test]
fn everything_the_store_is_doing_is_in_one_list() {
    let s = start("linux-x64-arch", Shell::Desktop);
    let rows = |s: &Session| -> Vec<(String, i32, String)> {
        s.store().get_activity().iter().map(|row| (row.name.to_string(), row.state, row.status.to_string())).collect()
    };
    assert!(rows(&s).is_empty() && !s.has("Activity: Kestrel"));
    // One is downloading and another is asked for: under way, and waiting its turn.
    s.app.hold_download(&s.ui, Some(("github:kestrel-sh/kestrel".into(), "Kestrel".into())));
    s.app.open(&s.ui, "github:tidewave/tidewave");
    s.app.install(&s.ui, 0);
    let listed = rows(&s);
    assert_eq!((listed[0].0.as_str(), listed[0].1), ("Kestrel", 0));
    assert_eq!(listed[1], ("Tidewave".to_string(), 1, "Waiting its turn".to_string()));
    assert_eq!(s.store().get_activity_running(), 2);
    // It is in view from the page that is open, and leads to the whole list.
    assert!(s.has("Activity: Kestrel"));
    s.click("Activity: Kestrel");
    assert_eq!((s.store().get_page(), s.store().get_details_open()), (2, false));
    assert!(s.has("Stop Kestrel"));
    // The first finishes and the second is installed: how it ended is kept.
    s.app.hold_download(&s.ui, None);
    let listed = rows(&s);
    assert_eq!(s.store().get_activity_running(), 0);
    assert_eq!((listed[0].0.as_str(), listed[0].1), ("Tidewave", 2));
    assert!(listed[0].2.contains("Installed to"), "{}", listed[0].2);
    assert!(!s.has("Activity: Kestrel"), "nothing is under way any more");
    // And is put away when the person says so.
    s.click("Clear what has finished");
    assert!(rows(&s).is_empty());
}

#[test]
fn an_app_can_be_kept_at_the_version_that_is_installed() {
    let s = start_with("linux-x64-debian", Shell::Desktop, Some(OLD_KESTREL));
    s.app.check_updates(&s.ui, false);
    assert_eq!(s.store().get_updates_count(), 1);
    let status = |s: &Session| s.store().get_library().row_data(0).unwrap().status_text.to_string();
    assert!(status(&s).starts_with("Update available"), "{}", status(&s));
    // Asked for on its page: the update is no longer offered, nor made with the rest.
    s.app.open(&s.ui, "github:kestrel-sh/kestrel");
    s.click("Manage");
    s.click("Keep Kestrel at this version");
    assert!(s.store().get_held() && s.saved().shared.library[0].held);
    assert_eq!(s.store().get_updates_count(), 0);
    let installed = s.saved().shared.library[0].version.clone();
    assert_eq!(status(&s), format!("Kept at {installed}"));
    s.app.check_updates(&s.ui, false);
    assert_eq!(s.store().get_updates_count(), 0, "looking again does not bring it back");
    s.app.update_all(&s.ui);
    assert_eq!(s.saved().shared.library[0].version, installed, "updating everything leaves it where it is");
    // And offered again when the person says so.
    s.app.open(&s.ui, "github:kestrel-sh/kestrel");
    s.click("Get updates for Kestrel again");
    assert!(!s.store().get_held() && !s.saved().shared.library[0].held);
    assert_eq!(s.store().get_updates_count(), 1);
}

/// Each app can update by itself or not, whatever the setting for every app says: an
/// unattended round updates only the apps that do.
#[test]
fn each_app_updates_by_itself_or_not() {
    // An AppImage on a computer that can run it as it is, which updates with nobody
    // there (an archive, or one that needs FUSE put in first, waits for the person).
    const OLD_TIDEWAVE: &str = r#"{"library":[{"id":"github:tidewave/tidewave","name":"Tidewave","author":"tidewave",
      "summary":"Music player","version":"v3.3.0","label":"AppImage · x86_64","file":"Tidewave-3.3.0-x86_64.AppImage","installed_at":1700000000}]}"#;
    // Always, with the setting off: updated with nobody asked.
    let s = start_with("linux-x64-arch", Shell::Desktop, Some(OLD_TIDEWAVE));
    s.app.check_updates(&s.ui, false);
    let before = s.saved().shared.library[0].version.clone();
    s.app.open(&s.ui, "github:tidewave/tidewave");
    s.click("Manage");
    assert!(s.has("Updates by itself") && s.has("As in Settings (off)"));
    assert_eq!(s.store().get_app_auto_update(), 0);
    s.app.update_unattended(&s.ui);
    assert_eq!(s.saved().shared.library[0].version, before, "as the setting says: off");
    s.click("Always");
    assert_eq!((s.store().get_app_auto_update(), s.saved().shared.library[0].auto_update), (1, Some(true)));
    s.app.update_unattended(&s.ui);
    assert_ne!(s.saved().shared.library[0].version, before, "updated by itself");

    // Never, with the setting then switched on: left as it is.
    let s = start_with("linux-x64-arch", Shell::Desktop, Some(OLD_TIDEWAVE));
    s.app.check_updates(&s.ui, false);
    s.app.open(&s.ui, "github:tidewave/tidewave");
    s.click("Manage");
    s.click("Never");
    assert_eq!(s.saved().shared.library[0].auto_update, Some(false));
    s.store().invoke_set_auto_update(true);
    assert!(s.has("As in Settings (on)"));
    s.app.update_unattended(&s.ui);
    assert_eq!(s.saved().shared.library[0].version, before, "it said never");
    assert_eq!(s.store().get_gate(), 0, "nothing updates by itself: nothing to offer to finish");

    // An app that never updates by itself is not "waiting for you to finish" beside
    // others that do, and a PIN stands before "Always" as before the setting itself.
    const TWO: &str = r#"{"settings":{"welcomed":true,"auto_update":true},"library":[
      {"id":"github:tidewave/tidewave","name":"Tidewave","version":"v3.3.0","label":"AppImage · x86_64","file":"Tidewave-3.3.0-x86_64.AppImage","installed_at":1700000000,"auto_update":false},
      {"id":"github:marquee-tv/marquee","name":"Marquee","version":"v999.0","installed_at":1700000000}]}"#;
    let s = start_with("linux-x64-arch", Shell::Desktop, Some(TWO));
    s.app.check_updates(&s.ui, false);
    s.app.update_unattended(&s.ui);
    s.app.offer_to_finish(&s.ui);
    assert_eq!(s.store().get_gate(), 0, "{}", s.store().get_gate_text());
    assert_eq!(s.saved().shared.library[0].version, "v3.3.0");

    let s = start_with("linux-x64-arch", Shell::Desktop, Some(OLD_TIDEWAVE));
    s.store().invoke_set_pin();
    s.store().invoke_gate_pin("2580".into());
    s.store().invoke_gate_pin("2580".into());
    s.app.open(&s.ui, "github:tidewave/tidewave");
    s.click("Manage");
    s.click("Always");
    assert_eq!(s.saved().shared.library[0].auto_update, None, "not without the PIN's say");
    assert!(s.store().get_toast().contains("PIN"), "{}", s.store().get_toast());

    // How often to look: offered in Settings, kept.
    s.store().invoke_set_check_every(3);
    assert_eq!((s.store().get_check_every(), s.saved().settings.check_every_hours), (3, Some(24)));
}

/// A download paused part-way is kept: its page and the Library's Activity offer to
/// carry it on, and carrying it on installs the app. Let go instead, nothing is installed.
#[test]
fn a_download_is_paused_resumed_or_let_go_from_its_page_and_the_library() {
    let id = "github:tidewave/tidewave";
    for shell in [Shell::Desktop, Shell::Mobile, Shell::Tv] {
        let s = start("linux-x64-arch", shell);
        s.app.open(&s.ui, id);
        s.app.pause_the_next_download();
        s.store().invoke_install(0);
        assert_eq!(s.store().get_install_state(), 4, "{shell:?}: paused, not failed and not done");
        assert!(s.saved().shared.library.is_empty(), "{shell:?}");
        assert_eq!(s.store().get_toast(), "Tidewave paused", "{shell:?}");
        // Its page says Resume where it said Install.
        assert!(s.has("Resume"), "{shell:?}");
        // Carried on: installed.
        s.store().invoke_resume_install(id.into());
        assert_ne!(s.store().get_install_state(), 4, "{shell:?}");
        assert_eq!(s.saved().shared.library.len(), 1, "{shell:?}");
    }

    // In the Library's Activity, by name; and let go from there.
    let s = start("linux-x64-arch", Shell::Desktop);
    s.app.open(&s.ui, id);
    s.app.pause_the_next_download();
    s.store().invoke_install(0);
    s.store().invoke_close_details();
    s.store().set_page(2);
    assert!(s.has("Resume downloading Tidewave"), "the Activity list offers it");
    s.store().invoke_discard_paused(id.into());
    assert!(!s.has("Resume downloading Tidewave"));
    assert!(s.saved().shared.library.is_empty());
    s.app.open(&s.ui, id);
    assert_eq!(s.store().get_install_state(), 0, "its page offers Install again");

    // Resumed while another download is going: it waits its turn, and its page says so.
    let s = start("linux-x64-arch", Shell::Desktop);
    s.app.open(&s.ui, id);
    s.app.pause_the_next_download();
    s.store().invoke_install(0);
    s.app.hold_download(&s.ui, Some(("github:kestrel-sh/kestrel".into(), "Kestrel".into())));
    s.store().invoke_resume_install(id.into());
    assert_eq!(s.store().get_install_state(), 0);
    assert!(s.store().get_queued(), "queued behind the one that is going, not still paused");
    assert!(s.saved().shared.library.is_empty());
    s.app.hold_download(&s.ui, None);
    assert_eq!(s.saved().shared.library.len(), 1, "installed when its turn came");
}

#[test]
fn games_on_a_wishlist_join_the_favourites_once() {
    use crumpet_fetch::model::SourceKind;
    let seed = r#"{"settings":{"welcomed":true},"favourites":[{"id":"gog:7","name":"Messiah"}],
        "gog":{"user":"48628349957132247","owned":[]}}"#;
    let s = start_with("linux-x64-debian", Shell::Desktop, Some(seed));
    let ids = || s.app.state().favourites.iter().map(|favourite| favourite.id.clone()).collect::<Vec<_>>();
    // GOG's wishlist, named by GOG's public listing: what is new joins the
    // favourites, last and in the wishlist's order; one already there stays as it is.
    let wished: Vec<String> = ["1207658924", "1495134320", "7"].map(String::from).to_vec();
    s.app.bring_in_wishlist(SourceKind::Gog, wished.clone());
    assert_eq!(ids(), ["gog:7", "gog:1207658924", "gog:1495134320"]);
    assert_eq!(s.store().get_toast(), "2 games from your wishlist are now in your Favourites.");
    let names: Vec<String> = s.store().get_favourites().iter().map(|card| card.name.to_string()).collect();
    assert!(names.contains(&"Lanternlight".to_string()), "{names:?}");
    // Looked at again: nothing new, nothing said.
    s.store().set_toast("".into());
    s.app.bring_in_wishlist(SourceKind::Gog, wished.clone());
    assert_eq!(s.store().get_toast(), "");
    assert_eq!(ids().len(), 3);
    // One at a time is said by its name.
    let one = crumpet_store::state::Favourite {
        id: "steam:620".into(),
        name: "Portal 2".into(),
        author: String::new(),
        summary: String::new(),
        brought: false,
    };
    s.app.show_brought(&s.ui, vec![one]);
    assert_eq!(s.store().get_toast(), "Portal 2 from your wishlist is now in your Favourites.");

    // Switched off in Settings: kept so, and nothing is brought.
    assert!(s.store().get_wishlists());
    s.store().invoke_set_wishlists(false);
    assert!(!s.store().get_wishlists() && s.saved().settings.leave_wishlists);
    let s = start_with(
        "linux-x64-debian",
        Shell::Desktop,
        Some(r#"{"settings":{"welcomed":true,"leave_wishlists":true}}"#),
    );
    s.app.bring_in_wishlist(SourceKind::Gog, wished);
    assert!(s.app.state().favourites.is_empty());
}

#[test]
fn the_wishlist_switch_is_in_settings_once_signed_in() {
    let s = start("linux-x64-debian", Shell::Desktop);
    s.store().set_page(3);
    s.store().set_settings_section(4);
    assert!(!s.has("Add wishlist games to Favourites"), "nothing to bring from, signed out");
    s.click("Sign in to Steam in a browser");
    assert!(s.has("Add wishlist games to Favourites"));
}

/// Comet stands in for GOG Galaxy only where the store starts GOG games itself.
#[cfg(target_os = "linux")]
#[test]
fn the_switch_for_gog_achievements_is_in_settings_once_signed_in_on_every_layout() {
    let signed_in = r#"{"settings":{"welcomed":true},"gog":{"user":"48628349957132247","owned":[]}}"#;
    let s = start("linux-x64-debian", Shell::Desktop);
    s.store().set_page(3);
    s.store().set_settings_section(4);
    assert!(!s.has("Record achievements in GOG games"), "signed out of GOG, there is nothing to record to");
    let s = start_with("linux-x64-debian", Shell::Desktop, Some(signed_in));
    s.store().set_page(3);
    s.store().set_settings_section(4);
    assert!(s.has("Record achievements in GOG games"));
    assert!(s.store().get_gog_galaxy(), "on unless switched off");
    s.store().invoke_set_gog_galaxy(false);
    assert!(!s.store().get_gog_galaxy() && s.saved().settings.leave_galaxy);
    // On a TV, a row of the settings, reached and switched with the remote.
    let s = start_with("linux-tv", Shell::Tv, Some(signed_in));
    // Up past today's picks first.
    s.press(Key::UpArrow);
    s.press(Key::UpArrow);
    s.press(Key::UpArrow);
    for _ in 0..3 {
        s.press(Key::RightArrow);
    }
    s.press(Key::Return);
    assert_eq!(s.store().get_page(), 3);
    s.tv_down_to("Record achievements in GOG games");
    s.press(Key::Return);
    assert!(!s.store().get_gog_galaxy() && s.saved().settings.leave_galaxy);
}

/// GOG is told how long its games were played only where the store starts them.
#[cfg(target_os = "linux")]
#[test]
fn the_switch_for_telling_gog_playtime_is_in_settings_once_signed_in_on_every_layout() {
    let signed_in = r#"{"settings":{"welcomed":true},"gog":{"user":"48628349957132247","owned":[]}}"#;
    let s = start("linux-x64-debian", Shell::Desktop);
    s.store().set_page(3);
    s.store().set_settings_section(4);
    assert!(!s.has("Tell GOG how long you play"), "signed out of GOG, there is no one to tell");
    let s = start_with("linux-x64-debian", Shell::Desktop, Some(signed_in));
    s.store().set_page(3);
    s.store().set_settings_section(4);
    assert!(s.has("Tell GOG how long you play"));
    assert!(s.store().get_gog_playtime(), "on unless switched off");
    // What was waiting to be told goes, unsent, when it is switched off.
    let waiting = s.dirs.config.join("gog-sessions.json");
    let session = r#"[{"user":"48628349957132247","game":1,"started":1765000000,"seconds":600}]"#;
    std::fs::write(&waiting, session).unwrap();
    s.store().invoke_set_gog_playtime(false);
    assert!(!s.store().get_gog_playtime() && s.saved().settings.leave_gog_playtime);
    assert!(!waiting.exists());
    s.store().invoke_set_gog_playtime(true);
    assert!(s.store().get_gog_playtime() && !s.saved().settings.leave_gog_playtime);
    // And when the person signs out of GOG.
    std::fs::write(&waiting, session).unwrap();
    s.app.gog_signout(&s.ui);
    assert!(!waiting.exists());
    // On a TV, a row of the settings, reached and switched with the remote.
    let s = start_with("linux-tv", Shell::Tv, Some(signed_in));
    // Up past today's picks first.
    s.press(Key::UpArrow);
    s.press(Key::UpArrow);
    s.press(Key::UpArrow);
    for _ in 0..3 {
        s.press(Key::RightArrow);
    }
    s.press(Key::Return);
    assert_eq!(s.store().get_page(), 3);
    s.tv_down_to("Tell GOG how long you play");
    s.press(Key::Return);
    assert!(!s.store().get_gog_playtime() && s.saved().settings.leave_gog_playtime);
}

/// What the makers of the person's games posted lately is on Home, with the game it
/// is from; pressed, it opens that game's page.
#[test]
fn home_has_news_from_the_persons_apps() {
    let seed = r#"{"settings":{"welcomed":true},
        "library":[{"id":"steam:4100010","name":"Hollow Peaks","version":"1.0"}]}"#;
    for shell in [Shell::Desktop, Shell::Mobile, Shell::Tv] {
        let s = start_with("linux-x64-debian", shell, Some(seed));
        let rows = if shell == Shell::Tv { s.store().get_tv_rows() } else { s.store().get_sections() };
        let row = rows.iter().find(|row| row.title == "News from apps you have").expect("no news");
        assert_eq!(row.look, 6);
        assert_eq!(row.note, "Written by their makers");
        // On a TV, the game's card, titled with its post.
        let card = row.apps.row_data(0).unwrap();
        assert_eq!((card.name.as_str(), card.summary.as_str()), ("Hollow Peaks", "The winter routes are open"));
        let post = s.store().get_home_news().row_data(0).unwrap();
        assert_eq!(post.title, "The winter routes are open");
        assert!(post.meta.contains("Tarn Studio"), "{}", post.meta);
        assert!(post.text.starts_with("Four new climbs"), "{}", post.text);
        if shell == Shell::Desktop {
            s.activate("Hollow Peaks: The winter routes are open");
            assert_eq!(s.store().get_app().id, "steam:4100010");
        }
    }
}

/// A card whose store was asked about it says how much room it takes, as the store
/// says before it is installed.
#[test]
fn a_card_says_how_much_room_the_app_takes() {
    let seed =
        r#"{"settings":{"welcomed":true},"favourites":[{"id":"flathub:io.quillpad.Quillpad","name":"Quillpad"}]}"#;
    let s = start_with("linux-x64-debian", Shell::Desktop, Some(seed));
    let row = s.store().get_sections().iter().find(|row| row.title == "Yours, not on this device").expect("no row");
    let card = row.apps.row_data(0).unwrap();
    assert_eq!(card.id, "flathub:io.quillpad.Quillpad");
    assert!(card.size.ends_with(" MB") || card.size.ends_with(" KB"), "{:?}", card.size);
}

/// Home puts forward one review of an app it shows, whole, beside what everyone who
/// rated the app thinks: never one of few stars, never one cut short.
#[test]
fn home_shows_one_review_whole() {
    // On a TV, only of what belongs on a TV (here, none of those has reviews).
    let tv = start("linux-x64-debian", Shell::Tv);
    for row in tv.store().get_tv_rows().iter().filter(|row| row.look == 7) {
        assert!(row.apps.iter().all(|card| !card.alert.starts_with("For ")), "{}", row.title);
    }
    for shell in [Shell::Desktop, Shell::Mobile] {
        let s = start("linux-x64-debian", shell);
        let review = s.store().get_home_review();
        assert!(!review.app.id.is_empty(), "{shell:?}: no review");
        // The most helpful of four stars or more, as the service gave it.
        assert_eq!((review.stars, review.title.as_str()), (5, "Exactly what I wanted"), "{shell:?}");
        assert!(review.text.ends_with("I moved everything over in an evening."), "{}", review.text);
        assert!(review.by.starts_with("Marta"), "{}", review.by);
        let row = s.store().get_sections().iter().find(|row| row.title == "What people say").expect("no row");
        assert_eq!(row.look, 7);
        assert_eq!(row.apps.row_data(0).unwrap().summary, "“Exactly what I wanted”");
        if shell == Shell::Desktop {
            s.activate(&format!("What people say: {}", review.app.name));
            assert_eq!(s.store().get_app().id, review.app.id);
        }
    }
    // Not where the person hid ratings.
    let hidden =
        start_with("linux-x64-debian", Shell::Desktop, Some(r#"{"settings":{"welcomed":true,"hide_ratings":true}}"#));
    assert!(hidden.store().get_sections().iter().all(|row| row.look != 7));
}

/// Home says how much room is left and what the person's apps take, the largest
/// first, each a way to its page (where it is removed).
#[test]
fn home_says_what_is_taking_room() {
    let folder = std::env::temp_dir().join(format!("bilby-room-ui-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let (big, small) = (folder.join("Big.AppImage"), folder.join("Small.AppImage"));
    std::fs::write(&big, vec![0u8; 3 * 1024 * 1024]).unwrap();
    std::fs::write(&small, vec![0u8; 1024 * 1024]).unwrap();
    let seed = format!(
        r#"{{"settings":{{"welcomed":true}},"library":[
            {{"id":"github:small/small","name":"Small","version":"1","path":{:?},"store_managed":true}},
            {{"id":"github:big/big","name":"Big","version":"1","path":{:?},"store_managed":true}}]}}"#,
        small.to_string_lossy(),
        big.to_string_lossy()
    );
    for shell in [Shell::Desktop, Shell::Mobile, Shell::Tv] {
        let s = start_with("linux-x64-debian", shell, Some(&seed));
        let rows = if shell == Shell::Tv { s.store().get_tv_rows() } else { s.store().get_sections() };
        let row = rows.iter().find(|row| row.title == "Room on this device").expect("no room row");
        assert_eq!(row.look, 9);
        assert!(row.note.contains(" free  ·  Your apps take 4.0 MB"), "{shell:?}: {}", row.note);
        let shown: Vec<(String, String)> =
            row.apps.iter().map(|card| (card.name.to_string(), card.size.to_string())).collect();
        assert_eq!(shown, [("Big".to_string(), "3.0 MB".to_string()), ("Small".to_string(), "1.0 MB".to_string())]);
    }
    std::fs::remove_dir_all(&folder).unwrap();
}

/// What the person installed from a code host has news too: its newest release, by
/// its version, with the first of what its notes say.
#[test]
fn a_projects_newest_release_is_news_from_its_makers() {
    let seed = r#"{"settings":{"welcomed":true},
        "library":[{"id":"github:tidewave/tidewave","name":"Tidewave","version":"3.0.0"}]}"#;
    let s = start_with("linux-x64-debian", Shell::Desktop, Some(seed));
    let posts: Vec<crumpet_store::HomeNews> = s.store().get_home_news().iter().collect();
    let post = posts.iter().find(|post| post.app.id == "github:tidewave/tidewave").expect("no news of Tidewave");
    assert_eq!(post.title, "Version 3.4.0", "the tag's v is not the version's");
    assert!(!post.text.is_empty() && !post.text.contains("##"), "{}", post.text);
}

#[test]
fn finding_apps_already_here_is_offered_only_where_there_are_appimages() {
    // AppImages are Linux's alone: elsewhere the button would find nothing, ever.
    for (platform, shell, offered) in [
        ("linux-x64-debian", Shell::Desktop, true),
        ("windows-x64", Shell::Desktop, false),
        ("android-arm64", Shell::Mobile, false),
    ] {
        let s = start(platform, shell);
        s.store().set_page(3);
        // In whichever section holds the updates, which differ by device.
        let found = (0..10).any(|section| {
            s.store().set_settings_section(section);
            s.has("Find apps already on this computer")
        });
        assert_eq!(found, offered, "{platform}");
    }
}

#[test]
fn what_the_command_does_to_the_library_meanwhile_is_kept_and_shown() {
    use crumpet_fetch::library::Library;
    let s = start("linux-x64-debian", Shell::Desktop);
    s.click("Lumen");
    s.click("Install Debian package · x86_64");
    let file = s.state_file.parent().unwrap().parent().unwrap().join("demo-library.json");
    let listed =
        |s: &Session| -> Vec<String> { s.store().get_library().iter().map(|row| row.card.id.to_string()).collect() };
    assert_eq!(listed(&s), ["github:lumen-labs/lumen"]);

    // `crumpet-fetch install` puts something of its own in the library while the
    // store is open.
    let by_command = |id: &str| {
        let mut theirs = Library::open(&file).0;
        let app = serde_json::json!({"id": id, "name": "By command", "version": "v1"});
        theirs.record_install(serde_json::from_value(app).unwrap());
        theirs.save(&file).unwrap();
    };
    by_command("github:someone/by-command");
    // The store saves next (something was played): the command's app is still there.
    s.app.note_played(&s.ui, "github:lumen-labs/lumen", 60);
    let ids = |library: &Library| -> Vec<String> { library.library.iter().map(|app| app.id.clone()).collect() };
    assert_eq!(ids(&Library::open(&file).0), ["github:someone/by-command", "github:lumen-labs/lumen"]);
    assert_eq!(Library::open(&file).0.library[1].played, 60);
    // And the Library page has it, at the next look.
    s.app.look_at_library(&s.ui);
    assert_eq!(listed(&s), ["github:someone/by-command", "github:lumen-labs/lumen"]);

    // Nothing saved here at all: the look alone finds what the command installed,
    // and what it removed.
    by_command("github:someone/another");
    let mut theirs = Library::open(&file).0;
    theirs.remove("github:someone/by-command");
    theirs.save(&file).unwrap();
    s.app.look_at_library(&s.ui);
    assert_eq!(listed(&s), ["github:someone/another", "github:lumen-labs/lumen"]);
    // The page of an app that is open follows: installed by the command, it offers
    // to install again, and removed by it (just before the store saves something
    // of its own), to install.
    s.app.open(&s.ui, "github:kestrel-sh/kestrel");
    assert_eq!(s.store().get_installed_version(), "");
    by_command("github:kestrel-sh/kestrel");
    s.app.look_at_library(&s.ui);
    assert_eq!(s.store().get_installed_version(), "v1");
    let mut theirs = Library::open(&file).0;
    theirs.remove("github:kestrel-sh/kestrel");
    theirs.save(&file).unwrap();
    s.app.note_played(&s.ui, "github:lumen-labs/lumen", 60);
    s.app.look_at_library(&s.ui);
    assert_eq!(s.store().get_installed_version(), "");
    assert!(s.saved().installed("github:kestrel-sh/kestrel").is_none());
    // Removing here does not bring it back, nor take the command's other one away.
    s.app.remove_from_library(&s.ui, "github:lumen-labs/lumen");
    assert_eq!(ids(&Library::open(&file).0), ["github:someone/another"]);
}
