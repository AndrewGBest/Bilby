use super::*;
use crate::error::Error;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

/// A keyring that is a list in memory, and can be made to refuse.
#[derive(Default)]
struct Pretend {
    kept: Mutex<BTreeMap<String, String>>,
    locked: Mutex<bool>,
    full: Mutex<bool>,
    /// How long each answer takes, and how many were asked for.
    slow: Mutex<std::time::Duration>,
    asked: Mutex<u32>,
}

impl Pretend {
    fn has(&self, name: &str) -> Option<String> {
        self.kept.lock().unwrap().get(name).cloned()
    }
    fn refused(&self) -> Result<()> {
        *self.asked.lock().unwrap() += 1;
        let wait = *self.slow.lock().unwrap();
        std::thread::sleep(wait);
        match *self.locked.lock().unwrap() {
            true => Err(Error::Unsupported("locked".into())),
            false => Ok(()),
        }
    }
}

impl Vault for Pretend {
    fn place(&self) -> Place {
        Place::Keyring
    }
    fn get(&self, name: &str) -> Result<Option<String>> {
        self.refused()?;
        Ok(self.has(name))
    }
    fn set(&self, name: &str, value: &str) -> Result<()> {
        self.refused()?;
        if *self.full.lock().unwrap() {
            return Err(Error::Unsupported("full".into()));
        }
        self.kept.lock().unwrap().insert(name.to_string(), value.to_string());
        Ok(())
    }
    fn forget(&self, name: &str) -> Result<()> {
        self.refused()?;
        self.kept.lock().unwrap().remove(name);
        Ok(())
    }
}

fn signed_in() -> State {
    let mut state = State::default();
    state.settings.github_token = "gh-token".into();
    state.settings.qbittorrent_password = "torrent-word".into();
    state.settings.theme = "dark".into();
    state
}

const SOON: std::time::Duration = std::time::Duration::from_secs(5);

/// A keeper over a pretend keyring, with the settings read as a start would.
fn started(keyring: &Arc<Pretend>, state: &mut State) -> Keeper {
    let keeper = Keeper::new(keyring.clone());
    keeper.fill(&mut state.settings, SOON);
    keeper
}

#[test]
fn with_a_keyring_sign_ins_leave_the_settings_file_and_come_back_from_the_keyring() {
    let keyring = Arc::new(Pretend::default());
    // As read from a settings file written before there was a keyring.
    let mut state = signed_in();
    let keeper = started(&keyring, &mut state);
    assert_eq!(state.settings.github_token, "gh-token", "what the file says stands");
    assert_eq!(keyring.has("github-token"), None, "reading changes nothing");
    assert!(keeper.moving(), "and whoever read it is told to save once, so that it moves");

    let written = keeper.stow(&state);
    // Not in what goes to disk, and nothing else is touched.
    assert_eq!(written.settings.github_token, "");
    assert_eq!(written.settings.qbittorrent_password, "");
    assert_eq!(written.settings.theme, "dark");
    let text = serde_json::to_string(&written).unwrap();
    assert!(!text.contains("gh-token") && !text.contains("torrent-word"), "{text}");
    assert_eq!(keyring.has("github-token").as_deref(), Some("gh-token"));
    assert_eq!(keyring.has("qbittorrent-password").as_deref(), Some("torrent-word"));
    assert_eq!(keyring.has("indexers-key"), None, "one that was never set is not made");
    assert!(keeper.all_in_keyring() && !keeper.moving() && !keeper.in_trouble());
    // The state in memory is as it was: the rest of Crumpet Store still finds the token.
    assert_eq!(state.settings.github_token, "gh-token");

    // The next start: read from disk without them, filled from the keyring.
    let mut read = written.clone();
    let keeper = started(&keyring, &mut read);
    assert_eq!(read.settings.github_token, "gh-token");
    assert_eq!(read.settings.qbittorrent_password, "torrent-word");
    assert!(keeper.all_in_keyring() && !keeper.moving());
}

#[test]
fn an_ordinary_save_does_not_ask_the_keyring_anything() {
    let keyring = Arc::new(Pretend::default());
    let mut state = signed_in();
    let keeper = started(&keyring, &mut state);
    keeper.stow(&state);
    let asked = *keyring.asked.lock().unwrap();
    // Something else changes, many times over.
    for n in 0..20 {
        state.settings.theme = format!("theme {n}");
        let written = keeper.stow(&state);
        assert_eq!(written.settings.github_token, "", "still left out of the file");
    }
    assert_eq!(*keyring.asked.lock().unwrap(), asked, "the keyring is asked only when a sign-in changes");
    // A new token is one such change, and only it is put.
    state.settings.github_token = "newer".into();
    keeper.stow(&state);
    assert_eq!(*keyring.asked.lock().unwrap(), asked + 1);
    assert_eq!(keyring.has("github-token").as_deref(), Some("newer"));
}

#[test]
fn signing_out_removes_it_from_the_keyring_and_a_locked_keyring_loses_nothing() {
    let keyring = Arc::new(Pretend::default());
    let mut state = signed_in();
    started(&keyring, &mut state).stow(&state);

    // The keyring is locked at the next start: nothing can be read.
    *keyring.locked.lock().unwrap() = true;
    let mut state = State::default();
    let keeper = started(&keyring, &mut state);
    assert_eq!(state.settings.github_token, "", "signed out for now");
    assert!(keeper.in_trouble() && !keeper.all_in_keyring());
    // Unlocked later the same run, and something else is saved: empty did not mean
    // signed out, so what the keyring holds stays.
    *keyring.locked.lock().unwrap() = false;
    keeper.stow(&state);
    assert_eq!(keyring.has("github-token").as_deref(), Some("gh-token"));
    assert_eq!(keyring.has("qbittorrent-password").as_deref(), Some("torrent-word"));

    // Read properly, then the person signs out of GitHub: that one is forgotten.
    let keeper = started(&keyring, &mut state);
    state.settings.github_token.clear();
    keeper.stow(&state);
    assert_eq!(keyring.has("github-token"), None);
    assert_eq!(keyring.has("qbittorrent-password").as_deref(), Some("torrent-word"));
}

#[test]
fn a_sign_out_the_keyring_could_not_be_told_of_is_finished_at_the_next_start() {
    let keyring = Arc::new(Pretend::default());
    let mut state = signed_in();
    let keeper = started(&keyring, &mut state);
    keeper.stow(&state);
    // The keyring locks; the person signs out of GitHub.
    *keyring.locked.lock().unwrap() = true;
    state.settings.github_token.clear();
    let written = keeper.stow(&state);
    assert_eq!(keyring.has("github-token").as_deref(), Some("gh-token"), "it could not be told");
    assert_eq!(written.settings.signed_out, ["github-token"], "so the settings remember it is owed");
    assert!(keeper.in_trouble());
    // And every save after still says so, until it is done.
    assert_eq!(keeper.stow(&state).settings.signed_out, ["github-token"]);

    // The next start, unlocked: forgotten there, and the person stays signed out.
    *keyring.locked.lock().unwrap() = false;
    let mut read = written.clone();
    let keeper = started(&keyring, &mut read);
    assert_eq!(read.settings.github_token, "", "not signed in again by what the keyring held");
    assert_eq!(keyring.has("github-token"), None);
    assert!(read.settings.signed_out.is_empty() && keeper.stow(&read).settings.signed_out.is_empty());
    assert_eq!(read.settings.qbittorrent_password, "torrent-word", "the others are as they were");
}

#[test]
fn signing_in_and_out_again_after_an_unread_start_is_a_real_sign_out() {
    let keyring = Arc::new(Pretend::default());
    let mut state = signed_in();
    started(&keyring, &mut state).stow(&state);
    // Locked at the start, so unread; unlocked while Crumpet Store runs.
    *keyring.locked.lock().unwrap() = true;
    let mut state = State::default();
    let keeper = started(&keyring, &mut state);
    *keyring.locked.lock().unwrap() = false;
    // The person signs in afresh, then out.
    state.settings.github_token = "second".into();
    keeper.stow(&state);
    assert_eq!(keyring.has("github-token").as_deref(), Some("second"));
    state.settings.github_token.clear();
    keeper.stow(&state);
    assert_eq!(keyring.has("github-token"), None, "signed out means gone from the keyring");
}

#[test]
fn a_sign_in_the_keyring_will_not_take_stays_in_the_settings_file_and_is_not_asked_about_again() {
    let keyring = Arc::new(Pretend::default());
    *keyring.full.lock().unwrap() = true;
    let mut state = signed_in();
    let keeper = started(&keyring, &mut state);
    let written = keeper.stow(&state);
    assert_eq!(written.settings.github_token, "gh-token", "never lost: the file keeps it");
    assert_eq!(keyring.has("github-token"), None);
    assert!(keeper.in_trouble());
    let asked = *keyring.asked.lock().unwrap();
    assert_eq!(keeper.stow(&state).settings.github_token, "gh-token");
    assert_eq!(*keyring.asked.lock().unwrap(), asked, "not tried again at every save");
}

#[test]
fn a_keyring_that_does_not_answer_is_not_waited_for() {
    let keyring = Arc::new(Pretend::default());
    let mut state = signed_in();
    started(&keyring, &mut state).stow(&state);
    // It now waits on a password prompt nobody answers.
    *keyring.slow.lock().unwrap() = std::time::Duration::from_secs(4);
    let began = std::time::Instant::now();
    let mut read = State::default();
    let keeper = Keeper::new(keyring.clone());
    keeper.fill(&mut read.settings, std::time::Duration::from_millis(200));
    assert!(began.elapsed() < std::time::Duration::from_secs(2), "{:?}", began.elapsed());
    assert_eq!(read.settings.github_token, "", "signed out for this run");
    assert!(keeper.in_trouble());
    keeper.stow(&read);
    assert_eq!(keyring.has("github-token").as_deref(), Some("gh-token"), "and nothing it holds is touched");
}

#[test]
fn a_keyring_that_hangs_holds_a_save_up_once_and_nothing_lands_out_of_order() {
    let keyring = Arc::new(Pretend::default());
    let mut state = State::default();
    let mut keeper = Keeper::new(keyring.clone());
    keeper.patience = std::time::Duration::from_millis(150);
    keeper.fill(&mut state.settings, SOON);
    // The keyring starts waiting on its prompt; the person signs in to two things.
    *keyring.slow.lock().unwrap() = std::time::Duration::from_millis(900);
    state.settings.github_token = "first".into();
    state.settings.qbittorrent_password = "word".into();
    let began = std::time::Instant::now();
    let written = keeper.stow(&state);
    assert!(
        began.elapsed() < std::time::Duration::from_millis(600),
        "waited for once, not twice: {:?}",
        began.elapsed()
    );
    assert_eq!(written.settings.github_token, "first", "kept in the file meanwhile");
    assert_eq!(written.settings.qbittorrent_password, "word");
    assert!(keeper.in_trouble());
    // They sign out of GitHub while it still hangs: the keyring cannot be told, so
    // that is owed; and the call given up on lands afterwards all the same.
    state.settings.github_token.clear();
    let written = keeper.stow(&state);
    assert_eq!(written.settings.signed_out, ["github-token"]);
    std::thread::sleep(std::time::Duration::from_millis(1200));
    assert_eq!(keyring.has("github-token").as_deref(), Some("first"), "the late call did land");
    // The next start finishes the sign-out: what landed late does not sign them in.
    *keyring.slow.lock().unwrap() = std::time::Duration::ZERO;
    let mut read = written.clone();
    started(&keyring, &mut read);
    assert_eq!(read.settings.github_token, "");
    assert_eq!(keyring.has("github-token"), None);
    assert_eq!(read.settings.qbittorrent_password, "word", "and the other is still theirs");
}

#[test]
fn signed_in_again_before_an_owed_sign_out_was_carried_out_the_new_sign_in_stands() {
    let keyring = Arc::new(Pretend::default());
    keyring.kept.lock().unwrap().insert("github-token".into(), "old".into());
    // As a settings file says after signing out with the keyring away, then in again.
    let mut state = State::default();
    state.settings.signed_out = vec!["github-token".into()];
    state.settings.github_token = "new".into();
    let keeper = started(&keyring, &mut state);
    assert_eq!(state.settings.github_token, "new", "the file's own is not dropped");
    assert_eq!(keyring.has("github-token"), None, "the old one is forgotten");
    assert!(keeper.moving() && state.settings.signed_out.is_empty());
    let written = keeper.stow(&state);
    assert_eq!((written.settings.github_token.as_str(), keyring.has("github-token").as_deref()), ("", Some("new")));
    assert!(keeper.all_in_keyring());
}

#[test]
fn a_changed_sign_in_the_keyring_refuses_is_kept_in_the_file_and_signing_out_still_clears_the_old_one() {
    let keyring = Arc::new(Pretend::default());
    let mut state = signed_in();
    let keeper = started(&keyring, &mut state);
    keeper.stow(&state);
    // The keyring fills up; the token is replaced by a newer one.
    *keyring.full.lock().unwrap() = true;
    state.settings.github_token = "newer".into();
    let written = keeper.stow(&state);
    assert_eq!(written.settings.github_token, "newer", "in the file, since the keyring would not take it");
    assert_eq!(keyring.has("github-token").as_deref(), Some("gh-token"), "the old one is still there");
    // Signing out removes the old one too: nothing is left to sign them in again.
    state.settings.github_token.clear();
    let written = keeper.stow(&state);
    assert_eq!(written.settings.github_token, "");
    assert_eq!(keyring.has("github-token"), None);
    assert!(written.settings.signed_out.is_empty());
}

#[test]
fn signed_out_of_while_the_keyring_was_away_it_does_not_sign_in_again_when_the_keyring_is_back() {
    let keyring = Arc::new(Pretend::default());
    let mut state = signed_in();
    started(&keyring, &mut state).stow(&state);
    assert_eq!(keyring.has("github-token").as_deref(), Some("gh-token"));

    // A start with no keyring: a file for a vault. The person signs in, then out.
    let dir = std::env::temp_dir().join(format!("bilby-secrets-away-{}", std::process::id()));
    let file: Arc<dyn Vault> = Arc::new(FileVault::new(dir.join("secrets.json")));
    let mut away = State::default();
    let keeper = Keeper::new(file);
    keeper.fill(&mut away.settings, SOON);
    away.settings.github_token = "typed while away".into();
    assert_eq!(keeper.stow(&away).settings.github_token, "typed while away", "the file is the private file");
    away.settings.github_token.clear();
    let written = keeper.stow(&away);
    assert_eq!(written.settings.signed_out, ["github-token"]);

    // The keyring is back: its older token does not sign the person in again.
    let mut back = written.clone();
    started(&keyring, &mut back);
    assert_eq!(back.settings.github_token, "");
    assert_eq!(keyring.has("github-token"), None);
}

#[test]
fn without_a_keyring_the_settings_file_is_the_private_file_and_nothing_moves() {
    let dir = std::env::temp_dir().join(format!("bilby-secrets-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let file = Arc::new(FileVault::new(dir.join("secrets.json")));
    assert_eq!(file.place(), Place::File);
    let mut state = signed_in();
    let keeper = Keeper::new(file.clone());
    keeper.fill(&mut state.settings, SOON);
    assert_eq!(state, signed_in(), "read as it is");
    let written = keeper.stow(&state);
    assert_eq!(written, state, "and written as it is");
    assert!(!keeper.all_in_keyring() && !keeper.in_trouble() && !keeper.moving());
    assert!(!dir.join("secrets.json").exists(), "and no second file is made for them");

    // What is given to the file itself (a store's sign-in) is kept, privately.
    file.set("gog", "token one").unwrap();
    file.set("epic", "token two").unwrap();
    assert_eq!(file.get("gog").unwrap().as_deref(), Some("token one"));
    assert_eq!(file.get("itch").unwrap(), None);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(dir.join("secrets.json")).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }
    file.forget("gog").unwrap();
    file.forget("gog").unwrap();
    assert_eq!(file.get("gog").unwrap(), None);
    file.forget("epic").unwrap();
    assert!(!dir.join("secrets.json").exists(), "nothing left to keep, no file left behind");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn every_entry_has_a_name_a_person_would_know_in_their_keyrings_list() {
    // These words are what the keyring finds an entry by: reworded, every sign-in
    // kept under the old words would be left behind. They do not change.
    assert_eq!(label("github-token"), "GitHub sign-in");
    assert_eq!(label("qbittorrent-password"), "qBittorrent password");
    assert_eq!(label("indexers-key"), "Prowlarr or Jackett key");
    assert_eq!(label("gog"), "GOG sign-in");
    assert_eq!(label("something-else"), "something-else", "a name not listed is shown as it is");
}

#[test]
fn a_system_without_a_keyring_is_offered_the_ones_it_can_install_its_own_desktops_first() {
    use crate::model::SourceKind;
    use crate::platform::Platform;
    let names = |preset: &str, sources: &[SourceKind], plasma: bool| {
        let platform = Platform::preset(preset).unwrap();
        keyring_apps(sources, &platform, plasma).iter().map(|app| app.id.to_string()).collect::<Vec<_>>()
    };
    let arch = [SourceKind::Pacman, SourceKind::Flathub];
    assert_eq!(names("linux-x64-arch", &arch, false), ["pacman:gnome-keyring", "pacman:keepassxc", "pacman:kwallet"]);
    assert_eq!(names("linux-x64-arch", &arch, true), ["pacman:kwallet", "pacman:gnome-keyring", "pacman:keepassxc"]);
    // Debian has no checked name for KWallet: it is not guessed at.
    assert_eq!(names("linux-x64-debian", &[SourceKind::Apt], true), ["apt:gnome-keyring", "apt:keepassxc"]);
    // With Flathub alone, the one that is there.
    assert_eq!(names("linux-x64-fedora", &[SourceKind::Flathub], false), ["flathub:org.keepassxc.KeePassXC"]);
    // Windows, a Mac and a phone bring their own.
    assert!(names("windows-x64", &[SourceKind::Winget], false).is_empty());
    assert!(names("android-arm64", &[SourceKind::FDroid], false).is_empty());
}

#[test]
fn a_stores_key_is_kept_by_name_and_signing_out_forgets_it_now_or_at_the_next_start() {
    let keyring = Arc::new(Pretend::default());
    let mut state = State::default();
    let keeper = started(&keyring, &mut state);
    assert_eq!(keeper.take(GOG), None);
    keeper.put(GOG, "gog-key").unwrap();
    assert_eq!(keyring.has("gog").as_deref(), Some("gog-key"));
    assert_eq!(keeper.take(GOG).as_deref(), Some("gog-key"));
    let text = serde_json::to_string(&keeper.stow(&state)).unwrap();
    assert!(!text.contains("gog-key"), "never in the settings file: {text}");
    assert_eq!(label(GOG), "GOG sign-in");

    // A keyring that will not take it: an error, so the person is not half signed in.
    *keyring.full.lock().unwrap() = true;
    assert!(keeper.put(GOG, "other").is_err());
    *keyring.full.lock().unwrap() = false;

    // Signed out while the keyring is locked: owed, and not offered meanwhile.
    *keyring.locked.lock().unwrap() = true;
    keeper.forget(GOG);
    let written = keeper.stow(&state);
    assert_eq!(written.settings.signed_out, ["gog"]);
    assert_eq!(keeper.take(GOG), None);
    *keyring.locked.lock().unwrap() = false;
    assert_eq!(keeper.take(GOG), None, "not even once the keyring answers again");
    // The next start forgets it.
    let mut read = written.clone();
    let keeper = started(&keyring, &mut read);
    assert_eq!(keyring.has("gog"), None);
    assert!(keeper.stow(&read).settings.signed_out.is_empty());

    // Without a keyring it is kept in the private file, and forgotten from there.
    let dir = std::env::temp_dir().join(format!("bilby-secrets-store-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let keeper = Keeper::new(Arc::new(FileVault::new(dir.join("secrets.json"))));
    keeper.put(GOG, "gog-key").unwrap();
    assert!(std::fs::read_to_string(dir.join("secrets.json")).unwrap().contains("gog-key"));
    keeper.forget(GOG);
    assert!(!dir.join("secrets.json").exists());
    let _ = std::fs::remove_dir_all(&dir);
}
