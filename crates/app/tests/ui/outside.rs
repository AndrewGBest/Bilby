//! Apps on the device that the store did not install: their updates.

use super::*;
use crumpet_fetch_install::os::FakeHost;

/// The made-up machine of `preset`, kept so the test can read what was run on it.
fn machine(preset: &str, change: impl FnOnce(FakeHost) -> FakeHost) -> Arc<FakeHost> {
    Arc::new(change(crumpet_fetch_install::os::demo_host(&Platform::preset(preset).unwrap())))
}

fn start_there(preset: &str, shell: Shell, host: &Arc<FakeHost>) -> Session {
    let s = start_on(preset, shell, Some(r#"{"settings":{"welcomed":true}}"#), Some(host.clone()));
    looked(&s);
    s
}

/// What is on the device and what is waiting for it have both been looked up. (The
/// real app redraws its lists a moment after the look for updates, on a timer that
/// does not run here.)
fn looked(s: &Session) {
    s.app.scan_installed(&s.ui);
    s.app.check_system(&s.ui, false);
    s.app.refresh(&s.ui);
}

fn also_installed(s: &Session) -> Vec<(String, bool, String)> {
    s.store().get_also_installed().iter().map(|c| (c.id.to_string(), c.has_update, c.summary.to_string())).collect()
}

#[test]
fn an_app_the_system_installed_is_updated_by_itself_from_the_library() {
    // apt has a newer harbor waiting, among the system's other updates.
    let host = machine("linux-x64-debian", |host| host);
    let s = start_there("linux-x64-debian", Shell::Desktop, &host);
    let listed = also_installed(&s);
    assert_eq!(
        listed[0],
        ("apt:harbor".to_string(), true, "5.0.3+ds1-2ubuntu1 → 5.3.1+ds1-1".to_string()),
        "first in the list, with what changes: {listed:?}"
    );

    // Its row has the button; apt is asked for that one package, behind the password.
    s.store().set_page(2);
    s.activate("Update harbor");
    assert_eq!(
        *host.streamed.lock().unwrap(),
        ["pkexec env DEBIAN_FRONTEND=noninteractive apt-get -y -o Dpkg::Options::=--force-confold install --only-upgrade harbor"]
    );
    assert_eq!(s.store().get_toast(), "harbor updated");
    assert!(!s.store().get_details_open(), "the Library stays where it was");
    assert!(also_installed(&s).iter().all(|(_, waiting, _)| !waiting), "and nothing is waiting for it now");
    assert!(!s.has("Update harbor"));
    assert!(s.store().get_system_log().contains("Updating through apt"));
}

#[test]
fn its_page_offers_the_update_and_says_when_it_did_not_go_in() {
    // The password prompt is closed: nothing changes, and that is said.
    let host = machine("linux-x64-debian", |host| FakeHost { install_code: 126, ..host });
    let s = start_there("linux-x64-debian", Shell::Desktop, &host);
    s.app.open(&s.ui, "apt:harbor");
    assert!(s.store().get_outside_update());
    assert_eq!(s.store().get_outside_change(), "5.0.3+ds1-2ubuntu1 → 5.3.1+ds1-1");
    s.click("Manage");
    assert!(s.has("Update available  ·  5.0.3+ds1-2ubuntu1 → 5.3.1+ds1-1"));
    s.click("Update harbor");
    assert_eq!(host.streamed.lock().unwrap().len(), 1);
    let said = s.store().get_toast().to_string();
    assert!(said.starts_with("harbor was not updated.") && said.contains("password prompt was closed"), "{said}");
    assert!(s.store().get_toast_is_error());

    // An app that is not on the device, or has nothing waiting, has no such offer.
    s.app.open(&s.ui, "github:lumen-labs/lumen");
    assert!(!s.store().get_outside_update());
}

#[test]
fn where_packages_only_move_together_the_whole_system_is_offered() {
    // pacman: bringing one package forward alone can break it or what uses it.
    let host = machine("linux-x64-arch", |host| host);
    let s = start_there("linux-x64-arch", Shell::Desktop, &host);
    let harbor = also_installed(&s).into_iter().find(|(id, _, _)| id == "pacman:harbor").unwrap();
    assert_eq!((harbor.1, harbor.2.as_str()), (true, "5.2.0-1 → 5.3.1-1"));
    s.store().set_page(2);
    s.activate("Update harbor");
    assert!(host.streamed.lock().unwrap().is_empty(), "nothing is run before the person agrees");
    assert_eq!(s.store().get_gate_title(), "Update the whole system?");
    assert!(s.store().get_gate_text().contains("harbor is updated together with everything else pacman looks after"));

    // "Later" changes nothing; "Update everything" is the system's own update.
    s.store().invoke_gate_answer(false);
    assert!(host.streamed.lock().unwrap().is_empty());
    s.activate("Update harbor");
    s.store().invoke_gate_answer(true);
    assert_eq!(host.streamed.lock().unwrap()[0], "pkexec pacman -Syu --noconfirm");
    assert!(also_installed(&s).iter().all(|(_, waiting, _)| !waiting));
}

#[test]
fn a_flatpak_from_somewhere_else_is_updated_from_its_page_on_a_tv() {
    let listing = "Looking for updates…\n\n 1.\t   \tio.quillpad.Quillpad\tstable\tu\tflathub\t< 2.1 MB\n\nProceed with these changes to the user installation? [Y/n]: n\n";
    let host = machine("linux-tv", |host| host.program("flatpak").command("flatpak update --user", 1, listing));
    let s = start_on("linux-tv", Shell::Tv, Some(r#"{"settings":{"welcomed":true}}"#), Some(host.clone()));
    let flatpak = s.dirs.flatpak_roots[0].join("app/io.quillpad.Quillpad/current/active/export/share/applications");
    std::fs::create_dir_all(&flatpak).unwrap();
    std::fs::write(flatpak.join("io.quillpad.Quillpad.desktop"), "[Desktop Entry]\nName=Quillpad\n").unwrap();
    looked(&s);

    // The Library's row of updates has it, whoever installed it.
    let rows: Vec<(String, Vec<String>)> = s
        .store()
        .get_tv_library_rows()
        .iter()
        .map(|row| (row.title.to_string(), row.apps.iter().map(|c| c.name.to_string()).collect()))
        .collect();
    let waiting = rows.iter().find(|(title, _)| title == "Updates available").expect("a row of updates");
    assert!(waiting.1.contains(&"Quillpad".to_string()), "{rows:?}");
    let also = rows.iter().find(|(title, _)| title == "Installed").map(|(_, apps)| apps.clone());
    assert!(!also.unwrap_or_default().contains(&"Quillpad".to_string()), "and is listed once");

    // On its page the first button is Update, and Flatpak is asked for that app alone.
    s.app.open(&s.ui, "flathub:io.quillpad.Quillpad");
    assert!(s.store().get_outside_update());
    assert!(s.has("Update"), "the main button");
    s.press(Key::Return);
    assert_eq!(*host.streamed.lock().unwrap(), ["flatpak update -y --noninteractive io.quillpad.Quillpad"]);
    assert_eq!(s.store().get_toast(), "Quillpad updated");
    assert!(!s.store().get_outside_update(), "the page no longer offers it");
}

#[test]
fn an_app_in_the_store_s_own_library_is_not_updated_this_way() {
    // The store installed harbor itself: its own look for updates is what counts.
    let host = machine("linux-x64-debian", |host| host);
    let seed = r#"{"settings":{"welcomed":true},"library":[{"id":"apt:harbor","name":"harbor","version":"5.0.3+ds1-2ubuntu1"}]}"#;
    let s = start_on("linux-x64-debian", Shell::Desktop, Some(seed), Some(host.clone()));
    looked(&s);
    assert!(also_installed(&s).iter().all(|(id, _, _)| id != "apt:harbor"));
    s.app.open(&s.ui, "apt:harbor");
    assert!(!s.store().get_outside_update());
}

#[test]
fn a_tv_offers_to_update_everything_when_the_updates_are_not_the_store_s_own() {
    // Two Flatpaks from somewhere else and a system package have updates, and the store's library is empty.
    let listing = "Looking for updates…\n\n 1.\t   \tio.quillpad.Quillpad\tstable\tu\tflathub\t< 2.1 MB\n 2.\t   \torg.tidepool.Tide\tstable\tu\tflathub\t< 9.0 MB\n\nProceed with these changes to the user installation? [Y/n]: n\n";
    let host = machine("linux-tv", |host| host.program("flatpak").command("flatpak update --user", 1, listing));
    let s = start_on("linux-tv", Shell::Tv, Some(r#"{"settings":{"welcomed":true}}"#), Some(host.clone()));
    for (id, name) in [("io.quillpad.Quillpad", "Quillpad"), ("org.tidepool.Tide", "Tide")] {
        let entries = s.dirs.flatpak_roots[0].join(format!("app/{id}/current/active/export/share/applications"));
        std::fs::create_dir_all(&entries).unwrap();
        std::fs::write(entries.join(format!("{id}.desktop")), format!("[Desktop Entry]\nName={name}\n")).unwrap();
    }
    looked(&s);
    assert_eq!(s.store().get_updates_count(), 0, "none of them is the store's own");
    let row: Vec<String> = s
        .store()
        .get_tv_library_rows()
        .iter()
        .filter(|row| row.title == "Updates available")
        .flat_map(|row| row.apps.iter().map(|c| c.name.to_string()).collect::<Vec<_>>())
        .collect();
    assert_eq!(row, ["Quillpad", "Tide", "harbor"], "the system's own package manager has one too");
    assert_eq!(s.store().get_updates_waiting(), 3);

    // The Library says how many, and has the button though the store installed nothing.
    s.store().set_page(2);
    assert!(s.has("Library  ·  3 updates"));
    assert!(s.has("Update all"));
    s.click("Update all");
    let ran = host.streamed.lock().unwrap().clone();
    assert!(ran.iter().any(|command| command.starts_with("flatpak update")), "Flatpak is asked: {ran:?}");
    assert_eq!(s.store().get_updates_waiting(), 0, "and nothing is waiting afterwards");
    assert!(!s.has("Update all"));
}

#[test]
fn a_desktop_and_a_phone_offer_to_update_everything_too() {
    // Two Flatpaks from somewhere else and a system package have updates, and the
    // store's library is empty.
    let listing = "Looking for updates…\n\n 1.\t   \tio.quillpad.Quillpad\tstable\tu\tflathub\t< 2.1 MB\n 2.\t   \torg.tidepool.Tide\tstable\tu\tflathub\t< 9.0 MB\n\nProceed with these changes to the user installation? [Y/n]: n\n";
    for shell in [Shell::Desktop, Shell::Mobile] {
        let host =
            machine("linux-x64-debian", |host| host.program("flatpak").command("flatpak update --user", 1, listing));
        let s = start_on("linux-x64-debian", shell, Some(r#"{"settings":{"welcomed":true}}"#), Some(host.clone()));
        for (id, name) in [("io.quillpad.Quillpad", "Quillpad"), ("org.tidepool.Tide", "Tide")] {
            let entries = s.dirs.flatpak_roots[0].join(format!("app/{id}/current/active/export/share/applications"));
            std::fs::create_dir_all(&entries).unwrap();
            std::fs::write(entries.join(format!("{id}.desktop")), format!("[Desktop Entry]\nName={name}\n")).unwrap();
        }
        looked(&s);
        s.store().set_page(2);
        assert!(s.has("3 updates available"), "counted whoever installed them");
        s.click("Update all");
        let ran = host.streamed.lock().unwrap().clone();
        assert!(ran.iter().any(|command| command.starts_with("flatpak update")), "Flatpak is asked: {ran:?}");
        assert!(ran.iter().any(|command| command.contains("apt-get")), "and so is apt: {ran:?}");
        assert_eq!(s.store().get_updates_waiting(), 0, "and nothing is waiting afterwards");
        assert!(!s.has("Update all"));
    }
}

#[test]
fn the_page_of_an_app_installed_another_way_opens_it() {
    // Kestrel is here as a Flatpak. Its page from GitHub says so on its tile, and
    // offers to open what is installed, not to install it a second time.
    let host = machine("linux-x64-debian", |host| host);
    let s = start_on("linux-x64-debian", Shell::Desktop, Some(r#"{"settings":{"welcomed":true}}"#), Some(host));
    let entries = s.dirs.flatpak_roots[0].join("app/sh.kestrel.Kestrel/current/active/export/share/applications");
    std::fs::create_dir_all(&entries).unwrap();
    std::fs::write(entries.join("sh.kestrel.Kestrel.desktop"), "[Desktop Entry]\nName=Kestrel\n").unwrap();
    looked(&s);
    s.app.open(&s.ui, "github:kestrel-sh/kestrel");
    assert!(s.store().get_can_open());
    s.click("Open");
    let ran = s.web_opened.lock().unwrap().clone();
    assert!(ran.iter().any(|(_, args)| args == "run sh.kestrel.Kestrel"), "{ran:?}");

    // An app that is not here in any form is still offered to install.
    s.app.open(&s.ui, "github:lumen-labs/lumen");
    assert!(!s.store().get_can_open());
}

#[test]
fn the_library_is_one_list_and_shows_a_system_update_going() {
    let host = machine("linux-x64-debian", |host| host);
    let seed = r#"{"settings":{"welcomed":true},"library":[{"id":"github:kestrel-sh/kestrel","name":"Kestrel","version":"1.0.0"}]}"#;
    let s = start_on("linux-x64-debian", Shell::Desktop, Some(seed), Some(host));
    looked(&s);
    s.store().set_page(2);
    // The store's own app and what apt installed are rows of the one list, the app
    // with an update waiting first.
    let rows: Vec<(String, bool)> =
        s.store().get_everything().iter().map(|row| (row.card.id.to_string(), row.outside)).collect();
    assert_eq!(rows[0], ("apt:harbor".to_string(), true), "{rows:?}");
    assert!(rows.contains(&("github:kestrel-sh/kestrel".to_string(), false)), "{rows:?}");
    assert!(s.has("Kestrel") && s.has("harbor") && !s.has("Also installed here"));

    // While the system's tools are at work, how far they have got is on this page.
    s.store().set_system_state(4);
    s.store().set_system_progress(0.4);
    s.store().set_system_step("harbor".into());
    assert!(s.has("40%  ·  harbor"));
}

/// An Arch machine with one package from the AUR on it, which builds whatever it is
/// asked to: every command a build runs is answered, and the ones that change the
/// machine are kept, in order.
struct ArchBox {
    inner: FakeHost,
    /// What `pacman -Qm` says: the AUR's packages here, and their versions.
    foreign: Mutex<String>,
    changed: Mutex<Vec<String>>,
}

impl crumpet_fetch_install::os::Host for ArchBox {
    fn read(&self, path: &str) -> Option<String> {
        self.inner.read(path)
    }
    fn exists(&self, path: &str) -> bool {
        self.inner.exists(path)
    }
    fn modified(&self, path: &str) -> Option<u64> {
        self.inner.modified(path)
    }
    fn env(&self, name: &str) -> Option<String> {
        self.inner.env(name)
    }
    fn has(&self, program: &str) -> bool {
        self.inner.has(program)
    }
    fn run(&self, program: &str, args: &[&str]) -> crumpet_fetch::Result<crumpet_fetch_install::os::Output> {
        let said =
            |code: i32, stdout: String| Ok(crumpet_fetch_install::os::Output { code, stdout, stderr: String::new() });
        match (program, args) {
            ("pacman", ["-Qm"]) => said(0, self.foreign.lock().unwrap().clone()),
            // Nothing is missing for the build.
            ("pacman", ["-T", ..]) => said(0, String::new()),
            // The old one is older than anything; what was just built is the newest.
            ("vercmp", [have, _]) => said(0, if have.starts_with("0.") { "-1" } else { "1" }.to_string()),
            ("tar", _) => said(0, String::new()),
            ("env", [.., "--packagelist"]) => said(0, format!("{}/lumen-bin-9.9-1-x86_64.pkg.tar.zst\n", args[1])),
            _ => self.inner.run(program, args),
        }
    }
    fn stream(&self, program: &str, args: &[&str], line: &mut dyn FnMut(&str)) -> crumpet_fetch::Result<i32> {
        let whole = std::iter::once(program).chain(args.iter().copied()).collect::<Vec<_>>().join(" ");
        line("==> Making package: lumen-bin");
        // Once pacman has installed what was built, that is the version here.
        if whole.contains("pacman -U") {
            *self.foreign.lock().unwrap() = "lumen-bin 9.9-1\n".to_string();
        }
        self.changed.lock().unwrap().push(whole);
        Ok(0)
    }
}

#[test]
fn a_package_from_the_aur_is_updated_from_the_library_with_no_terminal() {
    let host = Arc::new(ArchBox {
        inner: crumpet_fetch_install::os::demo_host(&Platform::preset("linux-x64-arch").unwrap()),
        foreign: Mutex::new("lumen-bin 0.1.0-1\n".to_string()),
        changed: Mutex::default(),
    });
    let s = start_on("linux-x64-arch", Shell::Desktop, Some(r#"{"settings":{"welcomed":true}}"#), Some(host.clone()));
    looked(&s);
    // It is in the Library with the others, and says an update is waiting.
    let listed = also_installed(&s);
    let (id, waiting, change) = listed.iter().find(|(id, _, _)| id == "aur:lumen-bin").expect("in the Library").clone();
    assert!(waiting && change.starts_with("0.1.0-1 → "), "{change}");
    let before = s.store().get_updates_waiting();

    // Its page says it is installed, and how it would be built.
    s.app.open(&s.ui, &id);
    assert_eq!(s.store().get_installed_version(), "0.1.0-1");
    assert!(s.store().get_outside_update() && s.store().get_can_uninstall());
    let option = s.store().get_options().row_data(0).unwrap();
    assert_eq!((option.verb.as_str(), option.command.as_str()), ("Build and install", "paru -S lumen-bin"));
    s.click("Back");

    // Update, from the Library: Crumpet Store builds it itself and installs what it built.
    s.store().invoke_update_app(id.as_str().into());
    assert_eq!(s.store().get_install_state(), 2, "{}", s.store().get_install_message());
    assert_eq!(s.store().get_install_message(), "Built and installed.");
    let changed = host.changed.lock().unwrap().clone();
    assert_eq!(changed.len(), 2, "{changed:?}");
    assert!(changed[0].starts_with("env -C ") && changed[0].ends_with(" makepkg -f --noconfirm"), "{changed:?}");
    assert!(!changed[0].contains("elevate"), "the build is never run as administrator");
    assert!(
        changed[1].contains(" pacman -U --noconfirm ") && changed[1].ends_with("lumen-bin-9.9-1-x86_64.pkg.tar.zst")
    );
    assert!(s.opened.lock().unwrap().is_empty(), "no terminal and nothing else was opened");
    // What the build said is in the install's log.
    assert!(s.store().get_install_log().contains("==> Making package: lumen-bin"));

    // Nothing is waiting for it any more, and the store keeps no second record of it.
    s.app.refresh(&s.ui);
    assert_eq!(s.store().get_updates_waiting(), before - 1);
    assert_eq!(s.store().get_installed_version(), "9.9-1");
    assert!(!s.store().get_outside_update());
    assert!(s.saved().shared.library.is_empty());
}
