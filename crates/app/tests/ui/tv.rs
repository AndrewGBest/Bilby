//! The TV layout, driven by a remote.

use super::*;

#[test]
fn moving_to_another_row_after_scrolling_along_one_starts_at_its_beginning() {
    let s = start("linux-tv", Shell::Tv);
    let rows = s.store().get_tv_rows();
    // A long row with a row of cards above it (not today's picks, which are a banner).
    let long = (2..rows.row_count())
        .find(|r| {
            let above = rows.row_data(r - 1).unwrap();
            rows.row_data(*r).unwrap().apps.row_count() > 5 && above.apps.row_count() > 1 && above.look == 0
        })
        .unwrap_or_else(|| {
            let sizes: Vec<(String, usize)> =
                rows.iter().map(|row| (row.title.to_string(), row.apps.row_count())).collect();
            panic!("a long row with another above it: {sizes:?}")
        });
    // (The remote starts on today's picks, above the first row of cards.)
    for _ in 0..long {
        s.press(Key::DownArrow);
    }
    let first_above = rows.row_data(long - 1).unwrap().apps.row_data(0).unwrap().id;
    let second_above = rows.row_data(long - 1).unwrap().apps.row_data(1).unwrap().id;
    // One step along, nothing has scrolled: up is the app straight above.
    s.press(Key::RightArrow);
    s.press(Key::UpArrow);
    s.press(Key::Return);
    assert_eq!(s.store().get_app().id, second_above);
    s.press(Key::Escape);
    s.press(Key::DownArrow);
    // Far along the row, it has scrolled: the row above is entered at its first app.
    for _ in 0..4 {
        s.press(Key::RightArrow);
    }
    s.press(Key::UpArrow);
    s.press(Key::Return);
    assert_eq!(s.store().get_app().id, first_above);
}

#[test]
fn tv_is_driven_entirely_by_the_remote() {
    let s = start("android-tv", Shell::Tv);
    assert_eq!(s.ui.get_effective(), Shell::Tv);
    let rows = s.store().get_tv_rows();
    // Today's picks are above the first row, where the remote starts.
    assert_eq!(rows.row_data(0).unwrap().title, "Today’s picks");
    assert_eq!(rows.row_data(1).unwrap().title, "Made for TV");
    let second = rows.row_data(1).unwrap().apps.row_data(1).unwrap();

    // Down off the picks, Right, OK: open the second app in the first row.
    s.press(Key::DownArrow);
    s.press(Key::RightArrow);
    s.press(Key::Return);
    assert!(s.store().get_details_open());
    assert_eq!(s.store().get_app().id, second.id);

    // OK installs the focused (best) option. Only Android itself installs an APK, and
    // this test runs on a computer acting the TV: the interface says so instead of
    // pretending.
    s.press(Key::Return);
    assert_eq!(s.store().get_install_state(), 3);
    assert!(s.store().get_install_message().contains("Only Android itself can install it"));

    // Back returns to the grid; Down and OK opens the first app of the next row.
    s.press(Key::Escape);
    assert!(!s.store().get_details_open());
    s.press(Key::LeftArrow);
    s.press(Key::DownArrow);
    s.press(Key::Return);
    let first_of_next = rows.row_data(2).unwrap().apps.row_data(0).unwrap();
    assert_eq!(s.store().get_app().id, first_of_next.id);
}

#[test]
fn the_top_bar_is_reachable_from_an_app_page_on_a_tv() {
    let s = start("linux-tv", Shell::Tv);
    let first = s.store().get_tv_rows().row_data(0).unwrap().apps.row_data(0).unwrap();
    s.press(Key::Return);
    assert!(s.store().get_details_open());
    // Up from the page's buttons is the top bar; Down is the page again, still open,
    // and OK there is the page's own button, not the bar's.
    s.press(Key::UpArrow);
    s.press(Key::DownArrow);
    assert!(s.store().get_details_open());
    assert_eq!(s.store().get_page(), 0);
    // Up, along to Library, OK: the app's page is put away and the library is shown.
    s.press(Key::UpArrow);
    s.press(Key::RightArrow);
    s.press(Key::Return);
    assert!(!s.store().get_details_open());
    assert_eq!(s.store().get_page(), 2);
    // And Home from an app's page, the same way.
    s.store().invoke_open(first.id.clone());
    assert!(s.store().get_details_open());
    s.press(Key::UpArrow);
    s.press(Key::LeftArrow);
    s.press(Key::Return);
    assert!(!s.store().get_details_open());
    assert_eq!(s.store().get_page(), 0);
    // Back in the bar, on an app's page, is the page again; Back again closes it.
    s.press(Key::Return);
    assert!(s.store().get_details_open());
    s.press(Key::UpArrow);
    s.press(Key::Escape);
    assert!(s.store().get_details_open());
    s.press(Key::Escape);
    assert!(!s.store().get_details_open());
}

#[test]
fn tv_focus_survives_rows_changing_under_it() {
    let s = start("android-tv", Shell::Tv);
    // Move to the last row and its last tile, then make the grid shorter by searching
    // for something with a single result row in front.
    for _ in 0..6 {
        s.press(Key::DownArrow);
    }
    for _ in 0..6 {
        s.press(Key::RightArrow);
    }
    s.app.search(&s.ui, "play");
    // Whatever is focused now must be a real app: OK opens it.
    s.press(Key::Return);
    assert!(s.store().get_details_open());
    let landed = s.store().get_app().id;
    assert!(landed.starts_with("github:") || landed.starts_with("web:"), "focus landed on {landed:?}");
    assert!(s.store().get_details_error().is_empty());
}

#[test]
fn the_tv_has_a_library_page_and_a_home_that_is_the_store() {
    let seed = r#"{"settings":{"welcomed":true},"library":[
        {"id":"github:marquee-tv/marquee","name":"Marquee","version":"v20.0"},
        {"id":"github:tidewave/tidewave","name":"Tidewave","version":"v3.4.0"}]}"#;
    let s = start_with("android-tv", Shell::Tv, Some(seed));
    // Home is the store: what is installed is not what it leads with.
    let home: Vec<String> = s.store().get_tv_rows().iter().map(|row| row.title.to_string()).collect();
    assert_eq!(home[..2], ["Today’s picks", "Made for TV"], "{home:?}");
    assert!(!home.iter().any(|t| t == "Developer tools"), "nobody writes code from the sofa: {home:?}");

    s.app.check_updates(&s.ui, false);
    assert_eq!(s.store().get_toast(), "", "a start-up check stays quiet");
    let library: Vec<String> = s.store().get_tv_library_rows().iter().map(|row| row.title.to_string()).collect();
    assert_eq!(library, ["This TV", "Updates available", "Installed"], "the device and the store itself come first");
    assert!(s.has("Library  ·  1 update"), "the top bar says an update is waiting");

    // With the remote, from today's picks: Up to search, Up to the tabs, Right to
    // Library, OK.
    s.press(Key::UpArrow);
    s.press(Key::UpArrow);
    s.press(Key::RightArrow);
    s.press(Key::Return);
    assert_eq!(s.store().get_page(), 2);
    // One app has an update: "Update apps" is there for it, with nothing else waiting.
    assert!(s.has("Update apps") && s.has("Check again") && !s.has("Update all"));
    assert!(s.tv_on("Update apps"));
    // The library's buttons have the focus; Down goes to the device's own row, Down
    // again to the apps, OK opens the first.
    s.press(Key::DownArrow);
    s.press(Key::DownArrow);
    s.press(Key::Return);
    assert!(s.store().get_details_open());
    assert_eq!(s.store().get_app().id, "github:marquee-tv/marquee", "the app with an update comes first");

    // Back closes the app, Back again goes up to the bar, and Back from there goes Home.
    s.press(Key::Escape);
    assert!(!s.store().get_details_open());
    assert_eq!(s.store().get_page(), 2);
    s.press(Key::Escape);
    s.press(Key::Escape);
    assert_eq!(s.store().get_page(), 0);
}

#[test]
fn the_tv_app_page_has_one_main_button_and_the_rest_a_step_away() {
    let s = start("android-tv", Shell::Tv);
    s.press(Key::DownArrow);
    s.press(Key::RightArrow);
    s.press(Key::Return);
    let id = s.store().get_app().id.to_string();
    assert_eq!(id, "github:marquee-tv/marquee");
    assert_eq!(s.store().get_screenshots().row_count(), 3, "the page has pictures to show");

    // Favourite is at the end of the tabs' line: Down to the tabs, Right past the
    // last of them, and OK stars the app without leaving the page.
    s.press(Key::DownArrow);
    for _ in 0..8 {
        s.press(Key::RightArrow);
    }
    s.press(Key::Return);
    assert!(s.store().get_is_favourite());
    assert!(s.store().get_details_open());
    assert_eq!(s.store().get_install_state(), 0, "nothing was installed by starring");

    // The files are under their tab: Down goes in, Down again is the second file, OK
    // takes it.
    s.activate("Files and versions");
    s.press(Key::DownArrow);
    s.press(Key::DownArrow);
    s.press(Key::Return);
    assert_eq!(s.store().get_install_index(), 1, "the second file, not the recommended one");

    // Back goes up to the tabs first, and only then leaves the page.
    s.press(Key::Escape);
    assert!(s.store().get_details_open());
    s.press(Key::Escape);
    assert!(!s.store().get_details_open());

    // Opening another app starts on its main button again: OK goes straight to installing.
    // (The app just starred is now in a row of the person's own, where the remote
    // comes back to it; the row under it has others.)
    s.press(Key::DownArrow);
    s.press(Key::Return);
    assert_ne!(s.store().get_app().id, id);
    s.press(Key::Return);
    assert_eq!(s.store().get_install_index(), 0);
}

#[test]
fn on_a_linux_tv_a_website_is_added_and_opened_like_an_app() {
    let s = start("linux-tv", Shell::Tv);
    let rows = s.store().get_tv_rows();
    let websites = rows.iter().find(|r| r.title == "Web apps").expect("a Web apps row on a Linux TV");
    assert!(websites.apps.iter().any(|a| a.id == "web:lichess.org"));

    // The site's picture, as the store keeps it once it has been fetched.
    std::fs::create_dir_all(s.dirs.cache.join("icons")).unwrap();
    std::fs::write(s.dirs.cache.join("icons").join("app-web-lichess-org.png"), b"\x89PNG stand-in").unwrap();
    // Without Crumpet Browser the page says the store will fetch it, and adding the site does:
    // nobody is sent to install it themselves.
    s.app.open(&s.ui, "web:lichess.org");
    assert_eq!(s.store().get_app().name, "Lichess");
    assert!(
        s.store().get_warning().contains("Crumpet Store installs it along with this"),
        "{}",
        s.store().get_warning()
    );
    s.press(Key::Return);
    assert_eq!(s.store().get_install_state(), 2, "{}", s.store().get_install_message());
    assert!(s.store().get_install_message().contains("Crumpet Browser was installed for it"));
    let browser = s.dirs.applications.join("Crumpet-Browser-x86_64.AppImage");
    assert!(browser.is_file(), "Crumpet Browser was fetched and placed");
    let library: Vec<String> = s.saved().shared.library.iter().map(|a| a.id.clone()).collect();
    assert_eq!(library, ["web:lichess.org", "github:OnCrumpet/Crumpet-Browser"], "both are in the library");
    assert!(s.dirs.menu.join("crumpet-github-oncrumpet-crumpet-browser.desktop").exists());

    // With Crumpet Browser there the page has nothing to warn about, and nothing more is fetched.
    s.app.remove_from_library(&s.ui, "web:lichess.org");
    s.app.open(&s.ui, "web:lichess.org");
    assert_eq!(s.store().get_warning(), "");
    s.press(Key::Return);
    assert_eq!(s.store().get_install_state(), 2, "{}", s.store().get_install_message());
    assert!(!s.store().get_install_message().contains("Crumpet Browser was installed"));
    assert_eq!(s.saved().shared.library[0].id, "web:lichess.org");
    let entry = std::fs::read_to_string(s.dirs.menu.join("crumpet-web-lichess-org.desktop")).unwrap();
    assert!(entry.contains("Name=Lichess\n"), "{entry}");
    assert!(entry.contains("Crumpet-Browser-x86_64.AppImage\" \"--url=https://lichess.org/\"\n"), "{entry}");
    // It carries the site's own picture, so the TV's list does not show a blank tile
    // or Crumpet Browser's picture for every website.
    assert!(entry.contains("\nIcon=") && entry.contains("app-web-lichess-org"), "{entry}");

    // The same button now opens it: Crumpet Browser is started on the site's address.
    assert!(s.store().get_can_open());
    s.press(Key::Return);
    assert_eq!(s.web_opened.lock().unwrap().as_slice(), [(browser.clone(), "--url=https://lichess.org/".to_string())]);

    // Removing it takes the entry out of the TV's app list.
    s.app.remove_from_library(&s.ui, "web:lichess.org");
    assert!(!s.dirs.menu.join("crumpet-web-lichess-org.desktop").exists());
    assert_eq!(s.store().get_toast(), "Lichess removed from this TV's app list");
}

#[test]
fn on_a_tv_a_review_is_written_with_the_remote_and_the_on_screen_keyboard() {
    let s = start_with("linux-tv", Shell::Tv, Some(r#"{"settings":{"welcomed":true,"reduce_motion":true}}"#));
    s.app.load_ratings(&s.ui);
    s.app.open(&s.ui, "flathub:io.quillpad.Quillpad");
    assert_eq!(s.store().get_review_places().row_count(), 1);
    // The reviews are under their tab; above the first of them is the box to
    // write one in, where Down from the tabs lands.
    s.activate("Reviews");
    s.press(Key::DownArrow);
    assert!(s.has("Write a review"), "offered above the reviews");
    let type_out = |words: &str| {
        for letter in words.chars() {
            s.press(SharedString::from(letter.to_string()));
        }
    };

    s.press(Key::Return);
    assert!(s.has("Title of your review") && s.has("Your review") && s.has("Name to show next to your review"));
    // Sending straight away says what is missing.
    s.activate("Send your review");
    assert_eq!(s.store().get_review_problem(), "Choose how many stars first.");

    // The stars: Right adds one. Then down the form, OK on a row to type into it.
    s.press(Key::UpArrow);
    s.press(Key::UpArrow);
    s.press(Key::UpArrow);
    s.press(Key::UpArrow);
    for _ in 0..4 {
        s.press(Key::RightArrow);
    }
    assert!(s.has("4 stars"));
    s.press(Key::DownArrow);
    s.press(Key::Return);
    assert!(s.has("On-screen keyboard") && s.has("What you have typed"));
    assert!(s.has("done"), "the last key puts the keyboard away; nothing is searched for");
    type_out("Does the job");
    s.press(Key::Return);
    assert!(!s.has("On-screen keyboard"));
    assert_eq!(s.store().get_review_title(), "Does the job");
    assert_eq!(s.store().get_query(), "", "the search was not typed into");

    s.press(Key::DownArrow);
    s.press(Key::Return);
    type_out("Starts fast and stays out of the wayy");
    s.press(Key::Backspace);
    s.press(Key::Return);
    assert_eq!(s.store().get_review_text(), "Starts fast and stays out of the way");

    s.press(Key::DownArrow);
    s.press(Key::Return);
    type_out("Ana");
    s.press(Key::Return);

    // Down to "Send review", and OK.
    s.press(Key::DownArrow);
    s.press(Key::Return);
    assert_eq!(s.store().get_review_state(), 2, "{}", s.store().get_review_problem());
    assert!(s.store().get_review_result().starts_with("Sent, thank you."));
    assert_eq!(s.saved().reviewer_name, "Ana");
    // OK closes it, back on the app's page.
    s.press(Key::Return);
    assert!(!s.has("Title of your review") && s.store().get_details_open());

    // Back leaves a review half written without sending anything.
    s.app.open(&s.ui, "flathub:org.sundial.Sundial");
    s.press(Key::DownArrow);
    if s.has("Write a review") {
        s.activate("Write a review");
        assert!(s.has("Title of your review"));
        assert_eq!(s.store().get_review_title(), "", "the last app's words do not linger");
        s.press(Key::Escape);
        assert!(!s.has("Title of your review"), "Back closes the form");
        assert!(s.store().get_details_open(), "and the app's page stays");
    }
}

#[test]
fn a_tv_remote_reaches_the_system_page_and_updates_from_it() {
    let s = start("linux-tv", Shell::Tv);
    s.app.check_system(&s.ui, false);
    assert_eq!(s.store().get_system_state(), 3);
    // Up to search, Up to the tabs, Right along them (past Library, Categories and Settings) to the device's, OK.
    // Up past today's picks first.
    s.press(Key::UpArrow);
    s.press(Key::UpArrow);
    s.press(Key::UpArrow);
    s.press(Key::RightArrow);
    s.press(Key::RightArrow);
    s.press(Key::RightArrow);
    s.press(Key::RightArrow);
    s.press(Key::Return);
    assert_eq!(s.store().get_page(), 4);
    assert!(s.has("Update system") && s.has("Check again"));
    // The first button is the update.
    s.press(Key::Return);
    assert_eq!(s.store().get_system_headline(), "Up to date");
    assert!(!s.has("Update system"));
    // Back returns to the apps.
    s.press(Key::Escape);
    assert_eq!(s.store().get_page(), 0);
}

#[test]
fn the_tv_layout_has_a_way_back_that_a_remote_can_reach() {
    let (ui, _app, state_file) =
        start_unforced("linux-x64-debian", r#"{"settings":{"welcomed":true,"interface":"tv"}}"#, false);
    let press = |key: slint::platform::Key| {
        let text: SharedString = key.into();
        ui.window().dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        ui.window().dispatch_event(WindowEvent::KeyReleased { text });
    };
    // Up past today's picks, Up to search, Up to the tabs, Right along them to "This TV",
    // OK; then right to the last button.
    press(Key::UpArrow);
    press(Key::UpArrow);
    press(Key::UpArrow);
    press(Key::RightArrow);
    press(Key::RightArrow);
    press(Key::RightArrow);
    press(Key::RightArrow);
    press(Key::Return);
    assert_eq!(ui.global::<Store>().get_page(), 4);
    press(Key::RightArrow);
    press(Key::RightArrow);
    press(Key::Return);
    // Asked first, with "Stay" chosen: Right to "Leave", OK.
    assert_eq!((ui.get_effective(), ui.global::<Store>().get_gate()), (Shell::Tv, 1));
    press(Key::RightArrow);
    press(Key::Return);
    assert_eq!(ui.get_effective(), Shell::Desktop);
    assert_eq!(
        State::load(&crumpet_store::state::Files::of(state_file.parent().unwrap().parent().unwrap(), "store", true))
            .settings
            .interface,
        "desktop"
    );
}

#[test]
fn a_tv_remote_reaches_settings_and_can_remove_an_app() {
    let seed = r#"{"settings":{"welcomed":true},"library":[
        {"id":"github:tidewave/tidewave","name":"Tidewave","version":"v3.4.0"}]}"#;
    let s = start_with("linux-tv", Shell::Tv, Some(seed));

    // Settings have a tab of their own: Up past search to the tabs, Right to it, OK, and
    // the first setting is highlighted.
    assert!(s.has("Settings"));
    // Up past today's picks first.
    s.press(Key::UpArrow);
    s.press(Key::UpArrow);
    s.press(Key::UpArrow);
    s.press(Key::RightArrow);
    s.press(Key::RightArrow);
    s.press(Key::RightArrow);
    s.press(Key::Return);
    assert_eq!(s.store().get_page(), 3);
    assert!(s.tv_on("Press OK for the next language"), "the first is the language, as in General elsewhere");
    s.tv_down_to("Offer test versions of apps");
    s.press(Key::Return);
    assert!(s.saved().settings.include_prereleases);
    s.tv_down_to("Ratings and reviews");
    assert!(s.store().get_show_ratings());
    s.press(Key::Return);
    assert!(!s.store().get_show_ratings(), "OK switches the focused setting");
    assert!(s.saved().settings.hide_ratings);
    // Up climbs back through the settings to the top bar.
    for _ in 0..60 {
        s.press(Key::UpArrow);
    }
    s.press(Key::LeftArrow);
    s.press(Key::LeftArrow);
    s.press(Key::Return);
    assert_eq!(s.store().get_page(), 2, "Library, from the top bar");

    // Past the device's own row to the installed app: its page offers Remove, which asks twice.
    s.press(Key::DownArrow);
    s.press(Key::DownArrow);
    s.press(Key::Return);
    assert!(s.store().get_details_open() && s.store().get_in_library());
    assert!(s.has("Install again"), "an installed app is not offered as if it were new");
    // Remove is the last thing under Manage.
    s.activate("Manage");
    for _ in 0..8 {
        s.press(Key::DownArrow);
    }
    s.press(Key::Return);
    assert!(s.has("Press OK again to remove Tidewave from this TV") || s.has("Confirm"));
    assert_eq!(s.saved().shared.library.len(), 1, "the first OK only asks");
    s.press(Key::Return);
    assert!(s.saved().shared.library.is_empty());
    assert!(!s.store().get_in_library() && !s.has("Remove"));
}

#[test]
fn a_tv_remote_reads_reviews_and_picks_an_older_version() {
    // Without motion: the page is where it is going at once, as the test's clock stands still.
    let s = start_with("linux-tv", Shell::Tv, Some(r#"{"settings":{"welcomed":true,"reduce_motion":true}}"#));
    s.app.load_ratings(&s.ui);

    // An app with reviews: they are a row on its page, and OK on one reads it in full.
    s.app.open(&s.ui, "flathub:io.quillpad.Quillpad");
    assert_eq!(s.store().get_reviews().row_count(), 3);
    // The reviews are under their tab, below the box to write one in; OK reads
    // the first.
    s.activate("Reviews");
    s.press(Key::DownArrow);
    assert!(s.has("Review: Exactly what I wanted"), "the reviews are on the page");
    s.press(Key::DownArrow);
    s.press(Key::Return);
    assert!(s.has("Review 1: Exactly what I wanted"));
    s.press(Key::DownArrow);
    assert!(s.has("Review 2: Good, with one wish") && !s.has("Review 1: Exactly what I wanted"));
    s.press(Key::DownArrow);
    s.press(Key::DownArrow);
    assert!(s.has("Review 3: Lost my window layout"), "it stops at the last one");
    // Back closes the reviews, not the page.
    s.press(Key::Escape);
    assert!(s.store().get_details_open() && !s.has("Review 3: Lost my window layout"));

    // Versions: a list to pick from. Left leaves the list instead of changing version.
    s.app.open(&s.ui, "github:kestrel-sh/kestrel");
    s.press(Key::RightArrow);
    s.press(Key::LeftArrow);
    assert!(s.has("☆  Favourite"), "the favourites button says what it is");
    let versions = s.store().get_versions().row_count();
    assert!(versions > 1, "the demo app has older releases");
    // Under Files and versions, the first row is "Change version".
    s.activate("Files and versions");
    s.press(Key::DownArrow);
    assert!(s.has("Change version"));
    assert_eq!(s.store().get_selected_version(), 0);
    let newest = s.store().get_app().version;
    // OK opens the releases; Down and OK takes the next one, and the files follow it.
    s.press(Key::Return);
    s.press(Key::DownArrow);
    s.press(Key::Return);
    assert_eq!(s.store().get_selected_version(), 1, "an older version was picked from the list");
    assert_ne!(s.store().get_app().version, newest);
    assert!(s.has("Change version"), "and the list of releases closed again");
    // Left and Right do not change the version, nor leave the page.
    s.press(Key::RightArrow);
    assert_eq!(s.store().get_selected_version(), 1);
    s.press(Key::LeftArrow);
    assert_eq!(s.store().get_selected_version(), 1);
    assert!(s.store().get_details_open());
}

/// A file that is not the first may be less safe than what the page says (not
/// sandboxed, where the first is a package of the system's). The TV says so on the file
/// the remote is on, before OK is pressed, as a desk does on every file's row.
#[test]
fn on_a_tv_the_file_the_remote_is_on_says_what_is_different_about_its_security() {
    let s = start_with("linux-x64-fedora", Shell::Tv, Some(r#"{"settings":{"welcomed":true,"reduce_motion":true}}"#));
    s.app.open(&s.ui, "github:tidewave/tidewave");
    let options: Vec<crumpet_store::OptionRow> = s.store().get_options().iter().collect();
    let said = |row: &crumpet_store::OptionRow| row.safety.iter().map(|fact| fact.text.to_string()).collect::<Vec<_>>();
    assert_eq!((said(&options[0]).len(), said(&options[1]).len(), said(&options[2]).len()), (0, 1, 2));
    let checked = "✓  Checked against the publisher's SHA-256 after download";
    assert!(options[1].verified, "the demo's release publishes a SHA-256 for it");
    let shown =
        |text: &str| ["A protection", "Worth knowing", "A risk"].iter().any(|mark| s.has(&format!("{mark}: {text}")));
    let own = "Not sandboxed. It can access your files and anything else you can.";
    assert!(!shown(own), "not on the page, which speaks of the first file");
    // Under Files and versions, Down goes in on the first file.
    s.activate("Files and versions");
    s.press(Key::DownArrow);
    assert!(!shown(own), "the first file is what the page describes");
    s.press(Key::DownArrow);
    assert!(shown(own), "the second file says what is different about it");
    assert!(s.has(checked), "and that its download is checked");
    s.press(Key::DownArrow);
    assert!(shown(&said(&options[2])[1]), "and the third says all of its own");
    s.press(Key::UpArrow);
    s.press(Key::UpArrow);
    assert!(!shown(own), "back on the first, nothing more is said");
    assert!(!s.has(checked) || options[0].verified);
}

#[test]
fn a_tv_remote_can_switch_version_from_the_versions_list() {
    let s = start("linux-tv", Shell::Tv);
    s.app.open(&s.ui, "web:youtube.com");
    let choices: Vec<crumpet_store::TvChoice> = s.store().get_tv_choices().iter().collect();
    // Each row is an app's own name with a few words on what it is; the group says
    // what the rows are, once.
    assert!(choices.len() >= 2, "{}", choices.len());
    assert_eq!(choices[0].heading, "Other ways to use YouTube");
    assert!(choices[1..].iter().all(|c| c.heading.is_empty()));
    assert!(choices.iter().all(|c| !c.name.contains("instead") && c.note.ends_with("unofficial")));
    let first = choices[0].clone();
    // Under Other ways, the other ways to use it come first.
    s.activate("Other ways");
    s.press(Key::DownArrow);
    assert!(s.has(first.name.as_str()) && s.has("Other ways to use YouTube"));
    s.press(Key::Return);
    assert_eq!(s.store().get_app().id, first.id, "OK on a version opens it");
    assert!(s.store().get_tv_choices().iter().any(|c| c.id == "web:youtube.com"), "and the way back is offered");
}

#[test]
fn on_a_tv_steam_sign_in_happens_in_the_browser_which_hands_the_list_back() {
    let s = start("linux-tv", Shell::Tv);
    // Without Crumpet Browser the store fetches it first, then signs in through it.
    let browser = s.dirs.applications.join("Crumpet-Browser-x86_64.AppImage");
    assert!(!browser.exists());
    s.store().invoke_steam_signin();
    assert!(browser.is_file(), "{}", s.store().get_toast());
    assert_eq!(s.saved().shared.library[0].id, "github:OnCrumpet/Crumpet-Browser");
    let (program, args) = s.web_opened.lock().unwrap().last().cloned().expect("Crumpet Browser was started");
    assert_eq!(program, browser);
    assert!(args.starts_with("--hand-back=steam-library --hand-back-to="), "{args}");
    assert!(args.ends_with("--url=https://store.steampowered.com/login/?redir=&redir_ssl=1"), "{args}");
    assert!(s.store().get_steam_signed_in());
    assert_eq!(s.saved().shared.steam.unwrap().owned, [440, 570]);
    assert!(!s.dirs.cache.join("hand-back").join("steam.json").exists(), "the answer is removed once read");
}

#[test]
fn on_a_tv_gog_sign_in_happens_in_the_browser_which_hands_the_code_back() {
    let s = start("linux-tv", Shell::Tv);
    s.store().invoke_gog_signin();
    let (program, args) = s.web_opened.lock().unwrap().last().cloned().expect("Crumpet Browser was started");
    assert_eq!(program, s.dirs.applications.join("Crumpet-Browser-x86_64.AppImage"));
    assert!(args.starts_with("--hand-back=gog-sign-in --hand-back-to="), "{args}");
    assert!(!args.contains("--url="), "Crumpet Browser knows GOG's page itself: {args}");
    assert!(s.store().get_gog_signed_in(), "{}", s.store().get_toast());
    // The store's own sign-in window was not opened for it.
    assert!(!s.dirs.config.join("gog-session").join("cookies").exists());
    // The answer and the mark that said "asked" are both gone once read.
    let left = s.dirs.cache.join("hand-back");
    assert!(!left.join("gog.json").exists() && !left.join("gog.json.asked").exists());
}

/// Signing in to GOG with a phone: the TV shows a code, the phone signs in at GOG and
/// hands the result back sealed, and the TV opens it. The phone here is a stand-in
/// that does what the page does, over a real connection to the TV's own address.
#[test]
fn on_a_tv_gog_sign_in_can_come_sealed_from_a_phone() {
    init_backend();
    crumpet_fetch::demo::DOWNLOAD_STEP_MS.store(0, Ordering::Relaxed);
    let dirs = dirs_in(&temp_root());
    let shown: Arc<Mutex<Vec<String>>> = Arc::default();
    let seen = shown.clone();
    let options = Options {
        demo: true,
        inline: true,
        platform: Some(Platform::preset("linux-tv").unwrap()),
        shell: Some(Shell::Tv),
        dirs: Some(dirs.clone()),
        scanned: Some(Arc::new(move |address: &str| {
            seen.lock().unwrap().push(address.to_string());
            // The phone: GOG's sign-in ended with this code; sealed with the key in
            // the address, and the browser sent on to the TV with it.
            let onward = crumpet_fetch_accounts::sealed::as_the_page_would(address, "one-time-code-1").unwrap();
            std::thread::spawn(move || {
                use std::io::{Read, Write};
                std::thread::sleep(std::time::Duration::from_millis(200));
                let rest = onward.strip_prefix("http://").unwrap();
                let (host, path) = rest.split_once('/').unwrap();
                let mut stream = std::net::TcpStream::connect(host).unwrap();
                write!(stream, "GET /{path} HTTP/1.1\r\nHost: {host}\r\n\r\n").unwrap();
                let mut answer = String::new();
                let _ = stream.read_to_string(&mut answer);
            });
        })),
        signin: Some(Arc::new(|_site: &str, _session: &std::path::Path| panic!("the store's own window is not used"))),
        runner: Some(Arc::new(|_program: &std::path::Path, _args: &[String]| panic!("nor is Crumpet Browser"))),
        ..Default::default()
    };
    let (ui, _app) = build(&options).unwrap();
    let store = ui.global::<Store>();
    store.invoke_gog_signin_phone();
    let address = shown.lock().unwrap().first().cloned().expect("a code was shown");
    // The page on the web, and after its # what no server is sent: where on the home
    // network to hand the result, the key, which sign-in, the person's language.
    let (page, kept) = address.split_once('#').unwrap();
    assert_eq!(page, "https://oncrumpet.github.io/Crumpet-Store/signin/");
    assert!(kept.starts_with("to=") && kept.contains("&k=") && kept.ends_with("&s=gog&l=en"), "{kept}");
    assert!(store.get_gog_signed_in(), "{}", store.get_toast());
    assert_eq!(store.get_gog_state(), 0, "and the code is gone from the screen");
}

/// A Crumpet Browser from before it could sign anyone in to GOG never says it was asked:
/// the store does not wait on it, says why, and opens its own sign-in window.
#[test]
fn a_browser_too_old_to_sign_in_to_gog_is_not_waited_for() {
    init_backend();
    crumpet_fetch::demo::DOWNLOAD_STEP_MS.store(0, Ordering::Relaxed);
    let dirs = dirs_in(&temp_root());
    let started: Arc<Mutex<Vec<String>>> = Arc::default();
    let noted = started.clone();
    let options = Options {
        demo: true,
        inline: true,
        platform: Some(Platform::preset("linux-tv").unwrap()),
        shell: Some(Shell::Tv),
        dirs: Some(dirs.clone()),
        // It starts, shows a page, and writes nothing.
        runner: Some(Arc::new(move |_program: &std::path::Path, args: &[String]| {
            noted.lock().unwrap().push(args.join(" "));
            Ok(())
        })),
        signin: Some(Arc::new(|site: &str, session: &std::path::Path| {
            assert_eq!(site, "gog");
            std::fs::create_dir_all(session)?;
            std::fs::write(session.join("cookies"), b"stand-in")?;
            Ok(Some(r#"{"code":"one-time-code-1"}"#.to_string()))
        })),
        ..Default::default()
    };
    let (ui, _app) = build(&options).unwrap();
    let store = ui.global::<Store>();
    store.invoke_gog_signin();
    assert!(
        started.lock().unwrap().iter().any(|args| args.starts_with("--hand-back=gog-sign-in ")),
        "Crumpet Browser was asked first"
    );
    assert!(dirs.config.join("gog-session").join("cookies").exists(), "then the store's own window");
    assert!(store.get_gog_signed_in(), "{}", store.get_toast());
    assert!(!dirs.cache.join("hand-back").join("gog.json.asked").exists());
}

/// Where Crumpet Browser cannot be started at all, signing in to GOG is not broken by it:
/// the store's own window, as before there was another way.
#[test]
fn a_browser_that_cannot_be_started_does_not_stop_a_gog_sign_in() {
    init_backend();
    crumpet_fetch::demo::DOWNLOAD_STEP_MS.store(0, Ordering::Relaxed);
    let dirs = dirs_in(&temp_root());
    let options = Options {
        demo: true,
        inline: true,
        platform: Some(Platform::preset("linux-tv").unwrap()),
        shell: Some(Shell::Tv),
        dirs: Some(dirs.clone()),
        runner: Some(Arc::new(|_program: &std::path::Path, _args: &[String]| {
            Err(crumpet_fetch::Error::Unsupported("it will not start here".to_string()))
        })),
        signin: Some(Arc::new(|_site: &str, session: &std::path::Path| {
            std::fs::create_dir_all(session)?;
            std::fs::write(session.join("cookies"), b"stand-in")?;
            Ok(Some(r#"{"code":"one-time-code-1"}"#.to_string()))
        })),
        ..Default::default()
    };
    let (ui, _app) = build(&options).unwrap();
    let store = ui.global::<Store>();
    store.invoke_gog_signin();
    assert!(dirs.config.join("gog-session").join("cookies").exists(), "the store's own window was used");
    assert!(store.get_gog_signed_in(), "{}", store.get_toast());
    // The Crumpet Browser that was fetched for it is in the library all the same.
    assert!(State::load(&crumpet_store::state::Files::of(&dirs.config, "store", true))
        .library
        .iter()
        .any(|app| app.id == "github:OnCrumpet/Crumpet-Browser"));
}

#[test]
fn a_tv_app_page_is_sections_to_move_down_through_and_open() {
    // Without motion, so the page is where it is going at once: the test's clock stands still.
    let s = start_with("linux-tv", Shell::Tv, Some(r#"{"settings":{"welcomed":true,"reduce_motion":true}}"#));
    s.app.open(&s.ui, "github:lumen-labs/lumen");
    s.press(Key::RightArrow);
    s.press(Key::LeftArrow);
    assert!(s.has("Description"), "the description is a thing to select, below the buttons");

    // OK on the description opens it to read; Back closes it and the page stays.
    s.activate("Description");
    assert!(!s.has("Description") || s.store().get_details_open());
    s.press(Key::DownArrow);
    s.press(Key::Escape);
    assert!(s.store().get_details_open(), "Back closes the description, not the page");
    s.press(Key::Escape);
    assert!(s.store().get_details_open(), "Back again goes up to the tabs");
    s.press(Key::Escape);
    assert!(!s.store().get_details_open(), "and once more closes the page");
    s.app.open(&s.ui, "github:lumen-labs/lumen");
    s.press(Key::RightArrow);
    s.press(Key::LeftArrow);

    // Further down are the app's own details, not the device's.
    let from = format!("From: {}", s.store().get_app().source);
    s.activate("About");
    let mut seen = s.has(&from);
    for _ in 0..3 {
        s.press(Key::DownArrow);
        seen |= s.has(&from);
    }
    assert!(seen, "{from}");
    assert!(!s.has("C library: glibc"));
    // And Up comes all the way back to the buttons, and past them to the top bar; Down
    // from there is the buttons again, which still work.
    for _ in 0..8 {
        s.press(Key::UpArrow);
    }
    s.press(Key::DownArrow);
    s.press(Key::Return);
    assert!(
        s.store().get_install_state() != 0 || s.store().get_in_library() || s.store().get_can_open(),
        "OK presses the main button again"
    );
}

#[test]
fn links_in_a_description_are_found_for_the_remote() {
    let text = "Docs at https://example.org/docs. Chat (https://chat.example.org/room), again https://example.org/docs and http://old.example.net; not a link: https://nodot or ftp://x.y";
    assert_eq!(
        crumpet_store::links_in(text),
        ["https://example.org/docs", "https://chat.example.org/room", "http://old.example.net"]
    );
    assert!(crumpet_store::links_in("nothing here").is_empty());
}

/// On a TV only OK changes a setting: Right, pressed on the way somewhere, leaves it
/// as it is. Leaving the TV layout is asked about, with "Stay" the answer OK gives.
#[test]
fn on_a_tv_only_ok_changes_a_setting_and_leaving_the_tv_layout_is_asked_about() {
    let s = start_with("linux-tv", Shell::Tv, Some(r#"{"settings":{"welcomed":true,"reduce_motion":true}}"#));
    // Up past today's picks first.
    s.press(Key::UpArrow);
    s.press(Key::UpArrow);
    s.press(Key::UpArrow);
    for _ in 0..3 {
        s.press(Key::RightArrow);
    }
    s.press(Key::Return);
    assert_eq!(s.store().get_page(), 3);
    // Into the first section, and down to ratings and reviews.
    s.press(Key::Return);
    s.tv_down_to("Ratings and reviews");
    let shown = s.store().get_show_ratings();
    s.press(Key::RightArrow);
    assert_eq!(s.store().get_show_ratings(), shown, "Right changes nothing");
    s.press(Key::Return);
    assert_eq!(s.store().get_show_ratings(), !shown, "OK does");
    // Up near the top is the desktop layout: OK asks, and OK again stays.
    s.tv_up_to("Use the desktop layout, for a mouse and keyboard");
    s.press(Key::RightArrow);
    assert_eq!(s.store().get_gate(), 0, "Right does not even ask");
    s.press(Key::Return);
    assert_eq!(s.store().get_gate(), 1);
    assert_eq!(s.store().get_gate_title(), "Leave the TV layout?");
    assert_eq!((s.store().get_gate_no().as_str(), s.store().get_gate_yes().as_str()), ("Stay", "Leave"));
    s.press(Key::Return);
    assert_eq!(s.store().get_gate(), 0);
    assert_eq!(s.store().get_shell(), Shell::Tv, "still the TV layout");
    // Choosing "Leave" does leave.
    s.press(Key::Return);
    s.press(Key::RightArrow);
    s.press(Key::Return);
    assert_ne!(s.store().get_shell(), Shell::Tv);
}

#[test]
fn the_tv_has_a_settings_tab_with_every_setting_reachable_by_remote() {
    // Without motion, so the list is where it is going at once: the test's clock stands still.
    let s = start_with("linux-tv", Shell::Tv, Some(r#"{"settings":{"welcomed":true,"reduce_motion":true}}"#));
    // Up past today's picks first.
    s.press(Key::UpArrow);
    s.press(Key::UpArrow);
    s.press(Key::UpArrow);
    s.press(Key::RightArrow);
    s.press(Key::RightArrow);
    s.press(Key::RightArrow);
    s.press(Key::Return);
    assert_eq!(s.store().get_page(), 3);
    // Every setting comes into view on the way down the list.
    let mut seen: Vec<&str> = Vec::new();
    let wanted = [
        "Press OK for the next language",
        "Use the desktop layout, for a mouse and keyboard",
        "Kind of app to offer first when there is a choice",
        "Torrent client",
        "Also show apps that do not run on this device",
        "Ratings and reviews",
        "Sign in to Steam with a QR code, to see what you own",
        "Or sign in to Steam in a browser (Crumpet Browser)",
        "Family mode: nothing for adults is shown anywhere",
        "Set a PIN to guard these settings, adult content and new sources",
        "Update apps automatically",
        "Save my list of apps to a file",
    ];
    for _ in 0..80 {
        seen.extend(wanted.iter().filter(|label| s.has(label)));
        s.press(Key::DownArrow);
    }
    for label in wanted {
        assert!(seen.contains(&label), "{label}");
    }
    // Sources can be switched off from the sofa too: up to the first of them, OK.
    let sources: Vec<SourceChoice> = s.store().get_sources().iter().collect();
    assert!(sources.len() >= 2 && sources.iter().all(|c| c.on));
    s.tv_up_to(&sources[0].label);
    s.press(Key::Return);
    assert!(!s.store().get_sources().row_data(0).unwrap().on, "OK on a source switches it off");
    assert_eq!(s.saved().settings.disabled_sources, [sources[0].id.to_string()]);
    // Whether apps are updated without being asked is under "Updates": Left for the
    // list of sections (the highlight is in Sources), down to Updates (past Windows
    // apps, which this TV does not offer), and in: its second row.
    s.press(Key::LeftArrow);
    for _ in 0..5 {
        s.press(Key::DownArrow);
    }
    s.press(Key::Return);
    s.press(Key::DownArrow);
    assert!(s.tv_on("Update apps automatically"));
    assert!(!s.saved().settings.auto_update);
    s.press(Key::Return);
    assert!(s.saved().settings.auto_update && s.store().get_auto_update());
    // (Switching that on looks for updates at once, and may ask about finishing them.)
    if s.store().get_gate() != 0 {
        s.store().invoke_gate_answer(false);
    }
    // Just below: how often to look while Crumpet Store stays open. OK goes round the choices.
    let every = s.store().get_check_every();
    s.press(Key::DownArrow);
    assert!(s.tv_on("Look for updates while Crumpet Store stays open"));
    s.press(Key::Return);
    assert_eq!(s.store().get_check_every(), (every + 1) % 4);
    // Under What is shown: whether to show what does not run here.
    s.tv_up_to("Also show apps that do not run on this device");
    assert!(!s.saved().settings.show_everything);
    s.press(Key::Return);
    assert!(s.saved().settings.show_everything && s.store().get_show_everything());
    // And below it the country for prices: Right is the next in the list (from the
    // system's own to the first by name), Left the one before.
    s.tv_down_to("Press Left or Right for another country");
    assert!(s.saved().settings.country.is_empty());
    s.press(Key::RightArrow);
    assert_eq!(s.saved().settings.country, "US");
    assert_eq!(s.store().get_country_name(), "United States");
    s.press(Key::LeftArrow);
    assert!(s.saved().settings.country.is_empty());
    // At the top is the language: OK steps to the next one in the list (from the
    // system's own to English by name, here).
    s.tv_up_to("Press OK for the next language");
    assert!(s.saved().settings.language.is_empty());
    s.press(Key::Return);
    assert_eq!(s.saved().settings.language, "en");
    assert_eq!(s.store().get_language_name(), "English");
    // The last of the sources.
    let last = s.store().get_sources().iter().last().unwrap().label;
    s.tv_down_to(&last);
    s.press(Key::Return);
    assert!(!s.store().get_sources().iter().last().unwrap().on);
    for _ in 0..60 {
        s.press(Key::UpArrow);
    }
    s.press(Key::RightArrow);
    s.press(Key::Return);
    assert_eq!(s.store().get_page(), 4);
}

#[test]
fn down_from_a_tab_goes_into_the_page_showing_and_only_ok_changes_page() {
    let s = start("linux-tv", Shell::Tv);
    // Home: up to search, up to the tabs, right to Library, then Down.
    s.press(Key::UpArrow);
    s.press(Key::UpArrow);
    s.press(Key::RightArrow);
    s.press(Key::DownArrow);
    assert_eq!(s.store().get_page(), 0, "Down from the Library tab does not open the Library");
    // It went to search, the first thing on Home; Down again is the apps.
    s.press(Key::DownArrow);
    s.press(Key::Return);
    assert!(s.store().get_details_open(), "and the apps are below that");
}

#[test]
fn a_tv_remote_enters_the_pin_digit_by_digit() {
    let s = start("linux-tv", Shell::Tv);
    s.store().invoke_set_pin();
    assert_eq!(s.store().get_gate(), 3);
    // The digits are a row: Right twice is 2, OK enters it; number keys work as well.
    let two = || {
        s.press(Key::Return);
    };
    s.press(Key::RightArrow);
    s.press(Key::RightArrow);
    for _ in 0..4 {
        two();
    }
    assert_eq!(s.store().get_gate(), 4, "2222 entered once");
    // A new question starts with the highlight back at the first digit.
    s.press(Key::RightArrow);
    s.press(Key::RightArrow);
    for _ in 0..4 {
        two();
    }
    assert!(s.store().get_has_pin() && s.store().get_gate() == 0);
    // Back steps away from a question without answering it.
    s.store().invoke_remove_pin();
    assert_eq!(s.store().get_gate(), 2);
    s.press(Key::Escape);
    assert!(s.store().get_gate() == 0 && s.store().get_has_pin());
}

#[test]
fn on_tv_typing_with_the_search_bar_highlighted_goes_straight_into_it() {
    let s = start("linux-tv", Shell::Tv);
    // Up from today's picks to search: highlighted, not yet typing.
    s.press(Key::UpArrow);
    assert!(!s.store().get_query().contains('x'));
    // A keyboard, or a remote's keys, types without OK.
    s.press("t");
    s.press("i");
    s.press("d");
    s.press("e");
    assert_eq!(s.store().get_query(), "tide", "the letters went into the box");
    // Keys that act are not taken into the box: an arrow still moves the highlight.
    s.press(Key::RightArrow);
    assert!(s.store().get_query() == "tide", "arrow keys are not typed");
    // OK still searches, as before.
    s.press(Key::Return);
    assert_eq!(s.store().get_page(), 1);
}

#[test]
fn on_a_tv_an_apps_page_at_its_source_opens_in_the_browser() {
    let s = start_with("linux-tv", Shell::Tv, Some(r#"{"settings":{"welcomed":true,"reduce_motion":true}}"#));
    s.app.open(&s.ui, "github:lumen-labs/lumen");
    // Under Safety, with what its source does to keep the person safe, is the way
    // to its page there; OK opens it.
    s.activate("Safety");
    s.tv_down_until("See it on GitHub  ↗");
    // Without Crumpet Browser on the TV it goes to whatever browser there is.
    s.press(Key::Return);
    assert_eq!(*s.opened.lock().unwrap(), [PathBuf::from("https://github.com/lumen-labs/lumen")]);
    assert!(s.web_opened.lock().unwrap().is_empty());
    // With Crumpet Browser there, that is what opens it: the browser a remote can work.
    let browser = s.dirs.applications.join("Crumpet-Browser-x86_64.AppImage");
    std::fs::create_dir_all(&s.dirs.applications).unwrap();
    std::fs::write(&browser, "").unwrap();
    s.press(Key::Return);
    let (program, args) = s.web_opened.lock().unwrap().last().cloned().expect("Crumpet Browser was started");
    assert_eq!((program, args.as_str()), (browser, "--url=https://github.com/lumen-labs/lumen"));
    assert_eq!(s.opened.lock().unwrap().len(), 1, "and not the other browser a second time");
}

/// On a TV a torrent's download shows on its page and as a row of the Library.
#[test]
fn a_torrent_download_shows_on_a_tv() {
    let s = start("linux-x64-arch", Shell::Tv);
    let hash = "00000000000000000000000000000000000000d9";
    s.app.open(&s.ui, &format!("torrent:{hash}"));
    assert!(!s.store().get_details_open() || s.store().get_details_error() != "", "not known until it is given");
    s.store().invoke_search(format!("magnet:?xt=urn:btih:{hash}&dn=Tv%20Pack").into());
    assert!(s.store().get_details_open(), "{}", s.store().get_toast());
    // What a torrent is, among what is known of it: that anyone can publish one,
    // that it is shared in public, and that what arrives is checked.
    let known: Vec<(String, String)> =
        s.store().get_glance_all().iter().map(|row| (row.title.to_string(), row.note.to_string())).collect();
    for wanted in [
        ("Not reviewed", "Anyone can publish a torrent"),
        ("Shared in public", "Others see your address"),
        ("Checked as it arrives", "Every piece is verified"),
    ] {
        assert!(known.iter().any(|(title, note)| (title.as_str(), note.as_str()) == wanted), "{wanted:?} in {known:?}");
    }
    s.store().invoke_install(0);
    if s.store().get_gate() != 0 {
        s.store().invoke_gate_answer(true);
    }
    assert_eq!(s.store().get_torrent_status(), "Downloading: 50%");
    assert!(s.store().get_torrent_detail().contains("People connected: 7"));
    // The Library has it in a row of downloads.
    let rows: Vec<(String, Vec<String>)> = s
        .store()
        .get_tv_library_rows()
        .iter()
        .map(|row| {
            (row.title.to_string(), row.apps.iter().map(|app| format!("{}: {}", app.name, app.summary)).collect())
        })
        .collect();
    let downloads = rows.iter().find(|(title, _)| title == "Downloads").expect("a row of downloads");
    assert_eq!(downloads.1, ["A torrent: Downloading: 50%"]);
}

#[test]
fn a_tv_library_has_a_row_for_what_the_store_is_doing() {
    let s = start("linux-x64-arch", Shell::Tv);
    let row = |s: &Session| -> Vec<(String, String)> {
        s.store()
            .get_tv_library_rows()
            .iter()
            .find(|section| section.title == "Activity")
            .map(|section| section.apps.iter().map(|card| (card.name.to_string(), card.summary.to_string())).collect())
            .unwrap_or_default()
    };
    assert!(row(&s).is_empty(), "no row while nothing is going on");
    // One is downloading and another waits behind it.
    s.app.hold_download(&s.ui, Some(("github:kestrel-sh/kestrel".into(), "Kestrel".into())));
    s.app.open(&s.ui, "github:tidewave/tidewave");
    s.app.install(&s.ui, 0);
    s.app.refresh(&s.ui);
    let doing = row(&s);
    assert_eq!(doing[0].0, "Kestrel");
    assert_eq!(doing[1], ("Tidewave".to_string(), "Waiting its turn".to_string()));
    // Finished: the row says how it ended.
    s.app.hold_download(&s.ui, None);
    s.app.refresh(&s.ui);
    let ended = row(&s);
    assert!(ended[0].0 == "Tidewave" && ended[0].1.contains("Installed to"), "{ended:?}");
}

#[test]
fn a_tv_can_reach_the_projects_own_page() {
    let s = start("linux-x64-arch", Shell::Tv);
    s.app.open(&s.ui, "flathub:io.quillpad.Quillpad");
    let links: Vec<String> = s.store().get_about_links().iter().map(|link| link.to_string()).collect();
    assert_eq!(links.first().map(String::as_str), Some("https://example.invalid/quillpad"), "{links:?}");
}

#[test]
fn a_tv_reaches_the_rest_of_an_apps_page_from_more() {
    let s = start_with("linux-tv", Shell::Tv, Some(r#"{"settings":{"welcomed":true,"reduce_motion":true}}"#));
    s.store().invoke_open("github:kestrel-sh/kestrel".into());
    // Under Safety, with the rest of what there is to know before trusting it.
    s.activate("Safety");
    s.tv_down_until("Is this the same app as another listing?");
    // Saying it is the same app as another listing: its name is typed on the
    // keyboard (here, put where the keyboard puts it), found, picked and sent.
    s.activate("Is this the same app as another listing?");
    assert!(s.store().get_same_open());
    s.store().set_same_query("player".into());
    s.store().invoke_same_search("player".into());
    assert!(s.store().get_same_found().row_count() > 0);
    s.press(Key::DownArrow);
    s.press(Key::Return);
    let picked = s.store().get_same_picked().id.to_string();
    assert!(!picked.is_empty() && s.has("Send"));
    // Sending asks GitHub's leave first; given (the demo's GitHub says yes), it goes.
    s.press(Key::Return);
    assert_eq!(s.store().get_same_state(), 1);
    assert!(s.has("Allow at GitHub"));
    s.press(Key::Return);
    assert_eq!(s.store().get_same_state(), 3, "{}", s.store().get_toast());
    assert_eq!(s.saved().settings.reported_same.len(), 1);
    s.press(Key::Return);
    assert!(!s.store().get_same_open(), "OK on Close goes back to the list");
    // What installing it will do is there to read, as the desk's "What will happen?".
    s.press(Key::DownArrow);
    s.press(Key::Return);
    assert!(s.has("What will happen?") && s.has("OK or Back to close."));
    assert!(s.has("2.  Check it against the SHA-256 published with the release"));
    s.press(Key::Return);
    // The technical details open to be read, and Back leaves each thing in turn.
    s.press(Key::DownArrow);
    s.press(Key::Return);
    assert!(s.has("Up and Down to read. OK or Back to close."));
    s.press(Key::Escape);
    assert!(s.has("Technical details") && s.store().get_details_open());
    s.press(Key::Escape);
    assert!(s.store().get_details_open(), "Back goes up to the tabs, not off the page");
}

#[test]
#[cfg(unix)]
fn a_tv_chooses_a_run_recipe_and_says_whether_it_worked() {
    let seed = r#"{"settings":{"welcomed":true},"library":[{"id":"github:winspect/winspect","name":"Winspect",
      "author":"winspect","summary":"","version":"v0.77","label":"Installer (.exe)","file":"WinspectSetup-0.77-x64.exe",
      "path":"{root}/Applications/Windows/github.com-winspect-winspect/run","store_managed":true,"installed_at":1700000000}]}"#;
    let s = start_with("linux-tv+windows", Shell::Tv, Some(seed));
    let folder = s.dirs.applications.join("Windows/github.com-winspect-winspect");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("run"), "#!/bin/sh\n").unwrap();
    std::fs::write(
        folder.join("recipe"),
        "# Written by Crumpet Store from the run recipe \"winspect\". Rewritten on every install.\n",
    )
    .unwrap();
    s.store().invoke_open("github:winspect/winspect".into());
    assert_eq!(s.store().get_vote_state(), 1);
    s.activate("Manage");
    s.press(Key::DownArrow);
    // First in the list: which recipe it is set up with, then whether it worked.
    assert!(s.has("Set up with: Winspect") && s.has("It worked") && s.has("It did not") && s.has("Keep this version"));
    s.press(Key::Return);
    assert!(s.store().get_recipes_open());
    assert!(s.has("○  Winspect on GE-Proton"), "the recipes are listed to choose from");
    s.press(Key::DownArrow);
    s.press(Key::Return);
    assert!(!s.store().get_recipes_open());
    assert_eq!(s.store().get_recipe_name(), "Winspect on GE-Proton");
    assert!(std::fs::read_to_string(folder.join("recipe")).unwrap().contains("GE-Proton"));
    // "It worked": leave is asked of GitHub, and given, the answer is sent.
    s.press(Key::DownArrow);
    s.press(Key::Return);
    assert_eq!(s.store().get_vote_state(), 2);
    assert!(s.has("Allow at GitHub"));
    s.press(Key::Return);
    assert_eq!(s.store().get_vote_state(), 4, "{}", s.store().get_toast());
    assert_eq!(s.saved().settings.recipe_votes.len(), 1);
    // Whether it updates by itself, from the same list: OK goes round the choices.
    assert!(s.has("Updates by itself"));
    s.click("Updates by itself");
    assert_eq!(s.store().get_app_auto_update(), 1);
    assert!(s.has("Always"));
    // And the version is kept from the same list.
    assert!(!s.store().get_held());
    s.click("Keep this version");
    assert!(s.store().get_held() && s.has("Get updates again"));
    assert!(!s.has("Updates by itself"), "one kept at its version updates in no way");
}

#[test]
fn a_tv_sorts_and_narrows_a_search_and_browses_one_source_with_tiles() {
    let s = start("linux-tv", Shell::Tv);
    let rows = |s: &Session| s.store().get_tv_rows().iter().collect::<Vec<_>>();
    let tiles = |s: &Session, title: &str| -> Vec<String> {
        let row = rows(s).into_iter().find(|row| row.title == title);
        row.map(|row| row.apps.iter().map(|card| card.id.to_string()).collect()).unwrap_or_default()
    };
    // The home page ends with the sources that can be browsed by themselves.
    let sources = tiles(&s, "Browse one source");
    assert!(sources.contains(&"browse:github".to_string()), "{sources:?}");
    s.store().invoke_search("player".into());
    // Under the likeliest results: tiles to sort by, for what is free, and per source.
    assert_eq!(rows(&s)[1].title, "Sort and narrow");
    let narrow = tiles(&s, "Sort and narrow");
    assert_eq!(narrow[..5], ["sort:0", "sort:1", "sort:2", "sort:3", "free:"]);
    assert!(narrow.contains(&"source:".to_string()) && narrow.contains(&"source:web".to_string()), "{narrow:?}");
    // Reached with the remote, and pressed like any tile.
    s.press(Key::DownArrow);
    s.press(Key::RightArrow);
    s.press(Key::Return);
    assert_eq!(s.store().get_result_order(), 1, "OK on the second tile sorts by popularity");
    assert!(!s.store().get_details_open());
    s.store().invoke_open("free:".into());
    assert!(s.store().get_free_only());
    s.store().invoke_open("free:".into());
    s.store().invoke_open("source:web".into());
    let shown: Vec<String> = rows(&s)[0].apps.iter().map(|card| card.id.to_string()).collect();
    assert!(!shown.is_empty() && shown.iter().all(|id| id.starts_with("web:")), "{shown:?}");
    // One source by itself, and back to all of them.
    s.store().invoke_open("browse:github".into());
    assert_eq!(s.store().get_pinned_source(), "GitHub");
    assert_eq!(tiles(&s, "Browse one source").first().map(String::as_str), Some("browse:"));
    s.store().invoke_open("browse:".into());
    assert_eq!(s.store().get_pinned_source(), "");
}

#[test]
fn a_tv_has_the_settings_the_other_layouts_have() {
    let s = start("linux-tv", Shell::Tv);
    s.store().set_page(3);
    // The look of things is under General, the first section: on a TV, how the
    // computer and phone layouts look, since a TV is always dark.
    s.press(Key::DownArrow);
    s.tv_down_to("Theme of the computer and phone layouts");
    // OK on the theme goes round its three choices.
    assert_eq!(s.store().get_theme_mode(), 0);
    s.press(Key::Return);
    assert_eq!(s.store().get_theme_mode(), 1);
    assert_eq!(s.saved().settings.theme, "light");
    s.press(Key::Return);
    s.press(Key::Return);
    assert_eq!(s.store().get_theme_mode(), 0);
    // Down in Storage: asking where each download goes is switched with OK.
    s.tv_down_to("Ask where to save each download");
    assert!(!s.store().get_ask_where());
    s.press(Key::Return);
    assert!(s.store().get_ask_where());
    // Back up in Sources, Torrents: the client goes round those there are, and each
    // brings its own rows.
    s.tv_up_to("Torrent client");
    let client = s.store().get_torrent_client();
    s.press(Key::Return);
    assert_ne!(s.store().get_torrent_client(), client);
    while s.store().get_torrent_client() != 2 {
        s.press(Key::Return);
    }
    assert!(s.has("Connect to qBittorrent") && s.has("Address of qBittorrent's web interface"));
    // Just above, the person's own sources: an address is typed on the keyboard, and
    // Back puts the keyboard away with nothing added.
    s.tv_up_to("Add this source");
    assert!(s.store().get_own_sources().row_count() == 0);
    s.press(Key::Return);
    assert_eq!(s.store().get_osk_target(), 5, "OK brings up the keyboard for it");
    assert!(s.has("What you have typed"));
    s.press(Key::Escape);
    assert_eq!(s.store().get_osk_target(), 0);
    assert!(s.store().get_own_sources().row_count() == 0);
    // The last of the torrent rows: the Internet Archive.
    s.tv_down_to("Search the Internet Archive");
    let unstated = s.store().get_archive_unstated();
    let archive = s.store().get_archive_search();
    s.press(Key::Return);
    assert!(s.store().get_archive_unstated() != unstated || s.store().get_archive_search() != archive);
}

/// Back goes up one level at a time: from a setting to the list of sections, and only
/// from there to Home. On an app's page, Left stops at the first button; Back leaves.
#[test]
fn on_a_tv_back_goes_up_one_level_and_left_does_not_leave_a_page() {
    let s = start_with("linux-tv", Shell::Tv, Some(r#"{"settings":{"welcomed":true,"reduce_motion":true}}"#));
    // Up past today's picks first.
    s.press(Key::UpArrow);
    s.press(Key::UpArrow);
    s.press(Key::UpArrow);
    for _ in 0..3 {
        s.press(Key::RightArrow);
    }
    s.press(Key::Return);
    assert_eq!(s.store().get_page(), 3);
    s.press(Key::Return);
    s.press(Key::DownArrow);
    s.press(Key::DownArrow);
    s.press(Key::Back);
    assert_eq!(s.store().get_page(), 3, "Back from a setting stays in Settings");
    // On the list of sections, on the first: OK goes back into it, on its first row.
    s.press(Key::Return);
    assert!(s.tv_on("Press OK for the next language"), "back in the section, on its first row");
    s.press(Key::Back);
    s.press(Key::Back);
    assert_eq!(s.store().get_page(), 0, "and from the list of sections, Home");

    s.app.open(&s.ui, "github:tidewave/tidewave");
    for _ in 0..4 {
        s.press(Key::LeftArrow);
    }
    assert!(s.store().get_details_open(), "Left does not leave the page");
    s.press(Key::Back);
    assert!(!s.store().get_details_open(), "Back does");
}

/// Signing out on a TV takes two presses of OK: the first only asks, as the row says.
/// Moving away, it asks nothing more.
#[test]
fn on_a_tv_signing_out_takes_a_second_ok() {
    let seed = r#"{"settings":{"welcomed":true,"reduce_motion":true,"github_token":"a-token"}}"#;
    let s = start_with("linux-tv", Shell::Tv, Some(seed));
    // Up past today's picks first.
    s.press(Key::UpArrow);
    s.press(Key::UpArrow);
    s.press(Key::UpArrow);
    for _ in 0..3 {
        s.press(Key::RightArrow);
    }
    s.press(Key::Return);
    // Into a section, Left to the list of them, down to the fifth, Accounts: GitHub
    // first.
    s.press(Key::Return);
    s.press(Key::LeftArrow);
    for _ in 0..4 {
        s.press(Key::DownArrow);
    }
    s.press(Key::Return);
    assert!(s.tv_on("Signed in to GitHub"));
    assert!(s.store().get_has_token());
    s.press(Key::Return);
    assert!(s.store().get_has_token(), "one OK only asks");
    let row = s.labelled("Signed in to GitHub").into_iter().next().expect("the GitHub row");
    assert_eq!(row.accessible_value().as_deref(), Some("Press OK again"), "and its row says so");
    // Moved away and back: asked nothing.
    s.press(Key::UpArrow);
    s.press(Key::DownArrow);
    s.press(Key::Return);
    assert!(s.store().get_has_token(), "moving away undid the asking");
    s.press(Key::Return);
    assert!(!s.store().get_has_token(), "the second OK signs out");
}

/// What is typed on a phone takes the place of what had been typed with the remote,
/// in whatever the keyboard was typing into, and the highlight goes to the key that
/// finishes.
#[test]
fn what_a_phone_types_lands_where_the_keyboard_was_typing() {
    let s = start("linux-tv", Shell::Tv);
    let store = s.store();
    // A setting (an address), typed partly with the remote first.
    store.set_osk_target(5);
    store.set_tv_typed("htt".into());
    s.app.typed_on_phone(&s.ui, "  http://nas.local:9696  ");
    assert_eq!(store.get_tv_typed(), "http://nas.local:9696");
    let at = store.get_osk_at() as usize;
    assert!(store.get_osk_keys().row_data(at).unwrap().go, "the highlight is on the key that finishes");
    assert!(store.get_toast().contains("phone"), "{}", store.get_toast());
    // A review's words, held to the ratings service's limit.
    store.set_osk_target(2);
    s.app.typed_on_phone(&s.ui, &"word ".repeat(2000));
    assert_eq!(store.get_review_text().chars().count(), crumpet_fetch::reviewing::TEXT_LIMIT);
    // The search.
    store.set_osk_target(0);
    s.app.typed_on_phone(&s.ui, "firefox");
    assert_eq!(store.get_query(), "firefox");
    // The keyboard coming up offers no code by itself: that is asked for.
    store.invoke_osk_open();
    assert_eq!(store.get_handoff_address(), "");
}

/// The TV's keyboard: letters as on a keyboard at a desk, shift and delete at the
/// ends of the last row of letters, and one row under them of the same few keys. A
/// review's words get a key for a new line. Typing on a phone is the last key, and
/// nothing answers on the network until it is pressed; a secret is given no such key.
#[test]
fn a_tvs_keyboard_lies_as_a_desks_does_and_a_phone_types_only_when_asked() {
    let s = start("linux-tv", Shell::Tv);
    let store = s.store();
    let keys = |store: &Store| -> Vec<crumpet_store::OskKey> { store.get_osk_keys().iter().collect() };
    let labels = |store: &Store| -> Vec<String> { keys(store).iter().map(|key| key.label.to_string()).collect() };
    // A review's words.
    store.set_osk_target(2);
    store.invoke_osk_open();
    let said = labels(&store);
    assert_eq!(said[..10].join(""), "qwertyuiop");
    assert_eq!(said[10..19].join(""), "asdfghjkl");
    assert_eq!((said[19].as_str(), said[29].as_str()), ("shift", "delete"), "{said:?}");
    assert_eq!(said[30..34], ["123", "space", "New line", "done"], "{said:?}");
    assert_eq!(store.get_osk_rows(), 4, "the way to a phone is in the strip under the keys");
    let last = keys(&store).len() - 1;
    assert!(keys(&store)[last].phone && said[last].starts_with("Write it on your phone"));
    // A new line is typed as one.
    store.set_review_text("One".into());
    assert!(!store.invoke_osk_tap(32));
    store.invoke_osk_type("T".into());
    assert_eq!(store.get_review_text(), "One\nT");
    // Asked for, the phone's page is offered; put away again, it is gone.
    assert_eq!(store.get_handoff_address(), "");
    assert!(!store.invoke_osk_tap(last as i32));
    assert_ne!(store.get_handoff_address(), "");
    store.invoke_osk_phone_stop();
    assert_eq!(store.get_handoff_address(), "");
    // A search is one line: no key for another.
    store.set_osk_target(0);
    store.invoke_osk_open();
    assert!(!labels(&store).iter().any(|label| label == "New line"));
    assert_eq!(labels(&store)[30..33], ["123", "space", "search"]);
    // A secret is never typed on a phone: its keyboard has no such key.
    store.set_osk_target(5);
    store.set_osk_secret(true);
    store.invoke_osk_open();
    assert!(!keys(&store).iter().any(|key| key.phone));
}

/// The button a review is sent with says what it does: Crumpet Store posts to the
/// open service itself; a store that takes a review only in its own box is opened,
/// and the button says that, not "post".
#[test]
fn the_button_for_a_review_says_whether_it_posts_or_opens_the_stores_page() {
    use crumpet_fetch::reviewing::{open_place, Place};
    let s = start("linux-tv", Shell::Tv);
    s.app.open(&s.ui, "github:tidewave/tidewave");
    s.app.offer_review_at(&s.ui, vec![open_place("org.example.Tidewave")]);
    assert_eq!(s.store().get_review_button(), "Post to Linux app stores");
    let steam = Place {
        id: "steam".into(),
        name: "Steam".into(),
        from_here: false,
        target: "https://store.steampowered.com/app/1/".into(),
        note: "Opens Steam's page with your words copied, ready to paste.".into(),
        key: "1".into(),
        account: false,
    };
    // (On a TV a store's own page cannot post for the person: its window is not
    // one a remote can work.)
    s.app.offer_review_at(&s.ui, vec![steam]);
    assert_eq!(s.store().get_review_button(), "Open Steam to post");
    assert!(s.store().get_review_copies() && !s.store().get_review_from_here());
}

/// On a TV, the Library's Favourites row starts with a tile that installs them all,
/// while some are not here yet.
#[test]
fn a_tv_installs_its_favourites_from_a_tile() {
    let s = start("linux-tv", Shell::Tv);
    s.app.open(&s.ui, "github:tidewave/tidewave");
    s.store().invoke_toggle_favourite();
    let favourites = |s: &Session| -> Vec<String> {
        let rows = s.store().get_tv_library_rows();
        let row = rows.iter().find(|row| row.title == "Favourites").expect("the row");
        row.apps.iter().map(|card| card.id.to_string()).collect()
    };
    let ids = favourites(&s);
    assert_eq!(ids.first().map(String::as_str), Some("install:favourites"), "{ids:?}");
    assert!(ids.contains(&"github:tidewave/tidewave".to_string()));
    s.store().invoke_open("install:favourites".into());
    let toast = s.store().get_toast().to_string();
    assert!(
        toast.starts_with("Installing 1 app") || toast.starts_with("None of them") || toast.contains("Open these"),
        "{toast}"
    );
}

/// A secret typed on the TV (qBittorrent's password, an indexer's key) is never offered
/// to a phone to type: the phone's page is plain http on the home network.
#[test]
fn a_secret_is_never_typed_on_a_phone() {
    let s = start_with("linux-tv", Shell::Tv, Some(r#"{"settings":{"welcomed":true,"reduce_motion":true}}"#));
    s.store().invoke_set_torrent_client(2);
    // Up past today's picks first.
    s.press(Key::UpArrow);
    s.press(Key::UpArrow);
    s.press(Key::UpArrow);
    for _ in 0..3 {
        s.press(Key::RightArrow);
    }
    s.press(Key::Return);
    assert_eq!(s.store().get_page(), 3);
    // An address may be typed on a phone.
    s.tv_down_to("Address of qBittorrent's web interface");
    s.press(Key::Return);
    assert!(!s.store().get_osk_secret() && s.app.phone_may_type(&s.ui));
    s.press(Key::Escape);
    // The password may not, and what a phone sent anyway goes nowhere.
    s.tv_down_to("Password to sign in to qBittorrent with");
    s.press(Key::Return);
    assert!(s.store().get_osk_secret(), "the password row marks what is typed as a secret");
    assert!(!s.app.phone_may_type(&s.ui));
    s.app.typed_on_phone(&s.ui, "hunter2");
    assert_eq!(s.store().get_tv_typed(), "");
}

#[test]
fn a_tv_games_page_has_a_row_of_achievements_to_move_along() {
    use crumpet_fetch::achievements::Achievement;
    let s = start_with("linux-tv", Shell::Tv, Some(r#"{"settings":{"welcomed":true,"reduce_motion":true}}"#));
    s.app.open(&s.ui, "steam:620");
    let one = |name: &str, earned: Option<u64>, hidden: bool| Achievement {
        name: name.into(),
        about: format!("About {name}"),
        earned,
        percent: Some(50.0),
        hidden,
    };
    s.app.show_achievements(
        &s.ui,
        &[one("First", Some(0), false), one("Second", None, false), one("Third", None, false)],
    );
    let (first, second, third) = (
        "First. About First. Earned. 50% of players have it",
        "Second. About Second. Not earned yet. 50% of players have it",
        "Third. About Third. Not earned yet. 50% of players have it",
    );
    // Under their tab; Right moves along the row and stops at its end.
    s.activate("Achievements");
    s.press(Key::DownArrow);
    assert!(s.tv_on(first));
    s.press(Key::RightArrow);
    assert!(s.tv_on(second));
    for _ in 0..3 {
        s.press(Key::RightArrow);
    }
    assert!(s.tv_on(third), "the last stays highlighted");
    // Up goes to the tabs, and Down comes back to it.
    s.press(Key::UpArrow);
    assert!(!s.tv_on(third));
    s.press(Key::DownArrow);
    assert!(s.tv_on(third));
    // Only hidden ones not yet earned: said, with no row for the remote to rest on.
    s.app.show_achievements(&s.ui, &[one("Secret", None, true)]);
    assert!(
        s.store().get_achievements_hidden() != ""
            && !s.has("Secret. About Secret. Not earned yet. 50% of players have it")
    );
    s.press(Key::RightArrow);
    s.press(Key::UpArrow);
    s.press(Key::DownArrow);
    assert!(s.store().get_details_open());
}

/// A TV recommends only what belongs on a TV; a search there still finds the rest,
/// each saying what kind of device it was made for.
#[test]
fn a_tv_recommends_what_belongs_on_a_tv_and_finds_the_rest() {
    let s = start("linux-tv", Shell::Tv);
    for row in s.store().get_tv_rows().iter() {
        for card in row.apps.iter() {
            assert!(!card.alert.starts_with("For "), "{}: {} ({})", row.title, card.name, card.alert);
        }
    }
    s.store().invoke_search("lumen".into());
    let lumen = s.store().get_results().iter().find(|card| card.id == "github:lumen-labs/lumen").expect("found");
    assert_eq!(lumen.alert, "For desktop");
    // Not on a desktop, where all of them are for one.
    let desk = start("linux-x64-debian", Shell::Desktop);
    desk.store().invoke_search("lumen".into());
    assert!(desk.store().get_results().iter().all(|card| card.alert != "For desktop"));
}

/// A TV's Library has the buttons a desk's has, in two lines the remote meets in the
/// order they are read: the system's own, then "Update all" and the apps'. While
/// something is being updated they stay where they are, and do nothing.
#[test]
fn the_tv_library_has_the_systems_buttons_and_the_apps_on_lines_of_their_own() {
    let platform = crumpet_fetch::platform::Platform::preset("linux-x64-fedora").unwrap();
    let host = std::sync::Arc::new(crumpet_fetch_install::os::demo_host(&platform).file("/run/reboot-required", ""));
    let seed = Some(r#"{"settings":{"welcomed":true}}"#);
    let s = start_on("linux-x64-fedora", Shell::Tv, seed, Some(host.clone()));
    s.app.check_system(&s.ui, false);
    // From today's picks: Up to search, Up to the tabs, Right to Library, OK.
    for key in [Key::UpArrow, Key::UpArrow, Key::RightArrow, Key::Return] {
        s.press(key);
    }
    assert_eq!(s.store().get_page(), 2);
    for button in ["Update system", "Update firmware", "Restart now", "Update all", "Check again"] {
        assert!(s.has(button), "{button}");
    }
    // The system's line first, left to right; then the line under it; then the apps.
    assert!(s.tv_on("Update system"));
    s.press(Key::RightArrow);
    assert!(s.tv_on("Update firmware"));
    s.press(Key::RightArrow);
    assert!(s.tv_on("Restart now"));
    s.press(Key::DownArrow);
    assert!(s.tv_on("Update all"));
    s.press(Key::UpArrow);
    assert!(s.tv_on("Update system"));
    // While something is being installed nothing more is started, and nothing moves.
    s.store().set_system_state(4);
    assert!(s.has("Update system") && s.has("Update all"), "the buttons stay");
    s.press(Key::Return);
    s.press(Key::DownArrow);
    assert!(s.tv_on("Update all"));
    s.press(Key::Return);
    assert!(host.streamed.lock().unwrap().is_empty(), "nothing was run");
    // Back to waiting: OK on "Update system" asks the system's tools.
    s.store().set_system_state(3);
    s.press(Key::UpArrow);
    s.press(Key::Return);
    assert!(!host.streamed.lock().unwrap().is_empty(), "the system's update was started");
}

/// A TV's tiles of the sources to browse say what each is and what it does for the
/// person, as a desk's panel of them does; and the pages are not made again for
/// nothing.
#[test]
fn a_source_to_browse_says_what_it_is_and_rows_that_did_not_change_are_kept() {
    let s = start("linux-x64-fedora", Shell::Tv);
    let rows = s.store().get_tv_rows();
    let browse = rows.iter().find(|row| row.look == 11).expect("the row of sources");
    let tiles = s.store().get_browse_tiles();
    assert_eq!(tiles.row_count(), browse.apps.row_count(), "one of each, in step");
    for (card, tile) in browse.apps.iter().zip(tiles.iter()) {
        assert_eq!(card.name, tile.name);
        assert!(!tile.about.is_empty() && !tile.status.is_empty(), "{}", tile.name);
    }
    let github = tiles.iter().find(|tile| tile.name == "GitHub").expect("GitHub");
    assert_eq!(github.about, "Open-source projects, from their makers' release pages");
    // Made again with nothing different, the rows are the ones that were there: the
    // list itself, and each row's own list of cards.
    let first = rows.row_data(1).unwrap().apps;
    s.app.refresh(&s.ui);
    assert!(s.store().get_tv_rows() == rows, "the same list");
    assert!(s.store().get_tv_rows().row_data(1).unwrap().apps == first, "and the same cards in it");
    // The desk's panel says the same of it. (Last: pictures are kept per thread, at
    // the size of the layout that asked last.)
    let desk = start("linux-x64-fedora", Shell::Desktop);
    let panel = desk.store().get_home_sources().iter().find(|tile| tile.name == "GitHub").unwrap();
    assert_eq!((panel.about, panel.status), (github.about.clone(), github.status.clone()));
}

#[test]
fn a_tv_has_what_the_desk_has_the_welcome_the_comparison_and_the_rest() {
    // The first start says what Crumpet Store is, once; OK has read it.
    let s = start_with("linux-tv", Shell::Tv, None);
    assert!(s.store().get_show_welcome() && s.has("Welcome to Crumpet Store") && s.has("Got it"));
    s.press(Key::DownArrow);
    assert!(s.store().get_show_welcome(), "nothing behind it is moved about meanwhile");
    s.press(Key::Return);
    assert!(!s.store().get_show_welcome() && !s.has("Welcome to Crumpet Store"));
    assert!(s.saved().settings.welcomed);
    // A made-up catalog says so on a TV too.
    assert!(s.has("Demo catalog"));

    // Apps that do the same job, side by side, under Safety. (Without motion: the
    // page is where it is going at once, as the test's clock stands still.)
    let s = start_with("linux-x64-arch", Shell::Tv, Some(r#"{"settings":{"welcomed":true,"reduce_motion":true}}"#));
    s.app.open(&s.ui, "flathub:io.quillpad.Quillpad");
    s.activate("Safety");
    s.tv_down_until("Compare side by side");
    s.activate("Compare side by side");
    for said in ["Rating", "Licence", "Security", "Used by", "Reviewed by Flathub, Sandboxed", "8.3k installs a month"]
    {
        assert!(s.has(said), "the comparison does not say {said}");
    }
    s.press(Key::Escape);
    assert!(s.has("Compare side by side") && !s.has("Used by"), "Back closes the table, not the list");

    // What was searched for lately is a row of Home, to search again with one press.
    let s = start("linux-tv", Shell::Tv);
    s.app.search(&s.ui, "kestrel");
    s.app.leave_search(&s.ui);
    let recent = s.store().get_tv_rows().iter().find(|row| row.title == "Recent searches").expect("no such row");
    let again: Vec<String> = recent.apps.iter().map(|card| card.name.to_string()).collect();
    assert_eq!(again, ["kestrel"]);
    s.store().invoke_open("recent:kestrel".into());
    assert_eq!(s.store().get_query(), "kestrel");
    assert!(s.store().get_tv_rows().iter().any(|row| row.title.starts_with("Top results")));

    // Settings says what leaves the device, occasion by occasion.
    let s = start("linux-tv", Shell::Tv);
    s.store().set_page(3);
    s.press(Key::DownArrow);
    s.tv_down_to("Ratings and reviews");
    // (The list shares the screen with what is said of the highlighted setting, so
    // its lines wrap: the last occasions come into view a row or two further down.)
    for _ in 0..2 {
        s.press(Key::DownArrow);
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(400));
    }
    let said = |text: &str| s.has(text) || s.has(&format!("{text}: Only the store signed in to"));
    assert!(said("Signing in"), "what leaves the device is not said by occasion");
}

/// Beside an app's main button a TV shows the three things most worth knowing and
/// how many there are in all; OK on them lists every one. What an install is doing
/// can be read while it goes, and a source's figures are its own.
#[test]
fn a_tv_lists_all_that_is_known_of_an_app_and_shows_what_an_install_is_doing() {
    let s = start_with("linux-tv", Shell::Tv, Some(r#"{"settings":{"welcomed":true,"reduce_motion":true}}"#));
    s.app.open(&s.ui, "github:tidewave/tidewave");
    let store = s.store();
    assert_eq!(store.get_glance().row_count(), 3, "three beside the button");
    let all = store.get_glance_all();
    assert!(all.row_count() > 3, "and the rest one press away");
    // A warning is never left out for something good: none of the three is a tick
    // while a warning waits in the list.
    let marks: Vec<i32> = all.iter().map(|check| check.mark).collect();
    let warnings = marks.iter().filter(|mark| **mark == 2 || **mark == 3).count();
    assert!(marks.iter().take(warnings.min(3)).all(|mark| *mark == 2 || *mark == 3), "{marks:?}");
    // Every one has a few words under it that fit beside the button.
    assert!(all.iter().all(|check| check.note.chars().count() <= 40), "short lines");
    assert!(s.has(&format!("All {} things about it", all.row_count())));
    // Right from the last button is the column; OK lists them all; Back closes.
    for _ in 0..3 {
        s.press(Key::RightArrow);
    }
    s.press(Key::Return);
    assert!(s.has("Everything about Tidewave"));
    s.press(Key::Escape);
    assert!(!s.has("Everything about Tidewave") && store.get_details_open());
    // A project's figures are its stars and its downloads, not a rating made up.
    let app = store.get_app();
    assert!(app.fig1_note.contains("GitHub") && !app.fig1.contains('★'), "{} {}", app.fig1, app.fig1_note);
    // While it installs, the progress says so and opens the log.
    store.set_install_state(1);
    store.set_install_progress(0.4);
    store.set_install_live("Fetching the file".into());
    assert!(s.has("Downloading  ·  40%") && s.has("Pause") && s.has("Cancel"));
    // (Left off the column, then Left from Pause to the progress.)
    s.press(Key::LeftArrow);
    s.press(Key::LeftArrow);
    s.press(Key::Return);
    assert!(s.has("Installing Tidewave") && s.has("Save to a file"));
    s.press(Key::Escape);
    // Paused, it can be carried on with; failed, the log is still to be had.
    store.set_install_state(4);
    assert!(s.has("Paused  ·  40%") && s.has("Resume"));
    store.set_install_state(3);
    store.set_install_message("It could not be fetched.".into());
    store.set_install_log("Fetching the file".into());
    assert!(s.has("Try again") && s.has("See the log"));
    // No tab is called "This app": what is not installed has nothing to manage.
    assert!(!s.has("This app") && !s.has("Manage"));
}

#[test]
fn a_tv_shows_what_is_under_each_tab_of_an_apps_page() {
    let s = start_with("linux-tv", Shell::Tv, Some(r#"{"settings":{"welcomed":true,"reduce_motion":true}}"#));
    s.app.open(&s.ui, "github:tidewave/tidewave");
    let store = s.store();
    // Overview says what it is in its makers' words, under that name.
    s.press(Key::DownArrow);
    assert!(s.has("What it is"));
    // Safety: what is known of it as a list, warnings first, beside what an
    // install will do; OK on one tells it in full, and Back closes that.
    while !s.has("What is known about it") {
        s.press(Key::RightArrow);
    }
    assert!(s.has("What will happen when you install"));
    let all = store.get_glance_all();
    let first = all.row_data(0).unwrap();
    assert!(first.mark == 2 || first.mark == 3, "a warning first: {}", first.title);
    s.press(Key::DownArrow);
    s.press(Key::Return);
    assert!(s.has("OK or Back to close.") && s.has(&format!("About {}", store.get_app().name)));
    s.press(Key::Escape);
    assert!(s.has("What is known about it") && store.get_details_open());
    s.press(Key::Escape);

    // What is sold to add to it has a tab of its own, with how many there are;
    // OK on a card is that add-on's page.
    let card = |name: &str, price: &str| AppCard {
        id: "github:kestrel-sh/kestrel".into(),
        name: name.into(),
        price: price.into(),
        ..Default::default()
    };
    store.set_add_ons(slint::ModelRc::new(slint::VecModel::from(vec![
        card("Expansion", "$9.99"),
        card("Soundtrack", "Free"),
    ])));
    assert!(s.has("Add-ons") && !s.has("Soundtrack"));
    while !s.has("Soundtrack") {
        s.press(Key::LeftArrow);
        if s.has("What it is") {
            s.press(Key::RightArrow);
        }
    }
    assert!(s.has("Expansion") && s.has("$9.99"));
    s.press(Key::DownArrow);
    s.press(Key::RightArrow);
    s.press(Key::Return);
    assert_eq!(store.get_app().id, "github:kestrel-sh/kestrel", "the add-on's own page");
    s.press(Key::Escape);
    s.app.open(&s.ui, "github:tidewave/tidewave");

    // What its makers posted is under News: a card each, saying what sort of post
    // it is and what it carries; OK opens it to read, with the way to the whole.
    let post = |kind: i32, title: &str, attached: &str| crumpet_store::NewsRow {
        kind,
        title: title.into(),
        text: "Words of the post.".into(),
        link: "https://example.org/post".into(),
        attached: attached.into(),
        ..Default::default()
    };
    store.set_news(slint::ModelRc::new(slint::VecModel::from(vec![
        post(0, "Version 3.5.0", ""),
        post(1, "A word from us", "video"),
    ])));
    s.press(Key::DownArrow);
    while !s.has("A word from us") {
        s.press(Key::RightArrow);
    }
    assert!(s.has("New version") && s.has("Announcement"));
    s.press(Key::DownArrow);
    s.press(Key::RightArrow);
    s.press(Key::Return);
    assert!(s.has("Read it there  ↗") || s.has("Watch and read it there  ↗"));
    s.press(Key::Return);
    // (With no Crumpet Browser on the device, the system's own opener is asked.)
    assert_eq!(s.opened.lock().unwrap().last(), Some(&PathBuf::from("https://example.org/post")));
    s.press(Key::Escape);
    assert!(!s.has("Read it there  ↗") && s.has("A word from us"));
    s.press(Key::Escape);

    // Reviews: each store that has them is a row in its own terms. Steam asks
    // whether people recommend a game, so its figure is a share and each review
    // carries its verdict; and going down the list asks for more.
    let row = |id: &str, name: &str, figure: &str, percent: bool, on: bool| crumpet_store::ReviewStore {
        id: id.into(),
        name: name.into(),
        figure: figure.into(),
        note: "recommend it".into(),
        percent,
        on,
        hue: 0,
    };
    store.set_review_stores(slint::ModelRc::new(slint::VecModel::from(vec![
        row("steam:1", "Steam", "94%", true, true),
        row("gog:1", "GOG", "★ 4.3", false, false),
    ])));
    store.set_review_word("Very positive".into());
    store.set_review_share(0.94);
    store.set_review_yes("960k recommend it".into());
    let said = |verdict: i32, n: usize| crumpet_store::ReviewRow {
        verdict,
        title: if verdict == 1 { "Recommended".into() } else { "Not recommended".into() },
        text: format!("What number {n} thought.").into(),
        ..Default::default()
    };
    store.set_reviews(slint::ModelRc::new(slint::VecModel::from(
        (0..6).map(|n| said(1 + (n % 2) as i32, n)).collect::<Vec<_>>(),
    )));
    while !s.has("Very positive") {
        s.press(Key::LeftArrow);
    }
    assert!(s.has("94%") && s.has("★ 4.3") && s.has("960k recommend it"));
    assert!(s.has("Recommended") && s.has("Not recommended") && !s.has("★★★★★"));
    assert!(!s.has("More reviews"), "they carry on by themselves");
    s.press(Key::DownArrow);
    s.press(Key::Return);
    assert!(s.has("What number 0 thought."), "OK reads the one the remote is on");
    s.press(Key::Escape);
    // Left is the stores; OK on another asks for that store's reviews.
    s.press(Key::LeftArrow);
    s.press(Key::DownArrow);
    s.press(Key::Return);
    assert!(store.get_review_stores().row_data(1).unwrap().on, "GOG is the one chosen");
}

/// A TV's settings say what the highlighted one is and does, beside the list, in the
/// words the desk has under the same setting: both read them from one place.
#[test]
fn a_tvs_settings_say_what_the_highlighted_one_does() {
    let s = start("linux-tv", Shell::Tv);
    s.store().set_page(3);
    s.press(Key::DownArrow);
    s.tv_down_to("Reduce motion");
    let motion = "Reduce motion: pages and buttons change at once instead of moving.";
    assert!(s.has(motion), "nothing is said of the highlighted setting");
    // It follows the highlight.
    s.tv_down_to("Ratings and reviews");
    assert!(!s.has(motion));
    assert!(s.has(
        "They come from the service the GNOME and KDE app stores use (odrs.gnome.org). Star ratings arrive as one \
         file a day for every app. Written reviews are asked for when you open the page of an app that has them, \
         which tells that service which app it was. Nothing that identifies you is sent."
    ));
}

#[test]
fn a_game_is_driven_the_same_from_whichever_shop_it_comes() {
    use crumpet_fetch::model::AppSummary;
    let s = start("linux-x64-arch", Shell::Tv);
    let mut steam = AppSummary::new(AppId::parse("steam:770011").unwrap(), "Harbour Lights");
    let gog = AppSummary::new(AppId::parse("gog:770012").unwrap(), "Harbour Lights");
    // GOG says nothing of controllers: by itself its copy reads as made for a desk.
    assert_eq!(s.app.card(&gog).fit, 3);
    // Steam says a controller drives it, and the two are known to be one game: the
    // copy from GOG is marked workable on a TV as the one from Steam is, on its tile
    // and so on its page, whose tag and check are the card's.
    steam.controls.gamepad = true;
    crumpet_fetch::merge::remember([&steam, &gog]);
    assert_eq!((s.app.card(&steam).fit, s.app.card(&gog).fit), (2, 2));
    // What the store itself warns of is told by what it is about, not "Worth knowing".
    s.click("Tidewave");
    s.store().set_warning("This is a pre-release. It may be unfinished or unstable.".into());
    s.app.show_glance(&s.store());
    let titles: Vec<String> = s.store().get_glance_all().iter().map(|check| check.title.to_string()).collect();
    assert!(titles.iter().any(|title| title == "Pre-release version"), "{titles:?}");
    assert!(!titles.iter().any(|title| title == "Worth knowing"), "{titles:?}");
}
