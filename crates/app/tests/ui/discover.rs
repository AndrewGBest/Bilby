//! The home page.

use super::*;

#[test]
fn first_run_explains_the_store_once() {
    let s = start_with("linux-x64-debian", Shell::Desktop, None);
    assert!(s.store().get_show_welcome());
    assert!(s.has("Welcome to Crumpet Store"));
    assert!(!s.has("View Tidewave"), "the welcome takes the picks' place");
    s.click("Got it");
    assert!(!s.store().get_show_welcome());
    assert!(!s.has("Welcome to Crumpet Store"));
    assert!(s.has("View Tidewave"));
    assert!(s.saved().settings.welcomed);

    let saved = std::fs::read_to_string(&s.state_file).unwrap();
    let again = start_with("linux-x64-debian", Shell::Desktop, Some(&saved));
    assert!(!again.has("Welcome to Crumpet Store"), "it does not come back");

    let phone = start_with("android-arm64", Shell::Mobile, None);
    assert!(phone.has("Welcome to Crumpet Store"));
    phone.click("Got it");
    assert!(!phone.has("Welcome to Crumpet Store"));
}

#[test]
fn discover_shows_only_what_runs_on_this_machine() {
    let s = start("linux-x64-debian", Shell::Desktop);
    assert!(s.has("Tidewave") && s.has("Lumen") && s.has("Relay"));
    // Windows-only, macOS-only and Android-only apps are not there at all.
    for absent in ["Winspect", "Barley", "Fern Launcher", "Atlas"] {
        assert!(!s.has(absent), "{absent} must not be listed on Linux");
    }
    // No AUR on Debian.
    assert!(!s.section_names().iter().any(|(title, _)| title == "Arch User Repository"));

    let arch = start("linux-x64-arch", Shell::Desktop);
    assert!(arch.section_names().iter().any(|(title, _)| title == "Arch User Repository"));

    let mac = start("macos-arm64", Shell::Desktop);
    assert!(mac.has("Barley") && !mac.has("Winspect"));

    let win = start("windows-x64", Shell::Desktop);
    assert!(win.has("Winspect") && !win.has("Barley"));
}

#[test]
fn category_chips_filter_discover() {
    let s = start("linux-x64-debian", Shell::Desktop);
    assert!(s.has("Tidewave") && s.has("Lumen"));
    s.click("Developer tools");
    assert_eq!(s.store().get_category(), "Developer tools");
    assert!(s.has("Lumen"));
    // Tidewave is a Media app; with the picks hidden too, it is gone from the page.
    assert!(!s.has("Tidewave") && !s.has("View Tidewave"));
    s.click("All");
    assert!(s.has("Tidewave"));
}

/// The Games page can be narrowed to one kind of game, and back to all of them.
#[test]
fn the_games_page_is_narrowed_by_its_kinds() {
    let s = start("linux-x64-arch", Shell::Desktop);
    let kinds = |s: &Session| -> Vec<(String, bool)> {
        s.store().get_game_kinds().iter().map(|kind| (kind.id.to_string(), kind.on)).collect()
    };
    assert!(kinds(&s).is_empty(), "only on the Games page");
    s.store().invoke_open("category:Games".into());
    let all = kinds(&s);
    assert_eq!(all.first(), Some(&("Games".to_string(), true)), "all of them first, and chosen");
    assert!(all.iter().any(|(kind, on)| kind == "Strategy" && !on), "{all:?}");
    assert!(!s.labelled("All games").is_empty(), "shown as chips");
    s.store().invoke_open("category:Strategy".into());
    let chosen: Vec<String> = kinds(&s).into_iter().filter(|(_, on)| *on).map(|(kind, _)| kind).collect();
    assert_eq!(chosen, ["Strategy"]);
    assert!(s.store().get_search_note().contains("Strategy"), "{}", s.store().get_search_note());
    // Another page has none.
    s.store().invoke_open("category:Utilities".into());
    assert!(kinds(&s).is_empty());
}

#[test]
fn a_category_can_be_chosen_and_browsed_in_full() {
    // On a TV the categories have a page of their own; choosing one gives it the page.
    let s = start("linux-tv", Shell::Tv);
    let rows = |s: &Session| -> Vec<(String, Vec<String>)> {
        let rows = s.store().get_tv_rows();
        rows.iter().map(|row| (row.title.to_string(), row.apps.iter().map(|c| c.id.to_string()).collect())).collect()
    };
    let home = rows(&s);
    assert!(home.iter().all(|(title, _)| title != "Categories"), "the categories are not a row of the home page");
    let kinds: Vec<String> = s.store().get_tv_categories().iter().map(|kind| kind.id.to_string()).collect();
    assert!(kinds.len() > 1 && kinds.iter().all(|id| id.starts_with("category:")), "{kinds:?}");
    // They are kinds of app, not the home page's recommendations or where apps come from.
    let names: Vec<String> = kinds.iter().map(|id| id.trim_start_matches("category:").to_string()).collect();
    for kind in ["Video", "Music", "Games"] {
        assert!(names.iter().any(|name| name == kind), "{kind} in {names:?}");
    }
    for not_a_kind in ["Essentials", "Made for TV", "Web apps", "Developer tools"] {
        assert!(names.iter().all(|name| name != not_a_kind), "{not_a_kind} in {names:?}");
    }
    // The made-up Flathub files one app, under utilities.
    let at = names.iter().position(|name| name == "Utilities").expect("utilities");
    let title = names[at].clone();
    s.store().invoke_open(kinds[at].clone().into());
    assert_eq!(s.store().get_page(), 1);
    assert!(!s.store().get_details_open() && !s.store().get_searching());
    let browsed = rows(&s);
    assert_eq!(browsed[0].0, title, "the category's name heads the page");
    assert!(browsed.iter().all(|(_, apps)| !apps.is_empty()));
    // Then each source's own list, saying whose it is and in what order.
    assert!(browsed.iter().skip(1).any(|(row, _)| row == "Most installed on Flathub"), "{browsed:?}");
    // Back is Home again.
    s.store().invoke_leave_search();
    assert_eq!(s.store().get_page(), 0);
    assert_eq!(rows(&s), home);

    // With the remote: Up to the search bar, Up to the top bar, along to Categories.
    let first = s.store().get_tv_categories().row_data(0).unwrap();
    // A category's tile is a button with its name; a row's heading is only text.
    let tiles = |s: &Session| {
        let button = Some(slint::private_unstable_api::re_exports::AccessibleRole::Button);
        s.labelled(&first.name).iter().filter(|e| e.accessible_role() == button).count()
    };
    assert_eq!(tiles(&s), 0);
    // Up past the picks to the search bar, up to the tabs, across to Categories.
    for key in [Key::UpArrow, Key::UpArrow, Key::UpArrow, Key::RightArrow, Key::RightArrow, Key::Return] {
        s.press(key);
    }
    assert_eq!(tiles(&s), 1, "the page of categories is up");
    assert_eq!(s.store().get_page(), 0);
    // Four to a row: Down and Right to the one wanted, and OK opens it in full.
    for _ in 0..at / 4 {
        s.press(Key::DownArrow);
    }
    for _ in 0..at % 4 {
        s.press(Key::RightArrow);
    }
    s.press(Key::Return);
    assert_eq!(s.store().get_page(), 1);
    assert_eq!(rows(&s)[0].0, title);
    // Back returns to the categories, with the same one still pointed at.
    s.press(Key::Escape);
    assert_eq!(s.store().get_page(), 0);
    assert_eq!(tiles(&s), 1);
    s.press(Key::Return);
    assert_eq!(s.store().get_page(), 1);
    assert_eq!(rows(&s)[0].0, title);
    // Back twice is Home, where OK opens an app.
    s.press(Key::Escape);
    s.press(Key::Escape);
    assert_eq!(s.store().get_page(), 0);
    assert_eq!(tiles(&s), 0, "the page of categories is put away");
    s.press(Key::Return);
    assert!(s.store().get_details_open());

    // On a desktop the chips do it: the section then holds the category in full.
    let s = start("linux-x64-debian", Shell::Desktop);
    let name = s.store().get_categories().row_data(0).unwrap();
    s.store().invoke_browse_category(name.clone());
    let section = s.store().get_sections().iter().find(|section| section.title == name).unwrap();
    assert!(section.apps.row_count() > 0);
    s.store().invoke_browse_category("".into());
    assert!(s.store().get_sections().row_count() > 1);
}

#[test]
fn a_damaged_state_file_does_not_stop_the_app() {
    let s = start_with("linux-x64-debian", Shell::Desktop, Some("{{{ not json"));
    assert_eq!(s.store().get_library().row_count(), 0);
    assert!(s.has("Tidewave"), "the store still starts and shows apps");
    // Kept under a name with the time in it, and the person is told where.
    let set_aside = std::fs::read_dir(s.state_file.parent().unwrap())
        .unwrap()
        .flatten()
        .map(|entry| entry.path())
        .find(|path| path.file_name().unwrap().to_string_lossy().starts_with("demo-settings.json.corrupt-"))
        .expect("set aside");
    assert_eq!(std::fs::read_to_string(&set_aside).unwrap(), "{{{ not json");
    let said = s.store().get_toast().to_string();
    assert!(
        said.starts_with("Your settings file was damaged, so Crumpet Store started afresh.")
            && said.contains(&set_aside.display().to_string()),
        "{said}"
    );
}

#[test]
fn the_home_page_adds_the_lists_a_source_keeps() {
    // On Linux with Flatpak, what is popular on Flathub follows the bundled apps.
    let s = start("linux-x64-debian", Shell::Desktop);
    let titles: Vec<String> = s.store().get_sections().iter().map(|section| section.title.to_string()).collect();
    assert!(titles.iter().any(|t| t == "Popular on Flathub"), "{titles:?}");
    assert!(titles.iter().position(|t| t == "Popular on Flathub") > titles.iter().position(|t| t == "Developer tools"));
    let popular = s.store().get_sections().iter().find(|section| section.title == "Popular on Flathub").unwrap();
    assert_eq!(popular.apps.row_data(0).unwrap().id, "flathub:org.reelstudio.Reel", "most installed first");

    // What Flathub files under a kind joins the row of that kind, among the rows of
    // kinds and ahead of the web apps, and is not then repeated in the lists after it.
    let tools = s.store().get_sections().iter().find(|section| section.title == "Utilities").expect("{titles:?}");
    let tool = tools.apps.row_data(tools.apps.row_count() - 1).unwrap().id;
    assert!(tool.starts_with("flathub:"), "{tool}");
    assert!(titles.iter().position(|t| t == "Utilities") < titles.iter().position(|t| t == "Web apps"));
    // (Home's panels that name apps from its rows, a chart or a table, are not rows.)
    let listed = s
        .store()
        .get_sections()
        .iter()
        .filter(|section| !matches!(section.look, 4 | 5 | 7 | 9 | 10) && section.apps.iter().any(|app| app.id == tool))
        .count();
    assert_eq!(listed, 1, "in one row only");

    // Where Flathub is not a source, there are no such lists and nothing is asked for.
    let windows = start("windows-x64", Shell::Desktop);
    assert!(windows.store().get_sections().iter().all(|section| !section.title.contains("Flathub")));
}

#[test]
fn the_banner_never_offers_what_is_already_installed() {
    // To begin with it shows the first featured app.
    let fresh = start("linux-x64-fedora", Shell::Desktop);
    let first = fresh.store().get_picks().row_data(0).unwrap().id.to_string();
    assert!(!first.is_empty());
    // With that one installed, the banner moves on to the next.
    let seed =
        format!(r#"{{"settings":{{"welcomed":true}},"library":[{{"id":"{first}","name":"It","version":"v1"}}]}}"#);
    let s = start_with("linux-x64-fedora", Shell::Desktop, Some(&seed));
    let now: Vec<AppCard> = s.store().get_picks().iter().collect();
    assert!(!now.is_empty() && now.iter().all(|p| p.id != first.as_str() && !p.installed), "{first} still picked");
}

/// Every card says where its app comes from, in that source's colour: the name on
/// its chip and the colour beside it are of the same source.
#[test]
fn every_card_is_marked_with_its_source() {
    for preset in ["linux-x64-debian", "macos-arm64", "windows-x64"] {
        let s = start(preset, Shell::Desktop);
        let cards: Vec<AppCard> =
            s.store().get_sections().iter().flat_map(|section| section.apps.iter().collect::<Vec<_>>()).collect();
        assert!(cards.len() > 3, "{preset}: {} cards", cards.len());
        for card in &cards {
            let id = AppId::parse(&card.id).unwrap_or_else(|| panic!("{preset}: {}", card.id));
            assert!(card.source_hue > 0, "{preset}: {} has no colour", card.name);
            let same = cards.iter().filter(|other| AppId::parse(&other.id).is_some_and(|o| o.source == id.source));
            assert!(same.clone().all(|other| other.source_hue == card.source_hue), "{preset}: {}", card.name);
        }
    }
}

/// Today's picks are the desktop's banner, a smaller one on a phone, and on a TV a
/// banner of their own above the first row of cards: the same few apps everywhere.
#[test]
fn todays_picks_are_in_every_layout() {
    let desktop = start("linux-x64-fedora", Shell::Desktop);
    let picks: Vec<String> = desktop.store().get_picks().iter().map(|p| p.id.to_string()).collect();
    assert_eq!(picks.len(), 5, "{picks:?}");
    assert!(desktop.has("Today’s picks"));
    let first = desktop.store().get_picks().row_data(0).unwrap();
    assert!(desktop.has(&format!("View {}", first.name)));
    let phone = start("linux-x64-fedora", Shell::Mobile);
    assert_eq!(phone.store().get_picks().iter().map(|p| p.id.to_string()).collect::<Vec<_>>(), picks);
    assert!(phone.has(&format!("View {}", first.name)));
    // A TV's are its own: chosen from its own rows, what was made for a TV first.
    let tv = start("linux-x64-fedora", Shell::Tv);
    let top = tv.store().get_tv_rows().row_data(0).unwrap();
    assert_eq!((top.title.as_str(), top.look), ("Today’s picks", 3));
    let own: Vec<String> = tv.store().get_picks().iter().map(|p| p.id.to_string()).collect();
    assert_eq!(top.apps.iter().map(|p| p.id.to_string()).collect::<Vec<_>>(), own);
    // (Fewer where the catalog has few such things: this made-up one has three.)
    assert!((1..=5).contains(&own.len()), "{own:?}");
    // Each of them from a row of things to watch and play, or made for a TV: not an
    // office suite on the screen across the room.
    let tv_ones: Vec<String> = tv
        .store()
        .get_tv_rows()
        .iter()
        .filter(|row| ["Made for TV", "Essentials", "Music and video", "Games"].contains(&row.title.as_str()))
        .flat_map(|row| row.apps.iter().map(|app| app.id.to_string()).collect::<Vec<_>>())
        .collect();
    assert!(own.iter().all(|id| tv_ones.contains(id)), "{own:?}");
    // At the top of the page the picks are a picture across the top, with no app named
    // large above the rows; the remote starts on them.
    let first = tv.store().get_picks().row_data(0).unwrap().name;
    assert!(tv.has(&format!("Today’s picks: {first}")));
    assert!(tv.tv_on(&format!("Today’s picks: {first}")));
}

/// The picks turn: with the arrows on a desktop (and the keyboard, from the banner's
/// button), round from the last to the first.
#[test]
fn the_picks_turn_with_the_arrows() {
    let s = start("linux-x64-fedora", Shell::Desktop);
    let names: Vec<String> = s.store().get_picks().iter().map(|p| p.name.to_string()).collect();
    s.click("Next pick");
    assert!(s.has(&format!("View {}", names[1])), "{names:?}");
    s.click("Previous pick");
    s.click("Previous pick");
    assert!(s.has(&format!("View {}", names[4])), "round to the last");
    s.activate(&format!("View {}", names[4]));
    assert_eq!(s.store().get_app().name, names[4].as_str(), "the one shown is the one opened");
}

/// On a TV the remote starts on the picks: Right turns them, OK opens the one shown,
/// Down leaves them for the first row of cards, a row at a time from there, and Up
/// or Back from further down comes back to the one that was showing.
#[test]
fn a_tv_starts_on_the_picks() {
    let tv = start("linux-x64-fedora", Shell::Tv);
    let rows = tv.store().get_tv_rows();
    let card = |row: usize, at: usize| rows.row_data(row).unwrap().apps.row_data(at).unwrap();
    // (The picks may be the first row's own apps, where a catalog has few things to
    // watch: which one the remote is on says where it is.)
    let (first_card, first_pick, second_pick) = (card(1, 0), card(0, 0), card(0, 1));
    let on_pick = |name: &str| tv.tv_on(&format!("Today’s picks: {name}"));
    assert!(on_pick(&first_pick.name), "the remote starts on the picks");
    tv.press(Key::RightArrow);
    assert!(on_pick(&second_pick.name), "Right turns them");
    tv.press(Key::Return);
    assert_eq!(tv.store().get_app().id, second_pick.id);
    tv.press(Key::Escape);
    // One press Down is the first card of the first row, not a row further.
    tv.press(Key::DownArrow);
    assert!(!on_pick(&second_pick.name));
    tv.press(Key::Return);
    assert_eq!(tv.store().get_app().id, first_card.id);
    tv.press(Key::Escape);
    // Up is the picks again, on the one that was showing.
    tv.press(Key::UpArrow);
    assert!(on_pick(&second_pick.name), "Up is the picks");
    // Further down the page, and Back: the top of the page, which is the picks.
    for key in [Key::DownArrow, Key::DownArrow, Key::DownArrow, Key::Escape] {
        tv.press(key);
    }
    assert!(on_pick(&second_pick.name), "Back is the top of the page");
}

/// A list that costs megabytes to fetch (what F-Droid added lately) is not asked for
/// when Crumpet Store starts: only once the person has come to the end of the home page, where
/// it is then shown.
#[test]
fn a_heavy_list_is_fetched_only_at_the_end_of_the_home_page() {
    // (The rows of apps: Home's panels, the sources' and the room's, stay near the end.)
    let titles = |s: &Session| -> Vec<String> {
        s.store()
            .get_sections()
            .iter()
            .filter(|section| section.look == 0)
            .map(|section| section.title.to_string())
            .collect()
    };
    // What is last on the page, whatever it is: seeing it is reaching the end.
    let last = |s: &Session| -> String { s.store().get_sections().iter().last().unwrap().title.to_string() };
    // (That nothing is asked at the start cannot be seen here: in a test's window every
    // row counts as in view before the page is laid out. In the real app, set as an
    // Android phone: no file fetched without scrolling, one on reaching the end.)
    // Asked once, however often the end is seen.
    let s = start("linux-x64-debian", Shell::Desktop);
    let rows = titles(&s);
    s.store().invoke_row_seen(last(&s).as_str().into());
    s.store().invoke_row_seen(last(&s).as_str().into());
    assert!(s.app.later_lists_asked());
    assert_eq!(titles(&s), rows, "nothing of the kind on this device: the page is as it was");

    // On an Android phone the list is then shown after the last row, newest first.
    // (Not on a TV: what F-Droid added is a notes app, which a TV does not recommend.)
    let tv = start("android-arm64", Shell::Tv);
    tv.store().invoke_row_seen(last(&tv).as_str().into());
    assert!(!titles(&tv).iter().any(|t| t == "New on F-Droid"), "{:?}", titles(&tv));
    {
        let shell = Shell::Mobile;
        let s = start("android-arm64", shell);
        s.store().invoke_row_seen(last(&s).as_str().into());
        let now = titles(&s);
        assert_eq!(now.iter().filter(|t| *t == "New on F-Droid").count(), 1, "once");
        let row = s.store().get_sections().iter().find(|row| row.title == "New on F-Droid").unwrap();
        assert_eq!(row.apps.row_data(0).unwrap().name, "Pebble Notes", "newest first");

        // The page goes on for as long as a source has more: each coming to its end
        // asks every source for its next helping. (In a test's window each new last
        // row is in view at once, so one coming to the end runs to the end of them.)
        // The made-up F-Droid's second helping has nothing in it, which nobody is
        // left waiting at the end for: its third is asked for at once, and is a row
        // under the same name, told apart by its number.
        assert_eq!(now.last().map(String::as_str), Some("New on F-Droid  ·  2"), "{shell:?}: {now:?}");
        let second = s.store().get_sections().iter().find(|row| row.title == "New on F-Droid  ·  2").unwrap();
        assert_eq!(second.apps.row_count(), 2);
        // Then it has no more, says so, and is not asked again; nor is any other
        // source, all of which ended at their first asking. The page ends there,
        // and says so, with a way back to its top and one to fetch it all afresh.
        let followed = s.app.later_followed();
        let fdroid = followed.iter().find(|(kind, ..)| *kind == crumpet_fetch::model::SourceKind::FDroid);
        assert_eq!(fdroid.map(|(_, step, done)| (*step, *done)), Some((3, true)));
        assert!(followed.iter().all(|(_, _, done)| *done), "{followed:?}");
        s.store().invoke_row_seen(last(&s).as_str().into());
        assert_eq!(titles(&s), now, "the same page, however often its end is seen");
        // (The closing banner is below what a test's window shows; its two buttons
        // are pressed here by what they call.)
        assert!(s.store().get_home_ended(), "{shell:?}");
        // Refresh starts every source again from its beginning, at the top of the
        // page: the first lists are fetched afresh and each source is asked for its
        // further helpings from the first one on, as the end is come to again.
        let (top, starts) = (s.store().get_home_top_tick(), s.app.later_starts());
        assert!(starts > 0);
        s.store().invoke_home_refresh();
        assert_eq!(s.store().get_home_top_tick(), top + 1);
        s.store().invoke_row_seen(last(&s).as_str().into());
        assert_eq!(s.app.later_starts(), starts * 2, "{shell:?}: every source asked again from the start");
        assert!(s.store().get_home_ended(), "{shell:?}");
        assert_eq!(titles(&s), now, "{shell:?}: and the same page comes of it");
        assert!(
            s.store().get_home_end_note().starts_with(&format!("{} rows from ", now.len())),
            "{}",
            s.store().get_home_end_note()
        );
    }
    // A TV's page ends with the same two things, as tiles in a last row of its own.
    let tv = start("android-arm64", Shell::Tv);
    assert!(!tv.store().get_tv_rows().iter().any(|row| row.look == 12));
    // (A TV's page is its own rows: the end is come to at the last of those.)
    let last_row = tv.store().get_tv_rows().iter().last().unwrap().title;
    tv.store().invoke_row_seen(last_row);
    assert!(tv.store().get_home_ended());
    let rows = tv.store().get_tv_rows();
    let end = rows.iter().last().unwrap();
    let buttons: Vec<String> = end.apps.iter().map(|card| card.name.to_string()).collect();
    // One band (look 12), not tiles: what it says, and its two buttons.
    assert_eq!(
        (end.title.as_str(), end.look, buttons),
        ("You have reached the end", 12, vec!["Back to top".to_string(), "Refresh".to_string()])
    );
    assert!(end.note.contains(" rows from ") && end.note.contains("Refresh asks every source again"), "{}", end.note);
    let top = tv.store().get_home_top_tick();
    tv.store().invoke_open("home:top".into());
    assert_eq!(tv.store().get_home_top_tick(), top + 1);
    assert!(tv.store().get_home_ended() && !tv.store().get_details_open());
    tv.store().invoke_open("home:refresh".into());
    assert_eq!(tv.store().get_home_top_tick(), top + 2);
    assert!(!tv.store().get_details_open());
}

/// What a games store has on sale is a banner of its own on a desktop and a phone: how
/// many there are and from where, the first few with their prices, and the rest a
/// press away. A TV keeps the row, with the same line beside its title.
#[test]
fn what_is_on_sale_is_a_banner_of_its_own() {
    // (A phone and a desktop share the rows and the banner; a phone draws only the rows
    // near the screen, so the banner, far down, is pressed here on a desktop.)
    let phone = start("linux-x64-fedora", Shell::Mobile);
    let sale = phone.store().get_sections().iter().find(|row| row.title == "On sale").expect("the demo's Steam");
    assert_eq!((sale.look, sale.note.as_str()), (1, "4 games you can run, from Steam"));
    let s = start("linux-x64-fedora", Shell::Desktop);
    assert!(s.has("On sale now") && s.has("4 games you can run, from Steam"));
    assert!(s.has("Hollow Peaks") && s.has("Usually $19.99"));
    s.click("See all 4 in On sale");
    assert_eq!(s.store().get_category(), "On sale");
    assert!(!s.has("On sale now"), "in full, it is a list like any other");
    assert!(s.has("Small Orchard"));
    let tv = start("linux-x64-fedora", Shell::Tv);
    let row = tv.store().get_tv_rows().iter().find(|row| row.title == "On sale").expect("on a TV too");
    assert_eq!((row.apps.row_count(), row.note.as_str()), (4, "4 games you can run, from Steam"));
    // On a TV it is one stop for the remote: across it there is nowhere to go, and OK
    // shows everything on sale.
    tv.tv_down_to("On sale now");
    tv.press(Key::RightArrow);
    assert!(tv.tv_on("On sale now"), "still on the banner");
    tv.press(Key::Return);
    assert_eq!(tv.store().get_page(), 1);
    let shown: Vec<String> = tv
        .store()
        .get_tv_rows()
        .iter()
        .flat_map(|row| row.apps.iter().map(|c| c.name.to_string()).collect::<Vec<_>>())
        .collect();
    assert!(shown.contains(&"Small Orchard".to_string()), "{:?} {shown:?}", tv.store().get_category());
}

/// A new major version of an app the person has is a banner of its own, under the
/// first rows, that opens the app's page; a smaller update is only marked on its card.
#[test]
fn a_big_new_version_has_a_banner_and_a_small_one_does_not() {
    let seed = r#"{"settings":{"welcomed":true},"library":[
        {"id":"github:tidewave/tidewave","name":"Tidewave","version":"v2.8.0","installed_at":1790000000},
        {"id":"github:kestrel-sh/kestrel","name":"Kestrel","version":"v1.20.0","installed_at":1790000500}]}"#;
    for shell in [Shell::Desktop, Shell::Mobile, Shell::Tv] {
        let s = start_with("linux-x64-fedora", shell, Some(seed));
        s.app.check_updates(&s.ui, false);
        let rows = if shell == Shell::Tv { s.store().get_tv_rows() } else { s.store().get_sections() };
        let big: Vec<crumpet_store::Section> = rows.iter().filter(|row| row.look == 2).collect();
        assert_eq!(big.len(), 1, "{shell:?}: Kestrel's 1.21 is a small step");
        assert_eq!((big[0].title.as_str(), big[0].note.as_str()), ("Tidewave 3.4.0 is out", "You have 2.8.0."));
        assert_eq!(big[0].apps.row_data(0).unwrap().id, "github:tidewave/tidewave");
        // What the new version brings, from its release notes, and a picture of it.
        assert_eq!(
            s.store().get_update_brief(),
            "Faster startup  ·  Fixes for reported crashes  ·  Updated translations.",
            "{shell:?}"
        );
        assert!(s.store().get_update_shot().size().width > 0, "{shell:?}");
        // The strip at the top names everything waiting, the big and the small.
        if shell != Shell::Tv {
            assert_eq!(s.store().get_updates_names(), "Tidewave and Kestrel", "{shell:?}");
            assert_eq!(s.store().get_updates_ready().row_count(), 2, "{shell:?}");
            assert!(s.has("Show updates"), "{shell:?}");
        }
        // (A phone draws only the rows near the screen: pressed on a desktop.)
        if shell == Shell::Desktop {
            s.activate("Tidewave 3.4.0 is out");
            assert_eq!(s.store().get_app().id, "github:tidewave/tidewave", "{shell:?}: it opens the page");
        }
    }
}

/// Each row of the home page says under its title how it was made, and a source's own
/// list is marked in its colour. Further down, the day's other picks come back one at a
/// time between the rows, on a desktop and a phone; a TV has them in a row of their own.
#[test]
fn rows_say_how_they_were_made_and_picks_come_back_between_them() {
    for shell in [Shell::Desktop, Shell::Mobile, Shell::Tv] {
        let s = start("linux-x64-fedora", shell);
        let rows: Vec<crumpet_store::Section> =
            if shell == Shell::Tv { s.store().get_tv_rows() } else { s.store().get_sections() }.iter().collect();
        // (A TV's own row of the sources to browse is no list of apps.)
        let listed = |row: &&crumpet_store::Section| {
            row.look == 0 && row.apps.row_count() > 0 && row.title != "Browse one source"
        };
        for row in rows.iter().filter(listed) {
            assert!(!row.note.is_empty(), "{shell:?}: {} says nothing of itself", row.title);
            if row.marked {
                assert!(row.note.ends_with("’s own list, kept to what runs here"), "{shell:?}: {}", row.note);
            }
        }
        // (A TV recommends no tools: its own row there is what was made for a TV.)
        let own_row = if shell == Shell::Tv { "Made for TV" } else { "Utilities" };
        let own = rows.iter().find(|row| row.title == own_row).expect("Crumpet Store's own row");
        // Crumpet Store's own choice, with whichever source's list of the same kind joined it.
        assert!(own.note.starts_with("Chosen by Crumpet Store, "), "{shell:?}: {}", own.note);
        assert!(!own.marked);

        let again: Vec<&crumpet_store::Section> = rows.iter().filter(|row| row.look == 4).collect();
        if shell == Shell::Tv {
            assert!(again.is_empty(), "a TV's picks are a row of their own");
            continue;
        }
        assert!(!again.is_empty(), "{shell:?}");
        let picks: Vec<AppCard> = s.store().get_picks().iter().collect();
        for row in &again {
            let pick = &picks[row.pick as usize];
            assert!(row.pick > 0, "not the one at the top");
            assert_eq!(row.apps.row_data(0).unwrap().id, pick.id, "{shell:?}");
        }
        // Never first, and never two together.
        let at: Vec<usize> = rows.iter().enumerate().filter(|(_, row)| row.look == 4).map(|(n, _)| n).collect();
        assert!(at[0] > 0 && at.windows(2).all(|pair| pair[1] - pair[0] > 1), "{shell:?}: {at:?}");
    }
}

/// What is being installed shows on Home, on a desktop and a phone, until it is done.
#[test]
fn what_is_being_installed_shows_on_home() {
    for shell in [Shell::Desktop, Shell::Mobile] {
        let s = start("linux-x64-fedora", shell);
        assert!(!s.has("Activity: Kestrel"));
        let row = crumpet_store::ActivityRow {
            id: "github:kestrel-sh/kestrel".into(),
            name: "Kestrel".into(),
            status: "Downloading…  40%".into(),
            progress: 0.4,
            ..Default::default()
        };
        s.store().set_activity(slint::ModelRc::new(slint::VecModel::from(vec![row])));
        s.store().set_activity_running(1);
        // (A desktop also has it at the foot of its side bar, on every page.)
        let shown = if shell == Shell::Desktop { 2 } else { 1 };
        assert_eq!(s.labelled("Activity: Kestrel").len(), shown, "{shell:?}: the strip on Home");
        s.store().set_activity_running(0);
        assert!(!s.has("Activity: Kestrel"), "{shell:?}: gone once done");
    }
}

/// A card says "Free" where its source sells nothing, but not of a web app (the site
/// may charge) nor of a store's game whose price it did not give.
#[test]
fn free_is_said_only_where_nothing_is_sold() {
    let s = start("linux-x64-fedora", Shell::Desktop);
    let cards: Vec<AppCard> =
        s.store().get_sections().iter().flat_map(|row| row.apps.iter().collect::<Vec<_>>()).collect();
    let price = |prefix: &str| -> Vec<String> {
        cards.iter().filter(|c| c.id.starts_with(prefix)).map(|c| c.price.to_string()).collect()
    };
    let github = price("github:");
    assert!(!github.is_empty() && github.iter().all(|p| p == "Free"), "{github:?}");
    let web = price("web:");
    assert!(!web.is_empty() && web.iter().all(String::is_empty), "{web:?}");
}

/// Each pick is shown with what its source has: screenshots for a project whose README
/// shows some, only its icon for a website. The slot keeps one height either way.
#[test]
fn each_pick_is_shown_with_its_own_pictures() {
    for shell in [Shell::Desktop, Shell::Mobile] {
        let s = start("linux-x64-fedora", shell);
        let picks: Vec<AppCard> = s.store().get_picks().iter().collect();
        let looks: Vec<PickLook> = s.store().get_pick_looks().iter().collect();
        assert_eq!(looks.len(), picks.len());
        for (pick, look) in picks.iter().zip(&looks) {
            match pick.id.split(':').next() {
                Some("github") => {
                    assert_eq!(look.shape, 2, "{}", pick.id);
                    assert!(look.first.size().width > 0 && look.second.size().width > 0, "{}", pick.id);
                }
                Some("web") => assert_eq!(look.shape, 0, "{}: nothing pretends to be a picture", pick.id),
                _ => {}
            }
            assert!(!look.trailer, "only a game's store has trailers");
        }
    }
}

/// Home has a chart of what is popular now: each store's own ranking, taken in turn,
/// numbered, saying whose rankings they are.
#[test]
fn home_has_a_chart_of_what_is_popular_now() {
    for shell in [Shell::Desktop, Shell::Mobile] {
        let s = start("linux-x64-debian", shell);
        let row = s.store().get_sections().iter().find(|row| row.look == 10).expect("no chart");
        assert_eq!(row.title, "Top this week");
        assert_eq!(row.note, "Trending on Flathub, taken in turn");
        // In the store's own order.
        let ids: Vec<String> = row.apps.iter().map(|card| card.id.to_string()).collect();
        assert_eq!(ids, ["flathub:org.sundial.Sundial", "flathub:io.quillpad.Quillpad", "flathub:org.reelstudio.Reel"]);
        if shell == Shell::Desktop {
            s.activate("Number 2: Quillpad");
            assert_eq!(s.store().get_app().id, "flathub:io.quillpad.Quillpad");
        }
    }
    // A TV charts only what belongs on a TV: here, too few for a chart.
    let tv = start("linux-x64-debian", Shell::Tv);
    assert!(tv.store().get_tv_rows().iter().all(|row| row.look != 10));
}
