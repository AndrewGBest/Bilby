//! Searching and what several sources make of one app.

use super::*;

#[test]
fn search_lists_only_installable_apps_and_says_what_it_left_out() {
    let mac = start("macos-arm64", Shell::Desktop);
    mac.app.search(&mac.ui, "monitor");
    assert_eq!(mac.store().get_page(), 1);
    assert!(mac.store().get_searched() && !mac.store().get_searching());
    let names: Vec<String> = mac.store().get_results().iter().map(|a| a.id.to_string()).collect();
    assert_eq!(names, ["github:barley/barley"]);
    assert!(mac.store().get_search_note().contains("1 more matched but does not work on this device"));
    assert_eq!(mac.store().get_results().row_data(0).unwrap().badge, "Disk image (.dmg)");

    let phone = start("android-arm64", Shell::Mobile);
    phone.app.search(&phone.ui, "monitor");
    assert_eq!(phone.store().get_results().row_count(), 0);
    assert!(phone.store().get_search_note().contains("2 more matched"));
    assert!(phone.has("No apps for this device") || phone.store().get_results().row_count() == 0);
}

#[test]
fn pasting_a_link_opens_the_app_and_searches_are_remembered() {
    let s = start("linux-x64-debian", Shell::Desktop);
    s.app.search(&s.ui, "https://github.com/lumen-labs/lumen/releases");
    assert!(s.store().get_details_open());
    assert_eq!(s.store().get_app().id, "github:lumen-labs/lumen");
    assert_eq!(s.option_labels()[0], "Debian package · x86_64");
    assert!(s.saved().recent_searches.is_empty(), "a link is not a search");

    s.app.search(&s.ui, "editor");
    assert!(!s.store().get_details_open(), "searching leaves the app page");
    s.app.search(&s.ui, "backup");
    assert_eq!(s.saved().recent_searches, ["backup", "editor"]);
    assert_eq!(s.store().get_recent().row_count(), 2);

    // An AUR link on a system without the AUR is treated as plain text, not opened.
    s.app.search(&s.ui, "aur:lumen-bin");
    assert!(!s.store().get_details_open());

    s.app.search(&s.ui, "x");
    assert_eq!(s.store().get_search_note(), "Type at least two characters.");
}

#[test]
fn nothing_is_looked_for_or_shown_until_enter() {
    let s = start("linux-x64-debian", Shell::Desktop);
    // "/" moves to the search field; letters go into it and that is all.
    s.press("/");
    s.press("l");
    s.press("u");
    s.press("m");
    assert_eq!(s.store().get_query(), "lum");
    assert_eq!(s.store().get_page(), 0, "the page being looked at stays");
    assert_eq!(s.store().get_results().row_count(), 0);
    assert!(!s.store().get_searched() && !s.store().get_searching(), "nothing was sent anywhere");
    assert!(s.saved().recent_searches.is_empty(), "keystrokes are not history");

    // Enter searches.
    s.press(Key::Return);
    assert_eq!(s.store().get_page(), 1);
    assert_eq!(s.store().get_results().row_data(0).unwrap().id, "github:lumen-labs/lumen");

    // Typing something else leaves those results alone until Enter is pressed again.
    s.press("/");
    s.press("x");
    assert!(s.store().get_results().row_count() > 0 && s.store().get_searched());
}

#[test]
fn system_repositories_are_searched_first_and_installed_packages_marked() {
    // An Arch-style machine with CachyOS repositories configured.
    let s = start("linux-x64-arch", Shell::Desktop);
    let facts: Vec<(String, String)> =
        s.store().get_facts().iter().map(|f| (f.name.to_string(), f.value.to_string())).collect();
    assert!(facts.contains(&("System repositories".into(), "cachyos-v3, extra, core".into())), "{facts:?}");

    s.app.search(&s.ui, "kernel");
    let hit = s.store().get_results().row_data(0).unwrap();
    assert_eq!(hit.id, "pacman:swiftkernel");
    assert_eq!(hit.source, "cachyos-v3", "the card names the repository");
    assert_eq!(hit.badge, "Repository package");
    assert_eq!(hit.version, "6.17.4-2");
    assert!(!hit.installed);

    s.app.open(&s.ui, "pacman:swiftkernel");
    assert!(s.store().get_is_package());
    let option = s.store().get_options().row_data(0).unwrap();
    assert_eq!(option.label, "Repository package · x86_64");
    assert_eq!(option.verb, "Install");
    assert_eq!(option.command, "sudo pacman -S --noconfirm --needed swiftkernel");
    assert!(s.store().get_notes().contains("“cachyos-v3” repository"));
    // One press: pacman installs it behind the system's password prompt, and keeps
    // track of it itself, so nothing goes in the store's library.
    s.app.install(&s.ui, 0);
    #[cfg(unix)]
    assert_eq!(s.store().get_install_message(), "Installed.");
    assert!(s.saved().shared.library.is_empty());

    // A package pacman already has, with a newer version in the repository.
    s.app.search(&s.ui, "containers");
    let harbor = s.store().get_results().row_data(0).unwrap();
    assert_eq!((harbor.id.as_str(), harbor.installed), ("pacman:harbor", true));
    s.app.open(&s.ui, "pacman:harbor");
    assert_eq!(s.store().get_installed_version(), "5.2.0-1");
    assert_eq!(s.store().get_app().version, "5.3.1-1");

    // The same machine type without pacman has no such source; apt takes its place.
    let debian = start("linux-x64-debian", Shell::Desktop);
    debian.app.search(&debian.ui, "containers");
    let hit = debian.store().get_results().row_data(0).unwrap();
    assert_eq!(hit.id, "apt:harbor");
    assert_eq!(hit.source, "noble-updates/universe");
    debian.app.open(&debian.ui, "apt:harbor");
    assert_eq!(debian.store().get_options().row_data(0).unwrap().command, "sudo apt-get install -y harbor");
    debian.app.open(&debian.ui, "pacman:harbor");
    assert!(!debian.store().get_details_error().is_empty(), "pacman packages are not offered on a Debian system");

    // And nowhere else.
    let windows = start("windows-x64", Shell::Desktop);
    windows.app.search(&windows.ui, "containers");
    assert_eq!(windows.store().get_results().row_count(), 0);
}

#[test]
fn aur_results_appear_only_on_arch() {
    let arch = start("linux-x64-arch", Shell::Desktop);
    arch.app.search(&arch.ui, "lumen");
    let sources: Vec<String> = arch.store().get_results().iter().map(|a| a.source.to_string()).collect();
    assert_eq!(sources, ["GitHub", "AUR", "AUR"]);

    let debian = start("linux-x64-debian", Shell::Desktop);
    debian.app.search(&debian.ui, "lumen");
    let sources: Vec<String> = debian.store().get_results().iter().map(|a| a.source.to_string()).collect();
    assert_eq!(sources, ["GitHub"]);
}

#[test]
fn back_and_home_both_leave_a_search() {
    // On a TV: Back from what was found is Home, with the box emptied.
    let s = start("linux-tv", Shell::Tv);
    s.app.search(&s.ui, "kestrel");
    s.store().set_query("kestrel".into());
    assert!(s.store().get_page() == 1 && s.store().get_results().row_count() > 0);
    let found = s.store().get_tv_rows().row_data(0).unwrap().title;
    assert!(found.starts_with("Top results"), "{found}");
    s.press(Key::Escape);
    assert_eq!(s.store().get_page(), 0);
    assert_eq!((s.store().get_query().as_str(), s.store().get_results().row_count()), ("", 0));
    let home = s.store().get_tv_rows().row_data(0).unwrap().title;
    assert!(!home.starts_with("Top results"), "Home shows the store again, not the search: {home}");

    // And so is the Home tab: up to the bar, across to Home, OK.
    s.app.search(&s.ui, "kestrel");
    s.store().set_query("kestrel".into());
    s.press(Key::UpArrow);
    s.press(Key::UpArrow);
    s.press(Key::Return);
    assert_eq!(s.store().get_page(), 0);
    assert_eq!((s.store().get_query().as_str(), s.store().get_results().row_count()), ("", 0));

    // On a desktop: the Back button beside the search box, Escape, and Discover.
    let d = start("linux-x64-debian", Shell::Desktop);
    for leave in ["Back", "Escape", "Discover"] {
        d.app.search(&d.ui, "kestrel");
        d.store().set_query("kestrel".into());
        assert_eq!(d.store().get_page(), 1);
        match leave {
            "Escape" => d.press(Key::Escape),
            label => d.click(label),
        }
        assert_eq!(d.store().get_page(), 0, "{leave}");
        assert_eq!((d.store().get_query().as_str(), d.store().get_results().row_count()), ("", 0), "{leave}");
    }
    // Back from an app opened from a search is still the search.
    d.app.search(&d.ui, "kestrel");
    d.app.open(&d.ui, "github:kestrel-sh/kestrel");
    d.press(Key::Escape);
    assert!(d.store().get_page() == 1 && !d.store().get_details_open());
    assert!(d.store().get_results().row_count() > 0);
}

#[test]
fn slash_and_ctrl_k_start_a_search_from_the_keyboard() {
    let s = start("linux-x64-debian", Shell::Desktop);
    // "/" moves the focus to the search field; what is typed next lands in it.
    s.press("/");
    s.press("l");
    s.press("u");
    assert_eq!(s.store().get_query(), "lu");
    // Enter searches.
    s.press(Key::Return);
    assert!(s.store().get_searched());
    assert_eq!(
        s.store().get_results().row_data(0).unwrap().id,
        "github:lumen-labs/lumen",
        "the app first, web apps after"
    );
    assert_eq!(s.saved().recent_searches, ["lu"]);
    // Escape leaves the field; Ctrl+K comes back to it and selects the text, so typing replaces it.
    s.press(Key::Escape);
    s.ui.window().dispatch_event(WindowEvent::KeyPressed { text: Key::Control.into() });
    s.press("k");
    s.ui.window().dispatch_event(WindowEvent::KeyReleased { text: Key::Control.into() });
    s.press("t");
    assert_eq!(s.store().get_query(), "t");
}

#[test]
fn sources_can_be_switched_off_and_results_filtered_by_source() {
    let s = start("linux-x64-debian", Shell::Desktop);
    // A search that several sources answer.
    s.app.search(&s.ui, "notes");
    let sources: Vec<(String, i32)> =
        s.store().get_result_sources().iter().map(|c| (c.id.to_string(), c.count)).collect();
    assert!(sources.len() >= 2 && sources.iter().any(|(id, _)| id == "flathub"), "{sources:?}");
    let all = s.store().get_results().row_count();

    // Narrow to one source, and back.
    s.store().invoke_filter_results("flathub".into());
    assert_eq!(s.store().get_source_filter(), "flathub");
    assert!(s.store().get_results().iter().all(|c| c.id.starts_with("flathub:")));
    assert!(s.store().get_results().row_count() < all);
    s.store().invoke_filter_results("".into());
    assert_eq!(s.store().get_results().row_count(), all);

    // Switched off in Settings: gone from searches and the home page, and remembered.
    s.store().set_page(3);
    assert!(s.store().get_sources().iter().any(|c| c.id == "flathub" && c.on));
    s.store().invoke_set_source("flathub".into(), false);
    assert_eq!(s.saved().settings.disabled_sources, ["flathub"]);
    assert!(s.store().get_sources().iter().any(|c| c.id == "flathub" && !c.on), "still listed, to switch back on");
    s.app.search(&s.ui, "notes");
    assert!(s.store().get_results().iter().all(|c| !c.id.starts_with("flathub:")));
    assert!(s.store().get_sections().iter().all(|section| !section.title.contains("Flathub")));
    // A link to an app from it still opens: the person asked for that app.
    s.app.search(&s.ui, "flathub:io.quillpad.Quillpad");
    assert!(s.store().get_details_open());

    s.store().invoke_set_source("flathub".into(), true);
    assert!(s.saved().settings.disabled_sources.is_empty());
    s.app.search(&s.ui, "notes");
    assert!(s.store().get_results().iter().any(|c| c.id.starts_with("flathub:")));
}

#[test]
fn an_app_found_at_several_sources_is_one_result_with_its_sources_by_the_button() {
    // On an Arch-based system the demo has Relay both in pacman's repositories and on GitHub.
    let s = start("linux-x64-arch", Shell::Desktop);
    s.app.search(&s.ui, "relay");
    let results: Vec<AppCard> = s.store().get_results().iter().collect();
    let harbors: Vec<&AppCard> = results.iter().filter(|c| c.name.to_lowercase() == "relay").collect();
    assert_eq!(
        harbors.len(),
        1,
        "one tile, not one per source: {:?}",
        results.iter().map(|c| c.id.to_string()).collect::<Vec<_>>()
    );
    assert!(harbors[0].more_sources >= 1);
    let lead = harbors[0].id.to_string();

    // Its page says which source the button uses and offers the others beside it.
    s.app.open(&s.ui, &lead);
    let sources: Vec<SourceChoice> = s.store().get_app_sources().iter().collect();
    assert!(sources.len() >= 2);
    assert_eq!(sources.iter().filter(|c| c.on).count(), 1);
    assert_eq!(sources.iter().find(|c| c.on).unwrap().id, lead.as_str());
    let other = sources.iter().find(|c| !c.on).unwrap().clone();
    assert!(s.has(&format!("Switch to {}", other.label)));

    // Choosing another source shows the app as that source has it, with the choice kept.
    s.click(&format!("Switch to {}", other.label));
    assert_eq!(s.store().get_app().id, other.id);
    let now: Vec<SourceChoice> = s.store().get_app_sources().iter().collect();
    assert_eq!(now.iter().find(|c| c.on).unwrap().id, other.id);
    assert_eq!(now.len(), sources.len());

    // Filtering by source shows each entry as that source has it.
    s.store().set_details_open(false);
    s.store().invoke_filter_results("github".into());
    assert!(s.store().get_results().iter().all(|c| c.id.starts_with("github:") && c.more_sources == 0));

    // An app only one source has offers no choice.
    s.app.open(&s.ui, "github:lumen-labs/lumen");
    assert_eq!(s.store().get_app_sources().row_count(), 0);
}

#[test]
fn an_apps_sources_stay_with_it_and_a_tv_switches_with_one_button() {
    let s = start("linux-x64-arch", Shell::Tv);
    s.app.search(&s.ui, "relay");
    let lead = s.store().get_results().iter().find(|c| c.name.to_lowercase() == "relay").unwrap().id.to_string();
    // Another search since, and the page opened from somewhere that is not a search:
    // its other sources are still its own. (Each search used to throw them away.)
    s.app.search(&s.ui, "lumen");
    s.store().set_details_open(false);
    s.app.open(&s.ui, &lead);
    let sources: Vec<SourceChoice> = s.store().get_app_sources().iter().collect();
    assert!(sources.len() >= 2, "{}", sources.len());
    let (here, other) = (sources.iter().find(|c| c.on).unwrap(), sources.iter().find(|c| !c.on).unwrap());
    assert_eq!(here.id, lead.as_str());
    // A TV has a switch for it above its buttons, each source with what is worth
    // knowing of it; the one the page is on is marked, and another is one press away.
    let line = s.store().get_sources_line().to_string();
    assert!(line.starts_with(here.label.as_str()) && line.contains(other.label.as_str()), "{line}");
    let tabs: Vec<crumpet_store::SourceTab> = s.store().get_source_tabs().iter().collect();
    assert_eq!(tabs.len(), sources.len());
    assert!(tabs.iter().filter(|tab| tab.on).count() == 1 && tabs[s.store().get_source_at() as usize].on);
    assert!(s.has(&format!("From {}", here.label)));
    let next = s.store().get_next_source().to_string();
    let to = sources.iter().find(|c| c.id == next.as_str()).unwrap().label.to_string();
    s.click(&format!("Show it from {to}"));
    assert_eq!(s.store().get_app().id, next.as_str());
    assert!(s.has(&format!("From {to}")), "the switch is on the source now shown");
    let turned = s.store().get_sources_line().to_string();
    assert!(!turned.starts_with(here.label.as_str()) && turned.contains(here.label.as_str()), "{turned}");
    assert_eq!(s.store().get_app_sources().row_count(), sources.len());
    // Its card says it has another source wherever it is shown, not only in a search.
    assert!(
        s.app.card(&crumpet_fetch::model::AppSummary::new(AppId::parse(&lead).unwrap(), "Relay")).more_sources >= 1
    );

    // Somebody who has it from one source gets that one's page, whichever card of
    // it they pressed; the page's own switch still goes to the one named.
    let has = other.id.to_string();
    let seed =
        format!(r#"{{"settings":{{"welcomed":true}},"library":[{{"id":"{has}","name":"Relay","version":"1"}}]}}"#);
    let theirs = start_with("linux-x64-arch", Shell::Desktop, Some(&seed));
    theirs.app.search(&theirs.ui, "relay");
    theirs.app.open(&theirs.ui, &lead);
    assert_eq!(theirs.store().get_app().id, has.as_str());
    theirs.app.switch_source(&theirs.ui, &lead);
    assert_eq!(theirs.store().get_app().id, lead.as_str());
}

#[test]
fn a_service_with_several_apps_leads_its_results_and_its_page_offers_the_others() {
    // A Linux TV can use YouTube's own site (in Crumpet Browser) and the desktop apps on Flathub and GitHub.
    let s = start("linux-tv", Shell::Tv);
    s.app.search(&s.ui, "youtube");
    let first = s.store().get_results().row_data(0).unwrap();
    // The results are the apps themselves: the service's own site first, as itself,
    // and no tile that stands for several things at once.
    assert_eq!((first.name.as_str(), first.id.as_str()), ("YouTube", "web:youtube.com"));
    assert_eq!(first.headline, "", "it is the website, not a bundle of versions");
    assert_eq!(first.more_sources, 0, "and a website is never one of a program's sources");
    let tiles = s.store().get_results().iter().filter(|c| c.id == "web:youtube.com").count();
    assert_eq!(tiles, 1);

    // The service's own app lists the other ways to use it, each once, and is not
    // among them itself.
    s.app.open(&s.ui, "web:youtube.com");
    assert_eq!(s.store().get_app_family_name(), "YouTube");
    let others: Vec<VersionChoice> = s.store().get_app_family().iter().collect();
    let names: Vec<&str> = others.iter().map(|v| v.name.as_str()).collect();
    assert_eq!(names, ["VacuumTube", "FreeTube"], "only what this device can use, each once");
    let vacuum = &others[0];
    assert_eq!(
        (vacuum.id.as_str(), vacuum.official),
        ("flathub:rocks.shy.VacuumTube", false),
        "whose it is, is always said"
    );
    assert_eq!(vacuum.note, "YouTube's TV interface, as an app");
    // On the TV they are under a tab of their own, though a website has no files.
    s.activate("Files and versions");
    assert!(s.has("Other ways to use YouTube"));

    // An app someone else made names the service's own, once, and not the other players.
    s.app.open(&s.ui, "flathub:rocks.shy.VacuumTube");
    let back: Vec<VersionChoice> = s.store().get_app_family().iter().collect();
    assert_eq!(back.len(), 1);
    assert_eq!((back[0].name.as_str(), back[0].id.as_str()), ("YouTube website", "web:youtube.com"));
    // Its sources beside the button, as before.
    let sources: Vec<(String, bool)> =
        s.store().get_app_sources().iter().map(|c| (c.label.to_string(), c.on)).collect();
    assert_eq!(sources, [("Flathub".to_string(), true), ("GitHub".to_string(), false)]);
    s.app.open(&s.ui, "github:shy1132/VacuumTube");
    assert_eq!(s.store().get_app_family().row_count(), 1, "the same from another source");

    // A service's own program lists its website and the apps others made; it is not
    // taken for one of those itself.
    s.app.open(&s.ui, "flathub:com.discordapp.Discord");
    let discord: Vec<String> = s.store().get_app_family().iter().map(|v| v.name.to_string()).collect();
    assert_eq!(discord, ["Discord website", "Vesktop"]);

    // On a phone the same family leads with the website and offers the Android apps.
    let phone = start("android-arm64", Shell::Mobile);
    phone.app.search(&phone.ui, "YouTube");
    let first = phone.store().get_results().row_data(0).unwrap();
    assert_eq!((first.name.as_str(), first.id.as_str()), ("YouTube", "web:youtube.com"));
    phone.app.open(&phone.ui, "web:youtube.com");
    let on_phone: Vec<String> = phone.store().get_app_family().iter().map(|v| v.name.to_string()).collect();
    assert!(on_phone.contains(&"NewPipe".to_string()) && !on_phone.contains(&"VacuumTube".to_string()), "{on_phone:?}");

    // An app that belongs to no family shows no such choice.
    s.app.open(&s.ui, "github:lumen-labs/lumen");
    assert_eq!(s.store().get_app_family().row_count(), 0);
}

#[test]
fn a_pasted_magnet_link_becomes_a_page_and_is_handed_to_a_torrent_client() {
    let hash = "c12fe1c06bba254a9dc9f519b335aa7c1367a88a";
    let link = format!("magnet:?xt=urn:btih:{hash}&dn=Example+Image&tr=udp%3A%2F%2Ftracker.example.org%3A1337");
    let s = start("linux-x64-arch", Shell::Desktop);
    s.store().invoke_search(link.as_str().into());
    // It has a page of its own, under the name the link gave it.
    assert!(s.store().get_details_open());
    assert_eq!(s.store().get_app().id, format!("torrent:{hash}").as_str());
    assert_eq!((s.store().get_app().name.as_str(), s.store().get_app().source.as_str()), ("Example Image", "Torrents"));
    assert_eq!(s.option_labels(), ["Torrent · any CPU"]);
    // The page says what a torrent is and is not.
    let said: Vec<String> = s.store().get_safety().iter().map(|fact| fact.text.to_string()).collect();
    assert_eq!(said[0], "Nobody reviews a torrent. Anyone can make one and name it anything.");
    assert_eq!(said[4], "Crumpet Store cannot update it. A newer version is another torrent.");
    // It is written down, so the page is there the next time too.
    // (Among whatever other tests running beside this one have brought.)
    let kept = s.saved().shared.torrents.into_iter().find(|torrent| torrent.hash == hash).expect("written down");
    assert_eq!(kept.trackers, ["udp://tracker.example.org:1337"]);

    // The first time, a word on what torrents are; then Crumpet Store's own client has it,
    // and the page says how far it has got.
    s.store().invoke_install(0);
    assert_eq!((s.store().get_gate(), s.store().get_gate_title().as_str()), (1, "Your first torrent"));
    assert_eq!(s.store().get_gate_yes(), "Download");
    assert_eq!(s.store().get_torrent_status(), "", "nothing is fetched before the answer");
    s.store().invoke_gate_answer(true);
    assert_eq!(s.store().get_install_state(), 2, "{}", s.store().get_install_message());
    assert_eq!(s.store().get_install_message(), "Crumpet Store is downloading it.");
    assert_eq!(s.store().get_torrent_status(), "Downloading: 50%");
    assert_eq!(s.store().get_torrent_progress(), 0.5);
    // With how much is here, how fast it comes, how long is left and how many give it.
    assert_eq!(
        s.store().get_torrent_detail(),
        "100 MB / 200 MB  ·  2.0 MB/s  ·  About 1 h 7 min left  ·  People connected: 7"
    );
    assert!(!s.has("Show the downloaded files in their folder"));
    assert!(s.opened.lock().unwrap().is_empty(), "no other program is asked");
    // All here, the page says where, and shows the folder: it opens nothing in it.
    s.app.open(&s.ui, &format!("torrent:{hash}"));
    assert_eq!(s.store().get_torrent_status(), "Downloaded to /home/you/Downloads/bilby/A torrent");
    assert_eq!(s.store().get_torrent_detail(), "Given to others: 3.0 MB");
    assert!(s.store().get_torrent_progress() < 0.0);
    s.click("Show the downloaded files in their folder");
    assert_eq!(*s.opened.lock().unwrap(), [std::path::PathBuf::from("/home/you/Downloads/bilby")]);
    s.opened.lock().unwrap().clear();
    // What it brought is named and said in plain words, and none of it is opened.
    let brought: Vec<(String, String)> =
        s.store().get_torrent_files().iter().map(|f| (f.name.to_string(), f.kind.to_string())).collect();
    assert_eq!(brought[0].0, "setup.exe");
    assert!(brought[0].1.starts_with("A program for Windows."), "{}", brought[0].1);
    assert_eq!(brought[1], ("readme.txt".to_string(), "A document.".to_string()));
    // The Library lists it among the downloads, from where it can be cleared:
    // what arrived stays.
    s.click("Back");
    s.app.leave_search(&s.ui);
    s.store().set_page(2);
    let downloads: Vec<(String, String)> =
        s.store().get_downloads().iter().map(|d| (d.name.to_string(), d.status.to_string())).collect();
    assert_eq!(downloads, [("A torrent".to_string(), "Downloaded to /home/you/Downloads/bilby/A torrent".to_string())]);
    s.click("Show A torrent in its folder");
    assert_eq!(s.opened.lock().unwrap().len(), 1);
    s.opened.lock().unwrap().clear();
    s.click("Take A torrent off the list");
    assert_eq!(s.store().get_downloads().row_count(), 0);
    assert_eq!(s.store().get_toast(), "Taken off the list. What was downloaded is still in its folder.");

    // With the device's own torrent app chosen instead, the link is handed to it,
    // and Crumpet Store has nothing to say about how far that has got.
    s.store().invoke_set_torrent_client(1);
    assert_eq!(s.saved().settings.torrent_client, "system");
    s.app.open(&s.ui, &format!("torrent:{hash}"));
    assert_eq!(s.store().get_torrent_status(), "");
    s.store().invoke_install(0);
    assert_eq!(s.store().get_install_message(), "Your torrent client is taking it from here.");
    let opened = s.opened.lock().unwrap().clone();
    assert_eq!(opened.len(), 1);
    assert!(
        opened[0].to_string_lossy().starts_with(&format!("magnet:?xt=urn:btih:{hash}&dn=Example%20Image")),
        "{opened:?}"
    );
    // Crumpet Store did not download it, so it is not in its library, and nothing was run.
    assert!(s.saved().shared.library.is_empty());
    assert_eq!(s.saved().settings.warned_sources.iter().filter(|name| *name == "torrent").count(), 1);
}

#[test]
fn a_torrent_file_is_read_and_shown_with_what_is_in_it() {
    let s = start("linux-x64-arch", Shell::Desktop);
    let info = "d5:filesld6:lengthi300e4:pathl4:docs6:READMEeed6:lengthi700e4:pathl9:setup.exeeee4:name6:My App12:piece lengthi16384e6:pieces20:aaaaaaaaaaaaaaaaaaaae";
    let file = s.dirs.cache.join("my app.torrent");
    std::fs::create_dir_all(&s.dirs.cache).unwrap();
    std::fs::write(&file, format!("d8:announce30:udp://tracker.example.org:13374:info{info}e")).unwrap();
    s.store().invoke_search(file.to_string_lossy().as_ref().into());
    assert!(s.store().get_details_open(), "{}", s.store().get_toast());
    assert_eq!(s.store().get_app().name, "My App");
    assert_eq!(s.store().get_app().summary, "A torrent of 2 files, 1000 B in all.");
    assert!(s.store().get_about().contains("docs/README") && s.store().get_about().contains("setup.exe"));
    // Reached through a search result that gave only the file's address, the page
    // keeps what the search said of it: who has it, and where it was found.
    s.click("Back");
    let result = crumpet_fetch::torrent::Torrent {
        hash: "00000000000000000000000000000000000000ab".to_string(),
        name: "My App".to_string(),
        file: file.to_string_lossy().into_owned(),
        seeds: Some(42),
        leech: Some(3),
        site: "Site Example".to_string(),
        ..Default::default()
    };
    crumpet_fetch::torrent::remember(result);
    s.app.open(&s.ui, "torrent:00000000000000000000000000000000000000ab");
    assert_eq!(s.store().get_app().name, "My App");
    assert_eq!(s.store().get_app().popularity, "42 seeders · 3 leechers");
    assert_eq!(s.store().get_app().author, "Site Example");
    // A file that is no torrent says so and opens nothing.
    s.click("Back");
    std::fs::write(&file, "not one").unwrap();
    s.store().invoke_search(file.to_string_lossy().as_ref().into());
    assert!(!s.store().get_details_open());
    assert_eq!(s.store().get_toast(), "Couldn't read that torrent file: That is not a torrent file.");
}

/// A plugin of the person's own is run by a real Python, and what it finds shows in
/// a search beside everything else.
#[cfg(unix)]
#[test]
fn a_search_plugin_the_person_added_finds_torrents() {
    if crumpet_fetch::torrent_search::python().is_none() {
        return;
    }
    let s = start("linux-x64-arch", Shell::Desktop);
    s.store().set_page(3);
    s.store().set_settings_section(1);
    assert_eq!(s.store().get_torrent_plugins().row_count(), 0);
    // A plugin that needs no network: it answers every search with two torrents,
    // one by its magnet link and one by the address of its file.
    let plugin = r#"
from novaprinter import prettyPrinter

class made_up(object):
    url = 'https://made-up.example'
    name = 'Made Up Site'
    supported_categories = {'all': '0', 'software': '1', 'games': '2'}

    def search(self, what, cat='all'):
        if cat != 'software':
            return
        prettyPrinter({'link': 'magnet:?xt=urn:btih:00000000000000000000000000000000000000bb', 'name': 'Harbor Image 5',
                       'size': '700 MB', 'seeds': 120, 'leech': 4, 'engine_url': self.url, 'desc_link': self.url + '/1'})
        prettyPrinter({'link': 'https://made-up.example/harbor.torrent', 'name': 'Harbor Image 4',
                       'size': -1, 'seeds': 3, 'leech': 0, 'engine_url': self.url})
"#;
    let file = s.dirs.cache.join("made_up.py");
    std::fs::create_dir_all(&s.dirs.cache).unwrap();
    std::fs::write(&file, plugin).unwrap();
    s.store().invoke_add_torrent_plugin(file.to_string_lossy().as_ref().into());
    // Not kept until the person has seen where it is from and what it may do.
    assert_eq!(s.store().get_gate(), 1);
    assert_eq!(s.store().get_gate_title(), "Add this search plugin?");
    let shown = s.store().get_gate_text().to_string();
    let fingerprint = crumpet_fetch::torrent_search::fingerprint(plugin);
    assert!(shown.starts_with("made_up, from ") && shown.contains(&format!("SHA-256: {fingerprint}")), "{shown}");
    let reach =
        if crumpet_fetch::torrent_search::shut_in_here() { "shut away from your files" } else { "cannot be shut away" };
    assert!(shown.contains(reach), "{shown}");
    s.store().invoke_gate_cancel();
    assert_eq!(s.store().get_torrent_plugins().row_count(), 0, "turned down, it is not kept");
    s.store().invoke_add_torrent_plugin(file.to_string_lossy().as_ref().into());
    s.store().invoke_gate_answer(true);
    assert_eq!(s.store().get_toast(), "made_up added. Torrents it finds now show when you search.");
    let listed: Vec<String> = s.store().get_torrent_plugins().iter().map(|name| name.to_string()).collect();
    assert_eq!(listed, ["made_up"]);
    assert!(s.has("Remove the plugin made_up"));
    // Something that is no plugin is turned away, and says why.
    std::fs::write(&file, "print('hello')").unwrap();
    s.store().invoke_add_torrent_plugin(file.to_string_lossy().as_ref().into());
    assert!(
        s.store().get_toast().starts_with("Couldn't add that plugin: That is not a search plugin."),
        "{}",
        s.store().get_toast()
    );

    // A search now also asks the plugin.
    s.store().invoke_search("harbor".into());
    let results: Vec<AppCard> = s.store().get_results().iter().collect();
    let found = results.iter().find(|card| card.name == "Harbor Image 5").expect("the plugin's result is listed");
    assert_eq!(found.id, "torrent:00000000000000000000000000000000000000bb");
    assert_eq!((found.source.as_str(), found.author.as_str()), ("Torrents", "Made Up Site"));
    // Another torrent of the same title is one more source on that card, not a card of
    // its own.
    assert!(!results.iter().any(|card| card.name == "Harbor Image 4"));
    // Its page is a torrent's page like any other, offering the other torrent beside it.
    s.app.open(&s.ui, &found.id);
    assert_eq!(s.option_labels(), ["Torrent · any CPU"]);
    assert_eq!(s.store().get_app_sources().row_count(), 2);
    assert_eq!(s.store().get_app().popularity, "120 seeders · 4 leechers");

    // In Family mode it is not asked: nothing says what on its site is for adults.
    s.store().invoke_set_family_mode(true);
    s.store().invoke_search("harbor".into());
    assert!(!s.store().get_results().iter().any(|card| card.source == "Torrents"));
    s.store().invoke_set_family_mode(false);

    // Removed, it is asked no more.
    s.store().invoke_remove_torrent_plugin("made_up".into());
    assert_eq!(s.store().get_torrent_plugins().row_count(), 0);
    s.store().invoke_search("harbor".into());
    assert!(!s.store().get_results().iter().any(|card| card.source == "Torrents"));
}

/// The person's qBittorrent as their torrent client: Settings says whether it
/// answered, a search also shows what its plugins find, and a torrent is handed to
/// it, with its progress on the page.
#[test]
fn qbittorrent_takes_torrents_searches_and_says_how_far_it_is() {
    let s = start("linux-x64-arch", Shell::Desktop);
    s.store().set_page(3);
    s.store().set_settings_section(1);
    assert_eq!(s.store().get_torrent_client(), 0, "Crumpet Store's own client, until another is chosen");
    assert!(s.store().get_torrent_client_built_in());
    // Sharing after a download is off until asked for.
    assert!(!s.store().get_torrent_share());
    s.store().invoke_set_torrent_share(true);
    assert!(s.store().get_torrent_share() && s.saved().settings.torrent_share);
    // A wrong name is told so, in the place it was typed.
    s.store().invoke_connect_qbittorrent(crumpet_fetch::demo::QBITTORRENT.into(), "nobody".into(), "x".into());
    assert!(s.store().get_qbittorrent_status().starts_with("qBittorrent turned the sign-in away."));
    s.store().invoke_connect_qbittorrent(crumpet_fetch::demo::QBITTORRENT.into(), "me".into(), "secret".into());
    assert_eq!(s.store().get_qbittorrent_status(), "Connected to qBittorrent v5.3.0.");
    assert_eq!(s.store().get_torrent_client(), 2);
    assert!(s.store().get_qbittorrent_has_password());
    assert_eq!(s.saved().settings.qbittorrent_name, "me");
    // Connecting again with no password typed keeps the saved one.
    s.store().invoke_connect_qbittorrent(crumpet_fetch::demo::QBITTORRENT.into(), "me".into(), "".into());
    assert_eq!(s.saved().shared.sign_ins.qbittorrent_password, "secret");
    // But it is never handed to another address.
    s.store().invoke_connect_qbittorrent("http://192.168.1.77:8080".into(), "me".into(), "".into());
    assert_eq!(s.saved().shared.sign_ins.qbittorrent_password, "");
    s.store().invoke_connect_qbittorrent(crumpet_fetch::demo::QBITTORRENT.into(), "me".into(), "secret".into());

    // What the plugins installed in it find joins a search, under its site's name.
    s.store().invoke_search("harbor".into());
    let results: Vec<AppCard> = s.store().get_results().iter().collect();
    let found = results.iter().find(|card| card.name == "Harbor Charts 2").expect("found by qBittorrent");
    assert_eq!((found.source.as_str(), found.author.as_str()), ("Torrents", "charts.example"));

    // Pressing Download hands it over, and the page says how far it has got.
    s.app.open(&s.ui, &found.id);
    assert_eq!(s.store().get_torrent_status(), "");
    s.store().invoke_install(0);
    // (The first time, the word on torrents comes first.)
    if s.store().get_gate() != 0 {
        s.store().invoke_gate_answer(true);
    }
    assert_eq!(s.store().get_install_message(), "qBittorrent has it, and is downloading it.");
    assert_eq!(s.store().get_torrent_status(), "qBittorrent is downloading it: 50%");
    assert_eq!(
        s.store().get_torrent_detail(),
        "50.0 MB / 100 MB  ·  1.0 MB/s  ·  Less than a minute left  ·  People connected: 7"
    );
    // When it was published and how many were fetching it come from the search.
    assert_eq!(s.store().get_app().popularity, "31 seeders · 2 leechers");
    assert_eq!(s.store().get_torrent_progress(), 0.5);
    // Back with the device's own torrent app, nothing is asked of qBittorrent.
    s.store().invoke_set_torrent_client(1);
    s.app.open(&s.ui, &found.id);
    assert_eq!(s.store().get_torrent_status(), "");
}

/// The person's own Prowlarr or Jackett: Settings says what answered, a search
/// also shows what the sites set up in it have, and forgetting it stops that.
#[test]
fn prowlarr_or_jackett_is_asked_when_searching() {
    let s = start("linux-x64-arch", Shell::Desktop);
    s.store().set_page(3);
    s.store().set_settings_section(1);
    let names = |s: &Session| -> Vec<String> {
        s.store().invoke_search("harbor".into());
        let results: Vec<AppCard> = s.store().get_results().iter().collect();
        let found = results.iter().filter(|card| card.source == "Torrents");
        found.map(|card| format!("{} ({})", card.name, card.author)).collect()
    };
    assert!(names(&s).is_empty(), "nothing is asked until one is given");

    // A wrong key is told so, and nothing is searched with it.
    s.store().invoke_connect_indexers(crumpet_fetch::demo::PROWLARR.into(), "wrong".into());
    assert!(
        s.store().get_indexers_status().starts_with("Prowlarr turned the key away."),
        "{}",
        s.store().get_indexers_status()
    );
    assert!(!s.store().get_indexers_connected() && names(&s).is_empty());

    s.store().invoke_connect_indexers(crumpet_fetch::demo::PROWLARR.into(), "a-key".into());
    assert_eq!(s.store().get_indexers_status(), "Connected to Prowlarr 1.30.2. A search now also asks it.");
    assert!(s.store().get_indexers_connected() && s.store().get_indexers_has_key());
    assert_eq!(s.saved().settings.indexers_kind, "prowlarr");
    assert_eq!(names(&s), ["Harbor Atlas 3 (Atlas Example)"]);
    let found = s.store().get_results().iter().find(|card| card.name == "Harbor Atlas 3").unwrap();
    s.app.open(&s.ui, &found.id);
    assert_eq!(s.store().get_app().popularity, "58 seeders · 6 leechers");

    // Jackett at another address, with the key typed again.
    s.store().invoke_connect_indexers(crumpet_fetch::demo::JACKETT.into(), "another".into());
    assert_eq!(s.store().get_indexers_status(), "Connected to Jackett. A search now also asks it.");
    assert_eq!(names(&s), ["Harbor Pilot 9 (Pilot Example)"]);

    // Forgotten, the key goes with it and searches ask it no more.
    s.app.leave_search(&s.ui);
    s.store().set_page(3);
    s.store().set_settings_section(1);
    s.click("Forget this Prowlarr or Jackett");
    assert!(!s.saved().shared.sign_ins.indexers_key.is_empty(), "one press only asks");
    s.click("Confirm forgetting this Prowlarr or Jackett");
    let kept = s.saved().settings;
    assert!(
        kept.indexers_address.is_empty() && s.saved().sign_ins.indexers_key.is_empty() && kept.indexers_kind.is_empty()
    );
    assert!(names(&s).is_empty());
}

/// The Internet Archive is searched unless the person switches it off, and each
/// result says whose word its tag is.
#[test]
fn the_internet_archive_is_searched_and_says_whose_word_the_tag_is() {
    let s = start("linux-x64-arch", Shell::Desktop);
    let found = |s: &Session| -> Vec<(String, String)> {
        s.store().invoke_search("harbor almanac".into());
        let results: Vec<AppCard> = s.store().get_results().iter().collect();
        let archive = results.iter().filter(|card| card.author == "Internet Archive");
        archive.map(|card| (card.name.to_string(), card.popularity.to_string())).collect()
    };
    // From the start: what its uploader tagged with a licence, and what its
    // uploader stated no rights for, each said as which it is.
    assert!(s.store().get_archive_search() && s.store().get_archive_unstated());
    assert_eq!(
        found(&s),
        [
            ("Harbor Almanac".to_string(), "Uploader-tagged free to share".to_string()),
            ("Harbor Quest".to_string(), "Uploader stated no rights".to_string())
        ]
    );
    // Its page says which licence, that nobody checked the tag, and how to have it removed.
    let id = s.store().get_results().iter().find(|card| card.name == "Harbor Almanac").unwrap().id;
    let known = crumpet_fetch::torrent::remembered(id.strip_prefix("torrent:").unwrap()).unwrap();
    assert_eq!(
        crumpet_fetch::source::torrent::rights_note(&known),
        "Its uploader tagged it as free to share (CC BY-SA 4.0). Nobody has checked that tag. It is held by the Internet Archive, not by Crumpet Store."
    );
    let silent = s.store().get_results().iter().find(|card| card.name == "Harbor Quest").unwrap().id;
    let silent = crumpet_fetch::torrent::remembered(silent.strip_prefix("torrent:").unwrap()).unwrap();
    assert_eq!(
        crumpet_fetch::source::torrent::rights_note(&silent),
        "Its uploader stated no rights for it: nobody has said it may be shared. It is held by the Internet Archive, not by Crumpet Store."
    );
    // That part can be switched off by itself.
    s.store().invoke_set_archive_search(true, false);
    assert!(s.saved().settings.archive_stated_only && found(&s).len() == 1);
    s.store().invoke_set_archive_search(true, true);
    // In family mode it is not asked at all: it does not say what is for adults.
    s.store().invoke_set_family_mode(true);
    assert!(s.saved().settings.family_mode && found(&s).is_empty());
    s.store().invoke_set_family_mode(false);
    // (Switching it off again is asked about first.)
    if s.store().get_gate() != 0 {
        s.store().invoke_gate_answer(true);
    }
    assert!(!s.saved().settings.family_mode);
    assert_eq!(found(&s).len(), 2);
    // Switched off, nothing is asked of it.
    s.store().invoke_set_archive_search(false, true);
    assert!(s.saved().settings.archive_off && found(&s).is_empty());
}

/// After a torrent has downloaded, a file in it that the store can install is
/// offered on its page: installed from where it lies, and only after a question
/// that is asked every time.
#[cfg(unix)]
#[test]
fn a_program_a_torrent_brought_is_installed_only_when_asked_and_confirmed() {
    let s = start("linux-x64-arch", Shell::Desktop);
    let hash = "00000000000000000000000000000000000000c7";
    let id = format!("torrent:{hash}");
    // What the pretend client will say it brought: two real files in the downloads folder.
    let folder = s.dirs.downloads.join("Tool pack");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("Tool-2.0-x86_64.AppImage"), b"\x7fELF pretend").unwrap();
    std::fs::write(folder.join("readme.txt"), b"hello").unwrap();
    let files = [("Tool-2.0-x86_64.AppImage".to_string(), 12u64), ("readme.txt".to_string(), 5u64)];
    crumpet_fetch::demo::pretend_arrival(&id, &folder.to_string_lossy(), &files);

    s.store().invoke_search(format!("magnet:?xt=urn:btih:{hash}&dn=Tool%20pack").into());
    assert_eq!(s.option_labels(), ["Torrent · any CPU"], "before it is downloaded, only the torrent");
    s.store().invoke_install(0);
    if s.store().get_gate() != 0 {
        s.store().invoke_gate_answer(true);
    }
    // All here: the page now also offers the program, first, and names it.
    assert_eq!(s.option_labels(), ["AppImage · x86_64", "Torrent · any CPU"]);
    assert!(s.saved().shared.library.is_empty(), "nothing is installed by the download itself");
    // Installing asks first, every time; "Cancel" installs nothing.
    s.store().invoke_install(0);
    assert_eq!(s.store().get_gate_title(), "Install a program from a torrent?");
    assert!(s.store().get_gate_text().starts_with("Tool-2.0-x86_64.AppImage came from a torrent."));
    s.store().invoke_gate_answer(false);
    assert!(s.saved().shared.library.is_empty());
    s.store().invoke_install(0);
    assert_eq!(s.store().get_gate_title(), "Install a program from a torrent?", "asked again, not remembered");
    s.store().invoke_gate_answer(true);
    assert_eq!(s.store().get_install_state(), 2, "{}", s.store().get_install_message());
    let placed = s.dirs.applications.join("Tool-2.0-x86_64.AppImage");
    assert!(placed.is_file(), "{}", s.store().get_install_message());
    assert_eq!(s.saved().shared.library.len(), 1);
    assert!(folder.join("Tool-2.0-x86_64.AppImage").is_file(), "the downloaded copy stays where it was");
}

/// The PIN, asked after another question, is good for that one install: the
/// answers before it are not asked again, and none of them carries over to another
/// app when the person steps back.
#[cfg(unix)]
#[test]
fn the_pin_and_the_answers_before_it_are_spent_on_one_install() {
    let s = start("linux-x64-arch", Shell::Desktop);
    let enter = |pin: &str| s.store().invoke_gate_pin(pin.into());
    s.store().invoke_set_pin();
    enter("2580");
    enter("2580");
    s.store().invoke_set_pin_for_installs(true);
    let hash = "00000000000000000000000000000000000000c8";
    let id = format!("torrent:{hash}");
    let folder = s.dirs.downloads.join("Tool pack");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("Tool-2.0-x86_64.AppImage"), b"\x7fELF pretend").unwrap();
    let files = [("Tool-2.0-x86_64.AppImage".to_string(), 12u64)];
    crumpet_fetch::demo::pretend_arrival(&id, &folder.to_string_lossy(), &files);
    s.store().invoke_search(format!("magnet:?xt=urn:btih:{hash}&dn=Tool%20pack").into());
    s.store().invoke_install(0);
    while s.store().get_gate() == 1 {
        s.store().invoke_gate_answer(true);
    }
    if s.store().get_gate() == 2 {
        enter("2580");
    }
    assert_eq!(s.option_labels(), ["AppImage · x86_64", "Torrent · any CPU"]);

    // Yes to the torrent's question, then the PIN, then stepping back.
    s.store().invoke_install(0);
    assert_eq!(s.store().get_gate_title(), "Install a program from a torrent?");
    s.store().invoke_gate_answer(true);
    assert_eq!(s.store().get_gate(), 2, "then the PIN");
    s.store().invoke_gate_cancel();
    assert!(s.saved().shared.library.is_empty());
    // Another app is not let through by what was said for this one.
    s.app.open(&s.ui, "github:lumen-labs/lumen");
    s.store().invoke_install(0);
    while s.store().get_gate() == 1 {
        s.store().invoke_gate_answer(true);
    }
    assert_eq!(s.store().get_gate(), 2, "the PIN is asked for this one too");
    s.store().invoke_gate_cancel();
    assert!(s.saved().shared.library.is_empty());

    // Both answered: the torrent's question is not asked a second time after the PIN.
    s.store().invoke_open(id.clone().into());
    s.store().invoke_install(0);
    assert_eq!(s.store().get_gate_title(), "Install a program from a torrent?");
    s.store().invoke_gate_answer(true);
    assert_eq!(s.store().get_gate(), 2);
    enter("2580");
    assert_eq!(s.store().get_gate(), 0, "nothing more to ask: {}", s.store().get_gate_title());
    assert!(s.dirs.applications.join("Tool-2.0-x86_64.AppImage").is_file(), "{}", s.store().get_install_message());
    assert_eq!(s.saved().shared.library.len(), 1);
}

/// A torrent started from a project's page: once it is here, that page leads to
/// the torrent's own, where what it brought can be installed.
#[cfg(unix)]
#[test]
fn a_torrent_from_a_projects_page_leads_to_installing_what_it_brought() {
    let s = start("linux-x64-arch", Shell::Desktop);
    let id = "github:mapstack/mapstack";
    let folder = s.dirs.downloads.join("Mapstack");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("Mapstack-5.0.0-x86_64.AppImage"), b"\x7fELF pretend").unwrap();
    let files = [("Mapstack-5.0.0-x86_64.AppImage".to_string(), 12u64)];
    crumpet_fetch::demo::pretend_arrival(id, &folder.to_string_lossy(), &files);

    s.app.open(&s.ui, id);
    assert_eq!(s.option_labels(), ["Torrent · x86_64"]);
    assert_eq!(s.store().get_torrent_offer(), "");
    s.store().invoke_install(0);
    if s.store().get_gate() != 0 {
        s.store().invoke_gate_answer(true);
    }
    assert!(
        s.store().get_torrent_status().starts_with("Downloaded to "),
        "{} / {}",
        s.store().get_torrent_status(),
        s.store().get_install_message()
    );
    let offer = s.store().get_torrent_offer().to_string();
    assert!(offer.starts_with("torrent:") && offer.len() == 48, "{offer}");
    assert!(s.saved().shared.library.is_empty(), "nothing is installed by the download itself");
    // Its own page offers the program, behind the question asked every time.
    s.store().invoke_open(offer.into());
    assert_eq!(s.option_labels(), ["AppImage · x86_64", "Torrent · any CPU"]);
    s.store().invoke_install(0);
    assert_eq!(s.store().get_gate_title(), "Install a program from a torrent?");
    s.store().invoke_gate_answer(true);
    assert!(
        s.dirs.applications.join("Mapstack-5.0.0-x86_64.AppImage").is_file(),
        "{}",
        s.store().get_install_message()
    );
    // Another page's download offers nothing of this one's.
    s.app.open(&s.ui, "github:skyline-tv/atlas");
    assert_eq!(s.store().get_torrent_offer(), "");
}

#[test]
fn a_misspelt_search_says_which_name_it_used_instead() {
    let s = start("linux-x64-arch", Shell::Desktop);
    s.store().invoke_search("kestral".into());
    assert!(s.store().get_results().iter().any(|card| card.id == "github:kestrel-sh/kestrel"));
    let note = s.store().get_search_note().to_string();
    assert!(note.starts_with("Nothing was found for “kestral”. ") && note.contains("for “Kestrel” instead."), "{note}");
    // Spelt right, nothing of the kind is said.
    s.store().invoke_search("kestrel".into());
    assert!(!s.store().get_search_note().contains("instead"), "{}", s.store().get_search_note());
}

#[test]
fn the_search_page_offers_every_kind_of_app_to_browse() {
    for shell in [Shell::Desktop, Shell::Mobile] {
        let s = start("linux-x64-arch", shell);
        s.store().set_page(1);
        let kinds: Vec<String> = s.store().get_tv_categories().iter().map(|kind| kind.name.to_string()).collect();
        assert!(kinds.contains(&"Games".to_string()) && kinds.contains(&"Utilities".to_string()), "{kinds:?}");
        // (One near the start of the row: the test only sees what is in view.)
        s.click("Browse Games");
        // The category has the page to itself, as a search's results would.
        assert_eq!(s.store().get_page(), 1);
        // A kind the made-up catalog has something of: the chips give way to it.
        s.store().invoke_open("category:Utilities".into());
        assert!(s.store().get_results().row_count() > 0, "{shell:?}");
        assert!(!s.has("Browse Games"), "{shell:?}: the chips give way to what was found");
    }
}

#[test]
fn results_can_be_sorted_narrowed_to_what_is_free_and_one_source_browsed_alone() {
    let s = start("linux-x64-arch", Shell::Desktop);
    s.store().invoke_search("kestrel".into());
    let names = |s: &Session| s.store().get_results().iter().map(|card| card.id.to_string()).collect::<Vec<_>>();
    let best = names(&s);
    assert!(best.len() >= 2 && s.store().get_results_found() as usize >= best.len(), "{best:?}");
    assert_eq!((s.store().get_result_order(), s.store().get_free_only()), (0, false));
    // Another order is the same results in another order, and "Best match" puts them back.
    s.click("Most popular");
    assert_eq!(s.store().get_result_order(), 1);
    let mut popular = names(&s);
    popular.sort();
    let mut same = best.clone();
    same.sort();
    assert_eq!(popular, same);
    s.click("Best match");
    assert_eq!(names(&s), best);
    // Everything in the demo is free: "Free only" leaves it all.
    s.click("Free only");
    assert!(s.store().get_free_only());
    assert_eq!(names(&s).len(), best.len());
    s.click("Free only");

    // One source by itself: what it puts forward, and then only what it has for a search.
    let sources: Vec<_> = s.store().get_browse_sources().iter().map(|source| source.id.to_string()).collect();
    assert!(sources.contains(&"aur".to_string()) && sources.contains(&"github".to_string()), "{sources:?}");
    s.store().invoke_browse_source("aur".into());
    assert_eq!(s.store().get_pinned_source(), "AUR");
    assert!(s.store().get_search_note().contains("AUR"), "{}", s.store().get_search_note());
    assert_eq!(s.store().get_browse_sources().row_data(0).unwrap().id, "aur", "the one being browsed leads");
    s.store().invoke_search("kestrel".into());
    let only = names(&s);
    assert!(!only.is_empty() && only.iter().all(|id| id.starts_with("aur:")), "{only:?}");
    // Letting go of it, a search is of every source again.
    s.store().invoke_browse_source("".into());
    assert_eq!(s.store().get_pinned_source(), "");
    s.store().invoke_search("kestrel".into());
    assert_eq!(names(&s), best);
}

/// The note above a search counts the tiles under it: an app found in two sources is
/// one tile, and one app.
#[test]
fn a_searchs_count_is_the_number_of_tiles() {
    let s = start("linux-x64-arch", Shell::Desktop);
    let mut grouped = false;
    for query in ["player", "editor", "harbor", "backup"] {
        s.app.search(&s.ui, query);
        let note = s.store().get_search_note().to_string();
        let said: usize = note.split_whitespace().next().and_then(|n| n.parse().ok()).unwrap_or(0);
        let tiles = s.store().get_results().row_count();
        assert_eq!(said, tiles, "{query}: {note}");
        grouped |= s.store().get_results().iter().any(|card| card.more_sources > 0);
    }
    assert!(grouped, "one of these searches finds an app in two sources");
}

/// What a search found can be narrowed to one kind of app, and back to all of them.
#[test]
fn search_results_are_narrowed_by_kind() {
    let s = start("linux-x64-arch", Shell::Desktop);
    let shown = |s: &Session| -> Vec<String> { s.store().get_results().iter().map(|a| a.id.to_string()).collect() };
    // The made-up Flathub files Reel under video, and Quillpad and Sundial under office.
    s.app.search(&s.ui, "your");
    let kinds: Vec<(String, i32)> = s.store().get_result_kinds().iter().map(|k| (k.id.to_string(), k.count)).collect();
    let keys: Vec<&str> = kinds.iter().map(|(key, _)| key.as_str()).collect();
    let at = |key: &str| keys.iter().position(|k| *k == key).unwrap_or_else(|| panic!("{key} in {kinds:?}"));
    assert!(at("video") < at("office"), "in the store's order of kinds: {kinds:?}");
    assert!(!s.labelled("All kinds").is_empty(), "shown as chips");
    let all = shown(&s);
    s.store().invoke_filter_kind("office".into());
    assert_eq!(s.store().get_kind_filter(), "office");
    let office = shown(&s);
    assert_eq!(office.len() as i32, kinds[at("office")].1, "as many as the chip says");
    assert!(office.len() < all.len());
    for id in ["flathub:io.quillpad.Quillpad", "flathub:org.sundial.Sundial"] {
        assert!(office.iter().any(|shown| shown == id), "{id} in {office:?}");
    }
    assert!(!office.iter().any(|shown| shown == "flathub:org.reelstudio.Reel"));
    s.store().invoke_filter_kind("".into());
    assert_eq!(shown(&s), all, "every kind again");
    // A new search starts with every kind.
    s.store().invoke_filter_kind("video".into());
    s.app.search(&s.ui, "your");
    assert_eq!(s.store().get_kind_filter(), "");
}

/// On a TV the kinds are tiles in the row that sorts and narrows, pressed like any other.
#[test]
fn a_tv_narrows_search_results_by_kind_with_tiles() {
    let s = start("linux-tv", Shell::Tv);
    s.app.search(&s.ui, "your");
    let narrow = |s: &Session| -> Vec<String> {
        let rows = s.store().get_tv_rows();
        let row = rows.iter().find(|row| row.title == "Sort and narrow").expect("the row");
        row.apps.iter().map(|card| card.id.to_string()).collect()
    };
    let tiles = narrow(&s);
    assert!(tiles.iter().any(|id| id == "kind:") && tiles.iter().any(|id| id == "kind:office"), "{tiles:?}");
    s.store().invoke_open("kind:office".into());
    assert_eq!(s.store().get_kind_filter(), "office");
    let results: Vec<String> = s.store().get_results().iter().map(|a| a.id.to_string()).collect();
    assert!(results.iter().any(|id| id == "flathub:io.quillpad.Quillpad"));
    assert!(!results.iter().any(|id| id == "flathub:org.reelstudio.Reel"), "{results:?}");
    s.store().invoke_open("kind:".into());
    assert_eq!(s.store().get_kind_filter(), "");
}

/// Flathub's website's Install button gives a `.flatpakref` (or an `appstream://` link):
/// handed to Crumpet Store, it opens that app's page here, where it is installed as usual.
#[test]
fn flathubs_install_links_open_the_apps_page() {
    let s = start("linux-x64-arch", Shell::Desktop);
    let file = s.dirs.downloads.join("io.quillpad.Quillpad.flatpakref");
    std::fs::create_dir_all(&s.dirs.downloads).unwrap();
    std::fs::write(
        &file,
        "[Flatpak Ref]\nName=io.quillpad.Quillpad\nBranch=stable\nIsRuntime=false\nUrl=https://dl.flathub.org/repo/\n",
    )
    .unwrap();
    s.app.search(&s.ui, file.to_string_lossy().as_ref());
    assert_eq!(s.store().get_app().id, "flathub:io.quillpad.Quillpad");
    assert!(s.store().get_details_open());
    // As the desktop hands it over: an address, with what is not plain letters encoded.
    let spaced = s.dirs.downloads.join("io.quillpad.Quillpad (1).flatpakref");
    std::fs::copy(&file, &spaced).unwrap();
    s.store().invoke_close_details();
    let address =
        format!("file://{}", spaced.to_string_lossy().replace(' ', "%20").replace('(', "%28").replace(')', "%29"));
    s.app.search(&s.ui, &address);
    assert!(s.store().get_details_open(), "{}", s.store().get_toast());
    assert_eq!(s.store().get_app().id, "flathub:io.quillpad.Quillpad");
    s.app.search(&s.ui, "appstream://org.sundial.Sundial");
    assert_eq!(s.store().get_app().id, "flathub:org.sundial.Sundial");
    // A file for another repository is not taken as Flathub's.
    let other = s.dirs.downloads.join("other.flatpakref");
    std::fs::write(&other, "[Flatpak Ref]\nName=io.quillpad.Quillpad\nUrl=https://example.org/repo/\n").unwrap();
    s.app.search(&s.ui, other.to_string_lossy().as_ref());
    assert_eq!(s.store().get_toast(), "That file is not one of Flathub's apps.");
}

#[test]
fn each_result_says_why_it_was_found_in_every_layout() {
    for (preset, shell) in
        [("linux-x64-debian", Shell::Desktop), ("android-arm64", Shell::Mobile), ("linux-tv", Shell::Tv)]
    {
        let s = start(preset, shell);
        s.store().set_query("music".into());
        s.app.search(&s.ui, "music");
        let why = |id: &str| {
            let card = s.store().get_results().iter().find(|c| c.id == id);
            let card = card.unwrap_or_else(|| panic!("{id} among the results on {preset}"));
            format!("{}: {}", card.matched, card.matched_what)
        };
        assert_eq!(why("web:music.youtube.com"), "Name: YouTube Music", "{preset}");
        assert_eq!(why("web:spotify.com"), "Tag: Music", "{preset}: its kind, though its name says nothing");
        assert_eq!(why("web:twitch.tv"), "Description: music", "{preset}");
        // Seen, not only in the model: the first result is on screen and says why.
        // [A TV's rows of results are not found by label in a test window; seen there in
        // a trial run.]
        if shell != Shell::Tv {
            let found = s.labelled("YouTube Music");
            let said = found.iter().filter_map(|e| e.accessible_description()).collect::<Vec<_>>();
            assert!(said.iter().any(|d| d.starts_with("Name: YouTube Music.")), "{preset}: {said:?}");
        }
        if shell == Shell::Desktop {
            assert!(s.has("Results for “music”"), "{preset}");
        }

        // Nothing is said of the same apps away from a search.
        let home = s.store().get_sections();
        assert!(home.iter().all(|row| row.apps.iter().all(|card| card.matched.is_empty())), "{preset}");
    }

    // An app put first because it is the way to use the service named says so.
    let s = start("linux-x64-arch", Shell::Desktop);
    s.app.search(&s.ui, "roblox");
    let all: Vec<String> =
        s.store().get_results().iter().map(|c| format!("{}={}: {}", c.id, c.matched, c.matched_what)).collect();
    assert_eq!(all.first().map(String::as_str), Some("flathub:org.vinegarhq.Sober=Family: Roblox"), "{all:?}");
}
