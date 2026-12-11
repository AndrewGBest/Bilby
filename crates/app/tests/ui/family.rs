//! Adult content, Family mode and the PIN.

use super::*;

#[test]
fn adult_things_have_a_covered_section_and_ask_before_opening() {
    let s = start("linux-tv", Shell::Tv);
    let site = adult_site();
    let id = format!("web:{}", site.host);
    s.app.search(&s.ui, &site.name);

    // In the results it is last, covered: the card as it is, but for its logo and
    // what it says about itself.
    let card = s.store().get_results().iter().find(|c| c.id == id.as_str()).expect("it is found, not hidden");
    assert!(card.adult);
    assert_eq!(
        (card.name.as_str(), card.summary.as_str(), card.author.as_str()),
        (site.name.as_str(), "Adult content. Select to view", site.host.as_str())
    );
    assert!(card.initials == "A" && card.icon.size().width == 0, "no logo, and no letters of its own");
    let last = s.store().get_results().iter().last().unwrap();
    assert!(last.adult, "after everything else");
    // On the TV it has a row of its own, named plainly, and is in no other row.
    let rows: Vec<(String, Vec<String>)> = s
        .store()
        .get_tv_rows()
        .iter()
        .map(|row| (row.title.to_string(), row.apps.iter().map(|c| c.id.to_string()).collect()))
        .collect();
    assert_eq!(rows.last().unwrap().0, "Adult");
    assert!(rows.iter().filter(|(title, _)| title != "Adult").all(|(_, ids)| !ids.contains(&id)), "{rows:?}");
    // Nothing for adults is on the home page unless asked for.
    assert!(!s.store().get_adult_on_home());

    // Choosing it asks first. No is the highlighted answer; it changes nothing.
    s.app.open(&s.ui, &id);
    assert_eq!(s.store().get_gate(), 1);
    assert!(s.store().get_gate_text().contains("18 or over") && !s.store().get_details_open());
    s.press(Key::Return);
    assert_eq!(s.store().get_gate(), 0);
    assert!(!s.store().get_details_open() && !s.saved().settings.adult_confirmed);

    // Yes opens it, as itself, and the question is not asked again.
    s.app.open(&s.ui, &id);
    s.press(Key::RightArrow);
    s.press(Key::Return);
    assert!(s.store().get_details_open() && s.saved().settings.adult_confirmed);
    assert_eq!(s.store().get_app().name, site.name.as_str());
    s.store().set_details_open(false);
    s.app.open(&s.ui, &id);
    assert_eq!(s.store().get_gate(), 0);
    assert!(s.store().get_details_open());
    // The tile in the list stays covered all the same.
    assert!(s
        .store()
        .get_results()
        .iter()
        .any(|c| c.id == id.as_str() && c.adult && c.summary == "Adult content. Select to view"));

    // For those who want no cover at all: shown as itself, among everything else.
    s.store().set_details_open(false);
    s.store().invoke_set_adult_uncovered(true);
    assert!(s.saved().settings.adult_uncovered && s.store().get_gate() == 0, "already confirmed an adult");
    s.app.search(&s.ui, &site.name);
    let card = s.store().get_results().iter().find(|c| c.id == id.as_str()).unwrap();
    assert_eq!(card.name, site.name.as_str());
    assert!(!card.adult && !s.store().get_tv_rows().iter().any(|row| row.title == "Adult"));
    s.app.open(&s.ui, &id);
    assert!(s.store().get_details_open() && s.store().get_gate() == 0);
    // Family mode still overrides it.
    s.store().set_details_open(false);
    s.store().invoke_set_family_mode(true);
    s.app.search(&s.ui, &site.name);
    assert!(!s.store().get_results().iter().any(|c| c.id == id.as_str()));
}

#[test]
fn a_site_nobody_listed_by_hand_is_still_recognised_as_adult() {
    let s = start("linux-tv", Shell::Tv);
    // A language edition of a listed site: on no hand-written list, typed as an address.
    let typed = format!("fr.{}", adult_site().host);
    s.app.search(&s.ui, &typed);
    let card =
        s.store().get_results().iter().find(|c| c.id == format!("web:{typed}").as_str()).expect("offered as typed");
    assert!(card.adult && card.summary == "Adult content. Select to view");
    s.store().invoke_set_family_mode(true);
    s.app.search(&s.ui, &typed);
    assert!(!s.store().get_results().iter().any(|c| c.id.contains(typed.as_str())), "and gone in Family mode");
}

#[test]
fn family_mode_takes_adult_things_out_altogether() {
    let s = start("linux-tv", Shell::Tv);
    let site = adult_site();
    let id = format!("web:{}", site.host);
    s.store().invoke_set_family_mode(true);
    assert!(s.store().get_family_mode() && s.saved().settings.family_mode, "anyone may switch it on");

    for query in [site.name.as_str(), site.host.as_str()] {
        s.app.search(&s.ui, query);
        assert!(!s.store().get_results().iter().any(|c| c.adult || c.id == id.as_str()), "{query}: not even covered");
        assert!(!s.store().get_tv_rows().iter().any(|row| row.title == "Adult"));
        assert!(!s.store().get_search_note().to_lowercase().contains("adult"), "and no word of it");
    }
    // By its link: refused, with no question to say yes to.
    s.app.open(&s.ui, &id);
    assert_eq!(s.store().get_gate(), 0);
    assert!(!s.store().get_details_open());
    assert!(s.store().get_toast().contains("Family mode"), "{}", s.store().get_toast());
    // Adult things on the home page cannot be asked for while it is on.
    assert!(!s.store().get_adult_on_home());
}

#[test]
fn a_pin_guards_the_settings_adult_content_and_installs() {
    let s = start("linux-x64-debian", Shell::Desktop);
    s.store().set_page(3);
    assert!(s.has("Set a PIN") && !s.store().get_has_pin());

    // Choosing a PIN: four digits, twice. Two that differ start over.
    let enter = |pin: &str| s.store().invoke_gate_pin(pin.into());
    s.click("Set a PIN");
    assert_eq!(s.store().get_gate(), 3);
    enter("2580");
    assert_eq!(s.store().get_gate(), 4);
    enter("2581");
    assert_eq!(s.store().get_gate(), 3, "not the same: choose again");
    enter("2580");
    enter("2580");
    assert_eq!(s.store().get_gate(), 0);
    assert!(s.store().get_has_pin());
    let saved = s.saved().settings;
    assert_eq!(saved.pin_hash.len(), 64);
    // (As a value of its own: the hash is sixty-four hex digits, which now and then
    // have "2580" among them by chance.)
    assert!(!std::fs::read_to_string(&s.state_file).unwrap().contains("\"2580\""), "the PIN itself is not kept");

    // Family mode goes on without the PIN, and comes off only with it.
    s.store().invoke_set_family_mode(true);
    assert!(s.saved().settings.family_mode && s.store().get_gate() == 0);
    s.store().invoke_set_family_mode(false);
    assert_eq!(s.store().get_gate(), 2);
    assert!(s.saved().settings.family_mode, "still on until the PIN is given");
    enter("0000");
    assert!(s.store().get_gate() == 2 && s.store().get_gate_error().contains("not the PIN"));
    assert!(s.saved().settings.family_mode);
    s.store().invoke_gate_cancel();
    assert!(s.saved().settings.family_mode, "stepping back changes nothing");
    s.store().invoke_set_family_mode(false);
    enter("2580");
    assert!(!s.saved().settings.family_mode && s.store().get_gate() == 0);

    // With a PIN, adult content asks for it rather than whether you are an adult.
    let id = format!("web:{}", adult_site().host);
    s.app.open(&s.ui, &id);
    assert_eq!(s.store().get_gate(), 2);
    s.store().invoke_gate_cancel();
    assert!(!s.store().get_details_open());

    // Installs and removals ask for it too, once that is switched on.
    s.store().invoke_set_pin_for_installs(true);
    assert!(s.saved().settings.pin_for_installs, "stricter: no PIN needed to switch it on");
    s.app.open(&s.ui, "github:lumen-labs/lumen");
    s.store().invoke_install(0);
    assert_eq!(s.store().get_gate(), 2);
    assert_eq!(s.store().get_install_state(), 0, "nothing starts until the PIN is given");
    enter("2580");
    assert_ne!(s.store().get_install_state(), 0, "then it goes ahead");
    assert!(s.saved().shared.library.iter().any(|a| a.id == "github:lumen-labs/lumen"));

    // Whatever lets new programs or apps in needs it as well: a source switched on,
    // a search plugin, a list on somebody's server, a torrent client or indexer.
    s.store().invoke_set_source("GitHub".into(), false);
    assert!(s.store().get_gate() == 0 && s.saved().settings.disabled_sources.contains(&"GitHub".to_string()));
    s.store().invoke_set_source("GitHub".into(), true);
    assert_eq!(s.store().get_gate(), 2);
    s.store().invoke_gate_cancel();
    assert!(s.saved().settings.disabled_sources.contains(&"GitHub".to_string()), "still off without the PIN");
    s.store().invoke_set_source("GitHub".into(), true);
    enter("2580");
    assert!(!s.saved().settings.disabled_sources.contains(&"GitHub".to_string()));
    s.store().invoke_add_own_source("https://lists.example/apps.json".into());
    assert_eq!(s.store().get_gate(), 2);
    s.store().invoke_gate_cancel();
    s.store().invoke_add_torrent_plugin("https://plugins.example/made_up.py".into());
    assert_eq!(s.store().get_gate(), 2);
    s.store().invoke_gate_cancel();
    s.store().invoke_connect_qbittorrent("http://127.0.0.1:1".into(), "admin".into(), "secret".into());
    assert_eq!(s.store().get_gate(), 2);
    s.store().invoke_gate_cancel();
    assert!(s.saved().settings.qbittorrent_address.is_empty(), "nothing kept without the PIN");
    s.store().invoke_connect_indexers("http://127.0.0.1:1".into(), "key".into());
    assert_eq!(s.store().get_gate(), 2);
    s.store().invoke_gate_cancel();
    assert!(s.saved().settings.indexers_address.is_empty());
    s.store().invoke_set_archive_search(false, false);
    assert_eq!(s.store().get_gate(), 0, "switching the Internet Archive off needs no PIN");
    s.store().invoke_set_archive_search(true, false);
    assert_eq!(s.store().get_gate(), 2);
    s.store().invoke_gate_cancel();
    assert!(s.saved().settings.archive_off);

    // Removing the PIN needs the PIN, and takes the install lock with it.
    s.store().invoke_remove_pin();
    assert_eq!(s.store().get_gate(), 2);
    enter("2580");
    let saved = s.saved().settings;
    assert!(saved.pin_hash.is_empty() && !saved.pin_for_installs && !s.store().get_has_pin());
}

#[test]
fn family_mode_also_takes_out_gambling_and_piracy_sites() {
    let s = start("linux-tv", Shell::Tv);
    let betting =
        ["bet365.com", "pokerstars.com"].into_iter().find(|h| crumpet_fetch::source::web::restricted_host(h)).unwrap();
    let id = format!("web:{betting}");
    // Ordinarily it is found like any other site, uncovered: it is not adult content.
    s.app.search(&s.ui, betting);
    let card = s.store().get_results().iter().find(|c| c.id == id.as_str()).expect("found when searched for");
    assert!(!card.adult);
    // It is never on the home page.
    s.app.search(&s.ui, "");
    assert!(!s.store().get_sections().iter().any(|row| row.apps.iter().any(|c| c.id == id.as_str())));
    // In Family mode it is gone, and will not open.
    s.store().invoke_set_family_mode(true);
    s.app.search(&s.ui, betting);
    assert!(!s.store().get_results().iter().any(|c| c.id == id.as_str()));
    s.app.open(&s.ui, &id);
    assert!(
        s.store().get_details_error().contains("Family mode") || !s.store().get_details_open(),
        "{}",
        s.store().get_details_error()
    );
    assert_eq!(s.store().get_options().row_count(), 0);
}

/// A yes-or-no question on the desktop is answered from the keyboard: it starts on
/// "No", so Return alone never says yes; Tab moves to the other answer; Y and N say
/// which; and the page behind it does not hear the keys.
#[test]
fn a_question_is_answered_from_the_keyboard_and_starts_on_no() {
    let s = start("linux-x64-arch", Shell::Desktop);
    let ask = || s.store().invoke_set_adult_uncovered(true);
    ask();
    assert_eq!(s.store().get_gate(), 1);
    s.press(Key::Return);
    assert_eq!(s.store().get_gate(), 0);
    assert!(!s.saved().settings.adult_uncovered, "Return alone answered no");
    ask();
    s.press(Key::Tab);
    s.press(Key::Return);
    assert!(s.saved().settings.adult_uncovered, "Tab, then Return, answered yes");
    // (Answered yes, it is not asked again: a new start for the rest.)
    let s = start("linux-x64-arch", Shell::Desktop);
    let ask = || s.store().invoke_set_adult_uncovered(true);
    ask();
    s.press("n");
    assert!(s.store().get_gate() == 0 && !s.saved().settings.adult_uncovered);
    ask();
    s.press("y");
    assert!(s.store().get_gate() == 0 && s.saved().settings.adult_uncovered);
}

/// After three wrong PINs in a row, the next is not even looked at for a while:
/// four digits cannot be tried one after another.
#[test]
fn wrong_pins_in_a_row_make_the_next_wait() {
    let s = start("linux-x64-arch", Shell::Desktop);
    let enter = |pin: &str| s.store().invoke_gate_pin(pin.into());
    s.store().invoke_set_pin();
    enter("2580");
    enter("2580");
    s.store().invoke_set_family_mode(true);
    s.store().invoke_set_family_mode(false);
    assert_eq!(s.store().get_gate(), 2);
    for wrong in ["0000", "1111", "2222"] {
        enter(wrong);
        assert!(s.store().get_gate_error().contains("not the PIN"), "{}", s.store().get_gate_error());
    }
    enter("2580");
    assert!(
        s.store().get_gate_error().starts_with("Too many wrong tries. Try again in "),
        "{}",
        s.store().get_gate_error()
    );
    assert!(s.saved().settings.family_mode, "the right PIN is not taken while waiting");
}

/// Family mode with an age: what is rated for older children is left out too, here as
/// everywhere on the page; choosing a younger age needs no PIN, an older one does.
#[test]
fn family_mode_for_an_age_leaves_out_what_is_rated_older() {
    let s = start("linux-x64-debian", Shell::Desktop);
    let reel = "flathub:org.reelstudio.Reel";
    s.app.open(&s.ui, reel);
    assert!(s.store().get_details_open(), "rated Teen, and no age chosen");
    s.store().invoke_close_details();
    s.store().invoke_set_family_mode(true);
    s.store().set_page(3);
    s.store().set_settings_section(6);
    assert!(s.has("Any age") && s.has("Up to 12"));
    s.store().invoke_set_family_age(12);
    assert_eq!(s.store().get_family_age(), 12);
    assert_eq!(s.saved().settings.family_age, Some(12));
    s.app.open(&s.ui, reel);
    // Teen is older than twelve: the page says it is not available, and nothing more.
    let said = s.store().get_details_error();
    assert!(said.contains("Family mode"), "{said:?} {}", s.store().get_app().name);
    assert_eq!(s.store().get_options().row_count(), 0, "nothing to install");
    s.store().invoke_close_details();
    s.store().invoke_set_family_age(16);
    s.app.open(&s.ui, reel);
    assert!(s.store().get_details_open() && s.store().get_details_error().is_empty(), "and younger than sixteen");
    s.store().invoke_close_details();

    // With a PIN, a younger age is anyone's to choose; an older one, or none, asks.
    s.store().invoke_set_pin();
    s.store().invoke_gate_pin("2580".into());
    s.store().invoke_gate_pin("2580".into());
    s.store().invoke_set_family_age(7);
    assert_eq!((s.store().get_gate(), s.saved().settings.family_age), (0, Some(7)));
    s.store().invoke_set_family_age(0);
    assert_eq!(s.store().get_gate(), 2, "the PIN is asked for");
    assert_eq!(s.saved().settings.family_age, Some(7));
}

/// On a TV, the row under Family mode steps through the ages, with the remote.
#[test]
fn a_tv_steps_through_family_modes_ages() {
    let s = start_with("linux-tv", Shell::Tv, Some(r#"{"settings":{"welcomed":true,"reduce_motion":true}}"#));
    // To Settings, as the TV's own test of its settings goes there.
    // Up past today's picks first.
    s.press(Key::UpArrow);
    s.press(Key::UpArrow);
    s.press(Key::UpArrow);
    for _ in 0..3 {
        s.press(Key::RightArrow);
    }
    s.press(Key::Return);
    assert_eq!(s.store().get_page(), 3);
    s.tv_down_to("Family mode: nothing for adults is shown anywhere");
    s.press(Key::Return);
    assert!(s.saved().settings.family_mode);
    s.press(Key::DownArrow);
    assert!(s.tv_on("For ages: what is rated for older children is left out too"));
    for age in [7, 12, 16, 0] {
        s.press(Key::Return);
        assert_eq!(s.store().get_family_age(), age);
    }
    assert_eq!(s.saved().settings.family_age, None);
}
