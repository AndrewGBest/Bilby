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

/// An update that was cut off (the power went) left the system's packages half set
/// up: said on every layout, with a button that puts it right.
#[test]
fn what_a_cut_off_update_left_is_said_and_repaired() {
    let platform = Platform::preset("linux-x64-debian").unwrap();
    let machine = || {
        crumpet_fetch_install::os::demo_host(&platform)
            .command("dpkg --audit", 0, "The following packages are only half configured:\n libc6\n")
            .then("dpkg --audit", 0, "")
    };
    let seed = Some(r#"{"settings":{"welcomed":true}}"#);
    for shell in [Shell::Desktop, Shell::Mobile, Shell::Tv] {
        let host = Arc::new(machine());
        let s = start_on("linux-x64-debian", shell, seed, Some(host.clone()));
        s.app.check_system(&s.ui, false);
        assert_eq!(s.store().get_system_headline(), "An earlier update did not finish", "{shell:?}");
        assert!(s.store().get_system_detail().starts_with("An earlier update was cut off before it finished."));
        s.store().set_page(4);
        // Repair comes first: updating is offered again once it is done.
        assert!(s.has("Repair") && !s.has("Update system"), "{shell:?}");
        match shell {
            Shell::Tv => s.press(Key::Return),
            _ => s.click("Repair"),
        }
        let ran = host.streamed.lock().unwrap().clone();
        assert_eq!(ran.len(), 1, "{shell:?}: {ran:?}");
        assert!(ran[0].starts_with("pkexec sh -c dpkg --configure -a"), "{ran:?}");
        assert_eq!(s.store().get_toast(), "Repaired. Updates can be installed again.");
        assert!(!s.has("Repair") && s.has("Update system"), "{shell:?}");
        assert_ne!(s.store().get_system_headline(), "An earlier update did not finish");
    }
}

/// A whole-image system that came back from its restart on the old image: another
/// restart is not asked for, what happened is said, and nothing is tried again by
/// itself.
#[test]
fn a_restart_that_did_not_take_the_update_in_is_said() {
    let platform = Platform::preset("linux-x64-fedora").unwrap();
    let old = r#"{"deployments":[{"booted":true,"checksum":"old"}]}"#;
    let available = "AvailableUpdate:\n        Version: 44.2 (2026-12-10T01:02:03Z)\n           Diff: 3 upgraded\n";
    let machine = || {
        crumpet_fetch_install::os::demo_host(&platform)
            .file("/run/ostree-booted", "")
            .file("/proc/sys/kernel/random/boot_id", "this-run\n")
            .program("rpm-ostree")
            .command("rpm-ostree status --json", 0, old)
            .command("rpm-ostree upgrade --check", 0, available)
            .command(
                "journalctl -b -1 -u ostree-finalize-staged.service -p err -o cat --no-pager -n 5",
                0,
                "error: Installing kernel: No space left on device\n",
            )
            .command("flatpak update --user", 0, "Nothing to do.\n")
            .command("flatpak update --system", 0, "Nothing to do.\n")
            .command("fwupdmgr get-updates --json --no-unreported-check", 2, "")
    };
    let seed = Some(r#"{"settings":{"welcomed":true,"auto_update":true}}"#);
    for shell in [Shell::Desktop, Shell::Mobile, Shell::Tv] {
        let host = Arc::new(machine());
        let s = start_on("linux-x64-fedora", shell, seed, Some(host.clone()));
        // Before the restart, the new image was waiting.
        std::fs::create_dir_all(&s.dirs.cache).unwrap();
        std::fs::write(s.dirs.cache.join("restart-waiting"), "the-run-before\nnew\nold\nwaiting\n").unwrap();
        s.app.check_system(&s.ui, false);
        let detail = s.store().get_system_detail().to_string();
        assert!(
            detail.starts_with("The last update was not applied when this device restarted. error: Installing kernel: No space left on device Updating again has another try."),
            "{shell:?}: {detail}"
        );
        assert!(host.streamed.lock().unwrap().is_empty(), "not put in place again with nobody there");
        s.store().set_page(4);
        assert!(s.has("Update system") && !s.has("Restart now"), "{shell:?}");
    }
    // With the same image still in place and not running, a restart is not offered
    // again: the headline says what happened.
    let stuck = r#"{"deployments":[{"booted":false,"checksum":"new"},{"booted":true,"checksum":"old"}]}"#;
    let host = Arc::new(machine().command("rpm-ostree status --json", 0, stuck));
    let s = start_on("linux-x64-fedora", Shell::Desktop, seed, Some(host));
    std::fs::create_dir_all(&s.dirs.cache).unwrap();
    std::fs::write(s.dirs.cache.join("restart-waiting"), "the-run-before\nnew\nold\nwaiting\n").unwrap();
    s.app.check_system(&s.ui, false);
    assert_eq!(s.store().get_system_headline(), "The update was not applied when this device restarted");
    s.store().set_page(4);
    assert!(!s.has("Restart now"));
}

/// "Update automatically" installs what needs no password with nobody there. Not on
/// the battery, and never a move to a whole new release; asked for, an update goes
/// ahead on a battery with enough in it, and not on one nearly empty.
#[test]
fn nothing_is_updated_by_itself_on_the_battery_or_to_a_new_release() {
    let platform = Platform::preset("linux-x64-fedora").unwrap();
    let running = r#"{"deployments":[{"booted":true,"checksum":"old","origin":"fedora:fedora/44/x86_64/kinoite"}]}"#;
    let available = "AvailableUpdate:\n        Version: 44.2 (2026-12-10T01:02:03Z)\n           Diff: 3 upgraded\n";
    let machine = |percent: &str| {
        crumpet_fetch_install::os::demo_host(&platform)
            .file("/run/ostree-booted", "")
            .program("rpm-ostree")
            .command("rpm-ostree status --json", 0, running)
            .command("rpm-ostree upgrade --check", 0, available)
            .command("flatpak update --user", 0, "Nothing to do.\n")
            .command("flatpak update --system", 0, "Nothing to do.\n")
            .command("fwupdmgr get-updates --json --no-unreported-check", 2, "")
            .file("/sys/class/power_supply/BAT0/type", "Battery\n")
            .file("/sys/class/power_supply/BAT0/status", if percent.is_empty() { "Full\n" } else { "Discharging\n" })
            .file("/sys/class/power_supply/BAT0/capacity", if percent.is_empty() { "100" } else { percent })
    };
    let seed = Some(r#"{"settings":{"welcomed":true,"auto_update":true}}"#);
    let ran = |host: &Arc<crumpet_fetch_install::os::FakeHost>| host.streamed.lock().unwrap().clone();
    // Plugged in: installed with nobody asking.
    let host = Arc::new(machine(""));
    let s = start_on("linux-x64-fedora", Shell::Desktop, seed, Some(host.clone()));
    s.app.check_system(&s.ui, false);
    assert_eq!(ran(&host), ["rpm-ostree upgrade"]);
    // On the battery: left alone, and nothing is said about it. Asked for, it goes
    // ahead, and says to keep the device on.
    let host = Arc::new(machine("64"));
    let s = start_on("linux-x64-fedora", Shell::Desktop, seed, Some(host.clone()));
    s.app.check_system(&s.ui, false);
    assert!(ran(&host).is_empty());
    assert_eq!(s.store().get_toast(), "");
    s.app.update_system(&s.ui);
    assert_eq!(ran(&host), ["rpm-ostree upgrade"]);
    assert!(s.store().get_system_log().contains("running on its battery (64%)"), "{}", s.store().get_system_log());
    // Nearly empty: not even when asked.
    let host = Arc::new(machine("12"));
    let s = start_on("linux-x64-fedora", Shell::Desktop, seed, Some(host.clone()));
    s.app.check_system(&s.ui, false);
    s.app.update_system(&s.ui);
    assert!(ran(&host).is_empty());
    assert!(s.store().get_toast().contains("The battery is at 12%"), "{}", s.store().get_toast());
    assert_eq!(s.store().get_system_headline(), "1 update available", "still waiting");

    // A whole new release: offered, never begun by itself.
    let about = "NAME=\"Fedora Linux\"\nID=fedora\nVERSION_ID=44\nVARIANT=\"Kinoite\"\nVARIANT_ID=kinoite\n";
    let list = r#"[{"version":"44","variant":"Kinoite"},{"version":"45","variant":"Kinoite"}]"#;
    let mut host = machine("")
        .file("/etc/os-release", about)
        .program("curl")
        .program("ostree")
        .command("rpm-ostree upgrade --check", 77, "No updates available.\n")
        .command("ostree remote refs fedora", 0, "fedora:fedora/45/x86_64/kinoite\n");
    let curl: Vec<String> = host.commands.keys().filter(|line| line.starts_with("curl ")).cloned().collect();
    assert!(curl.is_empty(), "the made-up machine has no answer for the release list yet");
    host = host.command("curl -fsSL --max-time 20 https://fedoraproject.org/releases.json", 0, list);
    let host = Arc::new(host);
    let s = start_on("linux-x64-fedora", Shell::Desktop, seed, Some(host.clone()));
    s.app.check_system(&s.ui, false);
    assert_eq!(s.store().get_system_headline(), "Fedora Kinoite 45 is available");
    assert!(ran(&host).is_empty(), "a new release is the person's to begin");
}

/// The system is asked to stay on (no shutting down, no sleep, no closed lid) for as
/// long as something is being installed, and let go when it is done: once each, for
/// an update of the system and for an app.
#[test]
fn the_device_is_kept_on_while_something_is_installed() {
    let s = start("linux-x64-debian", Shell::Desktop);
    assert!(s.awake.lock().unwrap().is_empty(), "nothing to stay on for");
    s.app.check_system(&s.ui, false);
    assert!(s.awake.lock().unwrap().is_empty(), "looking is not installing");
    s.app.update_system(&s.ui);
    assert_eq!(*s.awake.lock().unwrap(), [true, false]);
    let s = start("linux-x64-debian", Shell::Desktop);
    s.click("Lumen");
    s.click("Install Debian package · x86_64");
    assert_eq!(s.store().get_install_state(), 2);
    assert_eq!(*s.awake.lock().unwrap(), [true, false]);
}
