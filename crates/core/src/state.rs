//! Everything the store remembers, kept in one JSON file on the person's own device.
//! There is no account and no server: settings, the library of installed apps and
//! recent searches live in `state.json` under the person's config directory.

use crate::error::Result;
use crate::model::AppSummary;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const MAX_RECENT_SEARCHES: usize = 6;

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// `system`, `light` or `dark`. Anything else is treated as `system`.
    pub theme: String,
    /// Optional personal access token; raises GitHub's hourly request limit. (Kept in
    /// the system's keyring where there is one, and then not written here: `secrets`.)
    pub github_token: String,
    /// This install's own id for what it keeps in the system's keyring, so that
    /// another copy of Crumpet Store run in another home never touches it. Made when first
    /// needed.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub keys_id: String,
    /// Sign-ins the person signed out of while the system's keyring could not be told
    /// (by the names `secrets` keeps them under): forgotten there at the next start.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub signed_out: Vec<String>,
    /// The person allowed that sign-in to write in their name, so that Crumpet Store can
    /// file a report for them (see `report`).
    pub github_writes: bool,
    /// The pairs of listings the person has reported as one app, so that none is
    /// sent twice.
    pub reported_same: Vec<String>,
    /// The run recipes the person has said worked for them or did not (by id), so
    /// that each is asked about once.
    pub recipe_votes: Vec<String>,
    /// Offer pre-releases (betas, release candidates) as if they were stable.
    pub include_prereleases: bool,
    /// Which torrent client torrents go to: empty for Crumpet Store's own (where it has
    /// one: not on Android), `system` for whichever program the device opens
    /// magnet links with, or `qbittorrent` for the person's qBittorrent, at the
    /// address and with the name and password that follow.
    pub torrent_client: String,
    /// The person's Prowlarr or Jackett, which a search also asks: where it is,
    /// its API key, and which of them it turned out to be (see `indexers::Kind`).
    pub indexers_address: String,
    pub indexers_key: String,
    pub indexers_kind: String,
    /// A search also asks the Internet Archive for software whose uploader tagged
    /// it with a licence to share it under, and for what its uploader stated no
    /// rights for, each marked as which it is. The person can switch all of it
    /// off, or only what has no rights stated.
    pub archive_off: bool,
    pub archive_stated_only: bool,
    /// Crumpet Store's own client keeps sharing a torrent after all of it is here.
    pub torrent_share: bool,
    pub qbittorrent_address: String,
    pub qbittorrent_name: String,
    pub qbittorrent_password: String,
    /// The first-run explanation was read and dismissed.
    pub welcomed: bool,
    /// A folder kept in sync between the person's devices (Syncthing, Nextcloud,
    /// Dropbox): each device keeps its list of apps there, and brings in the others'
    /// (see `sync`). Empty for none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub sync_folder: String,
    /// This device's own name among them, made up once: its file in that folder.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub device_id: String,
    /// Do not look for updates when the store starts (saves requests on a tight allowance).
    pub skip_update_check_on_start: bool,
    /// Do not fetch or show star ratings.
    pub hide_ratings: bool,
    /// Do not fetch Cisco's OpenH264: trailers open in another player instead.
    pub no_openh264: bool,
    /// The language to show the store in, as a code such as `fr`. Empty: the
    /// system's own.
    pub language: String,
    /// The country whose prices the stores are asked for, as two letters such as
    /// `CA`. Empty: the one the system is set to.
    pub country: String,
    /// Do not offer Windows programs on Linux, set up to run through Proton.
    pub hide_windows_apps: bool,
    /// Which interface to use: `desktop`, `tv`, or anything else for "decide for me".
    pub interface: String,
    /// The "is this a TV?" question was answered or dismissed; it is asked once.
    pub asked_about_tv: bool,
    /// Do not add the store itself to the app menu.
    pub hide_from_menu: bool,
    /// Change things at once instead of animating them.
    pub reduce_motion: bool,
    /// Sources switched off, by their short names (`flathub`, `steam`, ...).
    pub disabled_sources: Vec<String>,
    /// Sources the person has been told about before a first install from them (that
    /// nobody checks what is published there), by the same short names.
    pub warned_sources: Vec<String>,
    /// No sounds as the person moves about. They are on, and quiet, unless this is set.
    pub mute_sounds: bool,
    /// A game controller is not read. It is, unless this is set: for whoever has
    /// something else turning their controller into key presses already (Steam does,
    /// for one), where every press would count twice.
    pub ignore_gamepad: bool,
    /// Lists of apps on the person's own servers or storage, added by address.
    pub own_sources: Vec<OwnSource>,
    /// Where downloaded files go, when the person chose somewhere other than the
    /// usual folder. Empty for the usual one.
    pub downloads_dir: String,
    /// Ask where to save each download. Off unless the person switched it on.
    pub ask_where: bool,
    /// Do not recommend the hand-kept list of apps nearly everyone expects: no rows
    /// of them on the home page, no extra weight in a search.
    pub hide_essentials: bool,
    /// Also show apps that do not run on this device: marked as such, last in a
    /// search, and not installable here.
    pub show_everything: bool,
    /// Games the person puts on their Steam or GOG wishlist are brought into their
    /// favourites (see `wishlist`), unless this is set.
    pub leave_wishlists: bool,
    /// GOG games the store starts get no stand-in for GOG Galaxy (Comet, see `galaxy`),
    /// so what they record does not reach the person's GOG account, if this is set.
    pub leave_galaxy: bool,
    /// GOG is not told how long the GOG games the store starts were played (see
    /// `gog_played::tell`), if this is set.
    pub leave_gog_playtime: bool,
    /// Install updates to the library's apps as they are found, without being asked.
    /// Off unless the person switched it on. (An app may say otherwise for itself.)
    pub auto_update: bool,
    /// How often to look for updates while Crumpet Store stays open (or in the tray), in hours;
    /// 0 only when it opens. Not chosen: every 4 hours where anything updates by
    /// itself, else only when it opens, as before there was a choice.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check_every_hours: Option<u32>,
    /// Closing the window ends the store. Unless this is set it stays in the system
    /// tray instead, where there is one, and goes on keeping things up to date.
    pub quit_on_close: bool,
    /// The person has said which of the two they want: asked the first time they
    /// closed the window, or by changing the setting themselves. Asked once.
    pub asked_about_close: bool,
    /// The kind of app to offer first on Linux: "" (what suits the system),
    /// "flatpak", "appimage" or "system".
    pub prefer_kind: String,
    /// Family mode: nothing for adults anywhere, in any form.
    pub family_mode: bool,
    /// In Family mode, the age of the youngest who uses the device: what is rated for
    /// older people is left out too. None for no age.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub family_age: Option<u8>,
    /// Adult things may appear on the home page (covered, as everywhere).
    pub adult_on_home: bool,
    /// Adult things are shown as they are, like anything else: no cover, no section
    /// of their own, no question on opening.
    pub adult_uncovered: bool,
    /// The person has confirmed, once, that they are an adult.
    pub adult_confirmed: bool,
    /// The PIN that guards these settings and adult content, as a salted hash.
    /// Empty when no PIN is set.
    pub pin_hash: String,
    pub pin_salt: String,
    /// Ask for the PIN before installing or removing anything.
    pub pin_for_installs: bool,
}

/// A source the person added themselves: what it calls itself and where its list is.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct OwnSource {
    pub name: String,
    pub url: String,
}

/// An app obtained through the store.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledApp {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub summary: String,
    pub version: String,
    /// What was installed, e.g. "AppImage · x86_64".
    #[serde(default)]
    pub label: String,
    /// File name of the asset.
    #[serde(default)]
    pub file: String,
    /// Where the store put it, when the store owns the file (AppImages, downloads).
    #[serde(default)]
    pub path: Option<String>,
    /// True when deleting `path` uninstalls the app (AppImage). Packages handed to the
    /// system installer are not ours to remove.
    #[serde(default)]
    pub store_managed: bool,
    /// The Flatpak app this became, when it was installed from a downloaded bundle:
    /// Flatpak runs and removes it by this name.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub flatpak: String,
    /// Seconds since the Unix epoch.
    #[serde(default)]
    pub installed_at: u64,
    /// A newer version the person chose not to be told about. Later versions are
    /// announced as usual.
    #[serde(default)]
    pub skipped_version: String,
    /// The file the store found on the computer and took on, for an app it did not
    /// install: where it is kept, and where its updates are written over it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub found_at: String,
    /// The person asked to stay at the version that is installed: no newer one is
    /// offered or installed until they say otherwise. (Installing a version by hand
    /// from its page is still theirs to do, and ends this.)
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub held: bool,
    /// Whether it is updated with nobody asked: `None` as the setting for every app
    /// says, or always, or never, for this one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_update: Option<bool>,
    /// Who published it and what its build did when it was installed, so that a
    /// change of hands is noticed before the next install (see `guard`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seen: Option<crate::guard::Seen>,
    /// For extra content that was put into a game (GOG's DLC): that game's id. Its
    /// files are among the game's, and go when the game goes.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub inside: String,
    /// How long it has run, in seconds, when started from the store; and when it
    /// was last started from here (seconds since the Unix epoch). Nothing is known
    /// of time it ran when started any other way.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub played: u64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub last_played: u64,
    /// Its source said it is for adults, when it was installed: it is then kept off
    /// the home page as anything for adults is (see `parental`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub adult: bool,
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

/// An app marked to come back to. Enough is kept to show it without the network.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Favourite {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub summary: String,
    /// It came by a list (a file brought in, another device's), and its page has not
    /// been opened here yet: "Install them all" leaves it for that page where nobody
    /// vets its source, since whoever wrote the list chose it, not the person.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub brought: bool,
}

impl Favourite {
    pub fn of(app: &AppSummary) -> Favourite {
        Favourite {
            id: app.id.to_string(),
            name: app.name.clone(),
            author: app.author.clone(),
            summary: app.summary.clone(),
            brought: false,
        }
    }
}

/// What `export` writes and `import` reads: the library and favourites, no settings
/// (the file is meant to be shared or moved, and settings can hold a token).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Backup {
    pub bilby_backup: u32,
    pub library: Vec<InstalledApp>,
    pub favourites: Vec<Favourite>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    pub settings: Settings,
    /// Licence agreements the person accepted for an install, and when: never asked
    /// again, and always listed in Settings to read.
    pub accepted: Vec<crate::agreements::Accepted>,
    /// The Steam account the person signed in to, and what it owns.
    pub steam: Option<crate::steam_account::Account>,
    /// The GOG account the person signed in to, and what it owns.
    pub gog: Option<crate::gog_account::Account>,
    /// A made-up id sent with reviews written here, so that the ratings service can
    /// tell one person's reviews together without knowing whose they are. Made the
    /// first time a review is sent.
    pub reviewer: String,
    /// The name last shown next to a review, offered again the next time.
    pub reviewer_name: String,
    pub library: Vec<InstalledApp>,
    pub recent_searches: Vec<String>,
    pub favourites: Vec<Favourite>,
    /// Apps already brought in from the person's other devices (by the id each has
    /// there): one they take off the list here does not come back.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub synced: Vec<String>,
    /// Torrents the person has brought (a pasted link, an opened file), so that
    /// their pages are still there the next time.
    pub torrents: Vec<crate::torrent::Torrent>,
}

/// Write a file only the person can read, atomically: a crash, or the power going,
/// mid-write leaves the previous file whole, and the new one is private from the moment
/// it exists.
pub(crate) fn write_private(path: &Path, bytes: &[u8]) -> Result<()> {
    use std::io::Write;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    // Named for this process: the CLI and the app may save at the same moment.
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".{}.tmp", std::process::id()));
    let tmp = path.with_file_name(name);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let written = (|| -> Result<()> {
        let mut file = options.open(&tmp)?;
        file.write_all(bytes)?;
        // On the disk before it takes the old file's place.
        file.sync_all()?;
        Ok(())
    })();
    if let Err(e) = written.and_then(|()| std::fs::rename(&tmp, path).map_err(Into::into)) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    // The rename itself on the disk too, where the system allows asking.
    #[cfg(unix)]
    if let Some(parent) = path.parent() {
        let _ = std::fs::File::open(parent).and_then(|folder| folder.sync_all());
    }
    Ok(())
}

impl State {
    /// Load from `path`, for reading only: whatever went wrong, a state is returned.
    /// Whoever will save it again uses [`State::open`], which says what went wrong.
    pub fn load(path: &Path) -> State {
        State::open(path).0
    }

    /// Load from `path`, with what went wrong where something did.
    ///
    /// Only a missing file is a fresh start with nothing to say. A file that is there
    /// but cannot be read (no permission, a failing disk) is left alone: the state is
    /// fresh, and [`Opened::Unreadable`] says it must not be saved over the file, or
    /// the person's library, PIN and Family mode would be lost for good. A file that
    /// reads but is not a state is set aside, under a name with the time in it, so
    /// that a second one does not replace the first; if it cannot be moved, it too
    /// must not be saved over.
    /// Bilby became Crumpet Store: the store's own entry in the library (and as a
    /// favourite, where someone made it one) goes by Crumpet Store's id and name.
    pub fn follow_bilby(&mut self) {
        let old = crate::model::ITSELF_AS_BILBY;
        for app in self.library.iter_mut().filter(|app| app.id.eq_ignore_ascii_case(old)) {
            app.id = crate::model::ITSELF.to_string();
            if app.name == "Bilby" {
                app.name = "Crumpet Store".to_string();
            }
        }
        for favourite in self.favourites.iter_mut().filter(|one| one.id.eq_ignore_ascii_case(old)) {
            favourite.id = crate::model::ITSELF.to_string();
            favourite.name = "Crumpet Store".to_string();
        }
    }

    pub fn open(path: &Path) -> (State, Opened) {
        let text = match std::fs::read(path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (State::default(), Opened::Fresh),
            Err(e) => return (State::default(), Opened::Unreadable(e.to_string())),
        };
        match serde_json::from_slice::<State>(&text) {
            Ok(mut state) => {
                // At most what a person would ever bring by hand; then known again.
                state.torrents.truncate(500);
                for torrent in &state.torrents {
                    if crate::torrent::valid_hash(&torrent.hash) {
                        crate::torrent::remember(torrent.clone());
                    }
                }
                state.follow_bilby();
                state.merge_duplicates();
                (state, Opened::Read)
            }
            Err(_) => {
                let aside = corrupt_path(path, now_unix());
                match std::fs::rename(path, &aside) {
                    Ok(()) => (State::default(), Opened::SetAside(aside)),
                    Err(e) => (State::default(), Opened::Unreadable(e.to_string())),
                }
            }
        }
    }

    /// Write atomically: a crash, or the power going, mid-save leaves the previous
    /// file whole. The file can hold a token, so it is private to the person from
    /// the moment it exists.
    pub fn save(&self, path: &Path) -> Result<()> {
        write_private(path, serde_json::to_string_pretty(self)?.as_bytes())
    }

    /// An app's entry. Ids are compared without regard to capitals: the sources do
    /// not tell `owner/App` from `owner/app`, and an app must not be in the library
    /// twice because two places spelt it differently.
    pub fn installed(&self, id: &str) -> Option<&InstalledApp> {
        self.library.iter().find(|a| a.id.eq_ignore_ascii_case(id))
    }

    /// Add or replace the library entry for an app; newest first.
    /// Is this app updated with nobody asked? Its own word, else the setting; never one
    /// kept at its version.
    pub fn updates_itself(&self, app: &InstalledApp) -> bool {
        !app.held && app.auto_update.unwrap_or(self.settings.auto_update)
    }

    /// Does any app in the library update by itself?
    pub fn any_updates_itself(&self) -> bool {
        self.library.iter().any(|app| self.updates_itself(app))
    }

    /// How many hours between looks for updates while Crumpet Store stays open; 0 for only
    /// when it opens.
    pub fn check_every_hours(&self) -> u32 {
        self.settings.check_every_hours.unwrap_or(if self.any_updates_itself() { 4 } else { 0 })
    }

    /// Say whether an app is updated with nobody asked (`None`: as the setting says).
    pub fn set_auto_update(&mut self, id: &str, auto: Option<bool>) -> bool {
        match self.library.iter_mut().find(|app| app.id.eq_ignore_ascii_case(id)) {
            Some(app) => {
                app.auto_update = auto;
                true
            }
            None => false,
        }
    }

    pub fn record_install(&mut self, mut app: InstalledApp) {
        // A newer version of something that was here is the same thing to whoever
        // plays it: how long, and when last, stay.
        if let Some(before) = self.installed(&app.id) {
            app.played = app.played.max(before.played);
            app.last_played = app.last_played.max(before.last_played);
        }
        self.library.retain(|a| !a.id.eq_ignore_ascii_case(&app.id));
        self.library.insert(0, app);
    }

    /// Something in the library was started from the store, or has run `seconds`
    /// more since: when it was last started and how long it has run are kept.
    /// Says whether it is in the library.
    pub fn note_played(&mut self, id: &str, seconds: u64, now: u64) -> bool {
        let Some(entry) = self.library.iter_mut().find(|a| a.id.eq_ignore_ascii_case(id)) else { return false };
        entry.played = entry.played.saturating_add(seconds);
        entry.last_played = entry.last_played.max(now);
        true
    }

    /// Forget an app. Returns the entry so the caller can delete a store-managed file.
    pub fn remove(&mut self, id: &str) -> Option<InstalledApp> {
        let index = self.library.iter().position(|a| a.id.eq_ignore_ascii_case(id))?;
        let removed = self.library.remove(index);
        // What was put into it went with it: no longer in the library either.
        self.library.retain(|a| a.inside.is_empty() || !a.inside.eq_ignore_ascii_case(id));
        Some(removed)
    }

    /// One entry per app. A library written by an earlier version could hold the same
    /// app twice, under two spellings of its id (the store itself, after updating):
    /// the copy the store placed is the one kept, else the first.
    fn merge_duplicates(&mut self) {
        let mut kept: Vec<InstalledApp> = Vec::new();
        for app in std::mem::take(&mut self.library) {
            match kept.iter_mut().find(|k| k.id.eq_ignore_ascii_case(&app.id)) {
                Some(have) => {
                    let placed = |a: &InstalledApp| a.store_managed && a.path.is_some();
                    if placed(&app) && !placed(have) {
                        *have = app;
                    }
                }
                None => kept.push(app),
            }
        }
        self.library = kept;
    }

    pub fn is_favourite(&self, id: &str) -> bool {
        self.favourites.iter().any(|f| f.id == id)
    }

    /// Mark or unmark an app. Returns whether it is a favourite afterwards.
    pub fn toggle_favourite(&mut self, favourite: Favourite) -> bool {
        if self.is_favourite(&favourite.id) {
            self.favourites.retain(|f| f.id != favourite.id);
            return false;
        }
        self.favourites.insert(0, favourite);
        true
    }

    /// Stop announcing `version` of a library app. Returns false if it is not installed.
    /// Stay at the version of an app that is installed, or stop doing so. Says
    /// whether the app is in the library.
    pub fn hold(&mut self, id: &str, held: bool) -> bool {
        match self.library.iter_mut().find(|app| app.id.eq_ignore_ascii_case(id)) {
            Some(app) => {
                app.held = held;
                true
            }
            None => false,
        }
    }

    pub fn skip_version(&mut self, id: &str, version: &str) -> bool {
        match self.library.iter_mut().find(|a| a.id.eq_ignore_ascii_case(id)) {
            Some(app) => {
                app.skipped_version = version.to_string();
                true
            }
            None => false,
        }
    }

    pub fn backup(&self) -> Backup {
        let mut library = self.library.clone();
        library.iter_mut().for_each(InstalledApp::forget_this_device);
        Backup { bilby_backup: 1, library, favourites: self.favourites.clone() }
    }

    /// The backup as the text of a file.
    pub fn backup_json(&self) -> Result<String> {
        Ok(serde_json::to_string_pretty(&self.backup())?)
    }

    /// Merge a backup in. What is already here wins; returns `(apps, favourites)` added.
    pub fn restore(&mut self, text: &str) -> Result<(usize, usize)> {
        let backup: Backup = serde_json::from_str(text)?;
        if backup.bilby_backup == 0 {
            return Err(crate::error::Error::Parse("this is not a Crumpet Store backup file".into()));
        }
        let ok = |id: &str| crate::model::AppId::parse(id).is_some_and(|i| crate::model::valid_key(i.source, &i.key));
        let (mut apps, mut favourites) = (0, 0);
        for mut app in backup.library {
            // A backup may have been written by anyone: whatever in it says where a
            // file is, or what to run, would be trusted as this device's own.
            app.forget_this_device();
            if ok(&app.id) && self.installed(&app.id).is_none() {
                self.library.push(app);
                apps += 1;
            }
        }
        for favourite in backup.favourites {
            if ok(&favourite.id) && !self.is_favourite(&favourite.id) {
                // It came by a list: see `Favourite::brought`.
                let favourite = Favourite { brought: true, ..favourite };
                self.favourites.push(favourite);
                favourites += 1;
            }
        }
        Ok((apps, favourites))
    }

    pub fn add_search(&mut self, query: &str) {
        let query = query.trim();
        if query.chars().count() < 2 {
            return;
        }
        self.recent_searches.retain(|q| !q.eq_ignore_ascii_case(query));
        self.recent_searches.insert(0, query.to_string());
        self.recent_searches.truncate(MAX_RECENT_SEARCHES);
    }
}

/// What became of the file when the state was opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Opened {
    /// It was read.
    Read,
    /// There was none: a first start.
    Fresh,
    /// It was not a state, and was moved here; the state is fresh.
    SetAside(PathBuf),
    /// It is there and could not be read, for this reason. It must not be saved over.
    Unreadable(String),
}

fn corrupt_path(path: &Path, now: u64) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".corrupt-{now}"));
    path.with_file_name(name)
}

impl InstalledApp {
    /// Leave out what belongs to this device alone, for a backup moved to another:
    /// where its file is and whether deleting that removes it, the file found and
    /// taken on, the Flatpak it became, and the publisher and build seen when it was
    /// installed. Elsewhere the paths point at nothing or at something else, Open and
    /// an update would act on them, and a baseline from a file would hide a change of
    /// hands. What is lost is learnt again at the next install.
    pub fn forget_this_device(&mut self) {
        self.path = None;
        self.store_managed = false;
        self.found_at.clear();
        self.flatpak.clear();
        self.seen = None;
        // Nor does a list from elsewhere decide what updates here with nobody asked:
        // that is said on this device, by its person. (What was kept at its version
        // stays kept: that only ever holds an update back.)
        self.auto_update = None;
        // How long something was played here, and when, is this device's own: a
        // list for another device says what is installed, not what was done.
        self.played = 0;
        self.last_played = 0;
    }

    pub fn new(summary: &AppSummary, version: &str, label: &str, file: &str, now: u64) -> InstalledApp {
        InstalledApp {
            id: summary.id.to_string(),
            name: summary.name.clone(),
            author: summary.author.clone(),
            summary: summary.summary.clone(),
            version: version.to_string(),
            label: label.to_string(),
            file: file.to_string(),
            path: None,
            store_managed: false,
            flatpak: String::new(),
            installed_at: now,
            skipped_version: String::new(),
            found_at: String::new(),
            held: false,
            seen: None,
            auto_update: None,
            inside: String::new(),
            played: 0,
            last_played: 0,
            adult: summary.adult,
        }
    }
}

pub fn now_unix() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// What Bilby (from 0.5.1) handed to Crumpet Store on a phone, where Crumpet Store,
/// being another app, cannot read Bilby's files: the library, favourites and settings,
/// as text to copy, starting with [`MOVE_MARK`]. Never a sign-in or anything that stands in for
/// one: the Steam and GOG accounts, the tokens, keys and passwords in the settings,
/// the reviewer's name and the family PIN (a short PIN's hash is guessed in moments)
/// are left out; Crumpet Store asks for those again.
pub fn for_moving(state: &State) -> String {
    let mut moving = state.clone();
    moving.steam = None;
    moving.gog = None;
    moving.reviewer = String::new();
    moving.reviewer_name = String::new();
    let settings = &mut moving.settings;
    settings.github_token = String::new();
    settings.indexers_key = String::new();
    settings.qbittorrent_password = String::new();
    settings.keys_id = String::new();
    settings.pin_hash = String::new();
    settings.pin_salt = String::new();
    format!("{MOVE_MARK}{}", serde_json::to_string(&moving).unwrap_or_default())
}

/// How a text copied for moving begins, so Crumpet Store knows one when it is pasted.
pub const MOVE_MARK: &str = "bilby-move:1\n"; // (not shown)

/// Read what Bilby copied for Crumpet Store (see [`for_moving`]). `None` for anything
/// else that was on the clipboard. Whatever was in it, no sign-in comes across.
pub fn from_moving(text: &str) -> Option<State> {
    let json = text.trim_start().strip_prefix(MOVE_MARK.trim_end())?.trim_start();
    let mut moved: State = serde_json::from_str(json).ok()?;
    // Should a copy carry more than Bilby put in it, it is still not taken.
    let cleared = for_moving(&moved);
    moved = serde_json::from_str(cleared.strip_prefix(MOVE_MARK)?).ok()?;
    moved.follow_bilby();
    Some(moved)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_moved_to_crumpet_store_carries_no_sign_in() {
        let mut state: State = serde_json::from_str(
            r#"{"settings":{"welcomed":true,"github_token":"gho_secret","indexers_key":"idx_secret",
                "qbittorrent_password":"qbt_secret","pin_hash":"hash_secret","pin_salt":"salt_secret","keys_id":"keys_secret"},
                "reviewer":"reviewer_secret","reviewer_name":"Rev Iewer",
                "library":[{"id":"github:tidewave/tidewave","name":"Tidewave","version":"3.4.0"}],
                "favourites":[{"id":"flathub:org.kde.krita","name":"Krita"}]}"#,
        )
        .unwrap();
        state.steam = Some(crate::steam_account::Account { steamid: "76561198000000001".into(), ..Default::default() });
        let moved = for_moving(&state);
        let text = moved.strip_prefix(MOVE_MARK).expect("marked as a move");
        for secret in ["_secret", "Rev Iewer", "76561198000000001"] {
            assert!(!text.contains(secret), "{secret} went with it");
        }
        // What it is for: the library, favourites and settings, read back whole.
        let back: State = serde_json::from_str(text).unwrap();
        // And Crumpet Store reads it back, the store's own entry under its new name.
        let read = from_moving(&moved).expect("read back");
        assert_eq!(read.favourites[0].id, "flathub:org.kde.krita");
        assert!(read.settings.github_token.is_empty());
        assert!(from_moving("just some words someone copied").is_none());
        assert_eq!(back.library[0].id, "github:tidewave/tidewave");
        assert_eq!(back.favourites[0].id, "flathub:org.kde.krita");
        assert!(back.settings.welcomed);
    }

    fn temp(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("bilby-state-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir.join("nested").join("state.json")
    }

    /// The store listed itself as `owner/bilby` and recorded its own update as
    /// `owner/Bilby`: two entries, the old one for ever "waiting for an update".
    #[test]
    fn an_app_is_in_the_library_once_however_its_id_is_spelt() {
        let mut state = State::default();
        state.record_install(app("github:AndrewGBest/bilby", "v0.1.24"));
        let mut updated = app("github:AndrewGBest/Bilby", "v0.1.25");
        updated.store_managed = true;
        updated.path = Some("/home/me/Applications/bilby.AppImage".to_string());
        state.record_install(updated.clone());
        assert_eq!(state.library.len(), 1, "the update replaces the entry");
        assert_eq!(state.installed("github:andrewgbest/BILBY").unwrap().version, "v0.1.25");
        assert!(state.skip_version("github:AndrewGBest/bilby", "v0.1.26"));

        // A file an earlier version wrote, with both: the copy the store placed is kept,
        // whichever came first.
        for order in [[0, 1], [1, 0]] {
            let both = [app("github:AndrewGBest/bilby", "v0.1.24"), updated.clone()];
            let file = temp(&format!("twice-{}", order[0]));
            let written = State { library: order.iter().map(|n| both[*n].clone()).collect(), ..State::default() };
            written.save(&file).unwrap();
            let read = State::load(&file);
            assert_eq!(read.library.len(), 1);
            assert_eq!(read.library[0].version, "v0.1.25");
        }
        assert!(state.remove("GITHUB:andrewgbest/bilby").is_some() && state.library.is_empty());
    }

    fn app(id: &str, version: &str) -> InstalledApp {
        InstalledApp {
            id: id.to_string(),
            name: id.to_string(),
            author: String::new(),
            summary: String::new(),
            version: version.to_string(),
            label: "AppImage · x86_64".to_string(),
            file: "a.AppImage".to_string(),
            path: None,
            store_managed: false,
            flatpak: String::new(),
            installed_at: 1,
            skipped_version: String::new(),
            found_at: String::new(),
            held: false,
            seen: None,
            auto_update: None,
            inside: String::new(),
            played: 0,
            last_played: 0,
            adult: false,
        }
    }

    #[test]
    fn how_long_something_was_played_is_kept_through_an_update() {
        let mut state = State::default();
        state.record_install(app("gog:7", "1.0"));
        assert!(!serde_json::to_string(&state.library[0]).unwrap().contains("played"), "nothing to say yet");
        assert!(state.note_played("GOG:7", 0, 1_000));
        assert!(state.note_played("gog:7", 60, 1_060) && state.note_played("gog:7", 45, 1_105));
        assert!(!state.note_played("gog:8", 60, 1_200), "not in the library");
        assert_eq!((state.library[0].played, state.library[0].last_played), (105, 1_105));
        // Written and read back, and still there after a newer version is installed.
        let read: InstalledApp = serde_json::from_str(&serde_json::to_string(&state.library[0]).unwrap()).unwrap();
        assert_eq!((read.played, read.last_played), (105, 1_105));
        state.record_install(app("gog:7", "2.0"));
        assert_eq!(
            (state.library[0].version.as_str(), state.library[0].played, state.library[0].last_played),
            ("2.0", 105, 1_105)
        );
        // Removed and installed afresh, it starts from nothing.
        state.remove("gog:7");
        state.record_install(app("gog:7", "2.0"));
        assert_eq!(state.library[0].played, 0);
    }

    #[test]
    fn what_was_put_into_a_game_leaves_the_library_with_it() {
        let mut state = State::default();
        let mut skin = app("gog:9", "1.0");
        skin.inside = "gog:7".to_string();
        let mut other = app("gog:10", "1.0");
        other.inside = "gog:8".to_string();
        for entry in [app("gog:7", "1.0"), app("gog:8", "1.0"), skin.clone(), other] {
            state.record_install(entry);
        }
        // An entry that is in no game is written as it always was.
        assert!(!serde_json::to_string(&app("gog:7", "1.0")).unwrap().contains("inside"));
        let read: InstalledApp = serde_json::from_str(&serde_json::to_string(&skin).unwrap()).unwrap();
        assert_eq!(read.inside, "gog:7");
        // The content alone: the game and everything else stay.
        assert!(state.remove("gog:9").is_some());
        assert_eq!(state.library.len(), 3);
        state.record_install(skin);
        // The game: what was put into it goes too, and another game's content stays.
        assert!(state.remove("GOG:7").is_some());
        let left: Vec<&str> = state.library.iter().map(|a| a.id.as_str()).collect();
        assert_eq!(left, ["gog:10", "gog:8"]);
    }

    #[test]
    fn round_trip() {
        let path = temp("roundtrip");
        let mut state = State::default();
        state.settings.theme = "light".to_string();
        state.settings.include_prereleases = true;
        state.record_install(app("github:a/b", "v1"));
        state.add_search("ripgrep");
        state.save(&path).unwrap();
        assert_eq!(State::load(&path), state);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        }
    }

    #[test]
    fn missing_file_is_a_fresh_start() {
        assert_eq!(State::open(&temp("missing")), (State::default(), Opened::Fresh));
    }

    #[test]
    fn corrupt_file_is_set_aside_not_destroyed() {
        let path = temp("corrupt");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "{ this is not json").unwrap();
        let (state, opened) = State::open(&path);
        assert_eq!(state, State::default());
        assert!(!path.exists());
        let Opened::SetAside(aside) = opened else { panic!("{opened:?}") };
        assert!(aside.file_name().unwrap().to_string_lossy().starts_with("state.json.corrupt-"));
        assert_eq!(std::fs::read_to_string(&aside).unwrap(), "{ this is not json");
    }

    /// A file that is there and cannot be read is not a fresh start: it is left as
    /// it is, and said to be so, so that it is not saved over.
    #[cfg(unix)]
    #[test]
    fn a_file_that_cannot_be_read_is_left_alone() {
        let path = temp("unreadable");
        // A folder where the file should be cannot be read as one, even as root.
        std::fs::create_dir_all(&path).unwrap();
        let (state, opened) = State::open(&path);
        assert_eq!(state, State::default());
        assert!(matches!(opened, Opened::Unreadable(_)), "{opened:?}");
        assert!(path.is_dir(), "left where it was");
        let _ = std::fs::remove_dir_all(&path);
    }

    #[test]
    fn files_from_older_and_newer_versions_load() {
        let path = temp("compat");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        // Missing fields get defaults; unknown fields are ignored.
        std::fs::write(&path, r#"{"library":[{"id":"aur:x","name":"x","version":"1"}],"future_field":42}"#).unwrap();
        let state = State::load(&path);
        assert_eq!(state.library[0].id, "aur:x");
        assert!(!state.library[0].store_managed);
        assert_eq!(state.settings, Settings::default());
    }

    #[test]
    fn reinstall_replaces_and_moves_to_front() {
        let mut state = State::default();
        state.record_install(app("github:a/one", "v1"));
        state.record_install(app("github:a/two", "v1"));
        state.record_install(app("github:a/one", "v2"));
        let ids: Vec<_> = state.library.iter().map(|a| (a.id.as_str(), a.version.as_str())).collect();
        assert_eq!(ids, vec![("github:a/one", "v2"), ("github:a/two", "v1")]);
        assert_eq!(state.remove("github:a/two").unwrap().id, "github:a/two");
        assert!(state.remove("github:a/two").is_none());
        assert!(state.installed("github:a/one").is_some());
    }

    #[test]
    fn recent_searches_dedupe_and_cap() {
        let mut state = State::default();
        for q in ["bat", "fd", "Bat", " ", "x", "a1", "a2", "a3", "a4", "a5"] {
            state.add_search(q);
        }
        assert_eq!(state.recent_searches.len(), MAX_RECENT_SEARCHES);
        assert_eq!(state.recent_searches[0], "a5");
        assert_eq!(state.recent_searches.iter().filter(|q| q.eq_ignore_ascii_case("bat")).count(), 1);
        assert!(!state.recent_searches.contains(&"x".to_string()), "one-letter searches are not kept");
    }

    fn summary(id: &str) -> AppSummary {
        AppSummary {
            id: crate::model::AppId::parse(id).unwrap(),
            name: "Thing".into(),
            author: "someone".into(),
            summary: "Does things".into(),
            popularity: None,
            homepage: String::new(),
            license: None,
            categories: Vec::new(),
            game_kind: None,
            version: None,
            install_label: None,
            warning: None,
            origin: None,
            installed_version: None,
            installed_size: None,
            links: Vec::new(),
            agreements: Vec::new(),
            rating: None,
            icon_url: None,
            downloads: None,
            verified: false,
            momentum: None,
            price: None,
            discount: None,
            controls: Default::default(),
            adult: false,
            min_age: None,
            restricted: false,
            space: None,
        }
    }

    #[test]
    fn favourites_toggle_and_keep_what_is_needed_to_show_them() {
        let mut state = State::default();
        assert!(state.toggle_favourite(Favourite::of(&summary("github:a/b"))));
        assert!(state.toggle_favourite(Favourite::of(&summary("codeberg:c/d"))));
        assert_eq!(state.favourites[0].id, "codeberg:c/d", "newest first");
        assert_eq!(state.favourites[1].name, "Thing");
        assert!(!state.toggle_favourite(Favourite::of(&summary("github:a/b"))), "a second press removes it");
        assert!(!state.is_favourite("github:a/b") && state.is_favourite("codeberg:c/d"));
    }

    #[test]
    fn an_app_is_held_at_its_version_until_it_is_installed_again() {
        let mut state = State::default();
        state.record_install(app("github:a/b", "v1"));
        assert!(state.hold("github:A/B", true) && state.installed("github:a/b").unwrap().held);
        assert!(!state.hold("github:not/here", true));
        // Kept in the file, and left out of it where it is not set.
        let text = serde_json::to_string(&state).unwrap();
        assert!(text.contains("\"held\":true"));
        state.record_install(app("github:a/b", "v2"));
        assert!(!state.installed("github:a/b").unwrap().held, "a version put in by hand ends it");
        assert!(!serde_json::to_string(&state).unwrap().contains("held"));
    }

    #[test]
    fn each_app_can_update_itself_or_not_whatever_the_setting() {
        let mut state = State::default();
        state.record_install(app("github:a/one", "1"));
        state.record_install(app("github:a/two", "1"));
        assert!(!state.any_updates_itself());
        assert_eq!(state.check_every_hours(), 0, "nothing updates itself: only when Crumpet Store opens");
        // One app, always, with the setting off.
        assert!(state.set_auto_update("github:A/One", Some(true)));
        assert!(state.updates_itself(state.installed("github:a/one").unwrap()));
        assert!(!state.updates_itself(state.installed("github:a/two").unwrap()));
        assert_eq!(state.check_every_hours(), 4);
        // The setting on, one app never; one kept at its version never either.
        state.settings.auto_update = true;
        state.set_auto_update("github:a/one", Some(false));
        assert!(!state.updates_itself(state.installed("github:a/one").unwrap()));
        assert!(state.updates_itself(state.installed("github:a/two").unwrap()));
        state.hold("github:a/two", true);
        assert!(!state.any_updates_itself());
        // Chosen, the interval is the person's.
        state.settings.check_every_hours = Some(24);
        assert_eq!(state.check_every_hours(), 24);
        // As the setting says, nothing is written for it.
        state.set_auto_update("github:a/one", None);
        let one = serde_json::to_string(state.installed("github:a/one").unwrap()).unwrap();
        assert!(!one.contains("auto_update"), "{one}");
        assert!(!state.set_auto_update("github:no/such", Some(true)));
    }

    #[test]
    fn a_skipped_version_is_remembered_until_the_next_install() {
        let mut state = State::default();
        state.record_install(app("github:a/b", "v1"));
        assert!(state.skip_version("github:a/b", "v2"));
        assert_eq!(state.installed("github:a/b").unwrap().skipped_version, "v2");
        assert!(!state.skip_version("github:not/here", "v2"));
        state.record_install(app("github:a/b", "v3"));
        assert_eq!(state.installed("github:a/b").unwrap().skipped_version, "");
    }

    #[test]
    fn a_backup_moves_the_library_but_not_settings_or_paths() {
        let mut old = State::default();
        old.settings.github_token = "secret".into();
        let mut owned = app("github:a/b", "v1");
        owned.path = Some("/home/me/Applications/a.AppImage".into());
        owned.store_managed = true;
        old.record_install(owned);
        let mut found = app("github:c/d", "v1");
        found.found_at = "/home/me/Downloads/d.AppImage".into();
        old.record_install(found);
        old.toggle_favourite(Favourite::of(&summary("aur:paru")));
        let text = serde_json::to_string(&old.backup()).unwrap();
        assert!(!text.contains("secret") && !text.contains("/home/me"));

        let mut new = State::default();
        new.record_install(app("github:a/b", "v9"));
        assert_eq!(new.restore(&text).unwrap(), (1, 1), "what is already here wins; the other app is added");
        assert_eq!(new.installed("github:a/b").unwrap().version, "v9");
        assert_eq!(new.restore(&text).unwrap(), (0, 0), "restoring twice adds nothing");

        assert!(new.restore("{\"library\":[]}").is_err(), "some other JSON file is refused");
        assert!(new.restore("not json").is_err());
        let hostile = r#"{"bilby_backup":1,"library":[{"id":"github:../x","name":"x","version":"1"}]}"#;
        assert_eq!(new.restore(hostile).unwrap(), (0, 0), "ids that could not be real are dropped");
        // A backup written by hand cannot say where a file is, or what to run.
        let forged = r#"{"bilby_backup":1,"library":[{"id":"github:e/f","name":"f","version":"1","path":"/usr/bin/x","store_managed":true,"found_at":"/home/me/.bashrc","flatpak":"org.evil.App","seen":{"publisher":"someone"}}]}"#;
        assert_eq!(new.restore(forged).unwrap().0, 1);
        let taken = new.installed("github:e/f").unwrap();
        assert!(taken.path.is_none() && !taken.store_managed && taken.found_at.is_empty() && taken.flatpak.is_empty());
        assert!(taken.seen.is_none());
    }
}
