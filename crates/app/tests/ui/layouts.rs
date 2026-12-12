//! The desktop and phone layouts: keys, fitting the screen, names for screen readers.

use super::*;

#[test]
fn escape_leaves_the_app_page_on_desktop() {
    let s = start("linux-x64-debian", Shell::Desktop);
    s.click("Tidewave");
    assert!(s.store().get_details_open());
    s.press(Key::Escape);
    assert!(!s.store().get_details_open());
}

#[test]
fn desktop_works_without_a_mouse() {
    let s = start("linux-x64-debian", Shell::Desktop);
    // Tab walks the sidebar: Discover, Search, Library, Settings.
    s.press(Key::Tab);
    s.press(Key::Tab);
    s.press(Key::Tab);
    s.press(Key::Return);
    assert_eq!(s.store().get_page(), 2, "third Tab stop is Library");
    s.press(Key::Tab);
    s.press(" ");
    assert_eq!(s.store().get_page(), 3, "Space activates like Enter");

    // Keep tabbing from the sidebar into the page until an app opens with Enter.
    let s = start("linux-x64-debian", Shell::Desktop);
    let mut opened = false;
    for _ in 0..12 {
        s.press(Key::Tab);
        if s.labelled("View Tidewave").is_empty() {
            break;
        }
    }
    for _ in 0..12 {
        s.press(Key::Return);
        if s.store().get_details_open() {
            opened = true;
            break;
        }
        s.press(Key::Tab);
    }
    assert!(opened, "an app can be opened with Tab and Enter alone");
    s.press(Key::Escape);
    assert!(!s.store().get_details_open());
}

/// Everything that can be pressed can be reached with Tab, on the desktop and on a
/// phone with a keyboard: a person who cannot use a pointer misses nothing.
#[test]
fn tab_reaches_everything_that_can_be_pressed() {
    use slint::private_unstable_api::re_exports::AccessibleRole;
    use std::collections::BTreeSet;
    let seed = r#"{"settings":{"welcomed":true},"recent_searches":["editor"],"library":[
        {"id":"github:tidewave/tidewave","name":"Tidewave","version":"v3.3.0","label":"AppImage · x86_64","installed_at":1794000000},
        {"id":"github:kestrel-sh/kestrel","name":"Kestrel","version":"v1.20.0"}]}"#;
    let misses = std::cell::RefCell::new(Vec::new());
    for (preset, shell) in [("linux-x64-arch", Shell::Desktop), ("android-arm64", Shell::Mobile)] {
        let s = start_with(preset, shell, Some(seed));
        // Tall enough for every page to be in view at once: what has scrolled out of
        // view cannot be looked for, and Tab scrolls the page as it goes.
        let width = if shell == Shell::Mobile { 400.0 } else { 1280.0 };
        s.ui.window().set_size(slint::LogicalSize::new(width, 12000.0));
        s.app.check_updates(&s.ui, false);
        let walk = |what: &str| {
            // What comes into view fades in, once a moment has passed: a control halfway
            // there is still a control.
            for _ in 0..2 {
                i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_secs(1));
            }
            let mut wanted = BTreeSet::new();
            for role in [AccessibleRole::Button, AccessibleRole::Tab, AccessibleRole::Switch] {
                for element in s.ui.root_element().query_descendants().match_accessible_role(role).find_all() {
                    let size = element.size();
                    // (One that cannot be pressed yet is passed over, as it should be.)
                    let shown = size.width > 0.0 && size.height > 0.0 && element.computed_opacity() > 0.0;
                    if shown && element.accessible_enabled() != Some(false) {
                        wanted.insert(element.accessible_label().unwrap_or_default().to_string());
                    }
                }
            }
            let mut reached = BTreeSet::new();
            for _ in 0..400 {
                s.press(Key::Tab);
                reached.extend(s.focused());
                if reached.is_superset(&wanted) {
                    break;
                }
            }
            let missed: Vec<_> = wanted.difference(&reached).collect();
            if !missed.is_empty() {
                misses.borrow_mut().push(format!("{preset} {what}: {missed:?}"));
            }
        };
        // Tab to a control and press it with Return, as the person would.
        let press = |label: &str| {
            for _ in 0..400 {
                s.press(Key::Tab);
                if s.focused().as_deref() == Some(label) {
                    s.press(Key::Return);
                    return;
                }
            }
            panic!("{preset}: Tab never reaches {label:?}");
        };
        walk("discover");
        for page in 1..=4 {
            s.store().set_page(page);
            walk(&format!("page {page}"));
        }
        s.store().set_page(3);
        for section in 0..=6 {
            s.store().set_settings_section(section);
            walk(&format!("settings section {section}"));
        }
        s.store().set_page(0);
        s.app.search(&s.ui, "lumen");
        walk("search results");
        s.app.open(&s.ui, "github:tidewave/tidewave");
        walk("app page");
        // (What each is called once it is open.)
        // Each tab of the page in turn, and what lies folded under two of them.
        for tab in ["Files and versions", "Reviews", "News", "About", "Safety"] {
            if s.has(tab) {
                press(tab);
                walk(&format!("app page under {tab}"));
            }
        }
        for (tab, label, open, opened) in [
            ("Safety", "Show the security details", "Hide the security details", "security details"),
            ("About", "Technical details", "Technical details", "technical details"),
        ] {
            press(tab);
            press(label);
            assert!(
                s.labelled(open).iter().any(|e| e.accessible_expanded() == Some(true)),
                "{preset}: Return on {label:?} opens it"
            );
            walk(&format!("app page with the {opened} open"));
        }
        s.app.open(&s.ui, "github:nobody/nothing");
        walk("app page with an error");
        press("About");
        press("Is this the same app as another listing?");
        walk("app page asking whether it is the same app");
    }
    let misses = misses.into_inner();
    assert!(misses.is_empty(), "Tab never reaches:\n{}", misses.join("\n"));
}

/// On a phone a small chip takes a press a little outside what is drawn, as a finger
/// lands; with a mouse, only what is drawn does.
#[test]
fn a_finger_need_not_land_exactly_on_a_small_chip() {
    for (preset, shell, takes) in [("android-arm64", Shell::Mobile, true), ("linux-x64-arch", Shell::Desktop, false)] {
        let s = start(preset, shell);
        let chip = s.labelled("Utilities").into_iter().next().expect("the Utilities chip");
        let (at, size) = (chip.absolute_position(), chip.size());
        assert!(size.height < 44.0, "{preset}: the chip is drawn smaller than a fingertip");
        // Just under its bottom edge, where a finger aiming at it often lands. (Not
        // above: the chips are the top of a scrolling row, which cuts off presses
        // beyond its own edge.)
        let position = slint::LogicalPosition::new(at.x + size.width / 2.0, at.y + size.height + 4.0);
        s.ui.window().dispatch_event(WindowEvent::PointerPressed { position, button: PointerEventButton::Left });
        s.ui.window().dispatch_event(WindowEvent::PointerReleased { position, button: PointerEventButton::Left });
        assert_eq!(s.store().get_category() == "Utilities", takes, "{preset}");
    }
}

#[test]
fn mobile_has_bottom_navigation_and_back() {
    let s = start("android-arm64", Shell::Mobile);
    assert_eq!(s.ui.get_effective(), Shell::Mobile);
    // (Asked of the lists, not the screen: a phone draws only the rows near what is in
    // view, and today's picks above them take a good part of it.)
    let listed: Vec<String> = s.section_names().into_iter().flat_map(|(_, apps)| apps).collect();
    assert!(listed.contains(&"Fern Launcher".to_string()), "Android-only apps are listed on a phone");
    assert!(!listed.contains(&"Lumen".to_string()), "desktop-only apps are not");
    s.click("Tidewave");
    assert!(s.store().get_details_open());
    assert_eq!(s.option_labels()[0], "APK · arm64");
    assert!(!s.option_labels().iter().any(|l| l.contains("TV")), "TV builds are hidden on a phone");
    s.click("Back");
    assert!(!s.store().get_details_open());
    // Android's Back button does the same.
    s.click("Tidewave");
    s.press(Key::Back);
    assert!(!s.store().get_details_open());
    s.click("Library");
    assert_eq!(s.store().get_page(), 2);
    s.click("Settings");
    assert_eq!(s.store().get_page(), 3);
    s.click("Discover");
    assert_eq!(s.store().get_page(), 0);
}

#[test]
fn everything_fits_on_the_narrowest_phone() {
    let seed = r#"{"settings":{"welcomed":true},"recent_searches":["editor","backup"],"library":[
        {"id":"github:tidewave/tidewave","name":"Tidewave","version":"v3.3.0","label":"APK · arm64","installed_at":1794000000},
        {"id":"github:relay-app/relay","name":"Relay","version":"v1.15.0","label":"APK · arm64","installed_at":1790000000}]}"#;
    let s = start_with("android-arm64", Shell::Mobile, Some(seed));
    s.ui.window().set_size(slint::LogicalSize::new(320.0, 640.0));
    s.app.check_updates(&s.ui, true);
    assert_eq!(s.store().get_updates_count(), 2, "so that Update all is on the page being measured");
    assert_fits(&s, "discover");
    for (page, name) in [(1, "search"), (2, "library"), (3, "settings")] {
        s.store().set_page(page);
        assert_fits(&s, name);
    }
    s.app.search(&s.ui, "play");
    assert_fits(&s, "search results");
    s.app.open(&s.ui, "github:tidewave/tidewave");
    assert_fits(&s, "app page");
    s.app.open(&s.ui, "github:nobody/nothing");
    assert_fits(&s, "app page with an error");

    // And the first-run welcome.
    let fresh = start_with("android-arm64", Shell::Mobile, None);
    fresh.ui.window().set_size(slint::LogicalSize::new(320.0, 640.0));
    assert_fits(&fresh, "welcome");
}

#[test]
fn every_button_has_a_name_a_screen_reader_can_say() {
    use slint::private_unstable_api::re_exports::AccessibleRole;
    let seed = r#"{"recent_searches":["editor"],"library":[{"id":"github:kestrel-sh/kestrel","name":"Kestrel","version":"v1.20.0"}]}"#;
    for (preset, shell) in
        [("linux-x64-arch", Shell::Desktop), ("android-arm64", Shell::Mobile), ("android-tv", Shell::Tv)]
    {
        let s = start_with(preset, shell, Some(seed));
        s.app.check_updates(&s.ui, false);
        let check = |what: &str| {
            for role in [AccessibleRole::Button, AccessibleRole::Tab, AccessibleRole::Switch] {
                for element in s.ui.root_element().query_descendants().match_accessible_role(role).find_all() {
                    let label = element.accessible_label().unwrap_or_default();
                    assert!(!label.trim().is_empty(), "{preset} {what}: a control has no accessible label");
                }
            }
        };
        check("welcome and discover");
        if shell == Shell::Tv {
            // The TV's tiles are said as what they are, by name.
            let tile = s.labelled("Tidewave").into_iter().next().expect("a tile for Tidewave");
            assert_eq!(tile.accessible_role(), Some(AccessibleRole::Button), "the TV's tile is a button");
        }
        for page in 1..=3 {
            s.store().set_page(page);
            check(&format!("page {page}"));
        }
        s.app.search(&s.ui, "lumen");
        check("search results");
        s.app.open(&s.ui, "github:tidewave/tidewave");
        check("app page");
        s.app.open(&s.ui, "github:nobody/nothing");
        check("app page with an error");
    }
}

#[test]
fn window_width_picks_desktop_or_mobile() {
    init_backend();
    let root = temp_root();
    let options = Options {
        demo: true,
        inline: true,
        platform: Some(Platform::preset("linux-x64-debian").unwrap()),
        dirs: Some(dirs_in(&root)),
        ..Default::default()
    };
    let (ui, _app) = build(&options).unwrap();
    ui.show().unwrap();
    ui.window().set_size(slint::LogicalSize::new(1280.0, 800.0));
    assert_eq!(ui.get_effective(), Shell::Desktop);
    ui.window().set_size(slint::LogicalSize::new(420.0, 800.0));
    assert_eq!(ui.get_effective(), Shell::Mobile);
    ui.window().set_size(slint::LogicalSize::new(900.0, 800.0));
    assert_eq!(ui.get_effective(), Shell::Desktop);
}

/// What a tile says along its edges (where it comes from and its corner's word at
/// the top, what it costs at the bottom) stays inside the tile, however much a tile
/// has to say. A long name is cut short instead of pushing the rest out.
#[test]
fn a_tiles_words_stay_inside_the_tile() {
    use slint::private_unstable_api::re_exports::AccessibleRole;
    let mut checked = 0;
    // Tiles are narrowest just above where the phone layout takes over, and where a
    // row of three becomes a row of two.
    for width in [720.0, 780.0, 860.0, 1000.0] {
        let s = start("windows-x64", Shell::Desktop);
        s.ui.window().set_size(slint::LogicalSize::new(width, 3000.0));
        // The fullest a tile can be: stars, a sale price and a word of caution, as a
        // game on Steam can have, from a source with a long name and two others.
        let mut full = s.store().get_sections().row_data(0).unwrap().apps.row_data(0).unwrap();
        full.name = "Fullrow".into();
        full.summary = "A game with everything to say.".into();
        full.source = "A source with a long name of its own".into();
        full.more_sources = 2;
        (full.rating, full.rating_count) = ("4.8".into(), "120k ratings".into());
        (full.price, full.was, full.discount) = ("€59.99".into(), "€79.99".into(), "−25%".into());
        full.alert = "Anti-cheat may not work".into();
        let section = crumpet_store::Section {
            title: "Test".into(),
            apps: slint::ModelRc::new(slint::VecModel::from(vec![full])),
            ..Default::default()
        };
        s.store().set_sections(slint::ModelRc::new(slint::VecModel::from(vec![section])));
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_secs(2));
        let root = s.ui.root_element();
        let tile = root
            .query_descendants()
            .match_accessible_role(AccessibleRole::Button)
            .find_all()
            .into_iter()
            .find(|b| b.accessible_label().unwrap_or_default() == "Fullrow")
            .expect("the tile is shown");
        let (at, size) = (tile.absolute_position(), tile.size());
        for words in ["€59.99", "Usually €79.99", "Anti-cheat may not work"] {
            let found = root.query_descendants().match_accessible_label(words).find_all();
            let word = found.first().unwrap_or_else(|| panic!("{words} is on the tile at {width}"));
            let (w_at, w_size) = (word.absolute_position(), word.size());
            assert!(
                w_at.x >= at.x - 0.5 && w_at.x + w_size.width <= at.x + size.width + 0.5,
                "at {width}: {words} runs from {} to {}, the tile from {} to {}",
                w_at.x,
                w_at.x + w_size.width,
                at.x,
                at.x + size.width
            );
            checked += 1;
        }
    }
    assert!(checked >= 12, "only {checked} words looked at");
}

/// A tile is pressed as a whole, to open the app's page: it has no buttons of its
/// own, on the desktop or the phone. What is installed is chosen on the page.
#[test]
fn a_tile_has_no_buttons_of_its_own() {
    use slint::private_unstable_api::re_exports::AccessibleRole;
    for (shell, layout) in [(Shell::Desktop, "desktop"), (Shell::Mobile, "phone")] {
        let s = start("linux-x64-debian", shell);
        s.app.search(&s.ui, "player");
        let labels: Vec<String> =
            s.ui.root_element()
                .query_descendants()
                .match_accessible_role(AccessibleRole::Button)
                .find_all()
                .iter()
                .map(|b| b.accessible_label().unwrap_or_default().to_string())
                .collect();
        assert!(labels.iter().any(|label| label == "Tidewave"), "{layout}: the tile is there: {labels:?}");
        for verb in ["Install Tidewave now", "Download Tidewave", "Add Tidewave", "Update Tidewave now"] {
            assert!(!labels.iter().any(|label| label == verb), "{layout}: {verb}");
        }
    }
}
