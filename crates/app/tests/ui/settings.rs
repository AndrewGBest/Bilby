//! Settings, and that they are remembered.

use super::*;

#[test]
fn settings_apply_immediately_and_survive_a_restart() {
    let s = start("linux-x64-debian", Shell::Desktop);
    s.click("Settings");
    assert_eq!(s.store().get_page(), 3);

    s.click("Light");
    assert_eq!(s.ui.global::<Theme>().get_mode(), 1);
    assert_eq!(s.saved().settings.theme, "light");

    assert!(!s.store().get_include_prereleases());
    s.activate("Include pre-releases");
    assert!(s.store().get_include_prereleases());
    assert!(s.saved().settings.include_prereleases);

    assert!(!s.store().get_has_token());
    s.store().invoke_save_token("  ghp_example  ".into());
    assert!(s.store().get_has_token());
    assert_eq!(s.saved().shared.sign_ins.github_token, "ghp_example");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&s.state_file).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "the file holding the token is private");
    }
    // (The GitHub card is far down the Settings page, so it is pressed through its action.)
    s.store().invoke_save_token("".into());
    assert!(!s.store().get_has_token());
    assert_eq!(s.saved().shared.sign_ins.github_token, "");

    // A second launch on the same files comes back the same way.
    let saved = std::fs::read_to_string(&s.state_file).unwrap();
    let again = start_with("linux-x64-debian", Shell::Desktop, Some(&saved));
    assert_eq!(again.store().get_theme_mode(), 1);
    assert!(again.store().get_include_prereleases());
}

#[test]
fn clearing_the_cache_only_touches_the_cache() {
    let s = start("linux-x64-debian", Shell::Desktop);
    let cached = s.dirs.cache.join("http").join("x.json");
    std::fs::create_dir_all(cached.parent().unwrap()).unwrap();
    std::fs::write(&cached, "{}").unwrap();
    std::fs::create_dir_all(&s.dirs.downloads).unwrap();
    let keep = s.dirs.downloads.join("keep.bin");
    std::fs::write(&keep, "x").unwrap();
    s.store().invoke_clear_cache();
    assert!(!cached.exists());
    assert!(keep.is_file());
    assert_eq!(s.store().get_toast(), "Cached catalog data cleared");
}

#[test]
fn a_settings_file_that_cannot_be_written_is_reported_not_fatal() {
    let s = start("linux-x64-debian", Shell::Desktop);
    // Replace the config directory with a plain file: saving must now fail.
    let config = s.state_file.parent().unwrap().to_path_buf();
    std::fs::remove_dir_all(&config).unwrap();
    std::fs::write(&config, "in the way").unwrap();
    s.store().invoke_set_prereleases(true);
    assert!(s.store().get_toast_is_error());
    assert!(s.store().get_toast().starts_with("Couldn't save your settings"));
    assert!(s.store().get_include_prereleases(), "the choice still applies for this session");
    assert!(s.has("Tidewave") || s.store().get_page() == 0, "and the app carries on");
}

#[test]
fn the_country_for_prices_can_be_chosen_and_is_remembered() {
    let s = start("linux-x64-debian", Shell::Desktop);
    // The system's own to begin with, named; then the countries on offer.
    let choices = s.store().get_countries();
    assert!(choices.row_count() > 40);
    assert!(choices.row_data(0).unwrap().on && choices.row_data(0).unwrap().id.is_empty());
    assert_eq!(s.store().get_country_name(), choices.row_data(0).unwrap().label);
    s.store().invoke_set_country("CA".into());
    assert_eq!(s.saved().settings.country, "CA");
    assert_eq!(s.store().get_country_name(), "Canada");
    let on: Vec<String> = s.store().get_countries().iter().filter(|c| c.on).map(|c| c.id.to_string()).collect();
    assert_eq!(on, ["CA"]);
    // Not a country on offer: nothing changes.
    s.store().invoke_set_country("ZZ".into());
    s.store().invoke_set_country("../x".into());
    assert_eq!(s.saved().settings.country, "CA");
    // A remote steps through them, both ways and round the ends; "" is the system's own.
    s.store().invoke_step_country(true);
    assert_eq!(s.saved().settings.country, "MX");
    s.store().invoke_step_country(false);
    s.store().invoke_step_country(false);
    assert_eq!(s.saved().settings.country, "US");
    s.store().invoke_step_country(false);
    assert_eq!(s.saved().settings.country, "");
    s.store().invoke_step_country(false);
    assert_eq!(s.saved().settings.country, "NZ");
    s.store().invoke_set_country("".into());
    assert!(s.store().get_countries().row_data(0).unwrap().on);
}

#[test]
fn settings_come_in_sections_and_windows_apps_have_choices_of_their_own() {
    // On a desktop: one section at a time. General first; a setting elsewhere is in its section.
    let s = start("linux-x64-debian", Shell::Desktop);
    s.click("Settings");
    assert_eq!(s.store().get_settings_section(), 0);
    assert!(!ElementHandle::find_by_accessible_label(&s.ui, "Include pre-releases").any(|_| true));
    s.click("What is shown");
    assert_eq!(s.store().get_settings_section(), 2);
    assert!(ElementHandle::find_by_accessible_label(&s.ui, "Include pre-releases").any(|_| true));
    // Going to Settings again opens it on General.
    s.click("Library");
    s.click("Settings");
    assert_eq!(s.store().get_settings_section(), 0);
    // The Windows section is only offered where Windows apps can run; not on this stand-in.
    assert!(!s.has("Windows apps"));

    // How Windows apps run is kept where their launchers read it, and shown back.
    assert_eq!((s.store().get_windows_proton(), s.store().get_windows_overlay()), (0, false));
    s.store().invoke_set_windows_proton(1);
    s.store().invoke_set_windows_overlay(true);
    assert_eq!((s.store().get_windows_proton(), s.store().get_windows_overlay()), (1, true));
    let kept = std::fs::read_to_string(crumpet_fetch_install::winrun::general_choices(&s.dirs)).unwrap();
    assert!(kept.contains("export PROTONPATH=GE-Proton") && kept.contains("export MANGOHUD=1"), "{kept}");
    s.store().invoke_set_windows_proton(0);
    s.store().invoke_set_windows_overlay(false);
    assert!(!crumpet_fetch_install::winrun::general_choices(&s.dirs).exists(), "nothing chosen leaves no file");
    // An app that is not installed has no choices to change.
    s.store().invoke_set_windows_app("github:nobody/nothing".into(), 2, 1);
    assert_eq!(s.store().get_windows_installed().row_count(), 0);

    // On a TV: the sections are a list on the left. Left goes to it, Down along it,
    // Right into the section pointed at.
    let tv = start_with("linux-tv", Shell::Tv, Some(r#"{"settings":{"welcomed":true,"reduce_motion":true}}"#));
    // (Up past today's picks, to search, to the tabs.)
    for key in
        [Key::UpArrow, Key::UpArrow, Key::UpArrow, Key::RightArrow, Key::RightArrow, Key::RightArrow, Key::Return]
    {
        tv.press(key);
    }
    assert_eq!(tv.store().get_page(), 3);
    assert!(tv.has("What is shown") && tv.has("This TV"));
    // Left, Down to Family, Right: the first setting of that section is the one OK
    // changes. Windows apps, which do not run on this TV, is stepped over on the way.
    tv.press(Key::LeftArrow);
    for _ in 0..5 {
        tv.press(Key::DownArrow);
    }
    tv.press(Key::RightArrow);
    assert!(!tv.saved().settings.family_mode);
    tv.press(Key::Return);
    assert!(tv.saved().settings.family_mode, "Family's first setting is family mode");
    // In the list of sections, OK does not change a setting.
    tv.press(Key::LeftArrow);
    tv.press(Key::Return);
    assert!(tv.saved().settings.family_mode);
    // Above the first section is This TV, its own page, as on a desktop or a phone.
    tv.press(Key::LeftArrow);
    // (From Family: Accounts, Privacy, What is shown, Sources, General, This TV.)
    for _ in 0..6 {
        tv.press(Key::UpArrow);
    }
    tv.press(Key::Return);
    assert_eq!(tv.store().get_page(), 4);
}

#[test]
fn the_layout_chosen_in_settings_is_remembered_and_switches_at_once() {
    // A desktop computer on which the TV layout was chosen earlier starts in it.
    let seed = r#"{"settings":{"welcomed":true,"interface":"tv"}}"#;
    let (ui, app, state_file) = start_unforced("linux-x64-debian", seed, false);
    let store = ui.global::<Store>();
    assert_eq!(ui.get_effective(), Shell::Tv);
    assert_eq!((store.get_interface_mode(), store.get_device_name().as_str()), (2, "This TV"));
    let websites = |store: &Store| store.get_tv_rows().iter().any(|row| row.title == "Web apps");
    assert!(websites(&store), "web apps are offered on a TV");

    // Back to the desktop layout: asked about first, then at once, and saved.
    app.set_interface(&ui, 1);
    assert_eq!((ui.get_effective(), store.get_gate()), (Shell::Tv, 1));
    app.gate_answer(&ui, true);
    assert_eq!(ui.get_effective(), Shell::Desktop);
    assert_eq!(store.get_device_name(), "This Linux computer");
    assert_eq!(
        State::load(&crumpet_store::state::Files::of(state_file.parent().unwrap().parent().unwrap(), "store", true))
            .settings
            .interface,
        "desktop"
    );
    assert!(websites(&store), "and on a computer, to open in its own browser");

    // "Automatic" on a device that is a TV is the TV layout; "Desktop" there is honoured.
    let (tv, tv_app, _) = start_unforced("android-tv", r#"{"settings":{"welcomed":true}}"#, false);
    assert_eq!(tv.get_effective(), Shell::Tv);
    tv_app.set_interface(&tv, 1);
    tv_app.gate_answer(&tv, true);
    assert_eq!(tv.get_effective(), Shell::Desktop);
    tv_app.set_interface(&tv, 0);
    assert_eq!(tv.get_effective(), Shell::Tv);

    // "Phone" is the phone's layout at any width, and what is offered stays what
    // suits a computer: the same rows, the same device. It is kept for next time.
    let (wide, wide_app, wide_state) = start_unforced("linux-x64-debian", r#"{"settings":{"welcomed":true}}"#, false);
    wide.window().set_size(slint::LogicalSize::new(1280.0, 800.0));
    assert_eq!(wide.get_effective(), Shell::Desktop);
    wide_app.set_interface(&wide, 3);
    assert_eq!((wide.get_effective(), wide.global::<Store>().get_interface_mode()), (Shell::Mobile, 3));
    assert_eq!(wide.global::<Store>().get_device_name(), "This Linux computer");
    assert_eq!(
        State::load(&crumpet_store::state::Files::of(wide_state.parent().unwrap().parent().unwrap(), "store", true))
            .settings
            .interface,
        "phone"
    );
    let (again, _, _) =
        start_unforced("linux-x64-debian", r#"{"settings":{"welcomed":true,"interface":"phone"}}"#, false);
    again.window().set_size(slint::LogicalSize::new(1280.0, 800.0));
    assert_eq!(again.get_effective(), Shell::Mobile);
}

#[test]
fn a_controller_on_an_ordinary_desktop_gets_one_question() {
    let seed = r#"{"settings":{"welcomed":true}}"#;
    let (ui, _app, state_file) = start_unforced("linux-x64-arch", seed, true);
    let store = ui.global::<Store>();
    assert!(store.get_ask_tv());
    assert_eq!(ui.get_effective(), Shell::Desktop, "nothing changes until it is answered");
    store.invoke_answer_tv(false);
    assert!(!store.get_ask_tv());
    let saved =
        State::load(&crumpet_store::state::Files::of(state_file.parent().unwrap().parent().unwrap(), "store", true))
            .settings;
    assert!(saved.asked_about_tv && saved.interface.is_empty());

    // It is not asked again, with or without the controller.
    let again = std::fs::read_to_string(&state_file).unwrap();
    let (later, _, _) = start_unforced("linux-x64-arch", &again, true);
    assert!(!later.global::<Store>().get_ask_tv());

    // Saying yes switches to the TV layout and remembers it.
    let (yes, _app, yes_file) = start_unforced("linux-x64-arch", seed, true);
    yes.global::<Store>().invoke_answer_tv(true);
    assert_eq!(yes.get_effective(), Shell::Tv);
    assert_eq!(
        State::load(&crumpet_store::state::Files::of(yes_file.parent().unwrap().parent().unwrap(), "store", true))
            .settings
            .interface,
        "tv"
    );

    // No controller, or a device already known to be a TV: no question.
    assert!(!start_unforced("linux-x64-arch", seed, false).0.global::<Store>().get_ask_tv());
    assert!(!start_unforced("android-tv", seed, true).0.global::<Store>().get_ask_tv());
}

#[test]
fn an_appimage_adds_itself_to_the_app_menu_and_can_be_told_not_to() {
    init_backend();
    let dirs = dirs_in(&temp_root());
    let options = Options {
        demo: true,
        inline: true,
        platform: Some(Platform::preset("linux-x64-debian").unwrap()),
        dirs: Some(dirs.clone()),
        self_program: Some(PathBuf::from("/home/someone/bilby.AppImage")),
        ..Default::default()
    };
    let (ui, _app) = build(&options).unwrap();
    let entry = crumpet_fetch_install::install::self_entry_path(&dirs);
    assert!(std::fs::read_to_string(&entry).unwrap().contains("Exec=\"/home/someone/bilby.AppImage\""));
    let store = ui.global::<Store>();
    assert!(store.get_can_register() && store.get_in_menu());

    // Turning it off in Settings removes the entry, and it stays off.
    store.invoke_set_in_menu(false);
    assert!(!entry.exists() && !store.get_in_menu());
    let (again, _app) = build(&options).unwrap();
    assert!(!entry.exists() && !again.global::<Store>().get_in_menu(), "the next start respects the choice");
    again.global::<Store>().invoke_set_in_menu(true);
    assert!(entry.exists());

    // Started any other way (from source, a package), there is nothing to add and no setting.
    let plain = start("linux-x64-debian", Shell::Desktop);
    assert!(!plain.store().get_can_register());
    assert!(!crumpet_fetch_install::install::self_entry_path(&plain.dirs).exists());
}

#[test]
fn motion_can_be_turned_down_and_the_choice_is_kept() {
    let s = start("linux-x64-debian", Shell::Desktop);
    assert!(!s.ui.global::<Theme>().get_reduce_motion(), "things move unless asked not to");
    s.store().invoke_set_reduce_motion(true);
    assert!(s.ui.global::<Theme>().get_reduce_motion());
    assert!(s.saved().settings.reduce_motion);
    assert_eq!(s.ui.global::<Theme>().get_smooth(), 0, "with it on, nothing takes time");

    // A download shows how far along it is on the button that started it.
    s.app.open(&s.ui, "github:lumen-labs/lumen");
    assert!(s.store().get_options().row_count() > 0);
    s.store().invoke_install(0);
    assert_eq!(s.store().get_install_state(), 2, "the demo download finishes at once");
}

#[test]
fn recommending_the_apps_everyone_knows_can_be_switched_off() {
    let s = start("linux-x64-debian", Shell::Desktop);
    assert!(s.store().get_show_essentials(), "on to begin with");
    s.store().invoke_set_essentials(false);
    assert!(!s.store().get_show_essentials() && s.saved().settings.hide_essentials);
    s.store().invoke_set_essentials(true);
    assert!(s.store().get_show_essentials() && !s.saved().settings.hide_essentials);
    // On a TV it is a row in Settings.
    let tv = start_with("linux-tv", Shell::Tv, Some(r#"{"settings":{"welcomed":true,"reduce_motion":true}}"#));
    // Up past today's picks first.
    tv.press(Key::UpArrow);
    tv.press(Key::UpArrow);
    tv.press(Key::UpArrow);
    tv.press(Key::RightArrow);
    tv.press(Key::RightArrow);
    tv.press(Key::RightArrow);
    tv.press(Key::Return);
    tv.tv_down_to("Recommend the apps everyone knows, on Home and in searches");
    tv.press(Key::Return);
    assert!(tv.saved().settings.hide_essentials, "OK on the row switches it off");
}

#[test]
fn the_downloads_folder_can_be_chosen_and_each_download_can_ask() {
    init_backend();
    let root = temp_root();
    let dirs = dirs_in(&root);
    std::fs::create_dir_all(dirs.config.join("store")).unwrap();
    std::fs::write(
        dirs.config.join("store").join("demo-settings.json"),
        r#"{"settings":{"welcomed":true,"warned_sources":["github"]}}"#,
    )
    .unwrap();
    let state_file = dirs.config.join("store").join("demo-settings.json");
    // The folder chooser: answers with whatever the test last put here.
    let answer: Arc<Mutex<crumpet_store::Picked>> = Arc::new(Mutex::new(crumpet_store::Picked::Cancelled));
    let asked: Arc<Mutex<usize>> = Arc::default();
    let (reply, count) = (answer.clone(), asked.clone());
    let options = Options {
        demo: true,
        inline: true,
        platform: Platform::preset("linux-x64-debian"),
        shell: Some(Shell::Desktop),
        dirs: Some(dirs.clone()),
        opener: Some(Arc::new(|_: &std::path::Path| Ok(()))),
        picker: Some(Arc::new(move |_: &std::path::Path| {
            *count.lock().unwrap() += 1;
            reply.lock().unwrap().clone()
        })),
        ..Default::default()
    };
    let (ui, app) = build(&options).unwrap();
    let store = ui.global::<Store>();
    let saved = || {
        State::load(&crumpet_store::state::Files::of(state_file.parent().unwrap().parent().unwrap(), "store", true))
            .settings
    };

    // To begin with: the usual folder, and no questions.
    assert_eq!(store.get_downloads_dir(), dirs.downloads.display().to_string().as_str());
    assert!(!store.get_downloads_custom() && !store.get_ask_where());

    // Choosing a folder: backing out changes nothing; picking one is remembered.
    store.invoke_choose_downloads();
    assert!(saved().downloads_dir.is_empty());
    let chosen = root.join("my downloads");
    std::fs::create_dir_all(&chosen).unwrap();
    *answer.lock().unwrap() = crumpet_store::Picked::Folder(chosen.clone());
    store.invoke_choose_downloads();
    assert_eq!(saved().downloads_dir, chosen.display().to_string());
    assert!(store.get_downloads_custom() && store.get_downloads_dir() == chosen.display().to_string().as_str());

    // A download goes there.
    app.open(&ui, "github:lumen-labs/lumen");
    store.invoke_install(0);
    assert!(std::fs::read_dir(&chosen).unwrap().count() >= 1, "the file was saved in the chosen folder");
    assert!(!dirs.downloads.exists(), "and not in the usual one");

    // A path can be typed instead; one that cannot be used is refused.
    store.invoke_set_downloads("relative/folder".into());
    assert!(store.get_toast().contains("cannot be used"), "{}", store.get_toast());
    assert_eq!(saved().downloads_dir, chosen.display().to_string());
    store.invoke_set_downloads("".into());
    assert!(saved().downloads_dir.is_empty() && !store.get_downloads_custom());

    // Asking each time: off until switched on; then each download asks first.
    let before = *asked.lock().unwrap();
    store.invoke_set_ask_where(true);
    assert!(saved().ask_where);
    let once = root.join("just this once");
    std::fs::create_dir_all(&once).unwrap();
    *answer.lock().unwrap() = crumpet_store::Picked::Folder(once.clone());
    app.open(&ui, "github:kestrel-sh/kestrel");
    store.invoke_install(0);
    assert_eq!(*asked.lock().unwrap(), before + 1);
    assert!(std::fs::read_dir(&once).unwrap().count() >= 1, "saved where the person said");
    assert!(saved().downloads_dir.is_empty(), "a one-off answer does not change the setting");
    // Backing out of the question cancels the download.
    *answer.lock().unwrap() = crumpet_store::Picked::Cancelled;
    app.open(&ui, "github:tidewave/tidewave");
    store.invoke_install(0);
    assert_eq!(store.get_install_state(), 0, "nothing was started");
    // The folder chosen once goes with that download only: the next, not asked, goes
    // to the usual folder.
    store.invoke_set_ask_where(false);
    let in_once = std::fs::read_dir(&once).unwrap().count();
    app.open(&ui, "github:lumen-labs/lumen");
    store.invoke_install(0);
    assert_eq!(std::fs::read_dir(&once).unwrap().count(), in_once, "nothing more where it was asked once");
    assert!(dirs.downloads.exists() && std::fs::read_dir(&dirs.downloads).unwrap().count() >= 1);
}

#[test]
fn a_list_on_the_persons_own_server_can_be_added_and_its_apps_installed() {
    let s = start("linux-x64-debian", Shell::Desktop);
    let address = crumpet_fetch::demo::OWN_SOURCE;
    assert_eq!(s.store().get_own_sources().row_count(), 0);

    // An address that is not such a list is refused, with the reason, and nothing is kept.
    s.store().invoke_add_own_source("https://workshop.example/not-a-list".into());
    assert!(s.store().get_toast().starts_with("Not added."), "{}", s.store().get_toast());
    s.store().invoke_add_own_source("ftp://workshop.example/apps.json".into());
    assert!(s.store().get_toast().contains("not a web address"), "{}", s.store().get_toast());
    assert!(s.saved().settings.own_sources.is_empty());

    // The real one is fetched, named by what it calls itself, and remembered.
    s.store().invoke_add_own_source(address.into());
    assert!(s.store().get_toast().contains("Added “Workshop apps”: 1 app"), "{}", s.store().get_toast());
    let kept = s.saved().settings.own_sources;
    assert_eq!((kept[0].name.as_str(), kept[0].url.as_str()), ("Workshop apps", address));
    assert_eq!(s.store().get_own_sources().row_data(0).unwrap().label, "Workshop apps");
    s.store().invoke_add_own_source(address.into());
    assert_eq!(s.saved().settings.own_sources.len(), 1, "not twice");

    // Its apps are searched like any others, and it is a source like any other.
    s.app.search(&s.ui, "gauge");
    let card = s.store().get_results().iter().find(|c| c.id == "own:workshop-apps/gauge").expect("found by searching");
    assert_eq!((card.name.as_str(), card.source.as_str()), ("Gauge", "Workshop apps"));
    assert!(s.store().get_sources().iter().any(|source| source.id == "own"), "and can be switched off with the rest");

    // The file for this device is picked from its name, and installs.
    s.app.open(&s.ui, "own:workshop-apps/gauge");
    assert!(s.store().get_details_error().is_empty(), "{}", s.store().get_details_error());
    assert_eq!(s.option_labels()[0], "Debian package · x86_64");
    s.store().invoke_install(0);
    assert!(s.saved().shared.library.iter().any(|a| a.id == "own:workshop-apps/gauge"));

    // Removing the source takes its apps out of searches; what was installed stays.
    s.store().set_details_open(false);
    s.store().invoke_remove_own_source(address.into());
    assert!(s.saved().settings.own_sources.is_empty());
    s.app.search(&s.ui, "gauge");
    assert!(!s.store().get_results().iter().any(|c| c.id.starts_with("own:")));
    assert!(s.saved().shared.library.iter().any(|a| a.id == "own:workshop-apps/gauge"));
}

#[test]
fn moving_about_makes_quiet_sounds_that_can_be_switched_off() {
    use crumpet_store::sound::Sound;
    init_backend();
    let dirs = dirs_in(&temp_root());
    std::fs::create_dir_all(dirs.config.join("store")).unwrap();
    let state_file = dirs.config.join("store").join("demo-settings.json");
    std::fs::write(&state_file, r#"{"settings":{"welcomed":true}}"#).unwrap();
    let heard: Arc<Mutex<Vec<Sound>>> = Arc::default();
    let record = heard.clone();
    let options = Options {
        demo: true,
        inline: true,
        platform: Platform::preset("linux-tv"),
        shell: Some(Shell::Tv),
        dirs: Some(dirs),
        heard: Some(Arc::new(move |sound| record.lock().unwrap().push(sound))),
        ..Default::default()
    };
    let (ui, _app) = build(&options).unwrap();
    ui.window().set_size(slint::LogicalSize::new(1280.0, 720.0));
    let press = |key: Key| {
        let text: SharedString = key.into();
        ui.window().dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        ui.window().dispatch_event(WindowEvent::KeyReleased { text });
    };
    let store = ui.global::<Store>();
    assert!(store.get_sounds(), "on to begin with");

    // The remote: a tick for each move, a pop for OK, a lower note for Back.
    press(Key::RightArrow);
    press(Key::DownArrow);
    press(Key::Return);
    press(Key::Escape);
    assert_eq!(*heard.lock().unwrap(), [Sound::Move, Sound::Move, Sound::Select, Sound::Back]);

    // Switched off, there is silence, and it is remembered.
    store.invoke_set_sounds(false);
    assert!(
        State::load(&crumpet_store::state::Files::of(state_file.parent().unwrap().parent().unwrap(), "store", true))
            .settings
            .mute_sounds
            && !store.get_sounds()
    );
    heard.lock().unwrap().clear();
    press(Key::RightArrow);
    press(Key::Return);
    press(Key::Escape);
    assert!(heard.lock().unwrap().is_empty());
    // Switching them back on is itself heard.
    store.invoke_set_sounds(true);
    assert_eq!(*heard.lock().unwrap(), [Sound::Toggle]);
}

#[test]
fn the_kind_of_app_offered_first_can_be_chosen_in_settings() {
    let s = start("linux-x64-arch", Shell::Desktop);
    let store = s.store();
    assert!(store.get_prefer_applies() && store.get_prefer_kind() == 0);
    // An app that comes more than one way on this system.
    let (id, first) = ["github:tidewave/tidewave", "github:lumen-labs/lumen", "github:kestrel-sh/kestrel"]
        .into_iter()
        .find_map(|id| {
            s.app.open(&s.ui, id);
            let labels: Vec<String> = store.get_options().iter().map(|o| o.label.to_string()).collect();
            (labels.len() > 1 && labels.iter().skip(1).any(|l| l.contains("AppImage"))).then(|| (id, labels[0].clone()))
        })
        .expect("a demo app whose AppImage is not the first choice on Arch");
    assert!(!first.contains("AppImage"));
    // Asked for, the AppImage leads; it is remembered; Automatic puts things back.
    store.invoke_set_prefer_kind(2);
    assert_eq!(
        State::load(&crumpet_store::state::Files::of(s.state_file.parent().unwrap().parent().unwrap(), "store", true))
            .settings
            .prefer_kind,
        "appimage"
    );
    s.app.open(&s.ui, id);
    assert!(store.get_options().row_data(0).unwrap().label.contains("AppImage"));
    store.invoke_set_prefer_kind(0);
    s.app.open(&s.ui, id);
    assert_eq!(store.get_options().row_data(0).unwrap().label, first.as_str());
}

#[test]
fn settings_say_what_each_source_does_to_keep_the_person_safe() {
    let s = start("linux-x64-arch", Shell::Desktop);
    s.store().set_page(3);
    s.store().set_settings_section(1);
    let sources: Vec<crumpet_store::SourceChoice> = s.store().get_sources().iter().collect();
    let safety: Vec<crumpet_store::SourceSafety> = s.store().get_sources_safety().iter().collect();
    // One set of answers for each source, in the same order as the switches.
    assert_eq!(
        sources.iter().map(|source| source.id.to_string()).collect::<Vec<_>>(),
        safety.iter().map(|source| source.id.to_string()).collect::<Vec<_>>()
    );
    assert!(safety.iter().all(|source| source.facts.row_count() == 5));
    // Folded away until asked for.
    assert!(!s.has("A risk: The AUR has no review process. Other users can report bad packages."));
    s.click("How safe is AUR?");
    assert!(s.has("A risk: The AUR has no review process. Other users can report bad packages."));
}

#[test]
fn a_list_of_apps_goes_to_another_device_and_becomes_favourites_there() {
    // One device has an app installed and one marked.
    let first = start_with("linux-x64-debian", Shell::Desktop, Some(OLD_KESTREL));
    first.app.open(&first.ui, "github:tidewave/tidewave");
    first.store().invoke_toggle_favourite();
    first.store().invoke_save_app_list();
    let saved = first.dirs.downloads.join("crumpet-store-apps.json");
    assert!(first.store().get_toast().starts_with("Your list of apps was saved to "), "{}", first.store().get_toast());
    let text = std::fs::read_to_string(&saved).unwrap();
    assert!(text.contains("github:kestrel-sh/kestrel") && !text.contains("warned_sources"), "no settings go with it");

    // Another device, of another kind, with nothing on it.
    let second = start("windows-x64", Shell::Desktop);
    second.store().invoke_bring_in_app_list();
    assert!(second.store().get_toast().starts_with("There is no list to bring in."), "{}", second.store().get_toast());
    std::fs::create_dir_all(&second.dirs.downloads).unwrap();
    // (Saved by Bilby, under the name it used: still brought in.)
    std::fs::write(second.dirs.downloads.join("bilby-apps.json"), &text).unwrap();
    second.store().invoke_bring_in_app_list();
    assert_eq!(
        second.store().get_toast(),
        "2 apps from your list are now in your favourites. Install them all from there."
    );
    let state = second.saved();
    let marked: Vec<&str> = state.favourites.iter().map(|app| app.id.as_str()).collect();
    assert!(marked.contains(&"github:kestrel-sh/kestrel") && marked.contains(&"github:tidewave/tidewave"));
    assert!(state.library.is_empty(), "nothing is called installed that is not");
    // Brought in again, nothing is doubled; and a file of something else is refused.
    second.store().invoke_bring_in_app_list();
    assert_eq!(second.store().get_toast(), "Everything on that list is already here.");
    std::fs::write(second.dirs.downloads.join("bilby-apps.json"), "{\"something\": 1}").unwrap();
    second.store().invoke_bring_in_app_list();
    assert_eq!(second.store().get_toast(), "That file is not a list of apps saved by Crumpet Store or by winget.");
}

/// A list from a Windows computer (winget's export) brought to a Linux one: each app as
/// this device has it, and those with no version here named.
#[test]
fn a_windows_list_of_apps_becomes_this_devices_versions() {
    let s = start("linux-x64-arch", Shell::Desktop);
    std::fs::create_dir_all(&s.dirs.downloads).unwrap();
    let export = r#"{"Sources":[{"Packages":[{"PackageIdentifier":"Mozilla.Firefox"},{"PackageIdentifier":"VideoLAN.VLC"},
        {"PackageIdentifier":"Some.WindowsOnlyTool"}]}]}"#;
    std::fs::write(s.dirs.downloads.join("bilby-apps.json"), export).unwrap();
    s.store().invoke_bring_in_app_list();
    let toast = s.store().get_toast().to_string();
    assert!(toast.starts_with("2 apps from your list are now in your favourites."), "{toast}");
    assert!(toast.ends_with("No version for this device: WindowsOnlyTool."), "{toast}");
    let marked: Vec<String> = s.saved().shared.favourites.iter().map(|app| app.id.clone()).collect();
    assert!(marked.iter().all(|id| !id.starts_with("winget:")), "this device's versions: {marked:?}");
    assert!(s.saved().shared.favourites.iter().any(|app| app.name == "VLC"));
}

/// Every favourite not here yet is installed in one go, one after another; one that
/// needs the person (an archive to unpack) is named, for its own page.
#[test]
fn favourites_are_installed_in_one_go() {
    let s = start("linux-x64-arch", Shell::Desktop);
    for id in ["github:tidewave/tidewave", "github:kestrel-sh/kestrel"] {
        s.app.open(&s.ui, id);
        s.store().invoke_toggle_favourite();
    }
    assert_eq!(s.store().get_favourites_to_install(), 2);
    s.click("Library");
    s.click("Install all 2 favourites that are not here yet");
    let library: Vec<String> = s.saved().shared.library.iter().map(|app| app.id.clone()).collect();
    assert_eq!(library, ["github:tidewave/tidewave"], "the AppImage, with nobody there");
    let toast = s.store().get_toast().to_string();
    assert!(toast.contains("Open these to install them: Kestrel") || toast.contains("Kestrel"), "{toast}");
    assert_eq!(s.store().get_favourites_to_install(), 1);
}

#[test]
fn settings_say_what_takes_room_and_clear_spent_installers_when_asked() {
    // A package was installed from a file that is still in the downloads folder.
    let seed = r#"{"settings":{"welcomed":true},"library":[{"id":"github:harbor/harbor","name":"Harbor",
        "version":"2.1","file":"harbor_2.1_amd64.deb"}]}"#;
    let s = start_with("linux-x64-debian", Shell::Desktop, Some(seed));
    std::fs::create_dir_all(&s.dirs.downloads).unwrap();
    std::fs::write(s.dirs.downloads.join("harbor_2.1_amd64.deb"), vec![0u8; 2_000_000]).unwrap();
    std::fs::write(s.dirs.downloads.join("mine.txt"), "kept").unwrap();
    assert!(!s.store().get_storage_measured());
    s.store().invoke_measure_storage();
    let rooms: Vec<String> = s.store().get_storage_rooms().iter().map(|room| room.name.to_string()).collect();
    assert!(rooms.contains(&"Downloads".to_string()), "{rooms:?}");
    assert_eq!(
        s.store().get_storage_left(),
        "Installers of apps that are already installed are still in the downloads folder: 1, taking 1.9 MB."
    );
    // Removed only when asked, and only that file.
    s.store().invoke_remove_leftovers();
    assert_eq!(s.store().get_toast(), "Installers removed: 1. Room given back: 1.9 MB.");
    assert!(!s.dirs.downloads.join("harbor_2.1_amd64.deb").exists());
    assert_eq!(std::fs::read_to_string(s.dirs.downloads.join("mine.txt")).unwrap(), "kept");
    assert_eq!((s.store().get_storage_left().as_str(), s.store().get_storage_left_count()), ("", 0));
}

#[test]
fn about_opens_bilbys_licence_and_what_it_owes_others() {
    let s = start("linux-x64-debian", Shell::Desktop);
    s.store().set_page(3);
    s.click("Licences and notices");
    let opened = s.opened.lock().unwrap().last().cloned().expect("a file was opened");
    let text = std::fs::read_to_string(&opened).unwrap();
    assert!(text.starts_with("                    GNU GENERAL PUBLIC LICENSE"), "the licence comes first");
    assert!(text.contains("# Third-party notices"), "then the notices");
    assert!(s.has("Copyright © the Crumpet Store contributors. Crumpet Store is free software: you may share and change it under the GNU General Public License, version 3. It comes with no warranty."));
}

#[test]
fn privacy_shows_the_number_a_review_service_needs_to_remove_ones_reviews() {
    // Nothing to say before a review was written.
    let s = start("linux-x64-debian", Shell::Desktop);
    s.store().set_page(3);
    s.store().set_settings_section(3);
    assert!(!s.has("Reviews you wrote"));
    let number = "0123456789abcdef0123456789abcdef01234567";
    let wrote = start_with(
        "linux-x64-debian",
        Shell::Desktop,
        Some(&format!(r#"{{"settings":{{"welcomed":true}},"reviewer":"{number}"}}"#)),
    );
    wrote.store().set_page(3);
    wrote.store().set_settings_section(3);
    assert!(wrote.has("Reviews you wrote"));
    assert_eq!(wrote.store().get_reviewer_number(), number);
}

/// Two devices keeping their lists in one synced folder: what one has, the other is
/// offered as a favourite, once.
#[test]
fn a_synced_folder_brings_one_devices_apps_to_another() {
    let folder = std::env::temp_dir().join(format!("bilby-ui-sync-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let first = start("linux-x64-arch", Shell::Desktop);
    first.app.open(&first.ui, "github:tidewave/tidewave");
    first.store().invoke_toggle_favourite();
    first.store().invoke_set_sync_folder(folder.to_string_lossy().as_ref().into());
    assert_eq!(first.store().get_sync_folder(), folder.to_string_lossy().as_ref());
    assert!(
        first.has(&format!("Kept in {}", folder.to_string_lossy())) || first.store().get_toast().contains("folder")
    );

    let second = start("windows-x64", Shell::Desktop);
    second.store().invoke_set_sync_folder(folder.to_string_lossy().as_ref().into());
    assert_eq!(
        second.store().get_toast(),
        "1 app from your other devices are in your favourites. Install them all from there."
    );
    assert!(second.saved().shared.favourites.iter().any(|app| app.id == "github:tidewave/tidewave"));
    // Taken off the list here, it does not come back.
    second.app.open(&second.ui, "github:tidewave/tidewave");
    second.store().invoke_toggle_favourite();
    second.app.sync_now(&second.ui);
    assert!(!second.saved().shared.favourites.iter().any(|app| app.id == "github:tidewave/tidewave"));
    // A path that is not whole is refused; empty stops.
    second.store().invoke_set_sync_folder("relative/folder".into());
    assert_eq!(second.store().get_toast(), "Type the folder's full path.");
    second.store().invoke_set_sync_folder("".into());
    assert!(second.saved().settings.sync_folder.is_empty());
    let _ = std::fs::remove_dir_all(&folder);
}

/// "Install them all" never skips what an app's own Install button asks first: an app
/// from a source nobody vets is left for its page until that source's warning has been
/// read, and always when it came by a list, whose writer chose it and named it.
#[test]
fn install_them_all_leaves_what_needs_a_look_for_its_page() {
    // The warning for GitHub has not been read on this device.
    let unread = r#"{"settings":{"welcomed":true,"warned_sources":[]},
        "favourites":[{"id":"github:tidewave/tidewave","name":"Tidewave"}]}"#;
    let s = start_with("linux-x64-arch", Shell::Desktop, Some(unread));
    s.store().invoke_install_favourites();
    assert!(s.saved().shared.library.is_empty(), "not installed with the warning unread");
    assert!(s.store().get_toast().contains("Tidewave"), "{}", s.store().get_toast());

    // Read, but this one came by a list, under a name the list gave it.
    let brought = r#"{"settings":{"welcomed":true},
        "favourites":[{"id":"github:tidewave/tidewave","name":"Firefox","brought":true}]}"#;
    let s = start_with("linux-x64-arch", Shell::Desktop, Some(brought));
    s.store().invoke_install_favourites();
    assert!(s.saved().shared.library.is_empty(), "not installed unseen");
    // Its page has been opened: it goes by its real name, and is the person's own now.
    s.app.open(&s.ui, "github:tidewave/tidewave");
    let favourite = s.saved().shared.favourites[0].clone();
    assert_eq!((favourite.name.as_str(), favourite.brought), ("Tidewave", false));
    s.store().invoke_close_details();
    // Pressed twice in a row, it is installed once.
    s.store().invoke_install_favourites();
    s.store().invoke_install_favourites();
    assert_eq!(s.saved().shared.library.len(), 1);
}

/// A keyring that is a list in memory.
#[derive(Default)]
struct PretendKeyring(Mutex<std::collections::BTreeMap<String, String>>);

impl crumpet_fetch_accounts::secrets::Vault for PretendKeyring {
    fn place(&self) -> crumpet_fetch_accounts::secrets::Place {
        crumpet_fetch_accounts::secrets::Place::Keyring
    }
    fn get(&self, name: &str) -> crumpet_fetch::Result<Option<String>> {
        Ok(self.0.lock().unwrap().get(name).cloned())
    }
    fn set(&self, name: &str, value: &str) -> crumpet_fetch::Result<()> {
        self.0.lock().unwrap().insert(name.to_string(), value.to_string());
        Ok(())
    }
    fn forget(&self, name: &str) -> crumpet_fetch::Result<()> {
        self.0.lock().unwrap().remove(name);
        Ok(())
    }
}

/// With a keyring, a sign-in written in the settings file moves into it at the first
/// save and is found there at the next start; Settings says where sign-ins are kept.
#[test]
fn a_sign_in_moves_from_the_settings_file_into_the_keyring_and_settings_says_so() {
    init_backend();
    let dirs = dirs_in(&temp_root());
    let file = dirs.config.join("store").join("demo-settings.json");
    std::fs::create_dir_all(dirs.config.join("store")).unwrap();
    std::fs::write(&file, r#"{"settings":{"welcomed":true,"github_token":"token-from-before"}}"#).unwrap();
    let keyring = Arc::new(PretendKeyring::default());
    for shell in [Shell::Desktop, Shell::Mobile, Shell::Tv] {
        let options = Options {
            demo: true,
            inline: true,
            platform: Some(Platform::preset("linux-x64-arch").unwrap()),
            shell: Some(shell),
            dirs: Some(dirs.clone()),
            vault: Some(keyring.clone()),
            ..Default::default()
        };
        let (ui, _app) = build(&options).unwrap();
        let store = ui.global::<Store>();
        assert!(store.get_has_token(), "{shell:?}: signed in, wherever the token is kept");
        assert!(store.get_keys_in_keyring() && !store.get_keys_in_file(), "{shell:?}");
        store.set_page(3);
        store.set_settings_section(4);
        // (A TV's settings are walked with the remote; what they say there is looked
        // at in the real app.)
        let said = "Your sign-ins are kept in your system's keyring, encrypted, and not in Crumpet Store's own files.";
        assert!(shell == Shell::Tv || ElementHandle::find_by_accessible_label(&ui, said).next().is_some(), "{shell:?}");
        // By the time Settings says so it is true: the token left the file for the
        // keyring as Crumpet Store started, not at some later save.
        let written = std::fs::read_to_string(&file).unwrap();
        assert!(!written.contains("token-from-before"), "{shell:?}, at the start: {written}");
        store.invoke_set_sounds(false);
        let written = std::fs::read_to_string(&file).unwrap();
        assert!(!written.contains("token-from-before"), "{shell:?}: {written}");
        assert_eq!(keyring.0.lock().unwrap().get("github-token").map(String::as_str), Some("token-from-before"));
    }
}

/// Without a keyring, Settings says the sign-ins are in a private file, and offers the
/// keyrings this system can install, on every layout.
#[test]
fn without_a_keyring_settings_says_so_and_offers_the_ones_this_system_can_install() {
    init_backend();
    for shell in [Shell::Desktop, Shell::Mobile, Shell::Tv] {
        let dirs = dirs_in(&temp_root());
        let vault = Arc::new(crumpet_fetch_accounts::secrets::FileVault::new(dirs.config.join("secrets.json")));
        let options = Options {
            demo: true,
            inline: true,
            platform: Some(Platform::preset("linux-x64-arch").unwrap()),
            shell: Some(shell),
            dirs: Some(dirs.clone()),
            vault: Some(vault),
            ..Default::default()
        };
        let (ui, _app) = build(&options).unwrap();
        let store = ui.global::<Store>();
        assert!(store.get_keys_in_file() && !store.get_keys_in_keyring() && store.get_keyring_apps(), "{shell:?}");
        store.set_page(3);
        store.set_settings_section(4);
        let warned =
            "No keyring was found on this system, so Crumpet Store keeps your sign-ins in a private file that only \
                      you can read. A keyring keeps them encrypted and opens with your login.";
        assert!(
            shell == Shell::Tv || ElementHandle::find_by_accessible_label(&ui, warned).next().is_some(),
            "{shell:?}"
        );
        store.invoke_find_keyring();
        assert_eq!(store.get_page(), 1, "{shell:?}: the keyrings are shown as a search's results are");
        let offered: Vec<String> = match shell {
            Shell::Tv => store
                .get_tv_rows()
                .iter()
                .flat_map(|row| row.apps.iter().map(|app| app.name.to_string()).collect::<Vec<_>>())
                .collect(),
            _ => store.get_results().iter().map(|app| app.name.to_string()).collect(),
        };
        // (A TV's rows go on with the ways to sort them.)
        assert_eq!(offered[..3], ["GNOME Keyring", "KeePassXC", "KWallet"], "{shell:?}");
    }

    // The demo, or a preview of another device, says nothing: it has no keyring to ask.
    let plain = start("linux-x64-arch", Shell::Desktop);
    assert!(!plain.store().get_keys_in_file() && !plain.store().get_keys_in_keyring());
    // Nor does a phone, which keeps each app's files from the others by itself.
    let dirs = dirs_in(&temp_root());
    let vault = Arc::new(crumpet_fetch_accounts::secrets::FileVault::new(dirs.config.join("secrets.json")));
    let options = Options {
        demo: true,
        inline: true,
        platform: Some(Platform::preset("android-arm64").unwrap()),
        dirs: Some(dirs),
        vault: Some(vault),
        ..Default::default()
    };
    let (phone, _app) = build(&options).unwrap();
    assert!(!phone.global::<Store>().get_keys_in_file());
}

/// On Android, where Crumpet Store is a new app beside Bilby, what Bilby copied for
/// it (library, favourites, settings) is pasted in; never a sign-in. Elsewhere Crumpet
/// Store moves Bilby's files itself, and nothing is offered.
#[test]
fn on_android_what_bilby_copied_can_be_pasted_in() {
    let bilbys: crumpet_store::state::State = serde_json::from_str(
        r#"{"settings":{"welcomed":true,"show_everything":true,"github_token":"gho_secret"},
            "favourites":[{"id":"flathub:org.kde.krita","name":"Krita"}]}"#,
    )
    .unwrap();
    let copied = crumpet_store::state::for_moving(&bilbys);
    for shell in [Shell::Mobile, Shell::Tv] {
        let s = start("android-arm64", shell);
        assert!(s.store().get_from_bilby(), "{shell:?}");
        s.store().invoke_paste_from_bilby(copied.clone().into());
        let saved = s.saved();
        assert_eq!(saved.favourites[0].id, "flathub:org.kde.krita", "{shell:?}");
        assert!(saved.settings.show_everything, "{shell:?}: Bilby's choices came too");
        assert!(saved.sign_ins.github_token.is_empty(), "{shell:?}: no sign-in");
        assert!(s.store().get_toast().starts_with("Your library, favourites and settings from Bilby are here."));
        // Something else on the clipboard is not taken for it.
        s.store().invoke_paste_from_bilby("a shopping list".into());
        assert!(s.store().get_toast().starts_with("That is not what Bilby copied."));
    }
    let desk = start("linux-x64-debian", Shell::Desktop);
    assert!(!desk.store().get_from_bilby());
}
