//! Keeping the library and Crumpet Store itself up to date, asked for or on their own.

use crate::gate::Guarded;
use crate::options::Options;
use crate::state::{now_unix, InstalledApp, State};
use crate::text::{l, plural};
use crate::{i18n, instance, App, AppWindow, Store, Waiting};
use crumpet_fetch::catalog::UpdateStatus;
use crumpet_fetch::model::{AppId, AppSummary, SourceKind};
use crumpet_fetch_install::install::{self, Dirs};
use slint::{ComponentHandle, SharedString};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::Arc;

/// Set for a copy that was started by an older one handing over, so that two copies
/// can never pass the person back and forth.
pub(crate) const HANDED_OVER: &str = "CRUMPET_HANDED_OVER";

/// A newer copy of the store than the one starting, which the store itself placed and
/// which is still there.
pub(crate) fn newer_own_copy(options: &Options) -> Option<PathBuf> {
    if std::env::var_os(HANDED_OVER).is_some() {
        return None;
    }
    let dirs = options.dirs.clone().unwrap_or_else(Dirs::for_current_user);
    let state = State::load(&crate::files_of(options, &dirs));
    let own = options
        .store_app
        .clone()
        .unwrap_or_else(|| AppId::new(SourceKind::GitHub, crumpet_fetch::catalog::STORE_REPOSITORY).to_string());
    newer_copy_in(&state, &own, &dirs, env!("CARGO_PKG_VERSION"), options.self_program.as_deref())
}

/// The rule itself, apart from the machine: the library's record of the store, when it
/// names a file in the store's own Applications folder, of a newer version, that is
/// not the one already running.
pub fn newer_copy_in(
    state: &State,
    own: &str,
    dirs: &Dirs,
    running: &str,
    program: Option<&std::path::Path>,
) -> Option<PathBuf> {
    let entry = state.library.iter().find(|app| app.id.eq_ignore_ascii_case(own))?;
    let path = PathBuf::from(entry.path.as_deref()?);
    let placed = entry.store_managed && path.starts_with(&dirs.applications) && path.is_file();
    let newer = crumpet_fetch::version::is_newer(&entry.version, running);
    if !(placed && newer && program != Some(path.as_path())) {
        return None;
    }
    // Handing over to a copy that cannot start would leave no Crumpet Store that
    // opens at all: not to one that failed to start before, nor to a file that is
    // no longer what was put in place (the power went as it was written, say).
    let failed = std::fs::read_to_string(bad_copy_note(dirs)).is_ok_and(|bad| bad.trim() == path.to_string_lossy());
    (!failed && entry.file_is_whole()).then_some(path)
}

/// Where it is kept that a newer copy of the store was started and did not start.
fn bad_copy_note(dirs: &Dirs) -> PathBuf {
    dirs.cache.join("own-copy-did-not-start") // (not shown)
}

/// Hand over to the newer copy at `newer`: start it with what this one was started
/// with, and say whether it took over. It is watched for a moment first. One that
/// ends at once with an error (a damaged file, a system it cannot run on) did not
/// take over: that is kept, so it is not tried at every start, and this copy
/// carries on as the store. [Tried with stand-in scripts; a real AppImage that
/// fails to start was not at hand.]
pub(crate) fn hand_over_to(newer: &std::path::Path, dirs: &Dirs) -> bool {
    let mut command = std::process::Command::new(newer);
    for name in crumpet_fetch_install::install::APPIMAGE_SAYS {
        command.env_remove(name);
    }
    let Ok(mut child) = command.args(std::env::args_os().skip(1)).env(HANDED_OVER, "1").spawn() else {
        return false;
    };
    let started = std::time::Instant::now();
    while started.elapsed() < std::time::Duration::from_millis(2500) {
        match child.try_wait() {
            // Ended already and well: it passed what was asked on to a store that
            // is running, as a second start does.
            Ok(Some(status)) if status.success() => return true,
            Ok(Some(_)) | Err(_) => {
                let _ = std::fs::create_dir_all(&dirs.cache);
                let _ = std::fs::write(bad_copy_note(dirs), newer.to_string_lossy().as_bytes());
                return false;
            }
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(50)),
        }
    }
    true
}

impl App {
    /// Update every library app that has an update waiting, one after another. A failure
    /// is reported and the rest carry on.
    pub fn update_all(self: &Arc<Self>, ui: &AppWindow) {
        self.start_updates(ui, false);
    }

    /// Every update there is, whoever installed the app: the library's own, then what
    /// the system's tools have waiting. Asked for by the person, so a password or an
    /// installer may appear.
    pub fn update_everything(self: &Arc<Self>, ui: &AppWindow) {
        self.update_all(ui);
        let system = self.system_check.lock().unwrap().as_ref().is_some_and(|c| !c.pending.is_empty());
        // (Firmware too: this is the one button that is everything.)
        if system {
            self.update_system_part(ui, crate::device::SystemPart::Everything);
        }
        self.update_aur_packages(ui);
    }

    /// With "update apps automatically" on: install what the last check found, with
    /// nobody asked. Updates that need the person stay waiting in the Library.
    pub fn update_unattended(self: &Arc<Self>, ui: &AppWindow) {
        // Any app that updates by itself (the setting, or its own word).
        if self.state().any_updates_itself() && self.update_queue.lock().unwrap().is_empty() {
            self.start_updates(ui, true);
        }
    }

    /// How many updates the store had to leave for the person (a password, an
    /// installer), and whether Crumpet Store or the device waits for a restart.
    pub(crate) fn left_for_the_person(&self, ui: &AppWindow) -> (usize, bool, bool) {
        let apps = {
            let updates = self.updates.lock().unwrap();
            // Only what would have been updated with nobody asked: an app the person
            // keeps as it is, or updates by hand, is not waiting on anyone.
            let state = self.state();
            state
                .library
                .iter()
                .filter(|app| state.updates_itself(app))
                .filter(|app| matches!(updates.get(&app.id), Some(UpdateStatus::Available { .. })))
                .count()
        };
        let check = self.system_check.lock().unwrap().clone();
        // (Firmware is not something the store would have installed by itself.)
        let system = check
            .as_ref()
            .map(|c| c.pending.iter().filter(|p| p.manager != crumpet_fetch_install::os::Manager::Firmware).count())
            .unwrap_or(0);
        let device = check.as_ref().is_some_and(|c| c.restart_needed);
        let _ = ui;
        (apps + system, self.self_new.lock().unwrap().is_some(), device)
    }

    /// With "update apps automatically" on, when the store has done what it can by
    /// itself: say what is left for the person. With the window open they are asked,
    /// once each time it is opened, whether to finish now or later; with the store in
    /// the system tray, a notification says so instead.
    pub fn offer_to_finish(self: &Arc<Self>, ui: &AppWindow) {
        let store = ui.global::<Store>();
        if !self.state().any_updates_itself() || store.get_gate() != 0 {
            return;
        }
        // Still at it: asked when it has finished.
        if self.unattended.load(Ordering::SeqCst)
            || !store.get_updating_id().is_empty()
            || matches!(store.get_system_state(), 1 | 4)
            || store.get_checking_updates()
        {
            return;
        }
        // Asked once about everything, not about each half as it comes in: wait until
        // both the apps and the system have been looked at.
        let apps_unknown = self.last_checked.load(Ordering::SeqCst) == 0 && !self.state().shared.library.is_empty();
        let system_unknown = self.system_check.lock().unwrap().is_none() && !self.system.managers.is_empty();
        if apps_unknown || system_unknown {
            return;
        }
        let (updates, bilby, device) = self.left_for_the_person(ui);
        if updates == 0 && !bilby && !device {
            return;
        }
        let said = if updates > 0 {
            format!(
                "{} waiting for you to finish: a password, an installer or a restart is needed.",
                plural(updates, "update")
            )
        } else if bilby {
            "A newer Crumpet Store is installed. Restart Crumpet Store to start using it.".to_string()
        } else {
            "Updates installed. Restart this device to finish.".to_string()
        };
        if self.in_tray.load(Ordering::SeqCst) {
            let mut notified = self.notified.lock().unwrap();
            if *notified != said {
                (self.notifier)("Crumpet Store", &i18n::tr(&said));
                *notified = said;
            }
            return;
        }
        if self.offered.swap(true, Ordering::SeqCst) {
            return;
        }
        if updates > 0 {
            self.ask(ui, 1, "Updates are waiting for you", &said, Guarded::FinishUpdates);
            store.set_gate_no(l("Later"));
            store.set_gate_yes(l("Finish now"));
        } else if bilby {
            self.ask(ui, 1, "Crumpet Store is updated", &said, Guarded::RestartStore);
            store.set_gate_no(l("Later"));
            store.set_gate_yes(l("Restart Crumpet Store now"));
        } else {
            self.ask_restart_for_updates(ui);
        }
    }

    /// The window has been opened again from the system tray (or the store started a
    /// second time): what is waiting for the person is offered afresh.
    pub fn window_opened(self: &Arc<Self>, ui: &AppWindow) {
        self.in_tray.store(false, Ordering::SeqCst);
        self.offered.store(false, Ordering::SeqCst);
        self.offer_to_finish(ui);
    }

    /// The window has been closed and the store stays in the system tray.
    pub fn window_closed_to_tray(&self) {
        self.in_tray.store(true, Ordering::SeqCst);
        // The PIN opened adult content for this sitting, and the sitting ends with
        // the window: whoever opens it next is asked again.
        self.adult_unlocked.store(false, Ordering::SeqCst);
    }

    /// Look for everything there is to update, as "update apps automatically" does when
    /// the store opens and every few hours after: apps, Crumpet Store itself and the system.
    pub fn check_everything(self: &Arc<Self>, ui: &AppWindow) {
        self.check_updates(ui, false);
        self.check_store_update(ui);
        self.check_system(ui, false);
    }

    pub(crate) fn start_updates(self: &Arc<Self>, ui: &AppWindow, unattended: bool) {
        if !ui.global::<Store>().get_updating_id().is_empty() {
            return;
        }
        let waiting: Vec<String> = {
            let updates = self.updates.lock().unwrap();
            let state = self.state();
            state
                .library
                .iter()
                .filter(|app| matches!(updates.get(&app.id), Some(UpdateStatus::Available { .. })))
                // With nobody asked, only the apps that update by themselves.
                .filter(|app| !unattended || state.updates_itself(app))
                .map(|app| app.id.clone())
                .collect()
        };
        self.unattended.store(unattended, Ordering::SeqCst);
        *self.update_queue.lock().unwrap() = waiting.into();
        self.update_next(ui);
    }

    /// Start the next queued update, if any and if nothing is running.
    pub(crate) fn update_next(self: &Arc<Self>, ui: &AppWindow) {
        let store = ui.global::<Store>();
        while store.get_updating_id().is_empty()
            && store.get_install_state() != 1
            && self.installing.lock().unwrap().is_none()
        {
            let Some(id) = self.update_queue.lock().unwrap().pop_front() else {
                // The store's own round is over: what it had to leave is the person's.
                if self.unattended.swap(false, Ordering::SeqCst) {
                    self.offer_to_finish(ui);
                }
                // A restart into a newer Crumpet Store waited for the round to be over.
                self.when_idle(ui);
                return;
            };
            self.update_app(ui, &id);
        }
    }

    /// Update a library app in place: look up its newest release for this device and
    /// install the best option, without leaving the Library page.
    pub fn update_app(self: &Arc<Self>, ui: &AppWindow, id: &str) {
        let store = ui.global::<Store>();
        // Not the store's own: the tool that installed it is asked to update it.
        if let Some(waiting) = self.outside_update(id) {
            return self.update_outside(ui, id, waiting);
        }
        if store.get_install_state() == 1
            || !store.get_updating_id().is_empty()
            || self.installing.lock().unwrap().is_some()
        {
            // Something is downloading: this update takes its turn after it.
            let mut queue = self.update_queue.lock().unwrap();
            if self.state.lock().unwrap().installed(id).is_some() && !queue.iter().any(|waiting| waiting == id) {
                queue.push_back(id.to_string());
            }
            return;
        }
        let Some(app_id) = AppId::parse(id) else { return };
        let Some(entry) = self.state.lock().unwrap().installed(id).cloned() else { return };
        store.set_updating_id(id.into());
        store.set_install_progress(0.0);
        let id = id.to_string();
        self.job(
            move |app| {
                let catalog = app.catalog();
                let details = catalog.details(&app_id).map_err(|e| e.to_string())?;
                // Who publishes it and what its build does now, as a page finds it.
                let seen = catalog.seen_now(&details.summary);
                Ok::<_, String>((details, seen))
            },
            move |app, ui, result| {
                let store = ui.global::<Store>();
                let fail = |message: String| {
                    store.set_updating_id(SharedString::new());
                    app.toast(ui, &message, true);
                    app.update_next(ui);
                };
                let (details, seen) = match result {
                    Ok(found) => found,
                    Err(e) => return fail(format!("Couldn't update {}: {e}", entry.name)),
                };
                let Some(release) = details.release.clone().filter(|r| !r.options.is_empty()) else {
                    return fail(format!("{} no longer has a file for this device", entry.name));
                };
                // An AppImage found on the computer is updated with an AppImage, to go
                // over the file the person keeps, whatever else would suit this device.
                let option = (!entry.found_at.is_empty())
                    .then(|| release.options.iter().position(|o| o.plan.action == install::Action::PlaceAppImage))
                    .flatten()
                    .unwrap_or(0);
                let quiet = app.unattended.load(Ordering::SeqCst);
                // A list on the person's network that came over plain http could have
                // been changed on the way: what it offers waits for the person.
                let plain_list = details.summary.id.source == crumpet_fetch::model::SourceKind::Own && {
                    let list = details.summary.id.key.split('/').next().unwrap_or_default().to_string();
                    app.state().settings.own_sources.iter().any(|source| {
                        crumpet_fetch::source::own::slug(&source.name) == list && source.url.starts_with("http://")
                    })
                };
                if quiet && (plain_list || !install::unattended(&release.options[option].plan)) {
                    // It needs the person: it stays waiting in the Library.
                    store.set_updating_id(SharedString::new());
                    return app.update_next(ui);
                }
                // The checks an install from its page makes, made here, since this
                // update does not go through its page.
                let changes = entry
                    .seen
                    .as_ref()
                    .map(|before| crumpet_fetch::guard::changes(details.summary.id.source, before, &seen))
                    .unwrap_or_default();
                let needs_pin = !quiet && app.needs_pin_to_install(&format!("install:{id}"));
                if !changes.is_empty() || needs_pin {
                    store.set_updating_id(SharedString::new());
                    if quiet {
                        app.toast(ui, &format!("{} was not updated by itself: it has changed since you installed it. Open its page to decide.", entry.name), true);
                        return app.update_next(ui);
                    }
                    // Asked by the person: its page opens, and asks there.
                    *app.install_when_loaded.lock().unwrap() = Some(id.clone());
                    return app.open(ui, &id);
                }
                // Handed straight to the install: the page that is open, whichever
                // app's it is, is left as it is.
                let name = app.library_card(&entry).name.to_string();
                let waiting = Waiting {
                    option: release.options[option].clone(),
                    version: release.version.clone(),
                    index: option as i32,
                    name,
                    folder: None,
                    requirement: None,
                    lacks_fuse: false,
                    seen: Some(seen),
                    details,
                };
                app.start_install(ui, waiting, true);
            },
        );
    }

    pub fn check_updates(self: &Arc<Self>, ui: &AppWindow, announce: bool) {
        let store = ui.global::<Store>();
        let apps: Vec<(AppId, String)> = self
            .state()
            .shared
            .library
            .iter()
            .filter_map(|a| Some((AppId::parse(&a.id)?, a.version.clone())))
            .collect();
        if apps.is_empty() || store.get_checking_updates() {
            return;
        }
        store.set_checking_updates(true);
        let work_apps = apps.clone();
        self.job(
            move |app| app.catalog().check_updates(&work_apps),
            move |app, ui, statuses| {
                let available = statuses.iter().filter(|s| matches!(s, UpdateStatus::Available { .. })).count();
                let failed = statuses.iter().filter(|s| matches!(s, UpdateStatus::Unknown(_))).count();
                {
                    let mut updates = app.updates.lock().unwrap();
                    let state = app.state();
                    for ((id, _), status) in apps.iter().zip(statuses) {
                        let id = id.to_string();
                        // A version the person chose to skip is not announced again.
                        let skipped = state.installed(&id).map(|a| a.skipped_version.clone()).unwrap_or_default();
                        // Nor is any version, for an app the person keeps where it is.
                        let held = state.installed(&id).is_some_and(|a| a.held);
                        let status = match status {
                            UpdateStatus::Available { .. } if held => UpdateStatus::UpToDate,
                            UpdateStatus::Available { version, .. } if version == skipped => UpdateStatus::UpToDate,
                            other => other,
                        };
                        updates.insert(id, status);
                    }
                }
                app.last_checked.store(now_unix(), Ordering::SeqCst);
                ui.global::<Store>().set_checking_updates(false);
                app.refresh(ui);
                if announce {
                    let message = match (available, failed) {
                        (0, 0) => "Everything is up to date".to_string(),
                        (0, f) => format!("Couldn't check {}", plural(f, "app")),
                        (n, _) => format!("{} available", plural(n, "update")),
                    };
                    app.toast(ui, &message, available == 0 && failed > 0);
                }
                app.update_unattended(ui);
            },
        );
    }

    /// Is there a newer release of the store itself with a file for this device? One
    /// request, and quiet: the answer appears in Settings.
    pub fn check_store_update(self: &Arc<Self>, ui: &AppWindow) {
        let _ = ui;
        let Some(id) = self.store_app.clone() else { return };
        self.job(
            move |app| app.catalog().check_update(&id, env!("CARGO_PKG_VERSION")),
            |_app, ui, status| {
                let version = match status {
                    UpdateStatus::Available { version, .. } => version,
                    // Up to date, nothing for this device, or could not be checked: say nothing.
                    _ => String::new(),
                };
                show_store_update(ui, version);
            },
        );
    }

    /// The store is an app like any other and is, plainly, installed: it is kept in
    /// the library at the version that is running, so that it is listed, marked
    /// installed wherever it is shown, and offered updates like the rest.
    pub(crate) fn note_self(&self, ui: &AppWindow) {
        let Some(id) = self.store_app.clone() else { return };
        let running = format!("v{}", env!("CARGO_PKG_VERSION"));
        let program = self.self_program.as_ref().map(|path| path.display().to_string());
        // Nothing to note when the record already says this version, or names a newer
        // copy the store placed that is still there: then an older copy is running
        // (the update was put off until later) and the record of the newer one stands.
        let unchanged = self.state.lock().unwrap().installed(&id.to_string()).is_some_and(|own| {
            let placed =
                own.store_managed && own.path.as_deref().is_some_and(|path| std::path::Path::new(path).is_file());
            own.version == running || (placed && crumpet_fetch::version::is_newer(&own.version, &running))
        });
        // An earlier version could write the store's name over another app's when that
        // app was updated from the Library: "Bilby", as the store was called then. Such
        // an entry gets its own name back.
        let own_id = id.to_string();
        let misnamed = |app: &InstalledApp| {
            matches!(app.name.as_str(), "Bilby" | "Crumpet Store") // (not shown)
                && !app.id.eq_ignore_ascii_case(&own_id)
                && AppId::parse(&app.id).is_some_and(|id| id.source.is_forge() && !id.key.ends_with("/Bilby") && !id.key.ends_with("/Crumpet-Store"))
        };
        let renamed: Vec<InstalledApp> =
            self.state.lock().unwrap().library.iter().filter(|a| misnamed(a)).cloned().collect();
        if !renamed.is_empty() {
            self.update_state(ui, |state| {
                for app in state.library.iter_mut().filter(|a| misnamed(a)) {
                    app.name = app.id.rsplit('/').next().unwrap_or(&app.id).to_string();
                }
            });
            for app in renamed {
                let name = app.id.rsplit('/').next().unwrap_or(&app.id).to_string();
                if let (true, Some(path)) = (app.store_managed, app.path.as_deref().map(PathBuf::from)) {
                    if path.exists() {
                        let _ = install::add_menu_entry(&self.dirs, &app.id, &name, &path);
                    }
                }
            }
        }
        if unchanged {
            return;
        }
        self.update_state(ui, |state| {
            let text = id.to_string();
            match state.library.iter_mut().find(|app| app.id.eq_ignore_ascii_case(&text)) {
                // A newer copy is running than the one last noted.
                Some(own) => {
                    own.version = running.clone();
                    own.skipped_version.clear();
                }
                None => {
                    let mut summary = AppSummary::new(id.clone(), "Crumpet Store");
                    summary.author = "This store".to_string();
                    summary.summary = "The app store you are using.".to_string();
                    let mut own = InstalledApp::new(&summary, &running, "", "", now_unix());
                    own.path = program.clone();
                    state.library.push(own);
                }
            }
        });
    }

    /// Look for a newer Crumpet Store because the person asked, and say what was found.
    pub fn check_store_update_now(self: &Arc<Self>, ui: &AppWindow) {
        let Some(id) = self.store_app.clone() else { return };
        self.toast(ui, "Looking for a newer Crumpet Store…", false);
        self.job(
            move |app| app.catalog().check_update(&id, env!("CARGO_PKG_VERSION")),
            |app, ui, status| {
                let have = env!("CARGO_PKG_VERSION");
                let (version, message, bad) = match status {
                    UpdateStatus::Available { version, .. } => {
                        let message = format!("Crumpet Store {version} is available. You have {have}.");
                        (version, message, false)
                    }
                    UpdateStatus::Unknown(why) => {
                        (String::new(), format!("Could not look for a newer Crumpet Store: {why}"), true)
                    }
                    _ => (String::new(), format!("Crumpet Store {have} is the newest version."), false),
                };
                show_store_update(ui, version);
                app.refresh(ui);
                app.toast(ui, &message, bad);
            },
        );
    }

    /// Whether the open app updates with nobody asked: 0 as Settings says, 1 always,
    /// 2 never.
    pub fn set_app_auto_update(self: &Arc<Self>, ui: &AppWindow, choice: i32) {
        let store = ui.global::<Store>();
        let id = store.get_app().id.to_string();
        let auto = match choice {
            1 => Some(true),
            2 => Some(false),
            _ => None,
        };
        // Letting an app install with nobody asked is what the PIN is for, here as in
        // Settings: with one set, "always" is chosen there, PIN in hand.
        if auto == Some(true) && !self.state().settings.pin_hash.is_empty() && !self.state().settings.auto_update {
            return self.toast(ui, "A PIN guards this device: switch automatic updates on in Settings first.", true);
        }
        let mut known = false;
        self.update_state(ui, |state| known = state.set_auto_update(&id, auto));
        if known {
            store.set_app_auto_update(choice.clamp(0, 2));
        }
    }

    /// Keep the open app at the version that is installed, or go back to being
    /// offered its updates.
    pub fn toggle_hold(self: &Arc<Self>, ui: &AppWindow) {
        let store = ui.global::<Store>();
        let id = store.get_app().id.to_string();
        let held = !self.state().installed(&id).is_some_and(|app| app.held);
        let mut known = false;
        self.update_state(ui, |state| known = state.hold(&id, held));
        if !known {
            return;
        }
        store.set_held(held);
        if held {
            // What was waiting for it is no longer waiting.
            self.updates.lock().unwrap().insert(id, UpdateStatus::UpToDate);
            self.refresh(ui);
            self.toast(
                ui,
                "Kept at this version. Crumpet Store will not offer or install a newer one until you say so.",
                false,
            );
        } else {
            self.refresh(ui);
            self.check_updates(ui, false);
            self.toast(ui, "Updates for it are offered again.", false);
        }
    }

    /// Stop offering the update that is waiting for this app; the one after it is
    /// announced as usual.
    pub fn skip_update(&self, ui: &AppWindow, id: &str) {
        let waiting = self.updates.lock().unwrap().get(id).cloned();
        let Some(UpdateStatus::Available { version, .. }) = waiting else { return };
        let mut name = String::new();
        self.update_state(ui, |state| {
            if state.skip_version(id, &version) {
                name = state.installed(id).map(|a| a.name.clone()).unwrap_or_default();
            }
        });
        if name.is_empty() {
            return;
        }
        self.updates.lock().unwrap().insert(id.to_string(), UpdateStatus::UpToDate);
        self.refresh(ui);
        self.toast(ui, &format!("Skipping {name} {version}. You'll hear about the next one."), false);
    }

    /// Is something being installed, updated or waiting its turn? Leaving now would
    /// cut it off: a system update stopped half way can leave the system broken.
    pub(crate) fn working(&self, ui: &AppWindow) -> bool {
        let store = ui.global::<Store>();
        store.get_system_state() == 4
            || store.get_install_state() == 1
            || !store.get_updating_id().is_empty()
            || self.installing.lock().unwrap().is_some()
            || !self.update_queue.lock().unwrap().is_empty()
            || !self.aur_queue.lock().unwrap().is_empty()
            || self.install_when_loaded.lock().unwrap().is_some()
            || self.hidden_downloads.load(Ordering::SeqCst) > 0
            || !self.extras_fetching.lock().unwrap().is_empty()
    }

    /// Everything that was being installed has finished: what waited for that has
    /// its turn. A restart into the new Crumpet Store the person already said yes to
    /// happens now, and one they have yet to be asked about is asked now.
    pub(crate) fn when_idle(&self, ui: &AppWindow) {
        self.keep_awake(ui);
        if self.working(ui) {
            return;
        }
        if self.restart_when_idle.swap(false, Ordering::SeqCst) {
            *self.restart_to_ask.lock().unwrap() = None;
            return self.restart_into_new(ui);
        }
        let asked = self.restart_to_ask.lock().unwrap().take();
        if let Some(version) = asked {
            // Another question is on screen: this one waits for it.
            if ui.global::<Store>().get_gate() != 0 {
                *self.restart_to_ask.lock().unwrap() = Some(version);
                return;
            }
            self.ask(
                ui,
                1,
                "Crumpet Store is updated",
                &format!("Crumpet Store {version} is installed. Restart Crumpet Store to start using it."),
                Guarded::RestartStore,
            );
            let store = ui.global::<Store>();
            store.set_gate_no(l("Later"));
            store.set_gate_yes(l("Restart Crumpet Store now"));
        }
    }

    /// Start the newer copy of the store that was just placed, and leave. Not while
    /// something is being installed: then it happens when that has finished.
    pub(crate) fn restart_into_new(&self, ui: &AppWindow) {
        if self.working(ui) {
            self.restart_when_idle.store(true, Ordering::SeqCst);
            self.toast(ui, "Crumpet Store will restart when what is being installed has finished.", false);
            return;
        }
        let Some(path) = self.self_new.lock().unwrap().clone() else { return };
        // The new copy must start as the store, not be taken for a second one of this.
        let _ = std::fs::remove_file(instance::note(&self.dirs.cache));
        match (self.launcher)(&path) {
            Ok(()) => {
                self.toast(ui, "Restarting into the new Crumpet Store…", false);
                if !self.inline {
                    let _ = slint::quit_event_loop();
                }
            }
            Err(e) => {
                self.toast(ui, &format!("The new Crumpet Store is installed but could not be started: {e}"), true)
            }
        }
    }

    /// A newer Crumpet Store is in place: restart into it now, or later? Asked once nothing
    /// else is being installed, so that the answer cannot cut an update off.
    pub(crate) fn ask_restart_bilby(&self, ui: &AppWindow, version: &str) {
        *self.restart_to_ask.lock().unwrap() = Some(version.to_string());
        self.when_idle(ui);
    }
}

/// Say in Settings that a newer store is available (`""`: none).
fn show_store_update(ui: &AppWindow, version: String) {
    ui.global::<Store>().set_store_update(version.into());
}

#[cfg(test)]
mod tests {
    /// A newer copy that ends at once with an error did not take over, and that is
    /// remembered; one that ends well, or is still running a moment later, did.
    #[cfg(unix)]
    #[test]
    fn a_newer_copy_that_does_not_start_is_not_handed_over_to() {
        use std::os::unix::fs::PermissionsExt;
        let root = std::env::temp_dir().join(format!("crumpet-handover-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let mut dirs = super::Dirs::for_current_user();
        dirs.cache = root.join("cache");
        let copy = |name: &str, does: &str| {
            let path = root.join(name);
            std::fs::write(&path, format!("#!/bin/sh\n{does}\n")).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
            path
        };
        let note = super::bad_copy_note(&dirs);
        assert!(super::hand_over_to(&copy("passes-on", "exit 0"), &dirs) && !note.exists());
        assert!(super::hand_over_to(&copy("opens", "sleep 4"), &dirs) && !note.exists());
        let broken = copy("broken", "exit 1");
        assert!(!super::hand_over_to(&broken, &dirs));
        assert_eq!(std::fs::read_to_string(&note).unwrap(), broken.to_string_lossy());
        assert!(!super::hand_over_to(&root.join("not-there"), &dirs));
        let _ = std::fs::remove_dir_all(&root);
    }
}
