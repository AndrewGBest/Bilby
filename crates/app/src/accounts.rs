//! Signing in to other services (GitHub, Steam, GOG) to raise a limit or to mark what
//! the person already owns.

use crate::pictures::code_image;
use crate::{App, AppWindow, Shell, Store};
use crumpet_fetch::model::{AppId, SourceKind};
use crumpet_fetch::Error;
use crumpet_fetch_install::install;
use slint::{ComponentHandle, SharedString};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

/// The store's sign-in window while it is open, so it can be closed from here.
pub(crate) static SIGNIN_WINDOW: Mutex<Option<std::process::Child>> = Mutex::new(None);

/// The program that shows the sign-in window. On Windows and macOS it is this program
/// run another way; on Linux it is a separate file beside this one, so that the store
/// itself starts on systems without the web engine the window needs.
pub(crate) fn signin_command() -> Option<std::process::Command> {
    let me = std::env::current_exe().ok()?;
    if cfg!(any(windows, target_os = "macos")) {
        let mut command = std::process::Command::new(me);
        command.arg("--signin");
        return Some(command);
    }
    // Only the one beside this program, as every package puts it: one found anywhere
    // else on the PATH could be anyone's, and it is shown the person's sign-in.
    let beside = me.parent().map(|dir| dir.join("crumpet-fetch-signin")).filter(|p| p.is_file());
    beside.map(std::process::Command::new)
}

/// Close the sign-in window, if one is open.
pub(crate) fn close_signin_window() {
    if let Some(mut window) = SIGNIN_WINDOW.lock().unwrap().take() {
        let _ = window.kill();
        let _ = window.wait();
    }
}

/// Show a store's sign-in page (`steam`, `gog`) in the store's own small window and
/// wait for it to hand back its answer, or to be closed.
pub(crate) fn signin_window(site: &str, data_dir: &std::path::Path) -> crumpet_fetch::Result<Option<String>> {
    use std::io::Read;
    use std::process::Stdio;
    let cannot = || {
        let needs = if cfg!(target_os = "linux") {
            " It needs WebKitGTK (the package libwebkit2gtk-4.1) on this system."
        } else {
            ""
        };
        Error::Unsupported(format!("The sign-in window could not be opened.{needs}"))
    };
    // Asking Steam again, unseen (see `refresh_steam_quietly`): never in place of a
    // window the person is using. That one is left alone, and this waits for another time.
    let unseen = site == "steam-refresh"; // (not shown)
                                          // The key's window (see `steam_key`): ends with 5 when Steam did not answer in time.
    let quiet = unseen || site.starts_with("steam-key-");
    let mut command = signin_command().ok_or_else(cannot)?;
    private_folder(data_dir)?;
    command.arg(site).arg("--data-dir").arg(data_dir).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    // Looked at, started and noted under one hold of the lock: no other window can
    // come between, and each knows its own by its number.
    let (mut said, own) = {
        let mut open = SIGNIN_WINDOW.lock().unwrap();
        if unseen && open.is_some() {
            return Err(Error::Cancelled);
        }
        // One sign-in window at a time: starting another closes the first.
        if let Some(mut first) = open.take() {
            let _ = first.kill();
            let _ = first.wait();
        }
        let mut window = command.spawn().map_err(|_| cannot())?;
        let said = window.stdout.take();
        let own = window.id();
        *open = Some(window);
        (said, own)
    };
    let mut line = String::new();
    if let Some(out) = said.as_mut() {
        let _ = out.read_to_string(&mut line);
    }
    // Its own, if it is still the one noted. Gone, or another in its place, means it
    // was closed from the store: the same as the person closing it. (For one nobody
    // sees, that is a sign-in being started: not "nobody signed in".)
    let mine = {
        let mut open = SIGNIN_WINDOW.lock().unwrap();
        if open.as_ref().is_some_and(|window| window.id() == own) {
            open.take()
        } else {
            None
        }
    };
    let Some(mut window) = mine else {
        return if unseen { Err(Error::Cancelled) } else { Ok(None) };
    };
    match window.wait()?.code() {
        Some(0) if !line.trim().is_empty() => Ok(Some(line)),
        // Closed by the person; or, unseen, Steam said nobody is signed in any more.
        Some(3) | Some(4) => Ok(None),
        // Unseen, and no answer in time (no network, Steam away): nothing is known.
        Some(5) if quiet => Err(Error::Network("Steam did not answer.".into())), // (not shown)
        _ => Err(cannot()),
    }
}

/// What the account owns and how long each was played, as one line of the kind a
/// sign-in's window hands back: so that both ways are taken the same way.
fn serde_line(account: &crumpet_fetch_accounts::steam_account::Account) -> String {
    let mut line = serde_json::json!({ "steamid": account.steamid, "owned": account.owned, "played": account.played });
    if let Some(wishlist) = &account.wishlist {
        line["wishlist"] = serde_json::json!(wishlist);
    }
    line.to_string()
}

/// The file Crumpet Browser's answer to a GOG sign-in comes back in, in the folder kept
/// for such answers.
const GOG_HAND_BACK: &str = "gog.json"; // (not shown)

/// How asking Crumpet Browser to sign the person in to GOG went.
enum ViaBrowser {
    /// Not a TV: it was not asked.
    NotTried,
    /// It answered: a code, a no, or (never saying it was asked) that it is too old.
    Answered(crumpet_fetch_accounts::gog_account::HandedBack),
    /// It is not here, and installing it needs the PIN nobody was asked for.
    NeedsPin,
    /// It could not be fetched or started, and why.
    Failed(String),
}

impl App {
    /// Sign in to GitHub with a code: show it, then wait for the person to enter it at
    /// GitHub. The token that comes back is kept exactly like a pasted one.
    /// The keyrings this system can install, its own desktop's first.
    pub(crate) fn keyrings_to_offer(&self) -> Vec<crumpet_fetch::model::AppSummary> {
        let catalog = self.catalog();
        let mut apps = crumpet_fetch_accounts::secrets::keyring_apps(
            &catalog.active_sources(),
            &self.platform.read().unwrap(),
            self.plasma,
        );
        // What each is, in the person's language.
        apps.iter_mut().for_each(|app| app.summary = crate::text::l(&app.summary).to_string());
        apps
    }

    /// From the note that sign-ins are kept in a file: the keyrings to choose from,
    /// shown as a search's results are.
    pub fn find_keyring(self: &Arc<Self>, ui: &AppWindow) {
        let apps = self.keyrings_to_offer();
        if apps.is_empty() {
            return;
        }
        let store = ui.global::<Store>();
        *self.pinned.lock().unwrap() = None;
        *self.kind_filter.lock().unwrap() = None;
        *self.result_filter.lock().unwrap() = None;
        *self.browsing.lock().unwrap() = None;
        self.search_generation.fetch_add(1, Ordering::SeqCst);
        self.close_details(ui);
        store.set_query(SharedString::new());
        store.set_search_error(SharedString::new());
        store.set_page(1);
        let outcome = crumpet_fetch::catalog::SearchOutcome { apps, ..Default::default() };
        self.show_search(ui, "", &outcome);
        store.set_search_note(crate::text::l(
            "Keyring apps for this system. Crumpet Store uses one the next time it starts.",
        ));
    }

    pub fn github_signin(self: &Arc<Self>, ui: &AppWindow) {
        self.github_signin_for(ui, false)
    }

    /// The same, asking GitHub also for leave to write in the person's name when
    /// `writes`: only ever at the moment they ask Crumpet Store to file something for them
    /// (see `same`), which is then sent as soon as the leave is given.
    pub(crate) fn github_signin_for(self: &Arc<Self>, ui: &AppWindow, writes: bool) {
        use crumpet_fetch_accounts::github_login::{self, Poll};
        let scope = if writes { github_login::WRITES } else { "" };
        let generation = self.signin_generation.fetch_add(1, Ordering::SeqCst) + 1;
        let store = ui.global::<Store>();
        store.set_signin_code(SharedString::new());
        store.set_signin_state(1);
        self.job(
            move |app| github_login::start_for(app.catalog().http().as_ref(), scope),
            move |app, ui, started| {
                let store = ui.global::<Store>();
                if app.signin_generation.load(Ordering::SeqCst) != generation {
                    return;
                }
                let code = match started {
                    Ok(code) => code,
                    Err(e) => {
                        store.set_signin_state(0);
                        app.toast(ui, &format!("Could not start signing in: {e}"), true);
                        return;
                    }
                };
                store.set_signin_code(code.user_code.as_str().into());
                store.set_signin_state(2);
                app.job(
                    move |app| {
                        let http = app.catalog().http();
                        let started = std::time::Instant::now();
                        let mut interval = code.interval;
                        loop {
                            // Wait in short steps, so cancelling is noticed promptly.
                            let wait_until = std::time::Instant::now() + std::time::Duration::from_secs(interval);
                            while std::time::Instant::now() < wait_until {
                                if app.signin_generation.load(Ordering::SeqCst) != generation {
                                    return Ok(None);
                                }
                                std::thread::sleep(std::time::Duration::from_millis(200));
                            }
                            if app.signin_generation.load(Ordering::SeqCst) != generation {
                                return Ok(None);
                            }
                            match github_login::poll(http.as_ref(), &code)? {
                                Poll::Done(token) => return Ok(Some(token)),
                                Poll::Pending => {}
                                Poll::SlowDown(seconds) => interval = seconds,
                                Poll::Denied => {
                                    return Err(Error::Unsupported("Signing in was declined at GitHub.".into()))
                                }
                                Poll::Expired => {
                                    return Err(Error::Unsupported(
                                        "The code ran out before it was entered. Try again.".into(),
                                    ))
                                }
                            }
                            if started.elapsed().as_secs() > code.expires_in.max(60) {
                                return Err(Error::Unsupported(
                                    "The code ran out before it was entered. Try again.".into(),
                                ));
                            }
                        }
                    },
                    move |app, ui, outcome: crumpet_fetch::Result<Option<String>>| {
                        if app.signin_generation.load(Ordering::SeqCst) != generation {
                            return;
                        }
                        let store = ui.global::<Store>();
                        store.set_signin_state(0);
                        store.set_signin_code(SharedString::new());
                        match outcome {
                            Ok(Some(token)) => {
                                app.update_state(ui, |state| {
                                    state.settings.github_token = token;
                                    state.settings.github_writes = writes;
                                });
                                app.rebuild_catalog();
                                app.refresh_settings(ui);
                                app.toast(ui, "Signed in to GitHub", false);
                                // What the person was sending when they were asked.
                                if writes && store.get_same_state() == crate::same::ASKING {
                                    app.same_send(ui);
                                }
                                if writes && store.get_vote_state() == crate::recipes::ASKING_LEAVE {
                                    app.vote(ui, store.get_vote_works());
                                }
                            }
                            Ok(None) => {}
                            Err(e) => app.toast(ui, &e.to_string(), true),
                        }
                    },
                );
            },
        );
    }

    /// Does the signed-in Steam account own this app?
    pub fn owns(&self, id: &AppId) -> bool {
        match id.source {
            SourceKind::Steam => self.steam.read().unwrap().as_ref().is_some_and(|account| account.owns_key(&id.key)),
            SourceKind::Gog => self.gog.read().unwrap().as_ref().is_some_and(|account| account.owns_key(&id.key)),
            _ => false,
        }
    }

    /// Sign in to GOG on GOG's own page, in a small window of the store's, to learn
    /// what the account owns. The store receives a one-time code, swaps it for GOG's
    /// key to the account, asks GOG for the list, and keeps both: the list in the
    /// settings, the key where sign-ins are kept.
    pub fn gog_signin(self: &Arc<Self>, ui: &AppWindow) {
        let generation = self.gog_generation.fetch_add(1, Ordering::SeqCst) + 1;
        let via_browser = ui.global::<Store>().get_shell() == Shell::Tv;
        ui.global::<Store>().set_gog_state(1);
        // Nothing of an earlier try is left to be taken for this one's answer.
        self.forget_gog_hand_back();
        let me = self.clone();
        self.job(
            move |app| -> crumpet_fetch::Result<Option<(crumpet_fetch_accounts::gog_account::Account, String)>> {
                use crumpet_fetch_accounts::gog_account;
                // On a TV, GOG's sign-in page is shown by Crumpet Browser, which a remote can
                // drive; where the Crumpet Browser here is from before it knew how, or
                // anywhere else, in the store's own small window.
                let asked = match via_browser {
                    true => app.gog_ask_browser(generation),
                    false => ViaBrowser::NotTried,
                };
                let code = match asked {
                    ViaBrowser::Answered(gog_account::HandedBack::Code(code)) => code,
                    ViaBrowser::Answered(gog_account::HandedBack::Declined) => return Ok(None),
                    // Crumpet Browser could not do it, for whatever reason: said, and the
                    // store's own window opened, which is what a TV had before.
                    other => {
                        let why = match other {
                            ViaBrowser::Answered(_) => Some("The Crumpet Browser on this TV is from before it could sign you in to GOG. Update Crumpet Browser to sign in with the remote. The sign-in window is opening instead.".to_string()),
                            ViaBrowser::NeedsPin => Some("Crumpet Browser, which a remote can drive, is not on this TV, and installing it needs this device's PIN. The sign-in window is opening instead.".to_string()),
                            ViaBrowser::Failed(e) => Some(format!("Crumpet Browser could not be used to sign in ({e}). The sign-in window is opening instead.")),
                            ViaBrowser::NotTried => None,
                        };
                        if let Some(why) = why {
                            let me = me.clone();
                            let _ = app.ui.upgrade_in_event_loop(move |ui| me.toast(&ui, &why, false));
                        }
                        let Some(line) = (app.signin)("gog", &app.dirs.config.join("gog-session"))? else { return Ok(None) };
                        gog_account::code_of(&line).ok_or_else(|| Error::Parse("GOG's answer could not be read.".into()))?
                    }
                };
                gog_account::library(app.catalog().http().as_ref(), &code).map(Some)
            },
            move |app, ui, result| {
                // A Crumpet Browser fetched for this is the person's now, in their library.
                app.record_fetched(ui);
                if app.gog_generation.load(Ordering::SeqCst) != generation {
                    return;
                }
                app.gog_signed_in(ui, result);
            },
        );
    }

    /// Learn the names of what the GOG account owns, for the Library's list of the
    /// person's games that are not installed yet. Asked of GOG's public listing,
    /// without the person's sign-in, and kept in the cache: asked once per game.
    pub(crate) fn name_gog_games(self: &Arc<Self>) {
        let Some(owned) = self.gog.read().unwrap().as_ref().map(|account| account.owned.clone()) else { return };
        let generation = self.gog_generation.load(Ordering::SeqCst);
        self.job(
            move |app| {
                let kept = app.dirs.cache.join("gog-owned.json");
                let still = || app.gog_generation.load(Ordering::SeqCst) == generation;
                crumpet_fetch::gog_titles::of(app.catalog().http().as_ref(), &kept, &owned, &still)
            },
            move |app, ui, titles| {
                // Signed out, or in as someone else, meanwhile: not theirs to show.
                if app.gog_generation.load(Ordering::SeqCst) != generation || app.gog.read().unwrap().is_none() {
                    return;
                }
                *app.gog_titles.lock().unwrap() = titles;
                app.refresh(ui);
                app.load_pictures(ui);
            },
        );
    }

    /// A sign-in to GOG has ended, however it was done (the store's own window,
    /// Crumpet Browser, the person's phone): with the account and GOG's key, with nothing
    /// (closed or called off), or with an error.
    fn gog_signed_in(
        self: &Arc<Self>,
        ui: &AppWindow,
        result: crumpet_fetch::Result<Option<(crumpet_fetch_accounts::gog_account::Account, String)>>,
    ) {
        let store = ui.global::<Store>();
        store.set_gog_state(0);
        store.set_gog_qr(slint::Image::default());
        match result {
            Ok(Some((account, lasting))) => {
                // GOG's key to the account goes where sign-ins are kept, and nowhere
                // else. Kept only now, when the sign-in is known not to have been
                // called off meanwhile: put away earlier, a key would be left there
                // with nobody signed in. And not kept, the person is not signed in:
                // half would be worse.
                if let Err(e) = self.keeper.put(crumpet_fetch_accounts::secrets::GOG, &lasting) {
                    return self.toast(ui, &format!("Could not sign in to GOG: {e}"), true);
                }
                let count = account.owned.len();
                // A working key had for an earlier sign-in is not this one's.
                *self.gog_access.lock().unwrap() = None;
                self.store_played.lock().unwrap().retain(|id, _| !id.starts_with("gog:"));
                *self.gog.write().unwrap() = Some(account.clone());
                self.share_gog_library();
                self.update_state(ui, |state| state.gog = Some(account));
                self.refresh_settings(ui);
                self.refresh(ui);
                self.name_gog_games();
                self.tell_gog_playtime();
                self.toast(ui, &format!("Signed in to GOG. {count} games are in your library."), false);
                // What is on the wishlist there, now rather than at the next look.
                self.look_at_wishlists_now();
            }
            // Closed or cancelled: nothing changes.
            Ok(None) => {}
            Err(e) => self.toast(ui, &format!("Could not read your GOG library: {e}"), true),
        }
    }

    /// Sign in to GOG on a TV with the person's phone: the TV shows a code to scan,
    /// the phone signs in on GOG's own page in its own browser, and what GOG's
    /// sign-in ends with comes back sealed so that only this TV can read it (see
    /// `crumpet_fetch_accounts::sealed`). For a TV with a remote and no keyboard, and for whoever
    /// would rather not type a password with one.
    pub fn gog_signin_phone(self: &Arc<Self>, ui: &AppWindow) {
        use crumpet_fetch::handoff;
        use crumpet_fetch_accounts::sealed;
        let generation = self.gog_generation.fetch_add(1, Ordering::SeqCst) + 1;
        let store = ui.global::<Store>();
        // The page the TV answers with itself says only where to look and that it worked.
        let page = handoff::Page {
            what: crate::i18n::tr("Scan the code on your TV to sign in."),
            send: String::new(),
            done: crate::i18n::tr("Sent. Look at your TV."),
            sealed: true,
        };
        let made = sealed::Seal::new().and_then(|seal| Ok((seal, handoff::start(page)?)));
        let (seal, waiting) = match made {
            Ok(made) => made,
            Err(e) => {
                return self.toast(
                    ui,
                    &format!("Couldn't start the sign-in for your phone: {e}. Is this TV on your home network?"),
                    true,
                )
            }
        };
        let to = waiting.url().trim_start_matches("http://").to_string(); // (not shown)
        let address = seal.address(&to, "gog", crate::i18n::language()); // (not shown)
        store.set_gog_qr(code_image(&address));
        store.set_gog_state(3);
        if let Some(scanned) = &self.scanned {
            scanned(&address);
        }
        self.job(
            move |app| -> crumpet_fetch::Result<Option<(crumpet_fetch_accounts::gog_account::Account, String)>> {
                use crumpet_fetch_accounts::gog_account;
                let started = std::time::Instant::now();
                // The page answers for ten minutes; so long is waited, unless the
                // person stops it first.
                // Only what this TV's own key sealed is taken for a code. Anything
                // else that arrives (made up by someone who saw the address go by)
                // is passed over, a few times, and the phone's own waited for.
                let mut made_up = 0;
                let code = loop {
                    if app.gog_generation.load(Ordering::SeqCst) != generation {
                        return Ok(None);
                    }
                    if let Some(sent) = waiting.take() {
                        let opened = seal
                            .open(&sent)
                            .and_then(|code| gog_account::code_of(&serde_json::json!({ "code": code }).to_string()));
                        match opened {
                            Some(code) => break code,
                            None => made_up += 1,
                        }
                        if made_up >= 20 {
                            return Err(Error::Unsupported(
                                "What came from your phone was not sealed for this TV. Scan the code again.".into(),
                            ));
                        }
                        continue;
                    }
                    // (Under test a stand-in plays the phone, and is given a moment.)
                    let patience = std::time::Duration::from_secs(if app.inline { 5 } else { 600 });
                    if started.elapsed() > patience {
                        return Err(Error::Unsupported("Nothing came from your phone. Try again.".into()));
                    }
                    std::thread::sleep(std::time::Duration::from_millis(300));
                };
                gog_account::library(app.catalog().http().as_ref(), &code).map(Some)
            },
            move |app, ui, result| {
                if app.gog_generation.load(Ordering::SeqCst) != generation {
                    return;
                }
                app.gog_signed_in(ui, result);
            },
        );
    }

    /// Tell the catalog which GOG games the person owns, so that it offers their
    /// installers: after signing in or out, at the start, and whenever the catalog is
    /// made anew.
    pub(crate) fn share_gog_library(&self) {
        let owned = self.gog.read().unwrap().as_ref().map(|account| account.owned.clone()).unwrap_or_default();
        self.catalog().set_gog_owned(owned);
    }

    /// Before a game from the person's GOG library is installed: GOG's lasting key is
    /// swapped for a working one, the new lasting key is kept in place of the old
    /// (GOG gives a new one each time, and the old stops working), and the working
    /// one is lent to the install. Whoever calls takes it back when the install is
    /// over (`gog_account::take_back`).
    pub(crate) fn lend_gog_key(&self) -> crumpet_fetch::Result<()> {
        // An install may go on for most of the hour a key is good for: it gets one
        // that is new, or nearly.
        let access = self.gog_working_key(std::time::Duration::from_secs(5 * 60), true)?;
        crumpet_fetch_accounts::gog_account::lend(&access);
        Ok(())
    }

    /// GOG's working key for the account, good for an hour: the one had no longer
    /// ago than `no_older_than`, or else the lasting key is swapped for a new pair,
    /// and the new lasting one kept in place of the old.
    ///
    /// One at a time: GOG gives a new lasting key with every swap and retires the
    /// old, so two swaps at once with the same key would leave the person signed
    /// out. And nothing is kept where the person has signed out meanwhile.
    pub(crate) fn gog_working_key(
        &self,
        no_older_than: std::time::Duration,
        for_an_install: bool,
    ) -> crumpet_fetch::Result<String> {
        use crumpet_fetch_accounts::{gog_account, secrets};
        let _one_at_a_time = self.gog_renewing.lock().unwrap_or_else(|e| e.into_inner());
        let generation = self.gog_generation.load(Ordering::SeqCst);
        if let Some((access, had)) = self.gog_access.lock().unwrap().as_ref() {
            if had.elapsed() < no_older_than {
                return Ok(access.clone());
            }
        }
        let signed_out = || Error::Unsupported("Sign in to GOG in Settings to install the games you own there.".into());
        let lasting = self.keeper.take(secrets::GOG).ok_or_else(signed_out)?;
        let keys = gog_account::renew(self.catalog().http().as_ref(), &lasting)?;
        // Signed out, or in as someone else, while GOG was being asked: these keys
        // are that earlier sign-in's, and are neither kept nor used.
        if self.gog_generation.load(Ordering::SeqCst) != generation {
            return Err(signed_out());
        }
        // Kept before anything else is done with it. Where it cannot be kept (the
        // keyring is locked, or does not answer), the old one no longer works and the
        // person is in truth signed out: the install they asked for goes ahead with
        // the working key in hand, and they are told, not left to find out.
        if let Err(e) = self.keeper.put(secrets::GOG, &keys.lasting) {
            if for_an_install {
                crumpet_fetch_install::install::journal::note(format!(
                    "Your GOG sign-in could not be kept ({e}). This install goes on; sign in to GOG again in Settings before the next."
                ));
            }
        }
        *self.gog_access.lock().unwrap() = Some((keys.access.clone(), std::time::Instant::now()));
        Ok(keys.access)
    }

    /// Ask Crumpet Browser to sign the person in to GOG and hand back the one-time code
    /// GOG's page ends with. Crumpet Browser asks the person first, in its own words. That
    /// Crumpet Browser cannot be had or used (no such thing on this system, nothing to
    /// fetch it with, an error starting it) is an answer too, not a failed sign-in.
    fn gog_ask_browser(&self, generation: u64) -> ViaBrowser {
        use crumpet_fetch_accounts::gog_account;
        let going = || self.gog_generation.load(Ordering::SeqCst) == generation;
        // Installing is behind the PIN where one is set, and nobody was asked for it here.
        if install::find_tv_browser(&self.dirs).is_none() && self.needs_pin_to_install("") {
            return ViaBrowser::NeedsPin;
        }
        let asked = (|| -> crumpet_fetch::Result<gog_account::HandedBack> {
            let browser = self.ensure_browser(&mut |_, _| going())?;
            // The answer comes back as a file only this user can read, removed once read.
            let dir = self.dirs.cache.join("hand-back");
            std::fs::create_dir_all(&dir)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
            }
            let file = dir.join(GOG_HAND_BACK);
            self.forget_gog_hand_back();
            (self.runner)(&browser.program, &browser.args_writing(&gog_account::browser_args(&file), &dir))?;
            // A Crumpet Browser that knows the request says so as soon as it has started.
            // (Under test nothing is started, and nothing is waited for.)
            let understood_within = std::time::Duration::from_millis(if self.inline { 150 } else { 25_000 });
            gog_account::await_hand_back(&file, understood_within, std::time::Duration::from_secs(600), &going)
        })();
        self.forget_gog_hand_back();
        match asked {
            Ok(answer) => ViaBrowser::Answered(answer),
            // Stopped by the person while Crumpet Browser was being fetched: a no.
            Err(Error::Cancelled) => ViaBrowser::Answered(gog_account::HandedBack::Declined),
            Err(e) => ViaBrowser::Failed(e.to_string()),
        }
    }

    /// Remove what a hand-back from Crumpet Browser may have left: its answer (GOG's
    /// one-time code) and the mark that said it was asked. Done before asking, after
    /// the answer is read, when the person stops waiting, and on signing out: a
    /// Crumpet Browser that answers late, to nobody, must not leave a code lying there.
    fn forget_gog_hand_back(&self) {
        let dir = self.dirs.cache.join("hand-back");
        let _ = std::fs::remove_file(dir.join(GOG_HAND_BACK));
        let _ = std::fs::remove_file(dir.join(format!("{GOG_HAND_BACK}.asked")));
    }

    /// Stop waiting for a GOG sign-in, closing the sign-in window if it is open.
    pub fn gog_cancel(&self, ui: &AppWindow) {
        self.gog_generation.fetch_add(1, Ordering::SeqCst);
        self.forget_gog_hand_back();
        close_signin_window();
        ui.global::<Store>().set_gog_state(0);
        ui.global::<Store>().set_gog_qr(slint::Image::default());
    }

    /// Forget the GOG account: what it owns, and the sign-in window's own data.
    pub fn gog_signout(&self, ui: &AppWindow) {
        self.gog_generation.fetch_add(1, Ordering::SeqCst);
        self.forget_gog_hand_back();
        *self.gog.write().unwrap() = None;
        // Its working key is let go of, and what GOG said of its playing.
        *self.gog_access.lock().unwrap() = None;
        self.store_played.lock().unwrap().retain(|id, _| !id.starts_with("gog:"));
        // What it owned is no longer shown, nor kept.
        self.gog_titles.lock().unwrap().clear();
        let _ = std::fs::remove_file(self.dirs.cache.join("gog-owned.json"));
        self.gog_game_keys.lock().unwrap().clear();
        self.galaxy_signed_out();
        self.forget_gog_playtime();
        let gog = "gog:"; // (not shown)
        crate::achievements::clear_achievements_of(ui, gog);
        // Before the save, which writes down a key the keyring could not be told to
        // forget, to be forgotten at the next start.
        self.keeper.forget(crumpet_fetch_accounts::secrets::GOG);
        self.share_gog_library();
        self.update_state(ui, |state| state.gog = None);
        let _ = std::fs::remove_dir_all(self.dirs.config.join("gog-session"));
        self.refresh_settings(ui);
        self.refresh(ui);
        self.toast(ui, "Signed out of GOG on this device", false);
    }

    /// Sign in to Steam on Steam's own page, to learn what the account owns. On a TV
    /// the page is shown by Crumpet Browser, which a remote can drive; elsewhere in a small
    /// window of the store's own. Either way the store receives only the account's
    /// number and the ids of what it owns.
    pub fn steam_signin(self: &Arc<Self>, ui: &AppWindow) {
        let generation = self.steam_generation.fetch_add(1, Ordering::SeqCst) + 1;
        let store = ui.global::<Store>();
        let via_browser = store.get_shell() == Shell::Tv;
        store.set_steam_state(if via_browser { 2 } else { 1 });
        self.job(
            move |app| app.steam_ask(via_browser, generation),
            move |app, ui, result| {
                app.record_fetched(ui);
                if app.steam_generation.load(Ordering::SeqCst) != generation {
                    return;
                }
                ui.global::<Store>().set_steam_state(0);
                match result {
                    Ok(Some(account)) => {
                        app.steam_signed_in(ui, account);
                        // In Crumpet Store's own window: a key to keep the hours up to date
                        // can be had from Steam's page there, on the person's word.
                        if !via_browser {
                            app.offer_steam_key(ui);
                        }
                    }
                    // Closed, declined or cancelled: nothing changes.
                    Ok(None) => {}
                    Err(e) => app.toast(ui, &e.to_string(), true),
                }
            },
        );
    }

    /// What a finished Steam sign-in leaves behind, whichever way it was done.
    pub fn steam_signed_in(self: &Arc<Self>, ui: &AppWindow, account: crumpet_fetch_accounts::steam_account::Account) {
        let count = account.owned.len();
        self.key_for_another_account(ui, &account.steamid);
        // Signed in just now: the next quiet look is a day away, and nothing is owed.
        self.note_steam_refreshed(crumpet_fetch::state::now_unix(), "ok");
        self.take_steam_account(ui, account, false);
        self.toast(ui, &format!("Signed in to Steam. {count} games and tools are in your library."), false);
    }

    /// What Steam said of the account (at a sign-in, or when asked again unseen): what
    /// it owns, kept with the settings, and how long each game was played, kept apart.
    fn take_steam_account(
        self: &Arc<Self>,
        ui: &AppWindow,
        account: crumpet_fetch_accounts::steam_account::Account,
        asked_again: bool,
    ) {
        // How long each game was played, where the sign-in learnt it: kept in a file
        // of its own on this device, and put together with what Steam's own files
        // here say. Asked again and given no times (Steam was slow to answer that
        // part), the times there were stay: only a new sign-in starts afresh.
        let file = self.steam_played_file();
        if account.played.is_empty() {
            if !asked_again {
                let _ = std::fs::remove_file(&file);
            }
        } else {
            let _ = crumpet_fetch_accounts::steam_played::keep(&file, &account.played);
        }
        self.store_played.lock().unwrap().retain(|id, _| !id.starts_with("steam:"));
        self.read_steam_playtime();
        let wishlist = account.wishlist.clone();
        *self.steam.write().unwrap() = Some(account.clone());
        self.update_state(ui, |state| state.steam = Some(account));
        self.refresh_settings(ui);
        self.refresh(ui);
        // What is new on the wishlist, where Steam said (after what is owned is known,
        // so that a game bought is not brought).
        if let Some(wishlist) = wishlist {
            self.bring_in_wishlist(SourceKind::Steam, wishlist.iter().map(u32::to_string).collect());
        }
    }

    /// Where it is noted when Steam was last asked again unseen, and what came of it:
    /// "ok", "nobody" (Steam no longer knew the sign-in), or "asked" (no answer).
    fn steam_refreshed_file(&self) -> std::path::PathBuf {
        self.dirs.config.join("steam-refreshed")
    }

    fn note_steam_refreshed(&self, at: u64, outcome: &str) {
        let _ = std::fs::write(self.steam_refreshed_file(), format!("{at} {outcome}"));
    }

    pub(crate) fn steam_refreshed(&self) -> Option<(u64, String)> {
        let text = std::fs::read_to_string(self.steam_refreshed_file()).ok()?;
        let (at, outcome) = text.trim().split_once(' ')?;
        Some((at.parse().ok()?, outcome.to_string()))
    }

    /// Ask Steam again, with nothing on screen, for what the account owns and how
    /// long each game was played: as the browser sign-in did, in the same window, now
    /// unseen and still signed in. About once a day, and only where the person signed
    /// in that way on this device (the window keeps Steam's session in its own
    /// folder). No key reaches Crumpet Store: the window asks, and hands on numbers.
    ///
    /// Where Steam no longer knows the sign-in, Settings says so, and nothing else is
    /// shown: the hours stay as they were.
    pub fn refresh_steam_quietly(self: &Arc<Self>, ui: &AppWindow) {
        const EVERY: u64 = 20 * 60 * 60;
        let session = self.dirs.config.join("steam-session");
        let Some(steamid) = self.steam.read().unwrap().as_ref().map(|account| account.steamid.clone()) else { return };
        // With a key kept, Steam is asked with it (see `steam_key`); else, the window's
        // own session, where the person signed in that way.
        let keyed = self.steam_key_kept().is_some() && self.steam_key_account().as_deref() == Some(steamid.as_str());
        if !(keyed || session.is_dir()) || ui.global::<Store>().get_steam_state() != 0 {
            return;
        }
        let now = crumpet_fetch::state::now_unix();
        if self.steam_refreshed().is_some_and(|(at, _)| now.saturating_sub(at) < EVERY) {
            return;
        }
        // Noted before asking: a window that cannot be made is not tried again
        // every quarter of an hour.
        self.note_steam_refreshed(now, "asked");
        let generation = self.steam_generation.load(Ordering::SeqCst);
        self.job(
            {
                let steamid = steamid.clone();
                move |app| {
                    if keyed {
                        if let Some(key) = app.keeper.take(crumpet_fetch_accounts::secrets::STEAM_KEY) {
                            let http = app.catalog().http();
                            match crumpet_fetch_accounts::steam_qr::owned_with_key(http.as_ref(), &key, &steamid) {
                                Ok(account) => {
                                    let before = app.steam.read().unwrap().clone();
                                    return Ok(Some(serde_line(&account.keeping_what_was_owned(before.as_ref()))));
                                }
                                // Steam no longer takes the key (taken away on its page, say):
                                // the window's way, where there is one, and said in Settings.
                                Err(Error::Status { code: 401 | 403, .. }) => {
                                    app.key_refused.store(true, Ordering::SeqCst);
                                }
                                Err(e) => return Err(e),
                            }
                        }
                    }
                    if !session.is_dir() {
                        return Err(Error::Cancelled);
                    }
                    (app.signin)("steam-refresh", &session)
                }
            },
            move |app, ui, answer: crumpet_fetch::Result<Option<String>>| {
                // Signed out, or in again, meanwhile: this answer is not theirs.
                if app.steam_generation.load(Ordering::SeqCst) != generation {
                    return;
                }
                // Steam no longer took the key: forgotten and said, however the window's
                // way went (or whether there was one).
                if app.key_refused.swap(false, Ordering::SeqCst) {
                    app.say_key_refused(ui);
                }
                match answer {
                    Ok(Some(line)) => {
                        // Only the same account's word: the window's session could be
                        // someone else's after a sign-in another way.
                        let Some(account) =
                            crumpet_fetch_accounts::steam_account::parse(&line).filter(|a| a.steamid == steamid)
                        else {
                            return;
                        };
                        app.note_steam_refreshed(now, "ok");
                        app.take_steam_account(ui, account, true);
                    }
                    Ok(None) => {
                        app.note_steam_refreshed(now, "nobody");
                        app.refresh_settings(ui);
                    }
                    // Started a sign-in meanwhile, or no window could be made: another time.
                    Err(Error::Cancelled) => {
                        let _ = std::fs::remove_file(app.steam_refreshed_file());
                    }
                    Err(_) => {}
                }
            },
        );
    }

    /// Steam no longer took the key kept: said in Settings, and the key forgotten.
    fn say_key_refused(self: &Arc<Self>, ui: &AppWindow) {
        self.keeper.forget(crumpet_fetch_accounts::secrets::STEAM_KEY);
        let _ = std::fs::remove_file(self.steam_key_marker());
        let store = ui.global::<Store>();
        store.set_steam_key_state(5);
        store.set_steam_key_note(crate::text::l("Steam no longer takes the key Crumpet Store kept, so it is forgotten. Your hours are still brought up to date each day while Steam keeps you signed in here."));
    }

    /// Sign in to Steam with a code: draw it, and wait for the person to scan it with
    /// the Steam app on their phone and approve there.
    pub fn steam_signin_qr(self: &Arc<Self>, ui: &AppWindow) {
        use crumpet_fetch_accounts::steam_qr;
        let generation = self.steam_generation.fetch_add(1, Ordering::SeqCst) + 1;
        let store = ui.global::<Store>();
        store.set_steam_qr(slint::Image::default());
        store.set_steam_qr_scanned(false);
        store.set_steam_state(3);
        self.job(
            |app| steam_qr::start(app.catalog().http().as_ref(), "Crumpet Store"),
            move |app, ui, started| {
                if app.steam_generation.load(Ordering::SeqCst) != generation {
                    return;
                }
                match started {
                    Ok(session) => {
                        ui.global::<Store>().set_steam_qr(code_image(&session.challenge_url));
                        app.steam_qr_wait(session, generation, std::time::Instant::now());
                    }
                    Err(e) => {
                        ui.global::<Store>().set_steam_state(0);
                        app.toast(ui, &format!("Could not start signing in to Steam: {e}"), true);
                    }
                }
            },
        );
    }

    /// Ask Steam once, after the wait it asks for, whether the code was approved; then
    /// show what changed and ask again.
    pub(crate) fn steam_qr_wait(
        self: &Arc<Self>,
        mut session: crumpet_fetch_accounts::steam_qr::Session,
        generation: u64,
        since: std::time::Instant,
    ) {
        use crumpet_fetch_accounts::steam_qr::{self, Poll};
        let shown = session.challenge_url.clone();
        self.job(
            move |app| {
                // Wait in short steps, so cancelling is noticed promptly.
                let until = std::time::Instant::now() + std::time::Duration::from_secs(session.interval);
                while std::time::Instant::now() < until && app.steam_generation.load(Ordering::SeqCst) == generation {
                    std::thread::sleep(std::time::Duration::from_millis(200));
                }
                if app.steam_generation.load(Ordering::SeqCst) != generation {
                    return (session, Ok(Poll::Expired));
                }
                let answer = steam_qr::poll(app.catalog().http().as_ref(), &mut session);
                (session, answer)
            },
            move |app, ui, (session, answer)| {
                if app.steam_generation.load(Ordering::SeqCst) != generation {
                    return;
                }
                let store = ui.global::<Store>();
                let stop = |message: &str| {
                    store.set_steam_state(0);
                    store.set_steam_qr(slint::Image::default());
                    app.toast(ui, message, true);
                };
                match answer {
                    Ok(Poll::Done(account)) => {
                        store.set_steam_state(0);
                        store.set_steam_qr(slint::Image::default());
                        app.steam_signed_in(ui, account);
                    }
                    Ok(Poll::Waiting { .. }) if since.elapsed().as_secs() > 300 => {
                        stop("Nobody scanned the code in five minutes. Try again when you are ready.")
                    }
                    Ok(Poll::Waiting { scanned }) => {
                        store.set_steam_qr_scanned(scanned);
                        if session.challenge_url != shown {
                            store.set_steam_qr(code_image(&session.challenge_url));
                        }
                        app.steam_qr_wait(session, generation, since);
                    }
                    Ok(Poll::Expired) => {
                        stop("The code ran out, or the sign-in was refused in the Steam app. Try again.")
                    }
                    Err(e) => stop(&e.to_string()),
                }
            },
        );
    }

    pub(crate) fn steam_ask(
        &self,
        via_browser: bool,
        generation: u64,
    ) -> crumpet_fetch::Result<Option<crumpet_fetch_accounts::steam_account::Account>> {
        use crumpet_fetch_accounts::steam_account;
        if !via_browser {
            let line = (self.signin)("steam", &self.dirs.config.join("steam-session"))?;
            return line
                .map(|line| {
                    steam_account::parse(&line).ok_or_else(|| Error::Parse("Steam's answer could not be read.".into()))
                })
                .transpose();
        }
        let going = || self.steam_generation.load(Ordering::SeqCst) == generation;
        // Installing is behind the PIN where one is set, and nobody was asked for it here.
        // Never cleared: nobody was asked for the PIN for this.
        if install::find_tv_browser(&self.dirs).is_none() && self.needs_pin_to_install("") {
            return Err(Error::Unsupported(
                "On a TV you sign in to Steam in Crumpet Browser, a browser for TVs. Installing it needs this device's PIN: open Crumpet Browser's page, install it there, then sign in.".into(),
            ));
        }
        // Not there yet: fetched first, without the person having to go and get it.
        let browser = self.ensure_browser(&mut |_, _| going())?;
        // The answer comes back as a file only this user can read, removed once read.
        let dir = self.dirs.cache.join("hand-back");
        std::fs::create_dir_all(&dir)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
        }
        let file = dir.join("steam.json");
        let _ = std::fs::remove_file(&file);
        (self.runner)(&browser.program, &browser.args_writing(&steam_account::browser_args(&file), &dir))?;
        let answer = steam_account::await_hand_back(&file, std::time::Duration::from_secs(600), &going);
        let _ = std::fs::remove_file(&file);
        answer
    }

    /// Stop waiting for a Steam sign-in, closing the sign-in window if it is open.
    pub fn steam_cancel(&self, ui: &AppWindow) {
        self.steam_generation.fetch_add(1, Ordering::SeqCst);
        close_signin_window();
        ui.global::<Store>().set_steam_state(0);
    }

    /// Forget the Steam account: what it owns, and the sign-in window's own data.
    pub fn steam_signout(self: &Arc<Self>, ui: &AppWindow) {
        self.steam_generation.fetch_add(1, Ordering::SeqCst);
        *self.steam.write().unwrap() = None;
        self.update_state(ui, |state| state.steam = None);
        // A window asking Steam again, unseen, holds that folder: it is closed first,
        // or the session would stay on disk (on Windows the folder cannot go while
        // it is in use).
        close_signin_window();
        // The key kept to keep the hours up to date goes too (taken away on Steam where
        // Crumpet Store made it, in the window, before its session goes).
        let _ = std::fs::remove_file(self.dirs.config.join("steam-key-declined"));
        if self.steam_key_kept().is_some() {
            self.remove_steam_key(ui, true);
        } else {
            let _ = std::fs::remove_dir_all(self.dirs.config.join("steam-session"));
        }
        let _ = std::fs::remove_file(self.steam_refreshed_file());
        // What the sign-in learnt of the account's playing goes with it. What the
        // Steam app's own files on this device say is no sign-in's: read again.
        let _ = std::fs::remove_file(self.steam_played_file());
        self.store_played.lock().unwrap().retain(|id, _| !id.starts_with("steam:"));
        ui.global::<Store>().set_played(self.played_text(ui.global::<Store>().get_app().id.as_str()));
        crate::achievements::clear_achievements_of(ui, "steam:"); // (not shown)
        self.read_steam_playtime();
        self.refresh_settings(ui);
        self.refresh(ui);
        self.toast(ui, "Signed out of Steam on this device", false);
    }

    /// Stop waiting for a sign-in.
    pub fn github_cancel(&self, ui: &AppWindow) {
        self.signin_generation.fetch_add(1, Ordering::SeqCst);
        let store = ui.global::<Store>();
        store.set_signin_state(0);
        store.set_signin_code(SharedString::new());
    }
}

/// A folder for a sign-in window's data, private to the person: it holds the
/// store's cookies, which sign in as them, and the files the web engine writes in
/// it take the folder's word for who may look.
pub(crate) fn private_folder(folder: &std::path::Path) -> std::io::Result<()> {
    std::fs::create_dir_all(folder)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}
