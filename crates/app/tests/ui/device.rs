//! The page about this device and the operating system's own updates.

use super::*;

#[test]
fn the_system_s_updates_are_in_the_library_and_on_their_own_page() {
    let s = start("linux-x64-arch", Shell::Desktop);
    assert!(s.store().get_system_supported());
    assert_eq!(s.store().get_system_name(), "Arch Linux");
    assert_eq!((s.store().get_system_state(), s.store().get_system_headline().as_str()), (0, "Not checked yet"));

    s.app.check_system(&s.ui, false);
    assert_eq!((s.store().get_system_state(), s.store().get_system_headline().as_str()), (3, "7 updates available"));
    let first = s.store().get_system_updates().row_data(0).unwrap();
    assert_eq!((first.name.as_str(), first.change.as_str()), ("linux", "6.11.5.arch1-1 → 6.11.6.arch1-1"));

    // The library leads with the system, even with no apps in it yet.
    s.store().set_page(2);
    assert!(s.has("Update system") && s.has("7 updates available"));
    s.click("System details");
    assert_eq!(s.store().get_page(), 4);
    assert!(s.has("linux: 6.11.5.arch1-1 → 6.11.6.arch1-1"), "what is waiting is listed");
    assert!(s.has("Version: Rolling release: always the newest") && s.has("Memory: 16 GB"));

    // Installing them: the made-up machine has none left afterwards.
    s.click("Update system");
    assert_eq!((s.store().get_system_state(), s.store().get_system_headline().as_str()), (2, "Up to date"));
    assert_eq!(s.store().get_system_updates().row_count(), 0);
    assert_eq!(s.store().get_toast(), "The system is up to date.");
    assert!(s.store().get_system_log().contains("Updating through pacman"));
    assert!(!s.has("Update system"), "nothing left to press");
    // All of what the updater said is in a file of its own, which a button opens.
    let file = std::path::PathBuf::from(s.store().get_system_log_file().to_string());
    assert!(file.starts_with(s.dirs.cache.join("logs")), "{file:?}");
    let written = std::fs::read_to_string(&file).unwrap();
    assert!(written.starts_with("Updating the system. ") && written.contains("Updating through pacman"), "{written}");
    assert!(written.trim_end().ends_with("[finished]"), "{written}");
    s.click("Open the file with everything the updater said");
    assert_eq!(s.opened.lock().unwrap().last(), Some(&file));
    s.click("Open the folder of update logs");
    assert_eq!(s.opened.lock().unwrap().last(), Some(&s.dirs.cache.join("logs")));
    s.store().set_page(2);
    assert!(!s.has("Update system") && s.has("Up to date"));
}

#[test]
fn an_update_still_going_from_before_is_shown_as_going() {
    // The system's updater is in the middle of a change that this Crumpet Store did not start:
    // it was closed and opened again while one was being installed.
    let platform = Platform::preset("linux-x64-fedora").unwrap();
    let busy = r#"{"transaction":["rebase","client","/run/x"],"deployments":[{"booted":true}]}"#;
    let host = crumpet_fetch_install::os::demo_host(&platform)
        .file("/run/ostree-booted", "")
        .program("rpm-ostree")
        .command("rpm-ostree status --json", 0, busy);
    let s =
        start_on("linux-x64-fedora", Shell::Desktop, Some(r#"{"settings":{"welcomed":true}}"#), Some(Arc::new(host)));
    s.app.check_system(&s.ui, false);
    assert_eq!((s.store().get_system_state(), s.store().get_system_headline().as_str()), (4, "Installing updates…"));
    assert_eq!(s.store().get_system_step(), "Started earlier and still going");
    s.store().set_page(4);
    assert!(!s.has("Update system"), "not offered again while it is being installed");
    s.app.update_system(&s.ui);
    assert_eq!(s.store().get_system_state(), 4);
}

#[test]
fn updates_that_wait_for_a_restart_offer_one_and_ask_first() {
    // A whole-image system with the new image in place: nothing is waiting but a restart.
    let platform = Platform::preset("linux-x64-fedora").unwrap();
    let staged = r#"{"deployments":[{"booted":false,"staged":true},{"booted":true}]}"#;
    let machine = || {
        crumpet_fetch_install::os::demo_host(&platform)
            .file("/run/ostree-booted", "")
            .program("rpm-ostree")
            .command("rpm-ostree status --json", 0, staged)
            .command("flatpak update --user", 0, "Nothing to do.\n")
            .command("flatpak update --system", 0, "Nothing to do.\n")
            // (And no firmware waiting: the made-up Fedora has some otherwise.)
            .command("fwupdmgr get-updates --json --no-unreported-check", 2, "")
    };
    let seed = Some(r#"{"settings":{"welcomed":true}}"#);
    for shell in [Shell::Desktop, Shell::Tv] {
        let s = start_on("linux-x64-fedora", shell, seed, Some(Arc::new(machine())));
        s.app.check_system(&s.ui, false);
        assert_eq!(s.store().get_system_headline(), "Restart to finish updating");
        s.store().set_page(4);
        assert!(s.has("Restart now") && !s.has("Update system"), "{shell:?}");
        // It asks before it does it; "later" changes nothing.
        match shell {
            Shell::Tv => s.press(Key::Return),
            _ => s.click("Restart now"),
        }
        assert_eq!(s.store().get_gate(), 1, "{shell:?}");
        assert_eq!(s.store().get_gate_title(), "Restart to finish updating");
        assert_eq!(
            (s.store().get_gate_yes().as_str(), s.store().get_gate_no().as_str()),
            ("Restart now", "Restart later")
        );
        s.store().invoke_gate_answer(false);
        assert_eq!(s.store().get_gate(), 0);
        assert!(s.has("Restart now"), "still offered");
    }
}

#[test]
fn systems_that_update_themselves_get_a_way_to_their_own_updater_instead() {
    let s = start("windows-x64", Shell::Desktop);
    assert!(!s.store().get_system_supported());
    s.app.check_system(&s.ui, false);
    assert_eq!(s.store().get_system_state(), 0, "nothing is checked where nothing can be");
    s.store().set_page(2);
    assert!(!s.has("System details"), "no system card in the library");
    // Still reachable from Settings, with the details and a button to Windows Update.
    s.store().set_page(3);
    s.click(&format!("This device: {}", s.store().get_device_name()));
    assert_eq!(s.store().get_page(), 4);
    assert!(s.has("Version: 10.0.26100.2314") && !s.has("Check again"));
    s.click("Open Windows Update");
    assert_eq!(s.opened.lock().unwrap().last().unwrap().to_str(), Some("ms-settings:windowsupdate"));

    let phone = start("android-arm64", Shell::Mobile);
    assert!(!phone.store().get_system_supported() && phone.store().get_system_handoff().is_empty());
    assert!(phone.store().get_system_note().contains("Settings"));
}

#[test]
fn the_device_page_has_one_home_listed_above_the_settings() {
    let s = start("linux-x64-arch", Shell::Desktop);
    let device = format!("This device: {}", s.store().get_device_name());
    // From the library's system card: it opens in Settings, and Escape goes to Settings.
    s.store().set_page(2);
    s.click("System details");
    assert_eq!((s.store().get_page(), s.store().get_system_from()), (4, 3));
    s.press(Key::Escape);
    assert_eq!(s.store().get_page(), 3);
    // In Settings it is listed above General; a section beside it leads back.
    s.store().set_settings_section(4);
    s.click(&device);
    assert_eq!(s.store().get_page(), 4);
    assert!(s.has("What the store goes by"), "what the store goes by is on the device page");
    s.click("General");
    assert_eq!((s.store().get_page(), s.store().get_settings_section()), (3, 0));
    // The card at the foot of the sidebar opens it too.
    s.click(&format!("{}. Everything shown works here.", s.store().get_device_name()));
    assert_eq!(s.store().get_page(), 4);
    // An app's page still closes with its arrow.
    s.app.open(&s.ui, "github:lumen-labs/lumen");
    s.click("Back");
    assert!(!s.store().get_details_open());

    // On a phone it is the first chip of Settings.
    let phone = start("linux-x64-arch", Shell::Mobile);
    phone.store().set_page(3);
    phone.click(&device);
    assert_eq!(phone.store().get_page(), 4);
    phone.click("Sources");
    assert_eq!((phone.store().get_page(), phone.store().get_settings_section()), (3, 1));
}

/// The system's own updates and firmware each have their button: one leaves the other
/// waiting. "Update all" in the Library is everything, firmware too; "Update apps" is
/// the apps alone.
#[test]
fn the_system_firmware_and_apps_each_have_their_own_update_button() {
    const OLD_TIDEWAVE: &str = r#"{"settings":{"welcomed":true},"library":[{"id":"github:tidewave/tidewave","name":"Tidewave",
      "version":"v3.3.0","label":"AppImage · x86_64","file":"Tidewave-3.3.0-x86_64.AppImage","installed_at":1700000000}]}"#;
    let firmware = |s: &Session| s.store().get_system_firmware();
    let packages = |s: &Session| s.store().get_system_packages();
    for shell in [Shell::Desktop, Shell::Mobile] {
        let s = start_with("linux-x64-fedora", shell, Some(OLD_TIDEWAVE));
        s.app.check_updates(&s.ui, false);
        s.app.check_system(&s.ui, false);
        assert_eq!((packages(&s), firmware(&s)), (6, 1), "{shell:?}: five packages and a Flatpak, and a keyboard");
        s.store().set_page(4);
        assert!(s.has("Update system") && s.has("Update firmware"), "{shell:?}");
        // The system alone: the firmware still waits.
        s.click("Update system");
        assert_eq!((packages(&s), firmware(&s)), (0, 1), "{shell:?}");
        assert_eq!(s.store().get_toast(), "Updates installed.", "not an error, and not \"up to date\"");
        assert!(!s.has("Update system") && s.has("Update firmware"), "{shell:?}");
        assert_eq!(s.store().get_system_headline(), "1 update available");
        // Then the firmware alone.
        s.click("Update firmware");
        assert_eq!((packages(&s), firmware(&s)), (0, 0), "{shell:?}");
        assert_eq!(s.store().get_toast(), "The system is up to date.");
        assert!(s.store().get_system_log().contains("Updating through fwupd"));
        assert!(!s.has("Update firmware"));
    }

    // In the Library: the apps alone, the system and its firmware untouched.
    let s = start_with("linux-x64-fedora", Shell::Desktop, Some(OLD_TIDEWAVE));
    s.app.check_updates(&s.ui, false);
    s.app.check_system(&s.ui, false);
    s.store().set_page(2);
    assert!(s.has("Update all") && s.has("Update apps"));
    s.click("Update apps");
    assert_ne!(s.saved().shared.library[0].version, "v3.3.0", "the app is updated");
    assert_eq!((packages(&s), firmware(&s)), (6, 1), "and nothing else");
    // And everything, firmware too.
    let s = start_with("linux-x64-fedora", Shell::Desktop, Some(OLD_TIDEWAVE));
    s.app.check_updates(&s.ui, false);
    s.app.check_system(&s.ui, false);
    s.store().set_page(2);
    s.click("Update all");
    assert_ne!(s.saved().shared.library[0].version, "v3.3.0");
    assert_eq!((packages(&s), firmware(&s)), (0, 0));
}

/// The TV's Library has all three of its buttons on the screen, the last one whole,
/// and an app's long name ends before the first of them.
#[test]
fn the_tv_librarys_update_buttons_all_fit_on_the_screen() {
    const NAME: &str = "Tidewave, with a name that goes on for a good deal longer than most";
    let state = format!(
        r#"{{"settings":{{"welcomed":true}},"library":[{{"id":"github:tidewave/tidewave","name":"{NAME}",
      "version":"v3.3.0","label":"AppImage · x86_64","file":"Tidewave-3.3.0-x86_64.AppImage","installed_at":1700000000}}]}}"#
    );
    let s = start_with("linux-x64-fedora", Shell::Tv, Some(&state));
    s.app.check_updates(&s.ui, false);
    s.app.check_system(&s.ui, false);
    s.store().set_page(2);
    s.press(Key::DownArrow);
    s.press(Key::DownArrow);
    assert!(s.has("Update all") && s.has("Update apps") && s.has("Check again"));
    assert_fits(&s, "the TV's library");
    let root = s.ui.root_element();
    let left_of = |label: &str| {
        let found = root.query_descendants().match_accessible_label(label).find_all();
        found.iter().map(|e| e.absolute_position().x).fold(f32::MAX, f32::min)
    };
    // The name is on the app's tile too; the large one at the top is the tallest.
    let names = root.query_descendants().match_accessible_label(NAME).find_all();
    let large = names.iter().max_by(|a, b| a.size().height.total_cmp(&b.size().height)).expect("the app's name");
    let ends = large.absolute_position().x + large.size().width;
    assert!(ends <= left_of("Update all"), "the name ends at {ends}, the buttons start at {}", left_of("Update all"));
}

/// On a TV the same buttons are side by side, and the remote reaches each.
#[test]
fn a_tv_remote_reaches_update_system_and_update_firmware() {
    let s = start("linux-x64-fedora", Shell::Tv);
    s.app.check_system(&s.ui, false);
    s.store().set_page(4);
    assert!(s.has("Update system") && s.has("Update firmware") && s.has("Check again"));
    // Right once from the first button is the firmware's; OK installs it alone.
    s.press(Key::RightArrow);
    s.press(Key::Return);
    assert_eq!((s.store().get_system_packages(), s.store().get_system_firmware()), (6, 0));
    // The system's is now the only one that leads: OK on the first button.
    s.press(Key::LeftArrow);
    s.press(Key::Return);
    assert_eq!(s.store().get_system_packages(), 0);
    assert!(!s.has("Update system") && !s.has("Update firmware"));
}

/// One part installed and waiting for a restart, the other still to do: the restart is
/// offered beside the update, on every layout, and the TV's remote reaches both.
#[test]
fn a_restart_is_offered_while_the_other_part_still_waits() {
    let platform = Platform::preset("linux-x64-fedora").unwrap();
    let machine = || crumpet_fetch_install::os::demo_host(&platform).file("/run/reboot-required", "");
    let seed = Some(r#"{"settings":{"welcomed":true}}"#);
    for shell in [Shell::Desktop, Shell::Mobile, Shell::Tv] {
        let s = start_on("linux-x64-fedora", shell, seed, Some(Arc::new(machine())));
        s.app.check_system(&s.ui, false);
        s.store().set_page(4);
        assert!(s.has("Update system") && s.has("Update firmware") && s.has("Restart now"), "{shell:?}");
    }
    // On the TV: system, firmware, restart, in that order; the third asks before restarting.
    let s = start_on("linux-x64-fedora", Shell::Tv, seed, Some(Arc::new(machine())));
    s.app.check_system(&s.ui, false);
    s.store().set_page(4);
    s.press(Key::RightArrow);
    s.press(Key::RightArrow);
    s.press(Key::Return);
    assert_ne!(s.store().get_gate(), 0, "the restart asks first");
    assert_eq!((s.store().get_system_packages(), s.store().get_system_firmware()), (6, 1), "nothing was installed");
}
