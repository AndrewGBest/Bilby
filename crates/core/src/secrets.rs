//! Where sign-ins are kept: the system's keyring where there is one, a private file
//! where there is not.
//!
//! A token stands in for the person at a store or a service, so it is worth more than
//! anything else Crumpet Store remembers. The system's keyring (the Secret Service on Linux,
//! which GNOME Keyring, KWallet and KeePassXC provide; the Keychain on a Mac; the
//! Credential Manager on Windows) keeps it encrypted, opens with the person's login,
//! and is left out of what a backup or a synced folder copies. Where no keyring
//! answers, the sign-in is kept in a file only the person can read, and Crumpet Store says so
//! and offers a keyring to install: silently falling back would be a promise broken.
//!
//! Everything goes through [`Vault`], so tests and the demo never touch a real
//! keyring, as everything on the network goes through `Http`.
//!
//! Each install of Crumpet Store has an id of its own for its entries (kept in its settings):
//! a second copy run in another home folder, to try something, neither reads nor
//! removes the sign-ins of the first.
//!
//! [Run for real on Arch with KWallet's Secret Service (ksecretd 6.32): a secret was
//! set, read back and removed, and a session without a keyring was told apart at once.
//! Not tried with GNOME Keyring or KeePassXC, nor on Windows or a Mac.]

use crate::error::Result;
use crate::state::{Settings, State};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Where a vault keeps what it is given.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// The system's own keyring.
    Keyring,
    /// A file only the person can read, because no keyring answered.
    File,
}

/// Somewhere to keep sign-ins, each under a short name of Crumpet Store's own.
pub trait Vault: Send + Sync {
    fn place(&self) -> Place;
    /// What is kept under `name`: `None` when nothing is, an error when it could not
    /// be asked (a locked keyring, say), which is not the same thing.
    fn get(&self, name: &str) -> Result<Option<String>>;
    fn set(&self, name: &str, value: &str) -> Result<()>;
    /// Nothing kept under `name` is not an error.
    fn forget(&self, name: &str) -> Result<()>;
}

/// Where in the settings a sign-in is.
type Field = fn(&mut Settings) -> &mut String;

/// The sign-ins the settings hold, each with the name it is kept under and what it is
/// called in the keyring's own list, where the person may look.
const KEPT: [(&str, &str, Field); 3] = [
    // The same words in every language: the keyring finds an entry by them.
    ("github-token", "GitHub sign-in", |s| &mut s.github_token), // (not shown)
    ("qbittorrent-password", "qBittorrent password", |s| &mut s.qbittorrent_password), // (not shown)
    ("indexers-key", "Prowlarr or Jackett key", |s| &mut s.indexers_key), // (not shown)
];

/// Sign-ins that have no place in the settings, each a store's key to the person's
/// account there: the name it is kept under and what the keyring's list calls it.
pub const GOG: &str = "gog"; // (not shown)
/// The person's own Steam Web API key, which reads what the account owns and how
/// long each game was played (it cannot buy or sell, nor change the account's
/// settings; it can also see and decline the account's trade offers).
pub const STEAM_KEY: &str = "steam-web-api-key"; // (not shown)
const STORES: [(&str, &str); 2] = [(GOG, "GOG sign-in"), (STEAM_KEY, "Steam Web API key")]; // (not shown)

/// What the person sees an entry called in their keyring's own list.
#[cfg(any(test, all(feature = "keyring", not(any(target_os = "android", target_os = "ios")))))]
fn label(name: &str) -> &str {
    KEPT.iter()
        .map(|(kept, label, _)| (*kept, *label))
        .chain(STORES)
        .find(|(kept, _)| *kept == name)
        .map_or(name, |(_, label)| label)
}

/// What is known of one sign-in's place in the keyring, this run.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Known {
    /// The keyring holds exactly this.
    Kept(String),
    /// The keyring holds nothing under the name.
    Absent,
    /// The keyring could not be asked: what it holds, if anything, is left alone
    /// until the person signs in or out.
    Unread,
    /// The keyring would not take it, or did not answer in time. It stays in the
    /// settings file and the keyring is not asked again this run: asked at every
    /// save, a keyring waiting on its own password prompt would hold up each one.
    GivenUp,
}

/// How long the keyring is waited for when the settings are first read, and for each
/// change after that. A locked keyring asks for its password and waits for as long as
/// that takes; Crumpet Store does not wait with it.
pub const AT_START: std::time::Duration = std::time::Duration::from_secs(5);
const A_CHANGE: std::time::Duration = std::time::Duration::from_secs(3);

type Job = Box<dyn FnOnce() + Send>;

/// The settings' sign-ins and the vault they are kept in: what moves between the
/// two, and when. The keyring is asked once when the settings are read, and after
/// that only when a sign-in changes, never at an ordinary save.
pub struct Keeper {
    vault: std::sync::Arc<dyn Vault>,
    known: Mutex<BTreeMap<&'static str, Known>>,
    /// Sign-ins the person signed out of while the keyring could not be told. Written
    /// in the settings (`signed_out`), and forgotten there at the next start: without
    /// this, what the keyring still held would sign them in again.
    owed: Mutex<Vec<&'static str>>,
    moving: Mutex<bool>,
    /// How long a change waits for the keyring.
    patience: std::time::Duration,
    /// The one thread that speaks to the keyring, given its work in order: a call
    /// that was given up on can then never land after a later one.
    worker: Mutex<Option<std::sync::mpsc::Sender<Job>>>,
    /// The call that was given up on and is still under way, if there is one. Until
    /// it is done the keyring is not asked anything more, and not waited for again.
    stuck: Mutex<Option<std::sync::Arc<std::sync::atomic::AtomicBool>>>,
    /// What each sign-in was when last looked at, where the vault is a file: one that
    /// was there and is now empty was signed out of.
    seen: Mutex<BTreeMap<&'static str, bool>>,
}

impl Keeper {
    pub fn new(vault: std::sync::Arc<dyn Vault>) -> Keeper {
        Keeper {
            vault,
            known: Mutex::default(),
            owed: Mutex::default(),
            moving: Mutex::default(),
            patience: A_CHANGE,
            worker: Mutex::default(),
            stuck: Mutex::default(),
            seen: Mutex::default(),
        }
    }

    /// `work`, if the keyring does it within `wait`: `None` when it does not, or when
    /// an earlier call is still waiting on it (a locked keyring holds every call up
    /// alike, so the second is not waited for as well).
    fn ask<T: Send + 'static>(
        &self,
        wait: std::time::Duration,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> Option<T> {
        use std::sync::atomic::{AtomicBool, Ordering};
        let mut stuck = self.stuck.lock().unwrap();
        if stuck.as_ref().is_some_and(|done| !done.load(Ordering::SeqCst)) {
            return None;
        }
        *stuck = None;
        let (answered, answer) = std::sync::mpsc::channel();
        let done = std::sync::Arc::new(AtomicBool::new(false));
        let finished = done.clone();
        let job: Job = Box::new(move || {
            let out = work();
            finished.store(true, Ordering::SeqCst);
            let _ = answered.send(out);
        });
        let mut worker = self.worker.lock().unwrap();
        let unsent = match worker.as_ref() {
            Some(jobs) => jobs.send(job).err().map(|std::sync::mpsc::SendError(job)| job),
            None => Some(job),
        };
        // No worker yet, or it has gone: one is started with this as its first.
        if let Some(job) = unsent {
            Self::start_worker(&mut worker, job);
        }
        drop(worker);
        match answer.recv_timeout(wait) {
            Ok(out) => Some(out),
            Err(_) => {
                *stuck = Some(done);
                None
            }
        }
    }

    fn start_worker(worker: &mut Option<std::sync::mpsc::Sender<Job>>, first: Job) {
        let (jobs, todo) = std::sync::mpsc::channel::<Job>();
        let started = std::thread::Builder::new()
            .name("keyring".into())
            .spawn(move || {
                for job in todo {
                    job();
                }
            })
            .is_ok();
        if started && jobs.send(first).is_ok() {
            *worker = Some(jobs);
        }
    }

    pub fn place(&self) -> Place {
        self.vault.place()
    }

    /// The keyring is in use and every sign-in is where it should be: none unread,
    /// none refused, none still owed a forgetting.
    pub fn all_in_keyring(&self) -> bool {
        self.place() == Place::Keyring
            && self.owed.lock().unwrap().is_empty()
            && self.known.lock().unwrap().values().all(|known| matches!(known, Known::Kept(_) | Known::Absent))
    }

    /// The keyring is there and did not do as asked: locked, or it refused.
    pub fn in_trouble(&self) -> bool {
        self.place() == Place::Keyring && !self.all_in_keyring() && !self.moving()
    }

    /// A sign-in read from the settings file is waiting to move into the keyring:
    /// whoever read the settings saves them once, so that it does.
    pub fn moving(&self) -> bool {
        self.place() == Place::Keyring && *self.moving.lock().unwrap()
    }
}

impl Keeper {
    /// Keep a store's key to the person's account (in the keyring, or without one in
    /// the private file `secrets.json`). An error when it could not be kept: the
    /// person is then not signed in, and is told.
    pub fn put(&self, name: &'static str, value: &str) -> Result<()> {
        let (vault, value) = (self.vault.clone(), value.to_string());
        let kept = self
            .ask(self.patience, move || vault.set(name, &value))
            .unwrap_or_else(|| Err(crate::error::Error::Unsupported("The system's keyring did not answer.".into())));
        if kept.is_ok() {
            self.owed.lock().unwrap().retain(|other| *other != name);
        }
        kept
    }

    /// A store's key, if one is kept. `None` too when the keyring could not be asked.
    pub fn take(&self, name: &'static str) -> Option<String> {
        if self.owed.lock().unwrap().contains(&name) {
            return None;
        }
        let vault = self.vault.clone();
        self.ask(self.patience, move || vault.get(name)).and_then(|kept| kept.ok()).flatten()
    }

    /// Signed out of a store: its key is forgotten, now or, where the keyring cannot
    /// be told now, at the next start (the next save writes that it is owed).
    pub fn forget(&self, name: &'static str) {
        let vault = self.vault.clone();
        if !matches!(self.ask(self.patience, move || vault.forget(name)), Some(Ok(()))) {
            let mut owed = self.owed.lock().unwrap();
            if !owed.contains(&name) {
                owed.push(name);
            }
        }
    }

    /// After the settings are read. With a keyring: a sign-out still owed is carried
    /// out, a sign-in still written in the settings file is noted to be moved (see
    /// [`Keeper::moving`]), and one the keyring holds is brought into the settings in
    /// memory, where the rest of Crumpet Store looks for it. The keyring is waited for no
    /// longer than `wait`: past that, the person is signed out for this run and
    /// nothing the keyring holds is touched. With a file for a vault nothing moves:
    /// the settings file is that private file.
    pub fn fill(&self, settings: &mut Settings, wait: std::time::Duration) {
        let named = |name: &str| {
            KEPT.iter()
                .map(|(kept, _, _)| *kept)
                .chain(STORES.iter().map(|(store, _)| *store))
                .find(|kept| *kept == name)
        };
        *self.owed.lock().unwrap() = settings.signed_out.iter().filter_map(|name| named(name)).collect();
        let mut seen = self.seen.lock().unwrap();
        for (name, _, field) in KEPT {
            seen.insert(name, !field(settings).is_empty());
        }
        drop(seen);
        // A store signed out of while its key could not be forgotten: now it is.
        for (store, _) in STORES {
            if self.owed.lock().unwrap().contains(&store) {
                let vault = self.vault.clone();
                if matches!(self.ask(wait, move || vault.forget(store)), Some(Ok(()))) {
                    self.owed.lock().unwrap().retain(|other| *other != store);
                }
            }
        }
        if self.place() != Place::Keyring {
            return;
        }
        let owed: Vec<&'static str> = self.owed.lock().unwrap().clone();
        let mut in_file: Vec<&'static str> = Vec::new();
        for (name, _, field) in KEPT {
            if !field(settings).is_empty() {
                in_file.push(name);
            }
        }
        let vault = self.vault.clone();
        let asked = {
            let (owed, in_file) = (owed.clone(), in_file.clone());
            self.ask(wait, move || {
                let mut found: Vec<(&'static str, Known, Option<String>, bool)> = Vec::new();
                for (name, _, _) in KEPT {
                    // Signed out of while the keyring could not be told: now it is.
                    let mut still_owed = false;
                    if owed.contains(&name) {
                        still_owed = vault.forget(name).is_err();
                    }
                    if in_file.contains(&name) {
                        // The file's own stands, and moves at the next save.
                        found.push((name, Known::Absent, None, still_owed));
                        continue;
                    }
                    if still_owed {
                        found.push((name, Known::Unread, None, true));
                        continue;
                    }
                    found.push(match vault.get(name) {
                        Ok(Some(kept)) => (name, Known::Kept(kept.clone()), Some(kept), false),
                        Ok(None) => (name, Known::Absent, None, false),
                        Err(_) => (name, Known::Unread, None, false),
                    });
                }
                found
            })
        };
        let mut known = self.known.lock().unwrap();
        match asked {
            Some(found) => {
                let mut owed = self.owed.lock().unwrap();
                // (What is owed to a store was seen to above, and stands.)
                owed.retain(|name| STORES.iter().any(|(store, _)| store == name));
                for (name, state, value, still_owed) in found {
                    if still_owed {
                        owed.push(name);
                    }
                    if let (Some(value), Some((_, _, field))) = (value, KEPT.iter().find(|(kept, _, _)| *kept == name))
                    {
                        *field(settings) = value;
                    }
                    known.insert(name, state);
                }
            }
            // It did not answer in time: nothing is known, and nothing is touched.
            None => KEPT.iter().for_each(|(name, _, _)| {
                known.insert(name, if in_file.contains(name) { Known::GivenUp } else { Known::Unread });
            }),
        }
        *self.moving.lock().unwrap() = !in_file.is_empty() && known.values().any(|k| *k == Known::Absent);
        settings.signed_out = self.owed.lock().unwrap().iter().map(|name| name.to_string()).collect();
    }

    /// Before the settings are saved: the state as it should be written to disk. With
    /// a keyring, a sign-in the keyring holds is left out of the file, a new or
    /// changed one is put there first (and stays in the file if the keyring will not
    /// take it, so that it is never lost), and one the person signed out of is
    /// forgotten there. A sign-in that has not changed costs the keyring nothing.
    pub fn stow(&self, state: &State) -> State {
        let mut written = state.clone();
        let keyring = self.place() == Place::Keyring;
        let mut known = self.known.lock().unwrap();
        let mut owed = self.owed.lock().unwrap();
        let mut seen = self.seen.lock().unwrap();
        for (name, _, field) in KEPT {
            let value = field(&mut written.settings);
            let was_there = seen.insert(name, !value.is_empty()).unwrap_or(false);
            if !keyring {
                // A file for a vault. Signed out of now: a keyring that comes back
                // may still hold it, and is told then.
                // (Signed in again instead, the file's own wins when the keyring is
                // back, and what it held is replaced then.)
                if value.is_empty() && was_there && !owed.contains(&name) {
                    owed.push(name);
                }
                continue;
            }
            let before = known.get(name).cloned().unwrap_or(Known::Unread);
            if !value.is_empty() {
                match before {
                    Known::Kept(kept) if kept == *value => value.clear(),
                    Known::GivenUp => {}
                    _ => {
                        let (vault, put) = (self.vault.clone(), value.clone());
                        match self.ask(self.patience, move || vault.set(name, &put)) {
                            Some(Ok(())) => {
                                known.insert(name, Known::Kept(value.clone()));
                                owed.retain(|other| *other != name);
                                value.clear();
                            }
                            _ => {
                                known.insert(name, Known::GivenUp);
                            }
                        }
                    }
                }
            } else if matches!(before, Known::Kept(_) | Known::GivenUp) {
                // Signed out of. (Empty and unread since the start is not that; and one
                // the keyring would not take may still be there from before.)
                let vault = self.vault.clone();
                match self.ask(self.patience, move || vault.forget(name)) {
                    Some(Ok(())) => {
                        known.insert(name, Known::Absent);
                        owed.retain(|other| *other != name);
                    }
                    _ => {
                        known.insert(name, Known::Unread);
                        if !owed.contains(&name) {
                            owed.push(name);
                        }
                    }
                }
            }
        }
        *self.moving.lock().unwrap() = false;
        written.settings.signed_out = owed.iter().map(|name| name.to_string()).collect();
        written
    }
}

/// A vault that is a file only the person can read: names and what is kept under
/// them, as JSON.
pub struct FileVault {
    path: PathBuf,
    // One change at a time: each reads the file, changes it and writes it whole.
    turn: Mutex<()>,
}

impl FileVault {
    pub fn new(path: PathBuf) -> FileVault {
        FileVault { path, turn: Mutex::new(()) }
    }

    fn read(&self) -> Result<BTreeMap<String, String>> {
        match std::fs::read_to_string(&self.path) {
            Ok(text) => Ok(serde_json::from_str(&text)?),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
            Err(e) => Err(e.into()),
        }
    }

    fn write(&self, kept: &BTreeMap<String, String>) -> Result<()> {
        if kept.is_empty() {
            return match std::fs::remove_file(&self.path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
                _ => Ok(()),
            };
        }
        crate::state::write_private(&self.path, serde_json::to_string_pretty(kept)?.as_bytes())
    }
}

impl Vault for FileVault {
    fn place(&self) -> Place {
        Place::File
    }

    fn get(&self, name: &str) -> Result<Option<String>> {
        Ok(self.read()?.remove(name))
    }

    fn set(&self, name: &str, value: &str) -> Result<()> {
        let _turn = self.turn.lock().unwrap();
        let mut kept = self.read()?;
        kept.insert(name.to_string(), value.to_string());
        self.write(&kept)
    }

    fn forget(&self, name: &str) -> Result<()> {
        let _turn = self.turn.lock().unwrap();
        let mut kept = self.read()?;
        if kept.remove(name).is_some() {
            self.write(&kept)?;
        }
        Ok(())
    }
}

/// The name sign-ins are kept under in the system's keyring: shared by every
/// Crumpet app, so one sign-in serves them all.
#[cfg(all(feature = "keyring", not(any(target_os = "android", target_os = "ios"))))]
const SERVICE: &str = "Crumpet"; // (not shown)
/// The name Bilby kept them under, before it became Crumpet Store.
#[cfg(all(feature = "keyring", not(any(target_os = "android", target_os = "ios"))))]
const BILBY_SERVICE: &str = "Bilby"; // (not shown)

/// The system's keyring, with this install's own id on every entry.
#[cfg(all(feature = "keyring", not(any(target_os = "android", target_os = "ios"))))]
pub struct Keyring {
    id: String,
}

#[cfg(all(feature = "keyring", not(any(target_os = "android", target_os = "ios"))))]
impl Keyring {
    /// The keyring, if one answers. (Asked once for the life of the program: a
    /// keyring installed meanwhile is found the next time Crumpet Store starts.)
    pub fn new(id: &str) -> Option<Keyring> {
        let fit = !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
        (fit && keyring::Entry::store_status().is_ok()).then(|| Keyring { id: id.to_string() })
    }

    fn entry(&self, name: &str) -> Result<keyring::Entry> {
        // In the keyring's own list the entry reads "keyring:GitHub sign-in (…)@Crumpet":
        // which sign-in, of which install, kept for every Crumpet app. These words are
        // also what it is found by.
        self.entry_of(SERVICE, name)
    }

    fn entry_of(&self, service: &str, name: &str) -> Result<keyring::Entry> {
        keyring::Entry::new(service, &format!("{} ({})", label(name), self.id)).map_err(said)
    }
}

#[cfg(all(feature = "keyring", not(any(target_os = "android", target_os = "ios"))))]
fn said(error: keyring::Error) -> crate::error::Error {
    crate::error::Error::Unsupported(format!("The system's keyring could not be used: {error}"))
}

#[cfg(all(feature = "keyring", not(any(target_os = "android", target_os = "ios"))))]
impl Vault for Keyring {
    fn place(&self) -> Place {
        Place::Keyring
    }

    fn get(&self, name: &str) -> Result<Option<String>> {
        match self.entry(name)?.get_password() {
            Ok(kept) => return Ok(Some(kept)),
            Err(keyring::Error::NoEntry) => {}
            Err(e) => return Err(said(e)),
        }
        // Kept by Bilby, before it became Crumpet Store: moved under Crumpet's name the
        // first time it is wanted. (Where it cannot be written there, it is still used,
        // and moved another time.) [Not run against a real keyring here.]
        let old = self.entry_of(BILBY_SERVICE, name)?;
        match old.get_password() {
            Ok(kept) => {
                if self.set(name, &kept).is_ok() {
                    let _ = old.delete_credential();
                }
                Ok(Some(kept))
            }
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(said(e)),
        }
    }

    fn set(&self, name: &str, value: &str) -> Result<()> {
        self.entry(name)?.set_password(value).map_err(said)
    }

    fn forget(&self, name: &str) -> Result<()> {
        // Crumpet Store's copy too, where it was never moved.
        let _ = self.entry_of(BILBY_SERVICE, name)?.delete_credential();
        match self.entry(name)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(said(e)),
        }
    }
}

/// The vault for this install: the system's keyring where one answers, else a private
/// file. (The settings' own sign-ins, without a keyring, stay in the settings file,
/// which is such a file already; `secrets.json` is for what has no place there.)
pub fn open(config: &Path, id: &str) -> std::sync::Arc<dyn Vault> {
    #[cfg(all(feature = "keyring", not(any(target_os = "android", target_os = "ios"))))]
    if let Some(keyring) = Keyring::new(id) {
        return std::sync::Arc::new(keyring);
    }
    let _ = id;
    std::sync::Arc::new(FileVault::new(config.join("secrets.json")))
}

/// A keyring to install, with the ids it goes by where Crumpet Store has checked them.
struct KeyringApp {
    name: &'static str,
    summary: &'static str,
    ids: &'static [&'static str],
    /// KDE's own: first on a Plasma desktop, last elsewhere.
    plasma: bool,
}

/// [The package names were looked up in the real catalogs of Arch, Debian 13 and
/// Fedora on 2026-12-04; openSUSE's are taken to be the same and were not looked up.
/// KWallet goes by a different name on each system, and is offered only where its
/// name was checked.]
const KEYRING_APPS: [KeyringApp; 3] = [
    KeyringApp {
        name: "GNOME Keyring", // (not shown) a name, the same in every language
        summary: "Keeps sign-ins encrypted and opens with your login. Works on any desktop.",
        ids: &["pacman:gnome-keyring", "apt:gnome-keyring", "dnf:gnome-keyring", "zypper:gnome-keyring"],
        plasma: false,
    },
    KeyringApp {
        name: "KWallet",
        summary: "KDE's own keyring: keeps sign-ins encrypted and opens with your login.",
        ids: &["pacman:kwallet"],
        plasma: true,
    },
    KeyringApp {
        name: "KeePassXC",
        summary: "A password manager that can keep other apps' sign-ins too, once that is switched on in its settings.",
        ids: &[
            "pacman:keepassxc",
            "apt:keepassxc",
            "dnf:keepassxc",
            "zypper:keepassxc",
            "flathub:org.keepassxc.KeePassXC",
        ],
        plasma: false,
    },
];

/// The keyrings this system can install, the one made for its desktop first: what is
/// offered where no keyring answered. Empty where the system brings its own (Windows,
/// a Mac, a phone) or none of them can be had from the sources in use.
pub fn keyring_apps(
    sources: &[crate::model::SourceKind],
    platform: &crate::platform::Platform,
    plasma: bool,
) -> Vec<crate::model::AppSummary> {
    if platform.linux.is_none() {
        return Vec::new();
    }
    let mut apps: Vec<(bool, crate::model::AppSummary)> = KEYRING_APPS
        .iter()
        .filter_map(|keyring| {
            let id = keyring
                .ids
                .iter()
                .filter_map(|id| crate::model::AppId::parse(id))
                .find(|id| sources.contains(&id.source))?;
            let mut app = crate::model::AppSummary::new(id, keyring.name.to_string());
            app.summary = keyring.summary.to_string();
            Some((keyring.plasma == plasma, app))
        })
        .collect();
    // (Stable: within each half the order above stands.)
    apps.sort_by_key(|(fits, _)| !fits);
    if !plasma {
        // KDE's own goes last off KDE, after the two that suit any desktop.
        apps.sort_by_key(|(_, app)| app.name == "KWallet");
    }
    apps.into_iter().map(|(_, app)| app).collect()
}

#[cfg(test)]
mod tests;
