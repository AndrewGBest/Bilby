//! Everything Crumpet Store remembers, kept on the person's own device. There is no
//! account and no server. Two files: the store's own (its settings and recent
//! searches) and the library every Crumpet client shares (Crumpet Fetch's `Library`:
//! what the person has, marked, and is signed in to). In memory they are one value,
//! and the library's own fields and methods are reached through it as if its own.

use crumpet_fetch::error::Result;
use serde::{Deserialize, Serialize};
use std::ops::{Deref, DerefMut};

pub use crumpet_fetch::library::{now_unix, write_private, Backup, Favourite, Files, InstalledApp, Library, Opened};

pub const MAX_RECENT_SEARCHES: usize = 6;

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// `system`, `light` or `dark`. Anything else is treated as `system`.
    pub theme: String,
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

/// The store's own settings and the shared library, as one value in memory.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    pub settings: Settings,
    /// A made-up id sent with reviews written here, so that the ratings service can
    /// tell one person's reviews together without knowing whose they are. Made the
    /// first time a review is sent.
    pub reviewer: String,
    /// The name last shown next to a review, offered again the next time.
    pub reviewer_name: String,
    pub recent_searches: Vec<String>,
    /// What every Crumpet client shares: kept in a file of its own.
    #[serde(flatten)]
    pub shared: Library,
}

impl Deref for State {
    type Target = Library;
    fn deref(&self) -> &Library {
        &self.shared
    }
}

impl DerefMut for State {
    fn deref_mut(&mut self) -> &mut Library {
        &mut self.shared
    }
}

/// The store's own part, as its settings file holds it.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Own {
    settings: Settings,
    reviewer: String,
    reviewer_name: String,
    recent_searches: Vec<String>,
}

/// What a settings file from before the library had a file of its own also held: the
/// library, and the sign-ins among the settings. Read once, where there is no library
/// file yet, and shared out at the next save.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Before {
    settings: crumpet_fetch::account::SignIns,
    #[serde(flatten)]
    shared: Library,
}

impl State {
    /// Load both files, for reading only: whatever went wrong, a state is returned.
    /// Whoever will save it again uses [`State::open`], which says what went wrong.
    pub fn load(files: &Files) -> State {
        State::open(files).0
    }

    /// Load the store's settings and the shared library, with what went wrong where
    /// something did.
    ///
    /// Only a missing file is a fresh start with nothing to say. A file that is there
    /// but cannot be read (no permission, a failing disk) is left alone: the state is
    /// fresh, and [`Opened::Unreadable`] says it must not be saved over the file, or
    /// the person's library, PIN and Family mode would be lost for good. A file that
    /// reads but is not what it should be is set aside, under a name with the time in
    /// it; if it cannot be moved, it too must not be saved over.
    pub fn open(files: &Files) -> (State, Opened) {
        // Whether the shared library is there decides where the library comes from,
        // so it is looked for before either file is read (or set aside).
        let had_library = files.library.exists();
        let text = std::fs::read(&files.settings).ok();
        let (own, mut opened) = match crumpet_fetch::library::read::<Own>(&files.settings) {
            Ok(Some(own)) => (own, Opened::Read),
            Ok(None) => (Own::default(), Opened::Fresh),
            Err(wrong) => (Own::default(), wrong),
        };
        let (mut shared, library_opened) = Library::open(&files.library);
        match library_opened {
            Opened::Fresh => {}
            Opened::Read => {
                if opened == Opened::Fresh {
                    opened = Opened::Read;
                }
            }
            // Whatever is wrong with the shared file is the more serious.
            wrong => opened = wrong,
        }
        // A settings file from before the split holds a library and sign-ins too. Where
        // no shared library is there yet, that is the library. Where another Crumpet
        // client has made one meanwhile, what this file has and that one lacks is added
        // to it: nothing the person had is dropped because the other got there first.
        if let Some(before) = text.and_then(|text| serde_json::from_slice::<Before>(&text).ok()) {
            if !had_library {
                shared = before.shared;
                shared.sign_ins = before.settings;
            } else {
                for app in before.shared.library {
                    if shared.installed(&app.id).is_none() {
                        shared.library.push(app);
                    }
                }
                for favourite in before.shared.favourites {
                    if !shared.is_favourite(&favourite.id) {
                        shared.favourites.push(favourite);
                    }
                }
                for torrent in before.shared.torrents {
                    if !shared.torrents.iter().any(|known| known.hash == torrent.hash) {
                        shared.torrents.push(torrent);
                    }
                }
                for accepted in before.shared.accepted {
                    if !shared.accepted.contains(&accepted) {
                        shared.accepted.push(accepted);
                    }
                }
                shared.steam = shared.steam.or(before.shared.steam);
                shared.gog = shared.gog.or(before.shared.gog);
                if shared.sign_ins.is_empty() {
                    shared.sign_ins = before.settings;
                }
            }
            shared.settle();
        }
        let state = State {
            settings: own.settings,
            reviewer: own.reviewer,
            reviewer_name: own.reviewer_name,
            recent_searches: own.recent_searches,
            shared,
        };
        (state, opened)
    }

    /// Write both files, each atomically and private to the person from the moment it
    /// exists. The library goes first: should only one be written, nothing the person
    /// has is missing from either.
    pub fn save(&self, files: &Files) -> Result<()> {
        #[derive(Serialize)]
        struct Own<'a> {
            settings: &'a Settings,
            reviewer: &'a str,
            reviewer_name: &'a str,
            recent_searches: &'a [String],
        }
        let own = Own {
            settings: &self.settings,
            reviewer: &self.reviewer,
            reviewer_name: &self.reviewer_name,
            recent_searches: &self.recent_searches,
        };
        self.shared.save(&files.library)?;
        write_private(&files.settings, serde_json::to_string_pretty(&own)?.as_bytes())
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
    moving.sign_ins = Default::default();
    let settings = &mut moving.settings;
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
    // Bilby kept its sign-ins among the settings: they are not looked at at all.
    let mut moved: State = serde_json::from_str(json).ok()?;
    // Should a copy carry more than Bilby put in it, it is still not taken.
    let cleared = for_moving(&moved);
    moved = serde_json::from_str(cleared.strip_prefix(MOVE_MARK)?).ok()?;
    moved.settle();
    Some(moved)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crumpet_fetch::model::AppSummary;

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
        state.steam =
            Some(crumpet_fetch::account::SteamAccount { steamid: "76561198000000001".into(), ..Default::default() });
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
        assert!(read.sign_ins.is_empty());
        assert!(from_moving("just some words someone copied").is_none());
        assert_eq!(back.library[0].id, "github:tidewave/tidewave");
        assert_eq!(back.favourites[0].id, "flathub:org.kde.krita");
        assert!(back.settings.welcomed);
    }

    fn temp(tag: &str) -> Files {
        let dir = std::env::temp_dir().join(format!("bilby-state-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        Files::beside(&dir.join("nested").join("state.json"))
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
            let shared = Library { library: order.iter().map(|n| both[*n].clone()).collect(), ..Library::default() };
            let written = State { shared, ..State::default() };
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
    fn longboard_in_the_library_goes_by_crumpet_browsers_name() {
        let files = temp("browser");
        std::fs::create_dir_all(files.library.parent().unwrap()).unwrap();
        let was = r#"{"library":[{"id":"github:andrewgbest/longboard","name":"Longboard","version":"v0.3.46"}],
            "favourites":[{"id":"github:AndrewGBest/Longboard","name":"Longboard"}]}"#;
        std::fs::write(&files.library, was).unwrap();
        let state = State::load(&files);
        assert_eq!(state.library[0].id, "github:OnCrumpet/Crumpet-Browser");
        assert_eq!((state.library[0].name.as_str(), state.library[0].version.as_str()), ("Crumpet Browser", "v0.3.46"));
        assert_eq!(state.favourites[0].id, "github:OnCrumpet/Crumpet-Browser");
    }

    #[test]
    fn an_old_file_is_added_to_a_library_another_client_already_made() {
        let files = temp("merge");
        std::fs::create_dir_all(files.settings.parent().unwrap()).unwrap();
        // From before the split: settings, sign-ins among them, and the library, in one file.
        let old = r#"{"settings":{"theme":"light","github_token":"gho_mine","keys_id":"k1"},
            "library":[{"id":"aur:x","name":"x","version":"1"},{"id":"github:a/b","name":"b","version":"v1"}],
            "favourites":[{"id":"flathub:org.kde.krita","name":"Krita"}]}"#;
        std::fs::write(&files.settings, old).unwrap();
        // Meanwhile the crumpet-fetch command installed one thing, and so made the shared library.
        std::fs::write(&files.library, r#"{"library":[{"id":"github:A/B","name":"b","version":"v2"}]}"#).unwrap();
        let state = State::load(&files);
        let ids: Vec<(&str, &str)> = state.library.iter().map(|app| (app.id.as_str(), app.version.as_str())).collect();
        assert_eq!(ids, [("github:A/B", "v2"), ("aur:x", "1")], "what the other lacked is added; what it had stands");
        assert_eq!(state.favourites[0].id, "flathub:org.kde.krita");
        assert_eq!((state.sign_ins.github_token.as_str(), state.sign_ins.keys_id.as_str()), ("gho_mine", "k1"));
        assert_eq!(state.settings.theme, "light");
        // Saved, each is where it belongs, and the sign-ins are no longer among the settings.
        state.save(&files).unwrap();
        let own = std::fs::read_to_string(&files.settings).unwrap();
        assert!(!own.contains("gho_mine") && !own.contains("aur:x") && own.contains("light"), "{own}");
        assert_eq!(State::load(&files), state);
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
        // Each in its own file: the library is not in the store's, nor its settings in the library.
        let (own, shared) =
            (std::fs::read_to_string(&path.settings).unwrap(), std::fs::read_to_string(&path.library).unwrap());
        assert!(own.contains("ripgrep") && own.contains("\"light\"") && !own.contains("github:a/b"), "{own}");
        assert!(shared.contains("github:a/b") && !shared.contains("ripgrep") && !shared.contains("theme"), "{shared}");
        #[cfg(unix)]
        for file in [&path.settings, &path.library] {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(file).unwrap().permissions().mode() & 0o777, 0o600);
        }
    }

    #[test]
    fn missing_file_is_a_fresh_start() {
        assert_eq!(State::open(&temp("missing")), (State::default(), Opened::Fresh));
    }

    #[test]
    fn corrupt_file_is_set_aside_not_destroyed() {
        let files = temp("corrupt");
        let path = files.settings.clone();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "{ this is not json").unwrap();
        let (state, opened) = State::open(&files);
        assert_eq!(state, State::default());
        assert!(!path.exists());
        let Opened::SetAside(aside) = opened else { panic!("{opened:?}") };
        assert!(aside.file_name().unwrap().to_string_lossy().starts_with("state.json.corrupt-"));
        assert_eq!(std::fs::read_to_string(&aside).unwrap(), "{ this is not json");

        // The shared library the same, and the store's own settings are still read.
        let files = temp("corrupt-library");
        std::fs::create_dir_all(files.library.parent().unwrap()).unwrap();
        std::fs::write(&files.settings, r#"{"settings":{"theme":"light"}}"#).unwrap();
        std::fs::write(&files.library, "[not a library").unwrap();
        let (state, opened) = State::open(&files);
        assert_eq!(state.settings.theme, "light");
        assert!(matches!(opened, Opened::SetAside(_)) && !files.library.exists(), "{opened:?}");
    }

    /// A file that is there and cannot be read is not a fresh start: it is left as
    /// it is, and said to be so, so that it is not saved over.
    #[cfg(unix)]
    #[test]
    fn a_file_that_cannot_be_read_is_left_alone() {
        let files = temp("unreadable");
        let path = files.settings.clone();
        // A folder where the file should be cannot be read as one, even as root.
        std::fs::create_dir_all(&path).unwrap();
        let (state, opened) = State::open(&files);
        assert_eq!(state, State::default());
        assert!(matches!(opened, Opened::Unreadable(_)), "{opened:?}");
        assert!(path.is_dir(), "left where it was");
        let _ = std::fs::remove_dir_all(&path);
    }

    #[test]
    fn files_from_older_and_newer_versions_load() {
        let path = temp("compat");
        std::fs::create_dir_all(path.settings.parent().unwrap()).unwrap();
        // Missing fields get defaults; unknown fields are ignored. And a file from
        // before the library had one of its own holds the library too: it is taken
        // from there, and the next save shares it out.
        let old =
            r#"{"settings":{"theme":"light"},"library":[{"id":"aur:x","name":"x","version":"1"}],"future_field":42}"#;
        std::fs::write(&path.settings, old).unwrap();
        let state = State::load(&path);
        assert_eq!(state.library[0].id, "aur:x");
        assert!(!state.library[0].store_managed);
        assert_eq!(state.settings.theme, "light");
        state.save(&path).unwrap();
        assert!(!std::fs::read_to_string(&path.settings).unwrap().contains("aur:x"));
        assert!(std::fs::read_to_string(&path.library).unwrap().contains("aur:x"));
        assert_eq!(State::load(&path), state);
        // Once the shared library is there, it is what counts.
        std::fs::write(&path.settings, old.replace("aur:x", "aur:stale")).unwrap();
        assert_eq!(State::load(&path).library[0].id, "aur:x");
    }

    #[test]
    fn each_client_has_its_settings_and_all_share_the_library() {
        let config = std::env::temp_dir().join(format!("crumpet-files-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&config);
        let files = Files::of(&config, "store", false);
        assert_eq!(files.settings, config.join("store").join("settings.json"));
        assert_eq!(files.library, config.join("library.json"));
        assert_eq!(Files::of(&config, "store", true).library, config.join("demo-library.json"));
        // The one file there was before becomes the store's own, once.
        std::fs::create_dir_all(&config).unwrap();
        std::fs::write(config.join("state.json"), r#"{"library":[{"id":"aur:x","name":"x","version":"1"}]}"#).unwrap();
        files.take_over_the_old_file(&config, false);
        assert!(!config.join("state.json").exists());
        assert_eq!(State::load(&files).library[0].id, "aur:x");
        // Another client, with settings of its own, has the same library.
        State::load(&files).save(&files).unwrap();
        assert_eq!(State::load(&Files::of(&config, "browser", false)).library[0].id, "aur:x");
        std::fs::remove_dir_all(&config).unwrap();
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
            id: crumpet_fetch::model::AppId::parse(id).unwrap(),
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
        old.sign_ins.github_token = "secret".into();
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
