//! Signing in to GitHub, Steam and GOG.

use super::*;

#[test]
fn a_steam_sign_in_in_the_browser_is_asked_again_about_once_a_day_unseen() {
    let s = start("linux-x64-debian", Shell::Desktop);
    s.store().set_page(3);
    s.click("Sign in to Steam in a browser");
    assert_eq!(s.saved().shared.steam.unwrap().owned, [10, 440, 620]);
    let toast = s.store().get_toast();
    // Just signed in: not asked again yet.
    s.app.refresh_steam_quietly(&s.ui);
    assert_eq!(s.saved().shared.steam.unwrap().owned, [10, 440, 620]);
    // A day later: what was bought since, and the hours, without a word on screen.
    let noted = s.dirs.config.join("steam-refreshed");
    std::fs::write(&noted, "1 ok").unwrap();
    s.app.refresh_steam_quietly(&s.ui);
    assert_eq!(s.saved().shared.steam.unwrap().owned, [10, 440, 620, 730]);
    assert_eq!(s.store().get_steam_summary(), "4 games and tools");
    assert_eq!(s.store().get_toast(), toast, "nothing is said");
    s.app.open(&s.ui, "steam:730");
    assert!(s.store().get_played().starts_with("1 h 30 min played"), "{}", s.store().get_played());
    s.store().set_details_open(false);
    s.store().set_page(3);
    assert_eq!(s.store().get_steam_note(), "");
    // Asked again and given no times: the hours there were stay.
    std::fs::write(&noted, "1 ok").unwrap();
    std::fs::write(s.dirs.config.join("steam-session").join("no-times"), "").unwrap();
    s.app.refresh_steam_quietly(&s.ui);
    std::fs::remove_file(s.dirs.config.join("steam-session").join("no-times")).unwrap();
    s.app.open(&s.ui, "steam:730");
    assert!(s.store().get_played().starts_with("1 h 30 min played"), "the hours were lost");
    s.store().set_details_open(false);
    s.store().set_page(3);
    // No answer at all (no network, Steam away): nothing is said, and it is not
    // taken for "signed out".
    std::fs::write(&noted, "1 ok").unwrap();
    std::fs::write(s.dirs.config.join("steam-session").join("no-answer"), "").unwrap();
    s.app.refresh_steam_quietly(&s.ui);
    std::fs::remove_file(s.dirs.config.join("steam-session").join("no-answer")).unwrap();
    assert_eq!(s.store().get_steam_note(), "");
    assert!(std::fs::read_to_string(&noted).unwrap().ends_with("asked"));
    // Steam no longer knows the sign-in: Settings says so, and nothing is lost.
    std::fs::write(&noted, "1 ok").unwrap();
    std::fs::write(s.dirs.config.join("steam-session").join("signed-out"), "").unwrap();
    s.app.refresh_steam_quietly(&s.ui);
    assert!(s.store().get_steam_signed_in() && s.saved().shared.steam.unwrap().owned.len() == 4);
    assert!(s.store().get_steam_note().contains("Sign in again"), "{}", s.store().get_steam_note());
    assert!(s.has(s.store().get_steam_note().as_str()));
    // Signing in again is offered there, and takes the note away.
    std::fs::remove_file(s.dirs.config.join("steam-session").join("signed-out")).unwrap();
    s.click("Sign in to Steam in a browser");
    assert_eq!(s.store().get_steam_note(), "");
    s.click("Sign out of Steam");
    s.click("Confirm signing out of Steam");
    assert!(!noted.exists(), "what was noted goes with the sign-in");
}

#[test]
fn a_gog_games_saves_are_kept_in_step_with_gogs_cloud_and_never_overwritten_unasked() {
    let s = start("linux-x64-debian", Shell::Desktop);
    s.store().set_page(3);
    s.click("Sign in to GOG");
    // Starfall Tactics, set up here through Proton, with a save of its own.
    let folder = crumpet_fetch_install::winrun::folder_for(
        &s.dirs,
        &crumpet_fetch_install::install::gog::name_of(1207658924, "windows"),
    );
    let game = folder.join("prefix").join("drive_c").join("GOG Games").join("Starfall Tactics");
    std::fs::create_dir_all(game.join("Saves")).unwrap();
    std::fs::write(game.join("goggame-1207658924.info"), "{}").unwrap();
    std::fs::write(game.join("Saves").join("slot1.sav"), "played here").unwrap();
    // Its page says how they stand, without moving anything.
    s.app.open(&s.ui, "gog:1207658924");
    assert!(s.store().get_cloud_saves().contains("sent to GOG's cloud after"), "{}", s.store().get_cloud_saves());
    assert_eq!(crumpet_fetch::demo::demo_cloud_get("saves/slot1.sav"), None, "looking sends nothing");
    // Brought into step: sent.
    s.store().invoke_cloud_saves_sync(0);
    assert_eq!(s.store().get_cloud_saves(), "1 saved file sent to GOG's cloud.");
    assert_eq!(crumpet_fetch::demo::demo_cloud_get("saves/slot1.sav").as_deref(), Some(&b"played here"[..]));
    s.store().invoke_cloud_saves_look();
    assert_eq!(s.store().get_cloud_saves(), "In step with GOG's cloud: 1 saved file.");
    // Played on another device, and here too: nothing moves, and the person chooses.
    crumpet_fetch::demo::demo_cloud_put("saves/slot1.sav", b"played elsewhere");
    std::fs::write(game.join("Saves").join("slot1.sav"), "played here again").unwrap();
    s.store().invoke_cloud_saves_sync(0);
    assert!(s.store().get_cloud_saves_differ(), "{}", s.store().get_cloud_saves());
    s.click("Manage");
    assert!(s.has("Keep this device's saves") && s.has("Keep the cloud's saves"));
    assert_eq!(std::fs::read_to_string(game.join("Saves").join("slot1.sav")).unwrap(), "played here again");
    // The cloud's kept: brought here, and this device's put aside first.
    s.click("Keep the cloud's saves");
    assert!(!s.store().get_cloud_saves_differ());
    assert!(s.store().get_cloud_saves().contains("kept on this device"), "{}", s.store().get_cloud_saves());
    assert_eq!(std::fs::read_to_string(game.join("Saves").join("slot1.sav")).unwrap(), "played elsewhere");
    let aside = s.dirs.config.join("cloud-saves").join("1207658924").join("aside");
    let copy = std::fs::read_dir(&aside).unwrap().next().unwrap().unwrap().path();
    assert_eq!(
        std::fs::read_to_string(copy.join("here").join("saves").join("slot1.sav")).unwrap(),
        "played here again"
    );
    // A game that is not set up through Proton says nothing of saves.
    s.app.open(&s.ui, "gog:1495134320");
    assert_eq!(s.store().get_cloud_saves(), "");
}

#[test]
fn a_steam_web_api_key_is_had_on_the_persons_word_and_kept_only_in_the_keyring() {
    let s = start("linux-x64-debian", Shell::Desktop);
    s.store().set_page(3);
    s.click("Sign in to Steam in a browser");
    // Offered once, after a sign-in in Crumpet Store's own window.
    assert_eq!(s.store().get_steam_key_state(), 1);
    // Yes: the account has no key yet, so Steam's terms are shown to accept first.
    s.click("Keep them up to date");
    assert_eq!(s.store().get_steam_key_state(), 2);
    let session = s.dirs.config.join("steam-session");
    assert!(session.join("asked-read").exists() && !session.join("asked-make").exists(), "nothing made unasked");
    assert!(s.has("Read Steam's terms") && s.has("Accept and ask Steam"));
    // Accepted: Steam is asked, the person approves on their phone, and the key is kept.
    s.click("Accept and ask Steam");
    assert_eq!(s.store().get_steam_key_state(), 4, "{}", s.store().get_steam_key_note());
    let vault = std::fs::read_to_string(s.dirs.config.join("secrets.json")).unwrap();
    assert!(vault.contains("0123456789ABCDEF0123456789ABCDEF"), "kept where sign-ins are kept");
    let on_disk = std::fs::read_to_string(&s.state_file).unwrap();
    assert!(!on_disk.contains("0123456789ABCDEF"), "never in the settings");
    // And used at once: what was bought since, and its hours.
    assert_eq!(s.saved().shared.steam.unwrap().owned, [10, 440, 620, 732]);
    s.app.open(&s.ui, "steam:732");
    assert!(s.store().get_played().starts_with("45 min played"), "{}", s.store().get_played());
    s.store().set_details_open(false);
    s.store().set_page(3);
    // The daily look uses the key, not the window.
    std::fs::write(s.dirs.config.join("steam-refreshed"), "1 ok").unwrap();
    let _ = std::fs::remove_file(session.join("asked-refresh"));
    s.app.refresh_steam_quietly(&s.ui);
    assert!(s.store().get_steam_note().is_empty());
    // Signing out takes it away on Steam (Crumpet Store made it), and forgets it here.
    s.click("Sign out of Steam");
    s.click("Confirm signing out of Steam");
    assert!(!std::fs::read_to_string(s.dirs.config.join("secrets.json"))
        .unwrap_or_default()
        .contains("0123456789ABCDEF"));
    assert!(!s.dirs.config.join("steam-key").exists());
    // Signed in again, with a key of the person's own already on Steam: read, and
    // never taken away on Steam when removed (Crumpet Store did not make it).
    s.click("Sign in to Steam in a browser");
    std::fs::write(s.dirs.config.join("steam-session").join("has-a-key"), "").unwrap();
    s.click("Keep them up to date");
    assert_eq!(s.store().get_steam_key_state(), 4);
    s.click("Remove the key");
    assert_eq!(s.store().get_steam_key_state(), 0);
    assert!(
        !s.dirs.config.join("steam-session").join("asked-revoke").exists(),
        "the person's own key is left on Steam"
    );
    // Removed: not offered again unasked.
    s.app.offer_steam_key(&s.ui);
    assert_eq!(s.store().get_steam_key_state(), 0);
    // Where the key is in a file (no keyring here, as in these tests), Settings says so.
    let _ = std::fs::remove_file(s.dirs.config.join("steam-key-declined"));
    let _ = std::fs::remove_file(s.dirs.config.join("steam-session").join("has-a-key"));
    s.store().invoke_steam_key_answer(1);
    s.click("Accept and ask Steam");
    assert!(s.store().get_steam_key_note().contains("file only you can read"), "{}", s.store().get_steam_key_note());
    // Steam does not confirm the key is gone: not taken for done. Said, and asked
    // again at the next start.
    std::fs::write(s.dirs.config.join("steam-session").join("refuse-revoke"), "").unwrap();
    s.click("Remove the key");
    assert_eq!(s.store().get_steam_key_state(), 5);
    assert!(s.store().get_steam_key_note().contains("could not be taken away"), "{}", s.store().get_steam_key_note());
    assert!(s.dirs.config.join("steam-key-revoke-owed").exists());
    std::fs::remove_file(s.dirs.config.join("steam-session").join("refuse-revoke")).unwrap();
    s.app.settle_owed_revoke(&s.ui);
    assert!(!s.dirs.config.join("steam-key-revoke-owed").exists(), "asked again, and done");
}

#[test]
fn a_steam_key_is_never_used_for_another_account() {
    let s = start("linux-x64-debian", Shell::Desktop);
    s.store().set_page(3);
    s.click("Sign in to Steam in a browser");
    s.click("Keep them up to date");
    s.click("Accept and ask Steam");
    assert_eq!(s.store().get_steam_key_state(), 4);
    // Signed in as someone else (by the code, say): the key is the other account's,
    // and is forgotten here; the person is told it may still be on that account.
    let mut other = s.saved().shared.steam.unwrap();
    other.steamid = "76561198000000002".into();
    s.app.steam_signed_in(&s.ui, other);
    assert!(!s.dirs.config.join("steam-key").exists());
    assert!(s.store().get_steam_key_note().contains("forgotten here"), "{}", s.store().get_steam_key_note());
}

#[test]
fn signing_in_to_gog_keeps_the_list_in_the_settings_and_gogs_key_where_sign_ins_are_kept() {
    let s = start("linux-x64-debian", Shell::Desktop);
    s.store().set_page(3);
    assert!(!s.store().get_gog_signed_in());
    s.click("Sign in to GOG");
    assert!(s.store().get_gog_signed_in(), "{}", s.store().get_toast());
    assert_eq!(s.store().get_gog_summary(), "2 games");
    assert_eq!(s.saved().shared.gog.unwrap().owned, [1207658924, 1495134320]);
    let kept = std::fs::read_to_string(&s.state_file).unwrap();
    assert!(
        !kept.contains("demo-gog-key") && !kept.contains("one-time-code") && !kept.contains("demo-gog-lasting-key")
    );
    // The key that lasts is where sign-ins are kept (a test's own file, here), so that
    // the account's games can be fetched later; never in the settings.
    let vault = s.dirs.config.join("secrets.json");
    assert!(std::fs::read_to_string(&vault).unwrap().contains("demo-gog-lasting-key"));
    assert!(s.app.owns(&AppId::parse("gog:1207658924").unwrap()));
    assert!(!s.app.owns(&AppId::parse("gog:7").unwrap()));
    // What the account owns and is not installed is in the Library by name, in the
    // order of the names, each leading to its page. Asked without the person's key.
    let yours: Vec<(String, String)> =
        s.store().get_owned().iter().map(|card| (card.id.to_string(), card.name.to_string())).collect();
    let named = |id: &str, name: &str| (id.to_string(), name.to_string());
    assert_eq!(yours, [named("gog:1495134320", "Lanternlight"), named("gog:1207658924", "Starfall Tactics")]);
    s.store().set_page(2);
    assert!(s.has("Yours on GOG"), "the Library has no list of them");
    // On a TV they are a shelf of their own.
    let shelves = s.store().get_tv_library_rows();
    let shelf = shelves.iter().find(|shelf| shelf.title == "Yours on GOG").expect("no shelf on the TV");
    assert_eq!(shelf.apps.row_count(), 2);
    assert!(s.dirs.cache.join("gog-owned.json").is_file());
    // And they lead Home's row of what is the person's and not on this device.
    let home = s.store().get_sections();
    let row = home
        .iter()
        .find(|row| row.title == "Yours, not on this device")
        .unwrap_or_else(|| panic!("not on Home: {:?}", home.iter().map(|r| r.title.to_string()).collect::<Vec<_>>()));
    assert_eq!(row.apps.row_count(), 2);
    assert_eq!(row.apps.row_data(0).unwrap().price, "Owned");
    s.store().set_page(3);

    // On a game's page: how long the account has played it, as GOG has it. GOG
    // says how long and not when. Of a game it has no time for, nothing is said.
    s.app.open(&s.ui, "gog:1207658924");
    assert_eq!(s.store().get_played(), "2 h 5 min played");
    s.app.open(&s.ui, "gog:1495134320");
    assert_eq!(s.store().get_played(), "");
    // Opened again, and again: still said. (Asked once; what was learnt is kept.)
    for _ in 0..3 {
        s.app.open(&s.ui, "gog:1207658924");
        assert_eq!(s.store().get_played(), "2 h 5 min played");
    }
    s.store().set_details_open(false);
    s.store().set_page(3);

    s.click("Sign out of GOG");
    assert!(s.store().get_gog_signed_in(), "one press only asks");
    s.click("Confirm signing out of GOG");
    assert!(!s.store().get_gog_signed_in() && s.saved().shared.gog.is_none());
    assert!(!s.dirs.config.join("gog-session").exists(), "the sign-in window's own data goes too");
    assert!(!vault.exists(), "and so does GOG's key");
    assert_eq!(s.store().get_owned().row_count(), 0, "what it owned is no longer listed");
    s.app.open(&s.ui, "gog:1207658924");
    assert_eq!(s.store().get_played(), "", "nor what GOG said of its playing");
    assert!(!s.dirs.cache.join("gog-owned.json").exists());
    assert!(!s.app.owns(&AppId::parse("gog:1207658924").unwrap()));
}

#[test]
fn signing_in_to_github_shows_a_code_and_keeps_the_token_it_is_given() {
    let s = start("linux-x64-debian", Shell::Desktop);
    s.store().set_page(3);
    assert!(!s.store().get_has_token());
    // The demo's GitHub says yes the first time it is asked.
    // (The GitHub card is far down the Settings page, so it is pressed through its action.)
    s.store().invoke_github_signin();
    assert!(s.store().get_has_token());
    assert_eq!(s.saved().shared.sign_ins.github_token, "demo-token");
    assert_eq!((s.store().get_signin_state(), s.store().get_signin_code().as_str()), (0, ""));
    assert_eq!(s.store().get_toast(), "Signed in to GitHub");
    assert!(s.store().get_has_token(), "nothing to sign in to twice");

    s.store().invoke_save_token("".into());
    assert!(!s.store().get_has_token() && s.saved().shared.sign_ins.github_token.is_empty());
    assert!(!s.store().get_has_token());

    // On a TV it is under Accounts on the Settings tab, reached with the remote.
    let tv = start("linux-tv", Shell::Tv);
    // Up past today's picks first.
    tv.press(Key::UpArrow);
    tv.press(Key::UpArrow);
    tv.press(Key::UpArrow);
    tv.press(Key::RightArrow);
    tv.press(Key::RightArrow);
    tv.press(Key::RightArrow);
    tv.press(Key::Return);
    tv.tv_down_to("Sign in to GitHub for more searches an hour");
    tv.press(Key::Return);
    assert!(tv.store().get_has_token(), "OK on the GitHub row signs in");
    tv.press(Key::Return);
    assert!(tv.store().get_has_token(), "OK on it again only asks");
    tv.press(Key::Return);
    assert!(!tv.store().get_has_token(), "and a second OK signs out");
}

#[test]
fn signing_in_to_steam_in_the_stores_window_records_what_the_account_owns() {
    let s = start("linux-x64-debian", Shell::Desktop);
    s.store().set_page(3);
    assert!(s.has("Sign in to Steam with a QR code"), "both ways are offered");
    assert!(s.has("Sign in to Steam in a browser") && !s.store().get_steam_signed_in());
    s.click("Sign in to Steam in a browser");
    assert!(s.store().get_steam_signed_in());
    assert_eq!(s.store().get_steam_summary(), "3 games and tools");
    assert!(s.store().get_toast().contains("3 games and tools"), "{}", s.store().get_toast());
    let saved = s.saved().shared.steam.expect("kept for next time");
    assert_eq!((saved.steamid.as_str(), saved.owned.as_slice()), ("76561198000000001", &[10, 440, 620][..]));
    assert!(s.app.owns(&AppId::parse("steam:440").unwrap()) && !s.app.owns(&AppId::parse("steam:570").unwrap()));
    assert!(!s.app.owns(&AppId::parse("flathub:440").unwrap()), "only Steam's own ids");
    // Only the list is kept by the store: nothing that could act as the account.
    let on_disk = std::fs::read_to_string(&s.state_file).unwrap();
    assert!(!on_disk.contains("token") || on_disk.contains("github_token"), "{on_disk}");

    // Signing out forgets the list and the window's own data.
    assert!(s.dirs.config.join("steam-session").join("cookies").exists());
    s.click("Sign out of Steam");
    assert!(s.store().get_steam_signed_in(), "one press only asks");
    s.click("Confirm signing out of Steam");
    assert!(!s.store().get_steam_signed_in() && s.saved().shared.steam.is_none());
    assert!(!s.dirs.config.join("steam-session").exists());
    assert!(!s.app.owns(&AppId::parse("steam:440").unwrap()));
}

#[test]
fn signing_in_to_steam_with_a_code_shows_it_and_keeps_only_the_list() {
    let s = start("linux-x64-debian", Shell::Desktop);
    s.store().set_page(3);
    // The demo's Steam swaps the code once and approves the second time it is asked.
    s.click("Sign in to Steam with a QR code");
    assert!(s.store().get_steam_signed_in() && s.store().get_steam_state() == 0);
    assert_eq!(s.saved().shared.steam.unwrap().owned, [440, 620]);
    let on_disk = std::fs::read_to_string(&s.state_file).unwrap();
    assert!(!on_disk.contains("demo.") && !on_disk.contains("refresh"), "no key from Steam is kept: {on_disk}");
    assert_eq!(s.store().get_steam_qr().size().width, 0, "the code is taken down afterwards");
    assert!(!s.dirs.config.join("steam-session").exists(), "and no browser was involved");
    // The same answer said how long each game was played: on its page, whether or
    // not the game is here. Kept in a file of its own, not with the settings.
    s.app.open(&s.ui, "steam:620");
    assert!(s.store().get_played().starts_with("12 h 34 min played  ·  Last played "), "{}", s.store().get_played());
    s.app.open(&s.ui, "steam:440");
    assert_eq!(s.store().get_played(), "", "never played");
    assert!(s.dirs.config.join("steam-played.json").is_file() && !on_disk.contains("754"));
    s.store().set_details_open(false);

    // A TV offers the same two ways, the code first.
    let tv = start("linux-tv", Shell::Tv);
    tv.store().invoke_steam_signin_qr();
    assert!(tv.store().get_steam_signed_in());
}

#[test]
fn two_listings_are_reported_as_one_app_without_leaving_bilby() {
    let s = start("linux-x64-arch", Shell::Desktop);
    s.store().invoke_search("kestrel".into());
    let first = s.store().get_results().row_data(0).expect("the demo has Kestrel");
    s.store().invoke_open(first.id.clone());
    assert!(!s.store().get_same_open() && s.store().get_same_state() == 0);

    // Another listing is looked for by name. This one and those already shown with it are not offered.
    s.store().set_same_open(true);
    s.store().invoke_same_search("kestrel".into());
    let found: Vec<_> = s.store().get_same_found().iter().collect();
    assert!(!found.is_empty(), "the demo has Kestrel in two places");
    assert!(found.iter().all(|row| row.id != first.id));
    s.store().invoke_same_pick(found[0].id.clone());
    assert_eq!(s.store().get_same_picked().id, found[0].id);

    // Not signed in to GitHub with leave to write: sending asks for that, and sends nothing.
    s.store().invoke_same_send();
    assert_eq!(s.store().get_same_state(), 1);
    assert!(s.saved().settings.reported_same.is_empty());
    // Allowed (the demo's GitHub says yes at once), it is sent without another press.
    s.store().invoke_same_allow();
    let saved = s.saved().settings;
    assert!(saved.github_writes && s.saved().sign_ins.github_token == "demo-token");
    assert_eq!(s.store().get_same_state(), 3, "{}", s.store().get_toast());
    assert_eq!(s.store().get_toast(), "Sent to Crumpet Store's makers under your GitHub name. Thank you.");
    assert_eq!(saved.reported_same.len(), 1);

    // Said again, nothing is sent twice; and on another page the panel starts afresh.
    s.store().invoke_same_send();
    assert_eq!(s.saved().settings.reported_same.len(), 1);
    s.store().invoke_open(found[0].id.clone());
    assert!(!s.store().get_same_open() && s.store().get_same_state() == 0 && s.store().get_same_picked().id.is_empty());

    // A token typed in by hand is not counted on to write: Crumpet Store asks first.
    s.store().invoke_save_token("typed".into());
    assert!(!s.saved().settings.github_writes);
}

#[test]
#[cfg(unix)]
fn a_windows_program_shows_its_run_recipes_and_takes_the_persons_choice_and_word() {
    // The demo's list has two recipes for Winspect: one that seven of eight people
    // on Arch say works, and one hardly anyone has spoken of.
    let s = start("linux-x64-arch+windows", Shell::Desktop);
    s.store().invoke_open("github:winspect/winspect".into());
    let rows = |s: &Session| s.store().get_recipes().iter().collect::<Vec<_>>();
    let listed = rows(&s);
    assert_eq!(listed.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(), ["winspect", "winspect-ge", ""]);
    // The one with weight on this kind of system is used without asking.
    assert!(listed[0].chosen && listed[0].usual && !listed[1].chosen && !listed[2].chosen);
    assert_eq!(s.store().get_recipe_name(), "Winspect");
    assert_eq!(listed[0].said, "Works for 7 of 8 people on systems like yours  ·  2026-11-20");
    assert_eq!(listed[1].said, "Works for 1 of 2 people, none of them on a system like yours");
    assert_eq!(s.store().get_vote_state(), 0, "nothing to ask of a program that is not installed");
    // The other, or none, is the person's to choose, and stays chosen.
    s.store().invoke_choose_recipe("".into());
    assert_eq!(s.store().get_recipe_name(), "No recipe");
    assert!(rows(&s)[2].chosen && rows(&s)[0].usual);
    s.store().invoke_choose_recipe("winspect-ge".into());
    assert_eq!(s.store().get_recipe_name(), "Winspect on GE-Proton");
    s.store().invoke_open("github:kestrel-sh/kestrel".into());
    assert!(rows(&s).is_empty(), "a program made for Linux has none");
    s.store().invoke_open("github:winspect/winspect".into());
    assert_eq!(s.store().get_recipe_name(), "Winspect on GE-Proton");
    // On Debian nobody has given the first enough weight: none is used unasked.
    let debian = start("linux-x64-debian+windows", Shell::Desktop);
    debian.store().invoke_open("github:winspect/winspect".into());
    assert_eq!(debian.store().get_recipe_name(), "No recipe");
    assert!(rows(&debian)[2].usual);

    // Installed with the shared recipe: the person is asked, once, whether it worked.
    let seed = r#"{"settings":{"welcomed":true},"library":[{"id":"github:winspect/winspect","name":"Winspect",
      "author":"winspect","summary":"","version":"v0.77","label":"Installer (.exe)","file":"WinspectSetup-0.77-x64.exe",
      "path":"{root}/Applications/Windows/github.com-winspect-winspect/run","store_managed":true,"installed_at":1700000000}]}"#;
    let s = start_with("linux-x64-arch+windows", Shell::Desktop, Some(seed));
    let folder = s.dirs.applications.join("Windows/github.com-winspect-winspect");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("run"), "#!/bin/sh\n").unwrap();
    std::fs::write(
        folder.join("recipe"),
        "# Written by Crumpet Store from the run recipe \"winspect\". Rewritten on every install.\n",
    )
    .unwrap();
    s.store().invoke_open("github:winspect/winspect".into());
    assert_eq!((s.store().get_vote_state(), s.store().get_vote_issue()), (1, 3));
    // Without leave to write at GitHub the answer waits for it, and goes when it is given.
    s.store().invoke_vote(true);
    assert_eq!(s.store().get_vote_state(), 2);
    assert!(s.saved().settings.recipe_votes.is_empty());
    s.store().invoke_same_allow();
    assert_eq!(s.store().get_vote_state(), 4, "{}", s.store().get_toast());
    assert_eq!(s.saved().settings.recipe_votes, ["winspect"]);
    // Asked once: the page does not ask again.
    s.store().invoke_open("github:winspect/winspect".into());
    assert_eq!(s.store().get_vote_state(), 0);
    // Choosing another for a program that is installed changes what it is set up with.
    s.store().invoke_choose_recipe("winspect-ge".into());
    assert!(std::fs::read_to_string(folder.join("recipe")).unwrap().contains("PROTONPATH='GE-Proton'"));
    s.store().invoke_choose_recipe("".into());
    assert!(!folder.join("recipe").exists());
}

#[test]
#[cfg(unix)]
fn licences_an_install_accepts_are_shown_asked_about_once_and_kept_to_read() {
    let s = start("linux-x64-arch+windows", Shell::Desktop);
    s.store().invoke_open("github:winspect/winspect".into());
    // On its page, always: its own licence, and that of the fonts its recipe puts in.
    let on_page: Vec<(String, String)> =
        s.store().get_app_agreements().iter().map(|row| (row.label.to_string(), row.url.to_string())).collect();
    assert_eq!(on_page.len(), 2, "{on_page:?}");
    assert!(on_page[0].0.starts_with("Winspect's licence"), "{on_page:?}");
    assert_eq!(
        on_page[1],
        ("Microsoft's core fonts licence (corefonts)".into(), "https://corefonts.sourceforge.net/eula.htm".into())
    );
    s.click("Safety");
    assert!(s.has("Read Microsoft's core fonts licence (corefonts)"));
    // Install: asked first, with each to read; Cancel accepts nothing.
    s.store().invoke_install(0);
    assert_eq!((s.store().get_gate(), s.store().get_gate_title().as_str()), (1, "Licences you accept"));
    assert_eq!(s.store().get_gate_links().row_count(), 2);
    s.store().invoke_gate_answer(false);
    assert!(s.saved().shared.accepted.is_empty() && s.store().get_install_state() == 0);
    // Accepted: kept with the day, listed in Settings, and the install goes ahead.
    s.store().invoke_install(0);
    s.store().invoke_gate_answer(true);
    let accepted = s.saved().shared.accepted;
    assert_eq!(accepted.len(), 2);
    assert!(accepted.iter().all(|done| done.on.len() == 10));
    assert_eq!(s.store().get_accepted_agreements().row_count(), 2);
    assert_ne!(s.store().get_install_state(), 0, "it went on to install");
    // Never asked again for what was accepted.
    let again = start_with(
        "linux-x64-arch+windows",
        Shell::Desktop,
        Some(&serde_json::json!({"settings": {"welcomed": true}, "accepted": accepted}).to_string()),
    );
    again.store().invoke_open("github:winspect/winspect".into());
    again.store().invoke_install(0);
    assert_ne!(again.store().get_gate_title().as_str(), "Licences you accept");
    again.app.close_details(&again.ui);
    again.store().set_page(3);
    again.store().set_settings_section(3);
    assert!(again.has("Licences you accepted"));
    assert!(again.has(&format!("Read Microsoft's core fonts licence (corefonts), accepted {}", accepted[1].on)));
}

/// A keyring that takes nothing.
struct Refusing;

impl crumpet_fetch_accounts::secrets::Vault for Refusing {
    fn place(&self) -> crumpet_fetch_accounts::secrets::Place {
        crumpet_fetch_accounts::secrets::Place::Keyring
    }
    fn get(&self, _: &str) -> crumpet_fetch::Result<Option<String>> {
        Ok(None)
    }
    fn set(&self, _: &str, _: &str) -> crumpet_fetch::Result<()> {
        Err(crumpet_fetch::Error::Unsupported("The keyring is full.".into()))
    }
    fn forget(&self, _: &str) -> crumpet_fetch::Result<()> {
        Ok(())
    }
}

/// GOG's key could not be kept: the person is not signed in, and is told. Signed in
/// without the key, Crumpet Store would say it can fetch their games and not be able to.
#[test]
fn a_gog_key_that_cannot_be_kept_is_not_a_sign_in() {
    init_backend();
    let dirs = dirs_in(&temp_root());
    let options = Options {
        demo: true,
        inline: true,
        platform: Some(Platform::preset("linux-x64-debian").unwrap()),
        dirs: Some(dirs.clone()),
        vault: Some(Arc::new(Refusing)),
        signin: Some(Arc::new(|_site: &str, _session: &std::path::Path| {
            Ok(Some(r#"{"code":"one-time-code-1"}"#.to_string()))
        })),
        ..Default::default()
    };
    let (ui, _app) = build(&options).unwrap();
    let store = ui.global::<Store>();
    store.invoke_gog_signin();
    assert!(!store.get_gog_signed_in(), "{}", store.get_toast());
    assert!(store.get_toast().starts_with("Could not sign in to GOG:"), "{}", store.get_toast());
    assert!(State::load(&crumpet_store::state::Files::of(&dirs.config, "store", true)).shared.gog.is_none());
}

#[test]
fn a_steam_games_page_shows_which_achievements_the_person_has() {
    let s = start("linux-x64-debian", Shell::Desktop);
    s.store().set_page(3);
    // Without a key kept: nothing is asked.
    s.click("Sign in to Steam in a browser");
    s.app.open(&s.ui, "steam:620");
    assert_eq!(s.store().get_achievements_summary(), "");
    s.store().set_details_open(false);
    s.store().set_page(3);
    s.click("Keep them up to date");
    s.click("Accept and ask Steam");
    assert_eq!(s.store().get_steam_key_state(), 4);

    s.app.open(&s.ui, "steam:620");
    assert_eq!(s.store().get_achievements_summary(), "Achievements earned: 1 of 3");
    let rows: Vec<_> = s.store().get_achievements().iter().collect();
    // Earned first; the hidden one not earned is counted, not shown.
    assert_eq!(rows.len(), 2);
    assert!(rows[0].earned && rows[0].name == "First Steps" && rows[0].when.starts_with("Earned"));
    assert_eq!(rows[0].rarity, "92% of players have it");
    assert!(!rows[1].earned && rows[1].rarity == "4.3% of players have it", "{}", rows[1].rarity);
    assert_eq!(s.store().get_achievements_hidden(), "1 hidden achievement is left to find.");
    // Each row is read out whole: what earns it, and how rare it is.
    s.click("Achievements");
    assert!(s.has("Better Together. Finish a chamber with a friend. Not earned yet. 4.3% of players have it"));

    // A game the account does not own: nothing asked, nothing left over.
    s.app.open(&s.ui, "steam:999");
    assert_eq!(s.store().get_achievements_summary(), "");
    assert_eq!(s.store().get_achievements().row_count(), 0);

    // Signed out with the page open: what was shown goes with the sign-in; signing
    // out of another store leaves it.
    s.app.open(&s.ui, "steam:620");
    assert_eq!(s.store().get_achievements().row_count(), 2);
    s.app.gog_signout(&s.ui);
    assert_eq!(s.store().get_achievements().row_count(), 2);
    s.app.steam_signout(&s.ui);
    assert_eq!(s.store().get_achievements_summary(), "");
    assert_eq!(s.store().get_achievements().row_count(), 0);
}

#[test]
fn a_gog_games_page_shows_the_achievements_gog_keeps() {
    let s = start("linux-x64-debian", Shell::Desktop);
    s.app.open(&s.ui, "gog:1207658924");
    assert_eq!(s.store().get_achievements_summary(), "", "not signed in, so owning nothing: nothing asked");
    s.store().set_details_open(false);
    s.store().set_page(3);
    s.click("Sign in to GOG");
    s.app.open(&s.ui, "gog:1207658924");
    assert_eq!(s.store().get_achievements_summary(), "Achievements earned: 1 of 2");
    let rows: Vec<_> = s.store().get_achievements().iter().collect();
    assert!(rows[0].earned && rows[0].name == "First Victory" && rows[0].rarity == "61% of players have it");
    assert!(!rows[1].earned && rows[1].rarity == "8.5% of players have it");
    // A game GOG lists no build of: nothing, and nothing left over.
    s.app.open(&s.ui, "gog:1495134320");
    assert_eq!(s.store().get_achievements_summary(), "");
    // Signed out with the page open: what was shown goes.
    s.app.open(&s.ui, "gog:1207658924");
    assert_eq!(s.store().get_achievements().row_count(), 2);
    s.app.gog_signout(&s.ui);
    assert_eq!(s.store().get_achievements().row_count(), 0);
}

/// What the Steam account owns and is not on this device is among the person's own
/// on Home, by the names Steam's store gives them (the account says only numbers).
#[test]
fn games_the_steam_account_owns_are_on_home_by_name() {
    let s = start("linux-x64-debian", Shell::Desktop);
    s.store().set_page(3);
    s.click("Sign in to Steam in a browser");
    // The account owns a game Steam's store describes, and one it says nothing of.
    let mut account = s.saved().shared.steam.unwrap();
    account.owned = vec![10, 4_100_010];
    s.app.steam_signed_in(&s.ui, account);
    s.app.load_pictures(&s.ui);
    let row = s
        .store()
        .get_sections()
        .iter()
        .find(|row| row.title == "Yours, not on this device")
        .expect("no row of the person's own");
    let steam: Vec<(String, String)> = row
        .apps
        .iter()
        .filter(|card| card.id.starts_with("steam:"))
        .map(|card| (card.id.to_string(), card.name.to_string()))
        .collect();
    // Known by the name its store page gives; the other waits for one, unseen.
    assert_eq!(steam, [("steam:4100010".to_string(), "Hollow Peaks".to_string())]);
}

/// Home shows each source in use in its colour, with what it does for the person:
/// how many the account owns once signed in, or that it is not.
#[test]
fn home_says_where_the_persons_apps_come_from() {
    let s = start("linux-x64-debian", Shell::Desktop);
    let tile = |name: &str| s.store().get_home_sources().iter().find(|tile| tile.name == name);
    let row = s.store().get_sections().iter().find(|row| row.look == 8).expect("no panel of sources");
    assert_eq!(row.title, "Where your apps come from");
    assert!(row.note.ends_with("  ·  Everything shown works here"), "{}", row.note);
    assert!(tile("Flathub").is_some_and(|tile| tile.hue > 0 && tile.status == "On"));
    assert_eq!(tile("Steam").unwrap().status, "Not signed in");
    s.store().set_page(3);
    s.click("Sign in to Steam in a browser");
    let owned = s.saved().shared.steam.unwrap().owned.len();
    assert_eq!(tile("Steam").unwrap().status, format!("{owned} owned"));
    // A TV has no empty row for it: its own row of sources is where they are.
    let tv = start("linux-x64-debian", Shell::Tv);
    assert!(tv.store().get_tv_rows().iter().all(|row| row.apps.row_count() > 0));
}

#[test]
fn a_game_here_from_steam_and_owned_on_gog_is_one_card_in_the_library() {
    // On the device from Steam, under the name Steam prints it by.
    let seed = r#"{"library":[{"id":"steam:990001","name":"Lanternlight: Definitive Edition","version":"1"}]}"#;
    for shell in [Shell::Desktop, Shell::Tv] {
        let s = start_with("linux-x64-debian", shell, Some(seed));
        s.app.gog_signin(&s.ui);
        assert!(s.store().get_gog_signed_in(), "{}", s.store().get_toast());
        // GOG's copy of it is not a second card under "Yours on GOG": the other game is.
        let yours: Vec<String> = s.store().get_owned().iter().map(|card| card.name.to_string()).collect();
        assert_eq!(yours, ["Starfall Tactics"], "{shell:?}");
        let shelves = s.store().get_tv_library_rows();
        let shelf = shelves.iter().find(|shelf| shelf.title == "Yours on GOG").expect("no shelf");
        assert_eq!(shelf.apps.row_count(), 1, "{shell:?}");
        // And the one card's page knows of both stores.
        let sources: Vec<String> =
            crumpet_fetch::merge::sources_of("steam:990001").into_iter().map(|member| member.id).collect();
        assert!(sources.iter().any(|id| id == "gog:1495134320"), "{sources:?}");
    }
}
