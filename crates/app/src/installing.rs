//! Downloading and installing: the button, the queue, what an app needs first, and
//! reporting how it went.

use crate::cards::HIDDEN_BASE;
use crate::gate::Guarded;
use crate::options::Picked;
use crate::state::{now_unix, InstalledApp};
use crate::text::{l, plural};
use crate::{App, AppWindow, Store, Waiting, ICON_PNG};
use crumpet_fetch::catalog::UpdateStatus;
use crumpet_fetch::model::{AppId, AppSummary, SourceKind};
use crumpet_fetch::platform::{FormFactor, Os};
use crumpet_fetch::Error;
use crumpet_fetch_install::install::{self, Action, Dirs};
use slint::{ComponentHandle, SharedString};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::Arc;

/// Would installing this accept licences the person has not read yet? (winget's, which
/// it is told to accept.)
fn owes_licences(
    app: &crumpet_fetch::model::AppSummary,
    plan: &install::InstallPlan,
    accepted: &[crumpet_fetch::agreements::Accepted],
) -> bool {
    use crumpet_fetch::agreements::{self, How};
    plan.action == Action::RunCommand
        && app.id.source == crumpet_fetch::model::SourceKind::Winget
        && !agreements::not_yet(&agreements::of_app(app, How::Winget), accepted).is_empty()
}

impl App {
    /// Fetch a file the store would not install on this device. It is checked like any
    /// other download and shown in the downloads folder; nothing is run or recorded.
    pub fn download_hidden(self: &Arc<Self>, ui: &AppWindow, index: i32) {
        let store = ui.global::<Store>();
        // One such download at a time, and none while this page's own install runs.
        if store.get_install_state() == 1 || self.hidden_downloads.load(Ordering::SeqCst) > 0 {
            return;
        }
        let id = store.get_app().id.to_string();
        let asset = {
            let current = self.current.lock().unwrap();
            let Some(release) = current.release() else { return };
            let Some(hidden) = release.hidden.get(index.max(0) as usize) else { return };
            hidden.asset.clone()
        };
        // Past any real option's index, so no install button takes it for its own.
        store.set_install_index(HIDDEN_BASE + index);
        store.set_install_state(1);
        store.set_install_progress(0.0);
        let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
        *self.cancel_hidden.lock().unwrap() = cancel.clone();
        *self.install_started.lock().unwrap() = Some(std::time::Instant::now());
        self.hidden_downloads.fetch_add(1, Ordering::SeqCst);
        let kept = asset.clone();
        self.job(
            move |app| {
                let http = app.catalog().http();
                let mut progress = |_: u64, _: Option<u64>| !cancel.load(Ordering::SeqCst);
                // A GOG game's installer for another system is fetched with the
                // person's sign-in, like one that is installed here.
                let from_gog =
                    asset.info.as_ref().is_some_and(|info| info.format == crumpet_fetch::asset::Format::GogGame);
                if from_gog {
                    app.lend_gog_key()?;
                }
                let done = install::execute(
                    &install::save_only(),
                    &asset,
                    http.as_ref(),
                    &app.dirs_with(None),
                    app.opener.as_ref(),
                    &mut progress,
                );
                if from_gog {
                    crumpet_fetch_accounts::gog_account::take_back();
                }
                done
            },
            move |app, ui, result| {
                app.hidden_downloads.fetch_sub(1, Ordering::SeqCst);
                // The page says it is done only where it still shows this download: on
                // another app's page an install of its own may be under way.
                let store = ui.global::<Store>();
                let here = store.get_app().id.as_str().eq_ignore_ascii_case(&id);
                if here && store.get_install_index() == HIDDEN_BASE + index {
                    store.set_install_state(0);
                }
                match result {
                    Ok(outcome) => app.toast(ui, &outcome.message, false),
                    Err(Error::Cancelled) => {
                        // What had come is not wanted, and nothing here carries it on.
                        install::discard_unfinished(&install::save_only(), &kept, &app.dirs_with(None));
                        app.toast(ui, "Download cancelled", false)
                    }
                    Err(e) => app.toast(ui, &format!("Download failed: {e}"), true),
                }
            },
        );
    }

    /// Is Steam missing from this device? (It has no library of games anywhere.)
    pub(crate) fn lacks_steam(&self) -> bool {
        let os = self.platform.read().unwrap().os;
        self.steam_libraries.clone().unwrap_or_else(|| crumpet_fetch::source::steam::default_libraries(os)).is_empty()
    }

    /// Is this the app being downloaded right now?
    pub(crate) fn installing_is(&self, id: &str) -> bool {
        self.installing.lock().unwrap().as_ref().is_some_and(|(busy, _)| busy.eq_ignore_ascii_case(id))
    }

    pub fn install(self: &Arc<Self>, ui: &AppWindow, index: i32) {
        let store = ui.global::<Store>();
        if store.get_install_state() == 1 {
            return;
        }
        // Already waiting its turn: asking again takes it out of the queue.
        let here = self.current.lock().unwrap().id.clone();
        let gone = {
            let mut queue = self.download_queue.lock().unwrap();
            let at = queue.iter().position(|w| w.details.summary.id.to_string().eq_ignore_ascii_case(&here));
            at.and_then(|at| queue.remove(at))
        };
        if let Some(gone) = gone {
            store.set_queued(false);
            self.show_activity(ui);
            self.toast(ui, &format!("{} is no longer queued", gone.name), false);
            return;
        }
        // (An update the store installs by itself does not come this way, and asks
        // nothing: see `update_app`.)
        // A source where nobody checks what is published: said once, before the PIN.
        if self.warns_before_first_install(ui, index) {
            return;
        }
        // Licences it accepts for the person: read and accepted first, once each.
        if self.asks_to_accept(ui, index) {
            return;
        }
        // It changed hands since it was installed: never installed without a word.
        // An update the store was making by itself is left for the person.
        let changed = self.guard.lock().unwrap().as_ref().filter(|(id, _, _)| *id == here).map(|(_, _, c)| c.clone());
        if let Some(changes) = changed.filter(|changes| !changes.is_empty()) {
            if !self.answered(&self.change_accepted, &here) {
                let said: Vec<String> = changes.iter().map(|change| crate::i18n::tr(change)).collect();
                let text = format!("{} {}", said.join(" "), crate::i18n::tr("Go on only if you trust the change."));
                self.ask(ui, 1, "This has changed since you installed it", &text, Guarded::Changed(index));
                store.set_gate_no(l("Not now"));
                store.set_gate_yes(l("Install anyway"));
                return;
            }
        }
        if self.needs_pin_to_install(&format!("install:{here}")) {
            let why = "Installing and removing apps on this device needs the PIN.";
            let name = store.get_app().name;
            self.ask(ui, 2, &format!("Enter the PIN to install {name}"), why, Guarded::Install(index));
            return;
        }
        // Every question is answered: those answers are spent on this install.
        self.forget_answers();
        // "Ask where to save each download": now, before anything is fetched.
        let action = {
            let current = self.current.lock().unwrap();
            current.release().and_then(|r| r.options.get(index.max(0) as usize).map(|o| o.plan.action.clone()))
        };
        // Handing over to a store that is not on this device would hand over to
        // nothing: the person is taken to the page that installs that store instead.
        if action == Some(Action::OpenStore) && store.get_app().id.starts_with("steam:") && self.lacks_steam() {
            self.toast(ui, "Steam is not installed on this device. Install it first.", true);
            // Where this device can get Steam from, its page is opened.
            let needed = store.get_helper_id().to_string();
            if !needed.is_empty() {
                self.open(ui, &needed);
            }
            return;
        }
        // The folder the person chose, if asked: it goes with this install, and no other.
        let folder = match action.map(|action| self.ask_where_to_save(&action)) {
            Some(None) => return,
            Some(Some(folder)) => folder,
            None => None,
        };
        let (details, option, version) = {
            let current = self.current.lock().unwrap();
            let Some(details) = current.details.clone() else { return };
            let Some(release) = current.release() else { return };
            let Some(option) = release.options.get(index.max(0) as usize).cloned() else { return };
            (details, option, release.version.clone())
        };
        let placing = option.plan.action == Action::PlaceAppImage;
        let requirement = if placing { self.needed.lock().unwrap().clone() } else { None };
        let lacks_fuse = placing && self.lacks_fuse.load(Ordering::SeqCst);
        let name = self.name_on_page(&store, &details.summary);
        let seen =
            self.guard.lock().unwrap().as_ref().filter(|(id, _, _)| *id == here).map(|(_, seen, _)| seen.clone());
        let waiting = Waiting { details, option, version, index, name, folder, requirement, lacks_fuse, seen };
        // One at a time: behind another app's download, this one waits its turn.
        let busy = self.installing.lock().unwrap().as_ref().map(|(_, name)| name.clone());
        if let Some(busy) = busy {
            let name = waiting.name.clone();
            self.download_queue.lock().unwrap().push_back(waiting);
            store.set_queued(true);
            self.show_activity(ui);
            self.toast(ui, &format!("{name} is queued. It starts when {busy} has finished."), false);
            return;
        }
        self.start_install(ui, waiting, false);
    }

    /// Install every favourite that is not installed yet, one after another, each the
    /// best file for this device. Those that need the person (a password, an installer
    /// to click through, FUSE put in first) are left for their own page.
    pub fn install_favourites(self: &Arc<Self>, ui: &AppWindow) {
        if self.needs_pin_to_install("install:favourites") {
            return self.toast(ui, "A PIN is needed to install apps on this device: install each from its page.", true);
        }
        let state = self.state();
        let wanted: Vec<(AppId, String, bool)> = state
            .favourites
            .iter()
            .filter(|app| {
                state.installed(&app.id).is_none() && !self.installing_is(&app.id) && !self.is_queued(&app.id)
            })
            .filter_map(|app| Some((AppId::parse(&app.id)?, app.name.clone(), app.brought)))
            .collect();
        let warned = state.settings.warned_sources.clone();
        let accepted = state.accepted.clone();
        if wanted.is_empty() {
            return self.toast(ui, "Every one of your favourites is already here.", false);
        }
        self.toast(ui, &format!("Looking up {}…", plural(wanted.len(), "app")), false);
        let lacks_fuse = self.lacks_fuse.load(Ordering::SeqCst);
        self.job(
            move |app| {
                let catalog = app.catalog();
                let (mut ready, mut left) = (Vec::new(), Vec::new());
                for (id, name, brought) in wanted {
                    // What the Install button on its page would ask first is not skipped
                    // here: a source nobody vets needs its warning read, and anything
                    // from one that came by a list needs a look at its page; licences it
                    // accepts for the person are read there too.
                    let unvetted = crumpet_fetch::safety::before_first_install(id.source).is_some();
                    if unvetted && (brought || !warned.iter().any(|seen| seen == id.source.prefix())) {
                        left.push(name);
                        continue;
                    }
                    let found = catalog.details(&id).ok().and_then(|details| {
                        let release = details.release.clone()?;
                        let option = release.options.first().cloned()?;
                        Some((details, option, release.version))
                    });
                    match found {
                        // Only what can be done with nobody there.
                        Some((details, option, version))
                            if install::unattended(&option.plan)
                                && !(option.plan.action == Action::PlaceAppImage && lacks_fuse)
                                && !owes_licences(&details.summary, &option.plan, &accepted) =>
                        {
                            let seen = Some(catalog.seen_now(&details.summary));
                            ready.push(Waiting {
                                details,
                                option,
                                version,
                                index: 0,
                                name,
                                folder: None,
                                requirement: None,
                                lacks_fuse: false,
                                seen,
                            });
                        }
                        _ => left.push(name),
                    }
                }
                (ready, left)
            },
            |app, ui, (mut ready, left)| {
                // Pressed twice while the first was still looking things up: what the
                // first press queued (or has since installed) is not queued again.
                let state = app.state();
                ready.retain(|waiting| {
                    let id = waiting.details.summary.id.to_string();
                    state.installed(&id).is_none() && !app.installing_is(&id) && !app.is_queued(&id)
                });
                let count = ready.len();
                app.download_queue.lock().unwrap().extend(ready);
                if app.installing.lock().unwrap().is_none() {
                    app.start_queued(ui);
                }
                app.show_activity(ui);
                let mut said = match count {
                    0 => "None of them can be installed with nobody there.".to_string(),
                    n => format!("Installing {}, one after another.", plural(n, "app")),
                };
                if !left.is_empty() {
                    said = format!("{said} Open these to install them: {}.", left.join(", "));
                }
                app.toast(ui, &said, false);
            },
        );
    }

    /// For tests, where a download is over before the next thing can be asked for:
    /// say that one is going (`Some((id, name))`), or that it has just finished.
    #[doc(hidden)]
    pub fn hold_download(self: &Arc<Self>, ui: &AppWindow, going: Option<(String, String)>) {
        let finished = going.is_none();
        *self.installing.lock().unwrap() = going;
        if finished {
            self.start_queued(ui);
            self.update_next(ui);
        }
        self.show_activity(ui);
    }

    /// For tests: the next download pauses itself part-way, as if Pause had been
    /// pressed while it was going (under test a download is over at once).
    #[doc(hidden)]
    pub fn pause_the_next_download(&self) {
        self.pause_next.store(true, Ordering::SeqCst);
    }

    /// An app's name as its page gives it, when that page is the one open.
    pub(crate) fn name_on_page(&self, store: &Store, app: &AppSummary) -> String {
        let shown = store.get_app();
        if shown.id.as_str().eq_ignore_ascii_case(&app.id.to_string()) && !shown.name.is_empty() {
            shown.name.to_string()
        } else {
            app.name.clone()
        }
    }

    /// Is this app waiting its turn to be downloaded?
    pub(crate) fn is_queued(&self, id: &str) -> bool {
        self.download_queue.lock().unwrap().iter().any(|w| w.details.summary.id.to_string().eq_ignore_ascii_case(id))
    }

    /// Start the next download that was waiting, if nothing is going.
    pub(crate) fn start_queued(self: &Arc<Self>, ui: &AppWindow) {
        if self.installing.lock().unwrap().is_some() {
            return;
        }
        let next = self.download_queue.lock().unwrap().pop_front();
        if let Some(next) = next {
            self.start_install(ui, next, true);
        }
    }

    pub(crate) fn start_install(self: &Arc<Self>, ui: &AppWindow, waiting: Waiting, queued: bool) {
        let store = ui.global::<Store>();
        // Kept whole, to be resumed from if it is paused.
        let again = waiting.clone();
        self.pausing.store(false, Ordering::SeqCst);
        self.paused.lock().unwrap().retain(|paused| paused.details.summary.id != waiting.details.summary.id);
        let Waiting { details, option, version, index, name: asked_name, folder, requirement, lacks_fuse, seen } =
            waiting;
        // From the queue, the page that is open may be some other app's: its buttons
        // are left as they are.
        let on_page = store.get_app().id.as_str().eq_ignore_ascii_case(&details.summary.id.to_string());
        if on_page || !queued {
            store.set_install_index(index);
            store.set_install_state(1);
            store.set_install_message(SharedString::new());
            store.set_queued(false);
        }
        store.set_install_progress(0.0);
        store.set_install_live(SharedString::new());
        *self.installing.lock().unwrap() = Some((details.summary.id.to_string(), asked_name.clone()));
        let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
        *self.cancel_install.lock().unwrap() = cancel.clone();
        self.install_changes_system.store(option.plan.action == Action::RunCommand, Ordering::SeqCst);
        if on_page || !queued {
            // Its page offers no Cancel for what cannot be stopped half way.
            store.set_install_locked(option.plan.action == Action::RunCommand);
        }
        *self.install_started.lock().unwrap() = Some(std::time::Instant::now());
        self.show_activity(ui);

        let inline = self.inline;
        let weak = self.ui.clone();
        let work_option = option.clone();
        // What it needs first (FUSE, for an AppImage) is installed first, as part of this.
        let layering = if lacks_fuse { self.layering.clone() } else { None };
        let log_id = details.summary.id.clone();
        let log_title = format!("{} · {}", details.summary.name, option.label());
        self.job(
            move |app| {
                // Everything it does is noted, for the person to read on the app's
                // page if they ask: most useful when it goes wrong.
                // Each line also goes to the page as it is written, for whoever
                // opens the log while it is still going.
                let tell = {
                    let weak = weak.clone();
                    move |line: &str| {
                        let line = line.to_string();
                        let add = move |ui: AppWindow| {
                            let store = ui.global::<Store>();
                            let so_far = store.get_install_live();
                            // The last of it: a page has room for a screenful.
                            let mut lines: Vec<&str> = so_far.lines().collect();
                            lines.push(&line);
                            let from = lines.len().saturating_sub(200);
                            store.set_install_live(lines[from..].join("\n").into());
                        };
                        if inline {
                            if let Some(ui) = weak.upgrade() {
                                add(ui);
                            }
                        } else {
                            let weak = weak.clone();
                            let _ = slint::invoke_from_event_loop(move || {
                                if let Some(ui) = weak.upgrade() {
                                    add(ui);
                                }
                            });
                        }
                    }
                };
                let (result, lines) = install::journal::keep_telling(tell, || -> crumpet_fetch::Result<install::Outcome> {
                // FUSE from the system's repositories where it can be had. Where it
                // cannot (no such package, or the install did not go through), the app
                // is unpacked instead, which needs none. Either way the person is not
                // sent to do anything.
                let mut unpack = lacks_fuse && requirement.is_none() && layering.is_none();
                if let Some(package) = &requirement {
                    unpack = app.install_requirement(package).is_err();
                }
                let mut last_percent = 0u64;
                let mut progress = |done: u64, total: Option<u64>| {
                    if let Some(total) = total.filter(|t| *t > 0) {
                        let percent = done * 100 / total;
                        // One UI update per percent is plenty.
                        if percent != last_percent {
                            last_percent = percent;
                            let set = move |ui: AppWindow| {
                                ui.global::<Store>().set_install_progress(percent as f32 / 100.0);
                                // The same in the Activity list, whatever page is open.
                                crate::activity::tick(&ui);
                            };
                            if inline {
                                if let Some(ui) = weak.upgrade() {
                                    set(ui);
                                }
                            } else {
                                let weak = weak.clone();
                                let _ = slint::invoke_from_event_loop(move || {
                                    if let Some(ui) = weak.upgrade() {
                                        set(ui);
                                    }
                                });
                            }
                        }
                    }
                    // (A test's stand-in for Pause pressed while it is going.)
                    if app.pause_next.swap(false, Ordering::SeqCst) {
                        app.pausing.store(true, Ordering::SeqCst);
                        return false;
                    }
                    !cancel.load(Ordering::SeqCst)
                };
                // A website on a TV opens in Crumpet Browser: fetched first when it is not there.
                let on_a_tv = work_option.asset.info.as_ref().is_some_and(|info| info.tv);
                if work_option.plan.action == Action::WebApp && on_a_tv {
                    app.ensure_browser(&mut progress)?;
                }
                let http = app.catalog().http();
                // A website's entry among the device's apps carries the site's own
                // picture: fetched now if the page has not got it yet.
                if work_option.plan.action == Action::WebApp {
                    let host = work_option.asset.url.trim_start_matches("https://").trim_end_matches('/');
                    if let Some(id) = AppId::parse(&format!("web:{host}")) {
                        let key = crumpet_fetch::icons::app_key(&id);
                        let _ = crumpet_fetch::icons::fetch_site(http.as_ref(), &app.dirs.cache.join("icons"), &key, &id.key);
                    }
                }
                // A build from the AUR runs on the computer the store looks at (a
                // made-up one in tests), through the same password prompt as the rest.
                let mut outcome = if work_option.plan.action == Action::BuildFromAur {
                    let name = work_option.asset.name.split_whitespace().next().unwrap_or_default();
                    // Said in words as it goes: a build has no size to count down.
                    let weak = weak.clone();
                    let mut stepping = |done: u64, total: Option<u64>| {
                        let doing = match done {
                            0 => "Fetching the build script…",
                            1 => "Checking what the build needs. Your system may ask for your password…",
                            2 => "Building it. This can take a while…",
                            _ => "Installing it. Your system asks for your password…",
                        };
                        let say = move |ui: AppWindow| ui.global::<Store>().set_install_step(l(doing));
                        if inline {
                            if let Some(ui) = weak.upgrade() {
                                say(ui);
                            }
                        } else {
                            let weak = weak.clone();
                            let _ = slint::invoke_from_event_loop(move || {
                                if let Some(ui) = weak.upgrade() {
                                    say(ui);
                                }
                            });
                        }
                        progress(done, total)
                    };
                    install::aur::carry_out(app.host.as_ref(), http.as_ref(), &app.dirs, name, &mut stepping)?
                } else if let (Action::Torrent, Some(client)) = (&work_option.plan.action, app.own_torrents()) {
                    // Crumpet Store's own client fetches it, unless the person chose another:
                    // the torrent file itself, where its checksum is published, once
                    // Crumpet Store has checked it.
                    let checked = install::checked_torrent(http.as_ref(), &work_option.asset, &app.dirs)?;
                    match &checked {
                        Some((file, _)) => client.add(&log_id.to_string(), &file.to_string_lossy())?,
                        None => client.add(&log_id.to_string(), &work_option.asset.url)?,
                    }
                    // Read as it was added: not needed any more.
                    if let Some((file, _)) = &checked {
                        let _ = std::fs::remove_file(file);
                    }
                    install::Outcome {
                        message: match checked {
                            Some(_) => "Checksum verified. Crumpet Store is downloading it.".to_string(),
                            None => "Crumpet Store is downloading it.".to_string(),
                        },
                        file: None,
                        store_managed: false,
                        flatpak_app: None,
                    }
                } else if let (Action::Torrent, Some(qbittorrent)) = (&work_option.plan.action, app.qbittorrent()) {
                    // The person's own qBittorrent takes it, where they chose that: by
                    // the magnet link of the torrent file Crumpet Store checked, where it could.
                    let checked = install::checked_torrent(http.as_ref(), &work_option.asset, &app.dirs)?;
                    let link = checked.as_ref().map_or(work_option.asset.url.clone(), |(_, magnet)| magnet.clone());
                    if let Some((file, _)) = &checked {
                        let _ = std::fs::remove_file(file);
                    }
                    crumpet_fetch_install::qbittorrent::sign_in(http.as_ref(), &qbittorrent)?.add(&link)?;
                    install::Outcome {
                        message: match checked {
                            Some(_) => "Checksum verified. qBittorrent has it, and is downloading it.".to_string(),
                            None => "qBittorrent has it, and is downloading it.".to_string(),
                        },
                        file: None,
                        store_managed: false,
                        flatpak_app: None,
                    }
                } else {
                    // Crumpet Store itself: only a file that Crumpet Store's own release workflow built,
                    // as GitHub's signed build record says, is put in place. The
                    // download is then held to that file's checksum.
                    #[cfg(target_os = "linux")]
                    if app.real_device
                        && app.store_app.as_ref().is_some_and(|own| own.to_string().eq_ignore_ascii_case(&log_id.to_string()))
                    {
                        crate::provenance::check(
                            http.as_ref(),
                            &log_id.key,
                            install::checkable_digest(&work_option.asset),
                        )?;
                    }
                    // A game from the person's GOG library is fetched with their
                    // sign-in: the key is lent for this one install, and taken back
                    // however it ends.
                    let from_gog = work_option.plan.action == install::Action::GogGame;
                    if from_gog {
                        app.lend_gog_key()?;
                    }
                    let done = install::execute_accepting(
                        &work_option.plan,
                        &work_option.asset,
                        http.as_ref(),
                        &app.dirs_with(folder.clone()),
                        app.opener.as_ref(),
                        &app.accepted_keys(),
                        &mut progress,
                    );
                    if from_gog {
                        crumpet_fetch_accounts::gog_account::take_back();
                    }
                    done?
                };
                // On a read-only system, once the file is here and is seen to need it:
                // FUSE is added on top of the image, to work from the next restart.
                if let (Some(tool), Some(file)) = (&layering, outcome.file.as_ref()) {
                    if crumpet_fetch_install::needs::wants_fuse_library(file) != Some(false) {
                        match app.stage_fuse(tool) {
                            true => {
                                outcome.message = format!(
                                    "{} FUSE, which it needs, has been added to this system and starts working after a restart.",
                                    outcome.message
                                )
                            }
                            false => unpack = true,
                        }
                    }
                }
                if unpack {
                    if let Some(file) = outcome.file.clone() {
                        match install::unpack_appimage(&file) {
                            Ok(program) => {
                                outcome.file = Some(program);
                                outcome.message = format!("{} Unpacked, so it runs here without FUSE.", outcome.message);
                            }
                            // Left as the file it is; opening it will say what is wrong.
                            Err(e) => outcome.message = format!("{} {e}", outcome.message),
                        }
                    }
                }
                Ok(outcome)
                });
                app.keep_install_log(&log_id, &log_title, &lines);
                result
            },
            move |app, ui, result| {
                ui.global::<Store>().set_install_step(SharedString::new());
                app.show_install_log(ui);
                if app.fuse_just_staged.swap(false, Ordering::SeqCst) {
                    app.ask_restart(ui);
                }
                let store = ui.global::<Store>();
                let fetched = app.record_fetched(ui);
                // Started from the Library page rather than an app page?
                let updating_in_place = !store.get_updating_id().is_empty();
                store.set_updating_id(SharedString::new());
                *app.installing.lock().unwrap() = None;
                // Is its page the one that is open? If the person has moved on to
                // another app's, that page is not the place to say how this one went.
                let on_page = store.get_app().id.as_str().eq_ignore_ascii_case(&details.summary.id.to_string());
                // How it ended is kept for the Activity list, whatever page is open.
                // (One the person stopped is not an ending worth keeping.)
                let whose = (details.summary.id.to_string(), app.name_on_page(&store, &details.summary));
                match &result {
                    Ok(outcome) => app.note_ended(&whose.0, &whose.1, &outcome.message, false),
                    Err(crumpet_fetch::Error::Cancelled) => {}
                    Err(e) => app.note_ended(&whose.0, &whose.1, &e.to_string(), true),
                }
                // Said in the Activity list at once, whichever way the rest of this
                // goes: a hand-over to another store ends here with nothing more to
                // redraw, and its row would otherwise stand there as still starting.
                app.show_activity(ui);
                match result {
                    Ok(mut outcome) => {
                        if fetched {
                            outcome.message = format!("{} Crumpet Browser was installed for it.", outcome.message);
                        }
                        if on_page {
                            store.set_install_state(2);
                            store.set_install_message(l(outcome.message.as_str()));
                        }
                        use crumpet_fetch_install::install::finish::{self, Keeper, Step};
                        match finish::keeper(&option.plan.action) {
                            // A command to run, or another store taking over: nothing was
                            // installed by this store, so nothing goes in its library.
                            Keeper::Nobody => {
                                // How far the client has got with it is said on the page.
                                if option.plan.action == Action::Torrent && on_page {
                                    app.watch_torrent(ui, &details.summary.id.to_string());
                                }
                                app.start_queued(ui);
                                return app.update_next(ui);
                            }
                            // The system's package manager installed it and keeps track of
                            // it; the page says so, and the store's own library stays as it is.
                            Keeper::System => {
                                // Built from the AUR: what is installed is looked at
                                // again, and the next one waiting has its turn.
                                if option.plan.action == Action::BuildFromAur {
                                    app.scan_installed(ui);
                                    app.toast(ui, &format!("{} is installed", details.summary.name), false);
                                    app.start_queued(ui);
                                    app.update_next(ui);
                                    return app.update_next_aur(ui);
                                }
                                if on_page {
                                    store.set_installed_version(if version.is_empty() {
                                        "installed".into()
                                    } else {
                                        version.as_str().into()
                                    });
                                }
                                app.toast(ui, &format!("{} is installed", details.summary.name), false);
                                app.start_queued(ui);
                                return app.update_next(ui);
                            }
                            Keeper::Library => {}
                        }
                        // Its name as its page gives it. Updated from the Library, the
                        // page that is open (if any) is some other app's: then its own.
                        let shown = store.get_app();
                        let name = if shown.id.as_str().eq_ignore_ascii_case(&details.summary.id.to_string()) {
                            shown.name.to_string()
                        } else {
                            asked_name.clone()
                        };
                        let id = details.summary.id.to_string();
                        let before = app.state().installed(&id).cloned();
                        let is_bilby = app.store_app.as_ref().is_some_and(|own| own.to_string().eq_ignore_ascii_case(&id));
                        // An app found on the computer gets its new version where the person
                        // keeps it: the file is moved there now (never Crumpet Store's own update).
                        let kept_at = if is_bilby { None } else { app.written_over_found(&id, &outcome) };
                        // What the core makes of it (see `install::finish`); carried out here.
                        let offered = details.release.as_ref();
                        let mut finished = finish::finish(finish::Done {
                            summary: &details.summary,
                            name: &name,
                            version: &version,
                            label: &option.label(),
                            file_name: &option.asset.name,
                            outcome: &outcome,
                            before: before.as_ref(),
                            is_bilby,
                            kept_at,
                            seen: seen.clone(),
                            offered: offered.map(|release| {
                                let label = release.options.first().map(|o| o.label()).unwrap_or_default();
                                (release.version.as_str(), label)
                            }),
                            now: now_unix(),
                        });
                        // Extra content for a GOG game went into that game: kept, so
                        // that it leaves the library when the game does.
                        finished.entry.inside = install::gog::put_into(&option.asset.url, &outcome).unwrap_or_default();
                        // Comet, for what the game will record, is fetched now rather
                        // than when the game first starts.
                        if id.starts_with("gog:") {
                            app.galaxy_ahead();
                        }
                        let mut message = finished.message.clone();
                        // A newer Crumpet Browser is another file: the websites in a
                        // TV's list of apps are pointed at it (once the steps below
                        // have taken the old one away).
                        let browser = id.eq_ignore_ascii_case(&format!("github:{}", crumpet_fetch::source::web::BROWSER));
                        for step in &finished.steps {
                            match step {
                                // A newer copy of the store itself. It offers to restart into
                                // it now, wherever the update was started from, the Library
                                // included, where there is no Open button to find. (Installed
                                // by the store itself with nobody asking, it is offered with
                                // whatever else is left, when the round is over.)
                                Step::BecomeStore(file) => {
                                    let _ = install::register_self(&app.dirs, file, ICON_PNG);
                                    *app.self_new.lock().unwrap() = Some(file.clone());
                                    if !app.unattended.load(Ordering::SeqCst) {
                                        app.ask_restart_bilby(ui, &version);
                                    }
                                }
                                // Said to be in the menu only once it is.
                                Step::MenuEntry { id, name, file } => {
                                    if install::add_menu_entry(&app.dirs, id, name, file).is_err() {
                                        message = None;
                                    }
                                }
                                Step::RemoveOld(old) => {
                                    install::remove_placed(&app.dirs, old);
                                }
                            }
                        }
                        if browser {
                            install::mend_tv_web_entries(&app.dirs);
                        }
                        if let (Some(message), true) = (message, on_page) {
                            store.set_install_message(l(message));
                        }
                        // What the open page held for it is spent.
                        let _ = app.guard.lock().unwrap().take_if(|(known, _, _)| *known == id);
                        app.update_state(ui, |state| state.record_install(finished.entry.clone()));
                        app.updates.lock().unwrap().insert(id, finished.update.clone());
                        if on_page {
                            store.set_installed_version(version.as_str().into());
                        }
                        app.refresh(ui);
                        if updating_in_place {
                            store.set_install_state(0);
                            app.toast(ui, &format!("{name} updated to {version}"), false);
                        } else {
                            app.toast(ui, &format!("{name} is in your library"), false);
                        }
                    }
                    // Paused: what has come is kept, and it waits to be resumed.
                    Err(Error::Cancelled) if app.pausing.swap(false, Ordering::SeqCst) => {
                        let name = again.name.clone();
                        app.paused.lock().unwrap().push(again);
                        if on_page {
                            store.set_install_state(4);
                            store.set_install_message(l("Paused. Resume carries on from where it stopped."));
                        }
                        app.toast(ui, &format!("{name} paused"), false);
                        app.show_activity(ui);
                    }
                    Err(Error::Cancelled) => {
                        store.set_install_state(0);
                        // What had come is not wanted.
                        install::discard_unfinished(&option.plan, &option.asset, &app.dirs_with(again.folder.clone()));
                        // Cancelling one stops the rest of an "Update all" too.
                        app.update_queue.lock().unwrap().clear();
                        app.toast(ui, "Download cancelled", false);
                    }
                    // Plain http on the internet: asked about, on the page it was
                    // asked for from, and tried again on a yes.
                    Err(Error::PlainHttp { host, .. }) if on_page && !updating_in_place => {
                        store.set_install_state(0);
                        let checked = install::checkable_digest(&option.asset).is_some();
                        let then = crate::gate::AfterPlainHttp::Install(index);
                        app.ask_plain_http(ui, &option.asset.url, &host, Some(checked), then);
                    }
                    Err(e) if !on_page => {
                        app.toast(ui, &format!("{} could not be installed: {e}", details.summary.name), true);
                    }
                    Err(e) => {
                        if updating_in_place {
                            // There is no app page open to show the message on.
                            store.set_install_state(0);
                            app.toast(ui, &format!("Update failed: {e}"), true);
                        } else {
                            store.set_install_state(3);
                            store.set_install_message(l(e.to_string()));
                            // First among what is worth knowing of it now.
                            app.show_glance(&store);
                        }
                    }
                }
                // Whatever was waiting its turn behind this one.
                app.start_queued(ui);
                app.update_next(ui);
            },
        );
    }

    /// Carry on with a paused install, from where its download stopped (its own turn,
    /// if another is under way).
    pub fn resume_install(self: &Arc<Self>, ui: &AppWindow, id: &str) {
        let waiting = {
            let mut paused = self.paused.lock().unwrap();
            let at = paused.iter().position(|w| w.details.summary.id.to_string().eq_ignore_ascii_case(id));
            at.map(|at| paused.remove(at))
        };
        let Some(waiting) = waiting else { return };
        if self.installing.lock().unwrap().is_some() {
            // Behind the one that is going: its page says queued, not paused.
            let store = ui.global::<Store>();
            if store.get_app().id.as_str().eq_ignore_ascii_case(id) {
                store.set_install_state(0);
                store.set_queued(true);
            }
            self.download_queue.lock().unwrap().push_back(waiting);
            self.show_activity(ui);
            return;
        }
        self.start_install(ui, waiting, false);
    }

    /// Let a paused install go: what its download had brought is thrown away.
    pub fn discard_paused(self: &Arc<Self>, ui: &AppWindow, id: &str) {
        let waiting = {
            let mut paused = self.paused.lock().unwrap();
            let at = paused.iter().position(|w| w.details.summary.id.to_string().eq_ignore_ascii_case(id));
            at.map(|at| paused.remove(at))
        };
        let Some(waiting) = waiting else { return };
        install::discard_unfinished(
            &waiting.option.plan,
            &waiting.option.asset,
            &self.dirs_with(waiting.folder.clone()),
        );
        let store = ui.global::<Store>();
        if store.get_app().id.as_str().eq_ignore_ascii_case(id) {
            store.set_install_state(0);
            store.set_install_message(SharedString::new());
        }
        self.toast(ui, "Download cancelled", false);
        self.show_activity(ui);
    }

    /// Is this app's install paused?
    pub(crate) fn is_paused(&self, id: &str) -> bool {
        self.paused.lock().unwrap().iter().any(|w| w.details.summary.id.to_string().eq_ignore_ascii_case(id))
    }

    /// The folders for a download: as usual, but saving where the person said to,
    /// when they were asked for this one.
    pub(crate) fn dirs_with(&self, folder: Option<PathBuf>) -> Dirs {
        let mut dirs = self.dirs.clone();
        dirs.downloads = folder.unwrap_or_else(|| self.downloads_folder());
        dirs
    }

    /// With "ask where to save each download" on: ask now. None when the person backed
    /// out, which stops the download; else the folder they chose, or none where they
    /// were not asked (also where this system has no dialog to ask with, so that the
    /// setting cannot block every install).
    pub(crate) fn ask_where_to_save(&self, action: &Action) -> Option<Option<PathBuf>> {
        if !self.state.lock().unwrap().settings.ask_where || !install::saves_a_file(action) {
            return Some(None);
        }
        match (self.picker)(&self.downloads_folder()) {
            Picked::Folder(folder) => Some(Some(folder)),
            Picked::Cancelled => None,
            Picked::NoDialog => Some(None),
        }
    }

    /// Install a package an app needs before it will run, from the system's own
    /// repository, the way any package is installed (the system asks for the password).
    pub(crate) fn install_requirement(&self, package: &AppId) -> crumpet_fetch::Result<()> {
        let details = self.catalog().details(package)?;
        let option = details.release.as_ref().and_then(|release| release.options.first()).ok_or_else(|| {
            Error::Unsupported(format!("{} could not be installed: nothing to install was found.", package.key))
        })?;
        let http = self.catalog().http();
        install::execute(&option.plan, &option.asset, http.as_ref(), &self.dirs, self.opener.as_ref(), &mut |_, _| {
            true
        })
        .map_err(|e| {
            Error::Unsupported(format!("What this app needs ({}) could not be installed: {e}", package.key))
        })?;
        // Look again at what the system has, so the notice goes once it is there.
        let now = match self.fuse_given {
            true => crumpet_fetch_install::needs::Fuse { library: true, mounter: true },
            false => crumpet_fetch_install::needs::fuse_here(),
        };
        *self.fuse.write().unwrap() = now;
        Ok(())
    }

    /// Crumpet Browser, ready to start: the copy on this device, or, when there is none, one
    /// the store fetches and installs here and now. The person is never sent to get it.
    /// What was installed waits in `fetched` for [`App::record_fetched`].
    pub(crate) fn ensure_browser(
        &self,
        progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
    ) -> crumpet_fetch::Result<install::TvBrowser> {
        if let Some(found) = install::find_tv_browser(&self.dirs) {
            return Ok(found);
        }
        let cannot = |why: String| {
            Error::Unsupported(format!(
                "This opens in Crumpet Browser, a browser for TVs, which Crumpet Store tried to install for you and could not: {why}"
            ))
        };
        let id = AppId::new(SourceKind::GitHub, crumpet_fetch::source::web::BROWSER);
        let details = self.catalog().details(&id).map_err(|e| cannot(e.to_string()))?;
        let release = details.release.as_ref().ok_or_else(|| cannot("it has no release yet.".into()))?;
        // The kinds the store can finish on its own, in the order it prefers them here.
        let option = release
            .options
            .iter()
            .find(|o| matches!(o.plan.action, Action::PlaceAppImage | Action::FlatpakBundle))
            .ok_or_else(|| cannot("none of its files suits this device.".into()))?;
        let http = self.catalog().http();
        let mut outcome =
            install::execute(&option.plan, &option.asset, http.as_ref(), &self.dirs, self.opener.as_ref(), progress)
                .map_err(|e| match e {
                    Error::Cancelled => Error::Cancelled,
                    e => cannot(e.to_string()),
                })?;
        // An AppImage on a system that cannot start one as it is: unpacked, which needs
        // nothing more and no password.
        if let Some(file) = outcome.file.clone().filter(|_| outcome.store_managed) {
            let fuse = *self.fuse.read().unwrap();
            let starts = match crumpet_fetch_install::needs::wants_fuse_library(&file) {
                Some(false) => fuse.mounter,
                _ => fuse.library,
            };
            if !starts {
                if let Ok(program) = install::unpack_appimage(&file) {
                    outcome.file = Some(program);
                }
            }
            let _ = install::add_menu_entry(
                &self.dirs,
                &id.to_string(),
                &details.summary.name,
                outcome.file.as_ref().unwrap_or(&file),
            );
        }
        let mut entry =
            InstalledApp::new(&details.summary, &release.version, &option.label(), &option.asset.name, now_unix());
        entry.path = outcome.file.as_ref().map(|p| p.display().to_string());
        entry.store_managed = outcome.store_managed;
        entry.flatpak = outcome.flatpak_app.clone().unwrap_or_default();
        *self.fetched.lock().unwrap() = Some(entry);
        install::find_tv_browser(&self.dirs).ok_or_else(|| cannot("it was installed but cannot be found.".into()))
    }

    /// Write the Crumpet Browser that [`App::ensure_browser`] installed into the library.
    /// Says whether there was one.
    pub(crate) fn record_fetched(&self, ui: &AppWindow) -> bool {
        let Some(entry) = self.fetched.lock().unwrap().take() else { return false };
        self.updates.lock().unwrap().insert(entry.id.clone(), UpdateStatus::UpToDate);
        self.update_state(ui, |state| state.record_install(entry));
        self.refresh(ui);
        true
    }

    /// On a Linux TV a website opens in Crumpet Browser; anywhere else in the usual browser.
    pub(crate) fn opens_sites_in_browser(&self) -> bool {
        let platform = self.platform.read().unwrap();
        platform.os == Os::Linux && platform.form_factor == FormFactor::Tv
    }

    /// Add FUSE on top of a read-only system's image, once. True when it is in place
    /// and waiting for a restart.
    pub(crate) fn stage_fuse(&self, tool: &std::path::Path) -> bool {
        if self.fuse_staged.load(Ordering::SeqCst) {
            return true;
        }
        let added = crumpet_fetch_install::needs::layer_fuse(tool).is_ok();
        if added {
            self.fuse_staged.store(true, Ordering::SeqCst);
            self.fuse_just_staged.store(true, Ordering::SeqCst);
        }
        added
    }
}

impl App {
    /// Where the notes of an app's last install are kept: one small file each, with
    /// the pictures and other things that can be fetched again.
    fn install_log_path(&self, id: &AppId) -> std::path::PathBuf {
        self.dirs.cache.join("logs").join(format!("{}.log", crumpet_fetch::icons::app_key(id)))
    }

    /// Write down what an install did, in place of what the one before it did.
    fn keep_install_log(&self, id: &AppId, title: &str, lines: &[String]) {
        if lines.is_empty() {
            return;
        }
        let platform = self.platform.read().unwrap().title();
        let head = format!("{title}\n{id}\nCrumpet Store {} on {platform}\n\n", env!("CARGO_PKG_VERSION")); // (not shown)
        let path = self.install_log_path(id);
        let _ = path.parent().map(std::fs::create_dir_all);
        let _ = std::fs::write(path, format!("{head}{}\n", lines.join("\n")));
    }

    /// Write the log the page has open (the install under way, else the last one)
    /// into the downloads folder, for the person to keep or to send with a report,
    /// and say where it went.
    pub fn save_install_log(&self, ui: &AppWindow) {
        let store = ui.global::<Store>();
        let live = store.get_install_live().to_string();
        let text = if live.trim().is_empty() { store.get_install_log().to_string() } else { live };
        if text.trim().is_empty() {
            return;
        }
        let name: String = store.get_app().name.chars().map(|c| if c.is_alphanumeric() { c } else { '-' }).collect();
        let folder = self.downloads_folder();
        let path = folder.join(format!("{name}-install-log.txt")); // (not shown)
        match std::fs::create_dir_all(&folder).and_then(|()| std::fs::write(&path, format!("{}\n", text.trim_end()))) {
            Ok(()) => self.toast(ui, &format!("Saved to {}", path.display()), false),
            Err(e) => self.toast(ui, &format!("The log could not be saved: {e}"), true),
        }
    }

    /// Put the open app's last install log where its page can show it. The page keeps
    /// it folded away until asked.
    pub(crate) fn show_install_log(&self, ui: &AppWindow) {
        let store = ui.global::<Store>();
        let log = AppId::parse(store.get_app().id.as_str())
            .and_then(|id| std::fs::read_to_string(self.install_log_path(&id)).ok())
            .unwrap_or_default();
        store.set_install_log(log.trim_end().into());
    }
}

impl App {
    /// For an app that was found on the computer and taken on: put the AppImage just
    /// downloaded over the file the person keeps, and say where that is. `None` when
    /// this is no such app, or the file could not be written over (a folder the
    /// person may not write in): then the new one stays where the store put it.
    pub(crate) fn written_over_found(&self, id: &str, outcome: &install::Outcome) -> Option<PathBuf> {
        let kept = self.state().installed(id).map(|a| a.found_at.clone()).filter(|at| !at.is_empty())?;
        let kept = PathBuf::from(kept);
        let new = outcome.file.as_ref().filter(|_| outcome.store_managed)?;
        if crumpet_fetch_install::needs::as_appimage(new).is_none() || !new.is_file() || *new == kept {
            return None;
        }
        // Moved where that can be done; copied across to another disk where not.
        if std::fs::rename(new, &kept).is_err() {
            std::fs::copy(new, &kept).ok()?;
            let _ = std::fs::remove_file(new);
        }
        Some(kept)
    }
}
