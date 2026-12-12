//! An app's page, and installing from it.

use super::*;

#[test]
fn install_an_appimage_end_to_end() {
    let s = start("linux-x64-fedora", Shell::Desktop);
    s.click("Tidewave");
    assert!(s.store().get_details_open());
    assert!(!s.store().get_details_loading());
    assert_eq!(s.option_labels(), ["RPM package · x86_64", "AppImage · x86_64", "Portable archive · x86_64"]);
    assert_eq!(s.store().get_hidden().row_count(), 13);
    assert_eq!(s.store().get_installed_version(), "");

    // The page leads with the best file; the others are one press away.
    assert!(!s.has("Install AppImage · x86_64"));
    s.click("Files and versions");
    s.click("Install AppImage · x86_64");
    assert_eq!(s.store().get_install_state(), 2, "{}", s.store().get_install_message());
    assert!(s.store().get_install_message().starts_with("Checksum verified."));
    let file = s.dirs.applications.join("Tidewave-3.4.0-x86_64.AppImage");
    assert!(file.is_file(), "the AppImage is in the Applications folder");
    assert!(s.opened.lock().unwrap().is_empty(), "an AppImage needs no system installer");
    assert_eq!(s.store().get_toast(), "Tidewave is in your library");
    assert_eq!(s.store().get_installed_version(), "v3.4.0");

    // It is in the library, on screen and on disk.
    let saved = s.saved();
    assert_eq!(saved.library.len(), 1);
    assert_eq!(saved.library[0].id, "github:tidewave/tidewave");
    assert_eq!(saved.library[0].name, "Tidewave");
    assert_eq!(saved.library[0].version, "v3.4.0");
    assert!(saved.library[0].store_managed);
    // And in the desktop's app menu, pointing at the file.
    let entry = s.dirs.menu.join("crumpet-github-tidewave-tidewave.desktop");
    let text = std::fs::read_to_string(&entry).expect("a menu entry was written");
    assert!(text.contains("Name=Tidewave\n") && text.contains("Tidewave-3.4.0-x86_64.AppImage"), "{text}");
    assert!(s.store().get_install_message().ends_with("It is in your app menu."));

    // The button that installed it now opens it, as in any store.
    assert!(s.store().get_can_open());
    s.click("Open Tidewave");
    assert_eq!(s.opened.lock().unwrap().last(), Some(&file), "the AppImage itself is started");
    assert_eq!(s.store().get_toast(), "Opening Tidewave…");

    // Back on Discover the tile now says so.
    s.click("Back");
    assert!(!s.store().get_details_open());
    let media = s.store().get_sections().row_data(0).unwrap();
    assert!(media.apps.row_data(0).unwrap().installed);

    // Remove it again from the library page: asks first, then deletes the file.
    s.click("Library");
    assert_eq!(s.store().get_page(), 2);
    s.click("Remove Tidewave");
    assert!(file.is_file(), "one click only asks for confirmation");
    s.click("Confirm removing Tidewave");
    assert!(!file.exists(), "the store deletes the AppImage it placed");
    assert!(!entry.exists(), "and takes it out of the app menu");
    assert!(s.saved().shared.library.is_empty());
    assert_eq!(s.store().get_toast(), "Tidewave uninstalled");
    assert!(s.has("Browse apps"), "the empty library offers a way forward");
}

#[test]
fn each_device_is_offered_its_own_file_first() {
    let cases = [
        ("windows-x64", "Installer (.msi) · x86_64"),
        ("windows-arm64", "Installer (.msi) · arm64"),
        ("macos-arm64", "Disk image (.dmg) · universal"),
        ("linux-x64-debian", "Debian package · x86_64"),
        ("linux-x64-arch", "AppImage · x86_64"),
        ("android-arm64", "APK · arm64"),
        ("ios", "iOS app (.ipa)"),
    ];
    for (preset, expected) in cases {
        let s = start(preset, Shell::Desktop);
        s.app.open(&s.ui, "github:tidewave/tidewave");
        assert_eq!(s.option_labels()[0], expected, "{preset}");
    }
    let tv = start("android-tv", Shell::Tv);
    tv.app.open(&tv.ui, "github:tidewave/tidewave");
    assert_eq!(tv.option_labels()[0], "APK · arm64 · TV");
}

#[test]
fn app_without_a_build_for_this_machine_says_so() {
    let s = start("linux-x64-debian", Shell::Desktop);
    s.app.open(&s.ui, "github:winspect/winspect");
    assert!(s.store().get_unavailable().contains("Linux"));
    assert_eq!(s.store().get_options().row_count(), 0);
    assert_eq!(s.store().get_hidden().row_count(), 3);
    // Nothing but these lies behind the link, so it names them, and one press lists
    // them. They can still be had: saved to the downloads folder, not installed.
    s.click("Files and versions");
    assert!(s.has("Files that won't work on this device"));
    s.activate("Download anyway: WinspectSetup-0.77-x64.exe");
    assert!(s.store().get_toast().starts_with("Checksum verified. Saved to "), "{}", s.store().get_toast());
    assert!(s.dirs.downloads.join("WinspectSetup-0.77-x64.exe").is_file());
    assert!(s.saved().shared.library.is_empty(), "a file for another device is not an installed app");
}

#[test]
fn the_app_page_warns_about_what_matters() {
    // A current, stable release: nothing to warn about.
    let s = start("linux-x64-debian", Shell::Desktop);
    s.app.open(&s.ui, "github:tidewave/tidewave");
    assert_eq!(s.store().get_warning(), "");
    assert!(!s.store().get_release_age().is_empty());

    // The AUR's own "out of date" flag is passed on.
    let arch = start("linux-x64-arch", Shell::Desktop);
    arch.app.open(&arch.ui, "aur:quillfeed");
    // It is said once, in the line on whether the app is looked after.
    assert_eq!(arch.store().get_health(), "Its package is behind the app's newest version.");
    assert_eq!((arch.store().get_health_state(), arch.store().get_warning().as_str()), (2, ""));

    // An abandoned project says so; so does a pre-release.
    arch.app.open(&arch.ui, "github:oldtimer/relic");
    assert!(arch.store().get_health().starts_with("No new version in "), "{}", arch.store().get_health());
    assert_eq!(arch.store().get_health_state(), 3);
    assert!(arch.store().get_release_age().ends_with("years ago"));
    arch.app.open(&arch.ui, "github:edge-labs/nightjar");
    assert!(arch.store().get_warning().contains("pre-release"), "{}", arch.store().get_warning());
    assert_eq!(arch.store().get_app().version, "v0.9.0-beta.3");
}

#[test]
fn an_older_version_can_be_chosen_and_installed() {
    let s = start("linux-x64-debian", Shell::Desktop);
    s.app.open(&s.ui, "github:kestrel-sh/kestrel");
    let versions: Vec<String> = s.store().get_versions().iter().map(|v| v.to_string()).collect();
    assert_eq!(versions, ["v1.21.0", "v1.20.0"]);
    assert_eq!(s.store().get_selected_version(), 0);
    assert_eq!(s.store().get_app().version, "v1.21.0");
    assert_eq!(s.store().get_options().row_count(), 2);

    assert!(!s.has("Version v1.20.0"), "older versions are not in the way");
    s.click("Files and versions");
    s.click("Version v1.20.0");
    assert_eq!(s.store().get_selected_version(), 1);
    assert_eq!(s.store().get_app().version, "v1.20.0");
    assert_eq!(s.store().get_options().row_count(), 1, "the older release had one Linux x86_64 file");
    assert_eq!(s.store().get_release_date(), "2026-09-14");
    assert!(s.store().get_warning().contains("older version"), "{}", s.store().get_warning());

    s.app.install(&s.ui, 0);
    assert_eq!(s.store().get_install_state(), 2);
    assert_eq!(s.saved().shared.library[0].version, "v1.20.0");
    assert_eq!(s.store().get_installed_version(), "v1.20.0");
    // The library knows a newer one exists, without another request.
    assert_eq!(s.store().get_updates_count(), 1);
    assert_eq!(s.store().get_library().row_data(0).unwrap().status_text, "Update available: v1.21.0");

    // Back to the newest: the warning goes away.
    s.click("Version v1.21.0");
    assert_eq!(s.store().get_warning(), "");
    assert_eq!(s.store().get_options().row_count(), 2);

    // An app with a single usable release shows no picker.
    s.app.open(&s.ui, "github:tidewave/tidewave");
    assert_eq!(s.store().get_versions().row_count(), 1);
    assert!(!s.has("Version v3.4.0"));
    // Out-of-range selections are ignored.
    s.store().invoke_select_version(7);
    assert_eq!(s.store().get_selected_version(), 0);
}

#[test]
fn failed_lookups_can_be_retried() {
    let s = start("linux-x64-debian", Shell::Desktop);
    s.app.open(&s.ui, "github:nobody/nothing");
    assert!(s.store().get_details_open());
    assert_eq!(s.store().get_details_error(), "GitHub has no project called “nobody/nothing”.");
    assert_eq!(s.store().get_app().source, "GitHub", "the page still says where it looked");
    assert!(s.has("Try again"));
    s.click("Try again");
    assert!(!s.store().get_details_error().is_empty(), "still failing, still explained");
    assert!(!s.store().get_details_loading());

    s.app.open(&s.ui, "not an id");
    assert!(s.store().get_details_error().contains("not an app id"));
}

// (One of the two is a package for pacman, installed through the stand-in for the
// password prompt, which the tests only have on Unix.)
#[cfg(unix)]
#[test]
fn a_download_asked_for_while_another_is_going_waits_its_turn() {
    let s = start("linux-x64-arch", Shell::Desktop);
    let names = |s: &Session| -> Vec<String> { s.saved().shared.library.iter().map(|a| a.name.clone()).collect() };
    // Something else is downloading.
    s.app.hold_download(&s.ui, Some(("github:kestrel-sh/kestrel".into(), "Kestrel".into())));
    s.app.open(&s.ui, "github:tidewave/tidewave");
    s.app.install(&s.ui, 0);
    assert!(s.store().get_queued() && s.store().get_install_state() == 0);
    assert_eq!(s.store().get_toast(), "Tidewave is queued. It starts when Kestrel has finished.");
    assert!(names(&s).is_empty(), "nothing has started");
    // Asked again, it leaves the queue.
    s.app.install(&s.ui, 0);
    assert!(!s.store().get_queued());
    assert_eq!(s.store().get_toast(), "Tidewave is no longer queued");
    // Two wait, and the person moves on to some other page; its own page remembers.
    s.app.install(&s.ui, 0);
    s.app.open(&s.ui, "github:lumen-labs/lumen");
    assert!(!s.store().get_queued());
    s.app.install(&s.ui, 0);
    assert!(s.store().get_queued());
    s.app.open(&s.ui, "github:tidewave/tidewave");
    assert!(s.store().get_queued(), "still waiting when its page is opened again");
    s.app.open(&s.ui, "pacman:harbor");
    // The first finishes: the others follow, in the order they were asked for.
    s.app.hold_download(&s.ui, None);
    let mut installed = names(&s);
    installed.sort();
    assert_eq!(installed, ["Lumen", "Tidewave"]);
    assert_eq!(
        (s.store().get_queued(), s.store().get_install_state()),
        (false, 0),
        "the page that is open is left alone"
    );
    s.app.open(&s.ui, "github:tidewave/tidewave");
    assert!(!s.store().get_queued() && !s.store().get_installed_version().is_empty());

    // An update asked for from the Library while something downloads waits as well.
    let s = start_with("linux-x64-debian", Shell::Desktop, Some(OLD_KESTREL));
    s.app.check_updates(&s.ui, false);
    s.app.hold_download(&s.ui, Some(("github:tidewave/tidewave".into(), "Tidewave".into())));
    s.app.update_app(&s.ui, "github:kestrel-sh/kestrel");
    assert_eq!(s.saved().shared.library[0].version, "v1.20.0");
    s.app.hold_download(&s.ui, None);
    assert_eq!(s.saved().shared.library[0].version, "v1.21.0");
}

#[test]
fn unsafe_links_are_refused() {
    let s = start("linux-x64-debian", Shell::Desktop);
    s.store().invoke_open_url("file:///etc/passwd".into());
    assert!(s.store().get_toast_is_error());
    assert!(s.store().get_toast().contains("not an https link"));
}

#[test]
fn an_app_page_says_what_the_project_is() {
    let s = start_with("linux-x64-debian", Shell::Desktop, Some(r#"{"settings":{"welcomed":true}}"#));
    s.app.open(&s.ui, "github:lumen-labs/lumen");
    let about = s.store().get_about().to_string();
    // Its opening line is the one already under its name: not said twice.
    let summary = s.store().get_app().summary.to_string();
    assert!(summary.starts_with("Fast, keyboard-driven text editor"), "{summary}");
    assert!(about.starts_with("Features") && !about.contains(summary.trim_end_matches('.')), "{about}");
    assert!(about.contains("•  Works offline") && !about.contains("badge") && !about.contains('<'), "{about}");
    assert!(s.has("About"));
    // A package from a repository has no README to show, and the page says nothing rather
    // than keeping the previous app's text.
    s.app.open(&s.ui, "apt:harbor");
    assert_eq!(s.store().get_about(), "");
}

#[test]
fn a_tile_opens_its_page_and_the_page_installs() {
    let s = start("linux-x64-fedora", Shell::Desktop);
    // A card has no button of its own: pressing it only opens the page.
    s.activate("Kestrel");
    assert!(s.store().get_details_open());
    assert_eq!(s.store().get_app().id, "github:kestrel-sh/kestrel");
    assert_eq!(s.store().get_install_state(), 0, "opening a page never installs anything by itself");
    assert!(s.saved().shared.library.is_empty());

    // (Its file here is an archive, only fetched: the page says so.)
    s.click("Download");
    assert_eq!(s.store().get_install_state(), 2, "{}", s.store().get_install_message());
    assert_eq!(s.saved().shared.library[0].id, "github:kestrel-sh/kestrel");
}

#[test]
fn a_repository_package_installs_with_one_press() {
    let s = start("linux-x64-arch", Shell::Desktop);
    s.app.open(&s.ui, "pacman:swiftkernel");
    assert!(s.store().get_details_open());
    s.click("Install");
    assert!(s.saved().shared.library.is_empty(), "pacman keeps track of it, not the store's library");
    #[cfg(unix)]
    {
        assert_eq!(s.store().get_install_state(), 2, "{}", s.store().get_install_message());
        let asked = std::fs::read_to_string(s.dirs.elevate.with_extension("log")).unwrap();
        assert_eq!(asked.trim(), "pacman -S --noconfirm --needed swiftkernel", "run through the password prompt");
        assert_eq!(s.store().get_installed_version(), "6.17.4-2");
        assert_eq!(s.store().get_toast(), "swiftkernel is installed");
    }
}

#[test]
fn an_app_page_shows_pictures_from_the_readme() {
    let s = start("linux-x64-debian", Shell::Desktop);
    s.app.open(&s.ui, "github:lumen-labs/lumen");
    assert_eq!(s.store().get_screenshots().row_count(), 3, "the logo and the badge are not screenshots");
    assert!(s.has("Picture 1 of 3"));
    let first = s.store().get_screenshots().row_data(0).unwrap();
    assert_eq!((first.size().width, first.size().height), (800, 500));
    assert!(s.dirs.cache.join("screenshots").read_dir().unwrap().count() >= 3, "they are kept for next time");

    // A package has no README, and the last app's pictures do not linger.
    s.app.open(&s.ui, "apt:harbor");
    assert_eq!(s.store().get_screenshots().row_count(), 0);
}

#[test]
fn an_apps_page_says_where_it_comes_from_and_links_to_its_page_there() {
    let s = start("linux-x64-arch", Shell::Desktop);
    // From a project's releases: the repository is a press away.
    s.app.open(&s.ui, "github:lumen-labs/lumen");
    assert_eq!(s.store().get_source_page(), "https://github.com/lumen-labs/lumen");
    assert!(s.has("Comes from GitHub") || s.has("Installing from GitHub"), "the source is named by the button");
    // Its page there is among the links under About.
    s.click("About");
    s.activate("See it on GitHub");
    assert_eq!(s.opened.lock().unwrap().last().unwrap(), &PathBuf::from("https://github.com/lumen-labs/lumen"));

    // From a store: its listing there, not the project's own website.
    s.app.open(&s.ui, "flathub:io.quillpad.Quillpad");
    assert_eq!(s.store().get_source_page(), "https://flathub.org/apps/io.quillpad.Quillpad");
    s.click("About");
    assert!(s.has("See it on Flathub"));

    // A phone's page says it too.
    let phone = start("android-arm64", Shell::Mobile);
    phone.app.open(&phone.ui, "github:lumen-labs/lumen");
    // (Wide and tall enough for the last tab and what is under it to be in view:
    // on a phone a person slides the tabs along to it.)
    phone.ui.window().set_size(slint::LogicalSize::new(760.0, 4000.0));
    phone.click("About");
    assert!(phone.has("See it on GitHub"));
}

#[test]
fn apps_that_do_not_run_here_can_be_shown_and_are_marked_not_installable() {
    let s = start("android-arm64", Shell::Mobile);
    s.app.search(&s.ui, "monitor");
    let usual = s.store().get_results().row_count();
    assert!(s.store().get_search_note().contains("do not work on this device"));

    // Settings has the switch; with it on, the same search finds them too.
    s.store().invoke_set_show_everything(true);
    assert!(s.saved().settings.show_everything);
    s.app.search(&s.ui, "monitor");
    let cards: Vec<AppCard> = s.store().get_results().iter().collect();
    assert_eq!(cards.len(), usual + 2);
    assert!(!s.store().get_search_note().contains("do not work on this device"));
    let marked: Vec<&AppCard> = cards.iter().filter(|card| card.headline == "Not for this device").collect();
    assert_eq!(marked.len(), 2);
    assert_eq!(cards.last().unwrap().headline, "Not for this device", "they come last");
    assert!(marked.iter().all(|card| card.stat == "Not for this device" && card.rating.is_empty()));
    // No quick Install on those.
    let name = marked[0].name.to_string();
    assert!(!s.has(&format!("Install {name} now")));

    // Off again: as before.
    s.store().invoke_set_show_everything(false);
    s.app.search(&s.ui, "monitor");
    assert_eq!(s.store().get_results().row_count(), usual);
}

#[test]
fn a_picture_on_an_apps_page_opens_large_and_is_put_away_again() {
    for shell in [Shell::Desktop, Shell::Mobile] {
        let s = start("linux-x64-debian", shell);
        s.app.open(&s.ui, "flathub:io.quillpad.Quillpad");
        assert_eq!(s.store().get_screenshots().row_count(), 2);
        assert_eq!(s.store().get_picture(), -1, "nothing is large until a picture is pressed");
        assert!(!s.has("Picture 1 of 2, large"));

        s.activate("Picture 1 of 2");
        assert_eq!(s.store().get_picture(), 0);
        assert!(s.has("Picture 1 of 2, large"));
        // The arrows go to the next picture and back, and stop at both ends.
        assert!(!s.has("Previous picture"));
        s.activate("Next picture");
        assert!(s.has("Picture 2 of 2, large") && !s.has("Next picture"));
        s.press(Key::RightArrow);
        assert_eq!(s.store().get_picture(), 1, "there is no third");
        s.press(Key::LeftArrow);
        assert_eq!(s.store().get_picture(), 0);

        // Escape puts the picture away and leaves the app's page open.
        s.press(Key::Escape);
        assert_eq!(s.store().get_picture(), -1);
        assert!(s.store().get_details_open());
        // And then Escape is the page's again.
        s.press(Key::Escape);
        assert!(!s.store().get_details_open());

        // The cross closes it too, and another app's page starts with nothing large.
        s.app.open(&s.ui, "flathub:io.quillpad.Quillpad");
        s.activate("Picture 2 of 2");
        s.activate("Close");
        assert_eq!(s.store().get_picture(), -1);
        s.activate("Picture 2 of 2");
        s.app.open(&s.ui, "github:lumen-labs/lumen");
        assert_eq!(s.store().get_picture(), -1);
    }
}

#[test]
fn an_installs_log_is_on_the_apps_page_folded_away_until_asked_for() {
    let s = start("linux-x64-fedora", Shell::Desktop);
    s.click("Tidewave");
    assert_eq!(s.store().get_install_log(), "", "nothing has been installed yet");
    assert!(!s.has("Show the install log"));

    s.click("Install");
    assert_eq!(s.store().get_install_state(), 2, "{}", s.store().get_install_message());
    // It says what was fetched, from where, how it was checked and how it ended.
    let log = s.store().get_install_log().to_string();
    assert!(log.starts_with("Tidewave · RPM package · x86_64\ngithub:tidewave/tidewave\nCrumpet Store "), "{log}");
    assert!(log.contains("\nFetching https://") && log.contains("SHA-256") && log.contains("\nDone: "), "{log}");
    // Not shown until asked for, under Manage.
    assert!(!s.store().get_log_open());
    s.click("Manage");
    assert!(s.has("Show the install log") && !s.has("Copy the log"));
    s.activate("Show the install log");
    assert!(s.store().get_log_open());
    assert!(s.has("Hide the install log") && s.has("Copy the log"));

    // Another app's page has no log of its own, and this one's is still there on
    // coming back, folded away again.
    s.click("Back");
    s.app.open(&s.ui, "github:lumen-labs/lumen");
    assert_eq!(s.store().get_install_log(), "");
    s.app.open(&s.ui, "github:tidewave/tidewave");
    assert!(s.store().get_install_log().contains("\nDone: "));
    assert!(!s.store().get_log_open());
}

#[test]
fn the_first_install_from_a_source_nobody_checks_is_explained_once() {
    let unwarned = Some(r#"{"settings":{"welcomed":true,"warned_sources":[]}}"#);
    for shell in [Shell::Desktop, Shell::Tv] {
        let s = start_with("linux-x64-fedora", shell, unwarned);
        s.app.open(&s.ui, "github:tidewave/tidewave");
        s.store().invoke_install(0);
        // Nothing starts until the person has read what is different about GitHub.
        assert_eq!(s.store().get_gate(), 1, "{shell:?}");
        assert_eq!(s.store().get_gate_title(), "Your first install from GitHub");
        assert!(s.store().get_gate_text().starts_with("GitHub has no review process."));
        assert_eq!(s.store().get_install_state(), 0);

        // Stepping back installs nothing and remembers nothing: it is said again.
        s.store().invoke_gate_answer(false);
        assert_eq!((s.store().get_gate(), s.store().get_install_state()), (0, 0));
        assert!(s.saved().settings.warned_sources.is_empty());
        s.store().invoke_install(0);
        assert_eq!(s.store().get_gate(), 1);

        // Going on installs it, and GitHub is not explained a second time.
        s.store().invoke_gate_answer(true);
        assert_eq!(s.store().get_gate(), 0);
        assert_eq!(s.store().get_install_state(), 2, "{}", s.store().get_install_message());
        assert_eq!(s.saved().settings.warned_sources, ["github"]);
        s.app.open(&s.ui, "github:lumen-labs/lumen");
        s.store().invoke_install(0);
        assert_eq!(s.store().get_gate(), 0, "{shell:?}");
    }
}

#[test]
fn an_apps_page_says_what_its_source_does_to_keep_the_person_safe() {
    use crumpet_store::SafetyFact;
    let s = start("linux-x64-arch", Shell::Desktop);
    s.app.open(&s.ui, "github:tidewave/tidewave");
    let facts: Vec<SafetyFact> = s.store().get_safety().iter().collect();
    assert_eq!(facts.len(), 5);
    // Nobody checks GitHub (a risk); this file has a checksum beside it (a protection).
    assert_eq!((facts[0].mark, facts[0].text.as_str()), (2, "GitHub has no review process. Anyone can publish there."));
    assert_eq!(
        (facts[2].mark, facts[2].text.as_str()),
        (0, "Crumpet Store checks that the download is the genuine file.")
    );
    // The verdict is in view in a few words; the facts are one press below it.
    let verdict: Vec<(i32, String)> = s.store().get_verdict().iter().map(|b| (b.mark, b.text.to_string())).collect();
    assert_eq!(
        verdict,
        [(2, "Not reviewed".to_string()), (2, "Not sandboxed".to_string()), (0, "Download checked".to_string())]
    );
    s.click("Safety");
    assert!(!s.has("GitHub security details"), "folded away until asked for");
    s.click("Show the security details");
    assert!(s.has("GitHub security details"));
    assert!(!s.has("Compare with the other sources"), "there is no other source to compare with");
    s.click("Hide the security details");
    assert!(!s.has("GitHub security details"));
    // Where the facts are the point, they start open: a build script from the AUR.
    s.app.open(&s.ui, "aur:quillfeed");
    s.click("Safety");
    assert!(s.store().get_safety_open() && s.has("AUR security details"));
    s.app.open(&s.ui, "github:tidewave/tidewave");
    assert!(!s.store().get_safety_open());

    // An app with a second source: the same questions for that one, a press away.
    s.store().invoke_search("relay".into());
    let lead = s.store().get_results().iter().find(|card| card.more_sources >= 1).expect("relay has two sources");
    s.app.open(&s.ui, &lead.id);
    let others: Vec<crumpet_store::SourceSafety> = s.store().get_other_sources().iter().collect();
    assert_eq!(others.len(), s.store().get_app_sources().row_count() - 1);
    assert_eq!(others[0].facts.row_count(), 5);
    assert!(!s.has("Use this source"));
    s.click("Safety");
    s.click("Show the security details");
    s.click("Compare with the other sources");
    assert!(s.has(&format!("Install from {} instead", others[0].label)));
    s.click(&format!("Install from {} instead", others[0].label));
    assert_eq!(s.store().get_app().id, others[0].id);
}

#[test]
fn the_safety_lines_follow_the_file_and_the_source_is_a_press_away() {
    let unwarned = Some(r#"{"settings":{"welcomed":true,"warned_sources":[]}}"#);
    let s = start_with("linux-x64-fedora", Shell::Desktop, unwarned);
    s.app.open(&s.ui, "github:tidewave/tidewave");
    assert_eq!(s.option_labels(), ["RPM package · x86_64", "AppImage · x86_64", "Portable archive · x86_64"]);
    let said =
        |facts: slint::ModelRc<crumpet_store::SafetyFact>| facts.iter().map(|f| f.text.to_string()).collect::<Vec<_>>();
    // The page speaks of the file its button installs: a package for the system.
    let page = said(s.store().get_safety());
    assert!(page[3].starts_with("Not sandboxed. Installing it needs administrator rights"), "{page:?}");
    // Each other file says only what would be different for it.
    let options: Vec<crumpet_store::OptionRow> = s.store().get_options().iter().collect();
    assert!(said(options[0].safety.clone()).is_empty());
    assert_eq!(said(options[1].safety.clone()), ["Not sandboxed. It can access your files and anything else you can."]);
    assert_eq!(
        said(options[2].safety.clone()),
        [
            "Not sandboxed. It can access your files and anything else you can.",
            "Crumpet Store downloads new versions. You unpack and run them yourself."
        ]
    );

    // The word before a first install ends on the word of the button that was pressed.
    s.store().invoke_install(2);
    assert_eq!((s.store().get_gate(), s.store().get_gate_yes().as_str()), (1, "Download"));
    s.store().invoke_gate_answer(false);
    s.store().invoke_install(0);
    assert_eq!(s.store().get_gate_yes(), "Install");
    s.store().invoke_gate_answer(false);

    // Its page at the source opens in the person's browser.
    s.click("Safety");
    s.click("Show the security details");
    s.click("Open its page on GitHub");
    assert_eq!(*s.opened.lock().unwrap(), [PathBuf::from("https://github.com/tidewave/tidewave")]);
}

#[test]
fn an_apps_page_says_whether_it_is_looked_after_and_keeps_the_fine_print_a_press_away() {
    let s = start("linux-x64-arch", Shell::Desktop);
    s.app.open(&s.ui, "flathub:io.quillpad.Quillpad");
    // One line on its health, and its licence in words everyone knows.
    assert!(s.store().get_health().starts_with("Actively maintained: new version "), "{}", s.store().get_health());
    assert_eq!(s.store().get_health_state(), 1);
    assert_eq!(
        (s.store().get_license_kind().as_str(), s.store().get_license().as_str()),
        ("Open source", "GPL-3.0-or-later")
    );
    // The exact licence and what the store knows it as are one press below.
    s.click("About");
    assert!(!s.has("Exact licence: GPL-3.0-or-later") && !s.has("Exact licence"));
    s.click("Technical details");
    let rows: Vec<(String, String, bool)> =
        s.store().get_technical().iter().map(|d| (d.name.to_string(), d.value.to_string(), d.copy)).collect();
    assert!(rows.contains(&("Exact licence".to_string(), "GPL-3.0-or-later".to_string(), false)), "{rows:?}");
    assert!(rows.contains(&(
        "Known to Crumpet Store as".to_string(),
        "flathub:io.quillpad.Quillpad".to_string(),
        true
    )));
    assert!(s.has("Copy Known to Crumpet Store as"));
    // A file with a published checksum shows it, to be copied.
    s.app.open(&s.ui, "github:tidewave/tidewave");
    let checksum = s.store().get_technical().iter().find(|d| d.name == "Checksum (SHA-256)").expect("a checksum");
    assert!(checksum.copy && checksum.value.len() == 64, "{}", checksum.value);
}

#[test]
fn an_apps_page_lists_similar_apps_to_weigh_against_it() {
    for shell in [Shell::Desktop, Shell::Mobile] {
        let s = start("linux-x64-arch", shell);
        s.app.open(&s.ui, "flathub:io.quillpad.Quillpad");
        let similar: Vec<String> = s.store().get_similar().iter().map(|card| card.name.to_string()).collect();
        assert_eq!(similar, ["Sundial"], "{shell:?}: what Flathub files under the same kind");
        // This app first, then the other, by the same few facts.
        let weighed: Vec<crumpet_store::Weighed> = s.store().get_weighed().iter().collect();
        assert_eq!((weighed[0].name.as_str(), weighed[1].name.as_str()), ("Quillpad", "Sundial"));
        assert_eq!((weighed[1].licence.as_str(), weighed[1].price.as_str()), ("Open source", "Free"));
        assert_eq!(weighed[1].safety, "Reviewed by Flathub, Sandboxed");
        assert!(
            weighed[1].line.contains("Open source") && weighed[1].line.contains("Sandboxed"),
            "{}",
            weighed[1].line
        );
        // Side by side, on both: the phone's table slides sideways.
        // (Pressed on the desktop layout; the phone's page is longer than the
        // test's window, and its rows are the same ones.)
        if shell == Shell::Desktop {
            s.click("Compare these apps side by side");
            assert!(s.has("Hide the comparison"));
            // Choosing one opens its page, which lists this one in turn.
            s.click("Open Sundial");
        } else {
            // (Its button is there too, below what the test's window shows: seen
            // in a picture of the real app, where the table slides sideways.)
            s.app.open(&s.ui, "flathub:org.sundial.Sundial");
        }
        assert_eq!(s.store().get_app().id, "flathub:org.sundial.Sundial");
        let back: Vec<String> = s.store().get_similar().iter().map(|card| card.name.to_string()).collect();
        assert_eq!(back, ["Quillpad"]);
    }
}

#[test]
fn another_source_of_an_app_says_what_would_be_different() {
    let s = start("linux-x64-arch", Shell::Desktop);
    s.store().invoke_search("relay".into());
    let lead = s.store().get_results().iter().find(|card| card.more_sources >= 1).expect("relay has two sources");
    s.app.open(&s.ui, &lead.id);
    let notes = s.store().get_source_notes().to_string();
    let other = s.store().get_app_sources().iter().find(|source| !source.on).unwrap();
    // Why this one is shown first, as it was decided; then how the other differs.
    let (why, differs) = notes.split_once('\n').expect("two lines");
    assert!(why.starts_with("This source is shown first because it matched your search best"), "{why}");
    assert!(differs.starts_with(&format!("{}: ", other.label)), "{notes}");
    // On the other source's page nothing is claimed about first place.
    s.app.open(&s.ui, &other.id);
    assert!(!s.store().get_source_notes().contains("shown first"), "{}", s.store().get_source_notes());
    // An app with one source has nothing to set it against.
    s.app.open(&s.ui, "flathub:io.quillpad.Quillpad");
    assert_eq!(s.store().get_source_notes(), "");
}

#[test]
#[cfg(unix)]
fn an_app_that_changed_hands_says_so_and_asks_before_it_is_installed_again() {
    // In the library from an earlier install, when someone else published it.
    let seed = r#"{"settings":{"welcomed":true},"library":[{"id":"flathub:io.quillpad.Quillpad","name":"Quillpad",
        "version":"4.1.0","seen":{"publisher":"Somebody Else"}}]}"#;
    let s = start_with("linux-x64-arch", Shell::Desktop, Some(seed));
    fake_flatpak(&s);
    s.app.open(&s.ui, "flathub:io.quillpad.Quillpad");
    let change = "Its publisher is now listed as Quillpad contributors. It was Somebody Else when you installed it.";
    assert_eq!(s.store().get_warning(), format!("Changed since you installed it. {change}"));
    // The update waits for a word from the person.
    s.store().invoke_install(0);
    assert_eq!((s.store().get_gate(), s.store().get_gate_yes().as_str()), (1, "Install anyway"));
    assert!(s.store().get_gate_text().starts_with(change), "{}", s.store().get_gate_text());
    s.store().invoke_gate_answer(false);
    assert_eq!(s.store().get_install_state(), 0, "nothing is installed on a no");
    assert_eq!(s.saved().shared.library[0].version, "4.1.0");
    // Going on installs it, and who publishes it now is what is kept.
    s.store().invoke_install(0);
    s.store().invoke_gate_answer(true);
    assert_eq!(s.store().get_install_state(), 2, "{}", s.store().get_install_message());
    let kept = s.saved().shared.library[0].clone();
    assert_eq!((kept.version.as_str(), kept.seen.unwrap().publisher.as_str()), ("4.2.0", "Quillpad contributors"));
    // It is not news the next time.
    s.app.open(&s.ui, "flathub:io.quillpad.Quillpad");
    assert_eq!(s.store().get_warning(), "");
    s.store().invoke_install(0);
    assert_eq!(s.store().get_gate(), 0);
}

#[test]
#[cfg(unix)]
fn a_first_install_keeps_who_published_it_and_asks_nothing() {
    let s = start("linux-x64-arch", Shell::Desktop);
    fake_flatpak(&s);
    s.app.open(&s.ui, "flathub:org.sundial.Sundial");
    s.store().invoke_install(0);
    assert_eq!((s.store().get_gate(), s.store().get_install_state()), (0, 2), "{}", s.store().get_install_message());
    assert_eq!(s.saved().shared.library[0].seen.clone().unwrap().publisher, "Sundial project");
}

/// A version that differs is not always newer: the page calls it an update only when
/// the one offered is, as the update check decides.
#[test]
fn a_step_back_is_never_called_an_update() {
    let s = start("linux-x64-debian", Shell::Desktop);
    s.app.open(&s.ui, "github:tidewave/tidewave");
    let offered = s.store().get_app().version.to_string();
    assert_eq!(offered, "v3.4.0");
    // Ahead of what is offered (a test build, say): installed, not "update".
    s.store().set_installed_version("v3.5.0-beta.2".into());
    s.click("Manage");
    assert!(s.has("Installed  ·  v3.5.0-beta.2"), "a newer one installed is not out of date");
    // Behind it: an update.
    s.store().set_installed_version("v3.3.0".into());
    assert!(s.has("Update available  ·  you have v3.3.0, latest is v3.4.0"));
    // The same version written another way: installed.
    s.store().set_installed_version("3.4.0".into());
    assert!(s.has("Installed  ·  3.4.0"));
}

/// A game whose anti-cheat keeps it from being played here leads with that: said under
/// the button, which is no longer the one the page invites, and nothing says it "works
/// on" this device. Its tile offers no quick install.
#[test]
fn a_game_blocked_here_leads_with_the_block() {
    let s = start("linux-x64-debian", Shell::Desktop);
    // Tall enough for the whole page to be in view, the Information table included.
    s.ui.window().set_size(slint::LogicalSize::new(1280.0, 4000.0));
    s.app.open(&s.ui, "github:tidewave/tidewave");
    let best = s.store().get_options().row_data(0).unwrap().label.to_string();
    s.click("About");
    assert!(s.has(&format!("Install {best}")) && s.has("Works on"));
    // As the page is for such a game (here made so by hand: the demo has none).
    let mut card = s.store().get_app();
    card.alert = "Blocked on Linux".into();
    s.store().set_app(card.clone());
    let said = "AreWeAntiCheatYet reports that it does not work on Linux because its makers have set its anti-cheat to refuse Proton.";
    s.store().set_runs(said.into());
    s.store().set_runs_state(3);
    assert!(s.has(&format!("Install anyway {best}")), "the button says it would go against the warning");
    assert!(s.has(said), "the block is said");
    assert!(!s.has("Works on"), "and the page does not say it works here");

    // Its tile: the warning, and no button to install it from the list.
    card.name = "Blockedgame".into();
    let section = crumpet_store::Section {
        title: "Test".into(),
        apps: slint::ModelRc::new(slint::VecModel::from(vec![card])),
        ..Default::default()
    };
    s.store().set_details_open(false);
    s.store().set_sections(slint::ModelRc::new(slint::VecModel::from(vec![section])));
    assert!(s.has("Blockedgame") && !s.has("Install Blockedgame now"));
}

/// The link beside the main button says what really lies behind it. An app that comes
/// one way, in one version, with nothing left out, is not said to have other versions
/// and files: its link is "What will happen?", and one press shows the steps.
#[test]
fn an_app_that_comes_one_way_is_not_said_to_have_other_versions_and_files() {
    for shell in [Shell::Desktop, Shell::Mobile] {
        let s = start("linux-x64-arch", shell);
        // One package, one version, nothing left out.
        s.app.open(&s.ui, "pacman:harbor");
        assert_eq!((s.store().get_options().row_count(), s.store().get_hidden().row_count()), (1, 0));
        assert!(!s.has("Files and versions"), "{shell:?}");
        let steps: Vec<String> =
            s.store().get_options().iter().next().unwrap().steps.iter().map(|step| step.to_string()).collect();
        assert!(!steps.is_empty());
        let first = format!("1.  {}", steps[0]);
        assert!(!s.has(&first), "{shell:?}: not before it is asked for");
        // What installing it does is told under Safety.
        s.ui.window().set_size(slint::LogicalSize::new(if shell == Shell::Mobile { 412.0 } else { 1280.0 }, 4000.0));
        s.click("Safety");
        assert!(s.has(&first), "{shell:?}: the steps, at one press");
        // Several files, two versions and files left out: those have their tab.
        s.app.open(&s.ui, "github:kestrel-sh/kestrel");
        assert!(s.has("Files and versions"), "{shell:?}");
    }
    // A TV has a tab for files and versions only where there are some to choose.
    let tv = start("linux-x64-arch", Shell::Tv);
    tv.app.open(&tv.ui, "pacman:harbor");
    assert!(!tv.has("Files and versions"));
    tv.app.open(&tv.ui, "github:kestrel-sh/kestrel");
    tv.activate("Files and versions");
    assert!(tv.has("Change version"));
}

/// Where all that lies behind it is files left out as not for this device, the link
/// says that, with how many, and opens straight onto them: it does not promise
/// versions and files and then show one more small link somewhere else.
#[test]
fn a_page_with_only_files_for_other_devices_names_them_and_opens_onto_them() {
    for shell in [Shell::Desktop, Shell::Mobile] {
        let s = start("android-arm64", shell);
        s.app.open(&s.ui, "github:lumen-labs/lumen");
        let hidden: Vec<String> = s.store().get_hidden().iter().map(|row| row.file.to_string()).collect();
        assert_eq!((s.store().get_options().row_count(), hidden.len()), (0, 12));
        assert!(!s.has(&hidden[0]), "{shell:?}: not listed before it is asked for");
        // (Tall enough for the whole list to be in view on a phone too.)
        s.ui.window().set_size(slint::LogicalSize::new(if shell == Shell::Mobile { 412.0 } else { 1280.0 }, 4000.0));
        s.click("Files and versions");
        assert!(s.has("Files that won't work on this device"), "{shell:?}: said for what they are");
        assert!(s.has(&hidden[0]) && s.has(&hidden[11]), "{shell:?}: all of them, at once");
        s.click("Overview");
        assert!(!s.has(&hidden[0]), "{shell:?}: and put away again");
    }
}

#[test]
fn what_comes_with_a_gog_game_is_listed_to_download() {
    use crumpet_fetch_accounts::gog_account::Extra;
    let extra = |id: u64, name: &str, kind: &str, count: u32, size: u64| Extra {
        id,
        name: name.into(),
        kind: kind.into(),
        count,
        total_size: size,
        files: Vec::new(),
    };
    let list = [
        extra(11, "soundtrack (MP3)", "audio", 1, 314_572_800),
        extra(12, "wallpapers", "wallpapers", 18, 100_663_296),
    ];
    let s = start("linux-x64-debian", Shell::Desktop);
    s.app.open(&s.ui, "gog:1207658924");
    assert_eq!(s.store().get_extras().row_count(), 0, "not signed in, so owning nothing: nothing listed");
    s.app.show_extras(&s.ui, 1207658924, &list);
    let rows: Vec<_> = s.store().get_extras().iter().collect();
    assert_eq!((rows[0].name.as_str(), rows[0].about.as_str()), ("Soundtrack (MP3)", "Music  ·  300 MB"));
    assert_eq!(rows[1].about, "Wallpapers  ·  18 files  ·  96.0 MB");
    assert!(s.has("Comes with it"));
    // Asked for while not signed in to GOG: said on the row, which is free to be
    // pressed again (and is asked again).
    s.click("Download Soundtrack (MP3)");
    let row = s.store().get_extras().row_data(0).unwrap();
    assert!(row.state.starts_with("Could not download it") && !row.busy, "{}", row.state);
    s.store().set_toast("".into());
    s.click("Download Soundtrack (MP3)");
    assert!(s.store().get_toast().starts_with("Could not download it"), "asked again");
    assert!(s.saved().shared.library.is_empty(), "nothing is installed");

    // On a TV, the same, last in More: OK on a row downloads that one.
    let tv = start("linux-tv", Shell::Tv);
    tv.app.open(&tv.ui, "gog:1207658924");
    tv.app.show_extras(&tv.ui, 1207658924, &list);
    tv.activate("Files and versions");
    assert!(tv.has("Download Soundtrack (MP3)"));
    tv.activate("Download Wallpapers");
    let rows: Vec<_> = tv.store().get_extras().iter().collect();
    assert!(rows[1].state.starts_with("Could not download it") && rows[0].state.is_empty(), "{:?}", rows[1].state);
}

/// The page on a desk and on a phone: where it comes from as tabs on a band, one
/// main button, the three things worth knowing with the rest a press away, and
/// everything else under tabs, with Favourite at the end of their line.
#[test]
fn an_apps_page_has_its_sources_one_button_three_checks_and_tabs() {
    for shell in [Shell::Desktop, Shell::Mobile] {
        let s = start("linux-x64-arch", shell);
        s.ui.window().set_size(slint::LogicalSize::new(if shell == Shell::Mobile { 760.0 } else { 1280.0 }, 2400.0));
        s.app.open(&s.ui, "github:tidewave/tidewave");
        // One source: said, with nothing to switch to or compare.
        assert!(s.has("Comes from GitHub") && !s.has("Compare"), "{shell:?}");
        // The checks: three at most on the page, all of them under Safety.
        let glance = s.store().get_glance().row_count();
        let all = s.store().get_glance_all().row_count();
        assert!(glance <= 3 && all > glance, "{shell:?}: {glance} of {all}");
        assert!(!s.has("What is known about it"), "{shell:?}");
        s.activate(&format!("All {all} things about it"));
        assert!(s.has("What is known about it"), "{shell:?}: the rest, at one press");
        // What is under one tab is not under another.
        s.click("Overview");
        assert!(!s.has("What is known about it") && !s.has("Information"), "{shell:?}");
        s.click("About");
        assert!(s.has("Information"), "{shell:?}");
        // Favourite, at the end of the tab line.
        assert!(!s.store().get_is_favourite());
        s.activate("Add to favourites");
        assert!(s.store().get_is_favourite() && s.has("Remove from favourites"), "{shell:?}");

        // Two sources: each a tab, the open one said to be it, the other a press away.
        s.app.search(&s.ui, "relay");
        let lead = s.store().get_results().iter().find(|card| card.more_sources >= 1).expect("relay has two sources");
        s.app.open(&s.ui, &lead.id);
        let tabs: Vec<crumpet_store::SourceTab> = s.store().get_source_tabs().iter().collect();
        assert_eq!(tabs.len(), 2, "{shell:?}");
        let (on, other) = if tabs[0].on { (&tabs[0], &tabs[1]) } else { (&tabs[1], &tabs[0]) };
        assert!(s.has(&format!("Installing from {}", on.label)), "{shell:?}");
        s.activate(&format!("Switch to {}", other.label));
        assert_eq!(s.store().get_app().id, other.id, "{shell:?}");
    }
}
