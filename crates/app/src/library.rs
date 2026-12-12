//! What is on the device: finding it, starting it and taking it off.

#[cfg(target_os = "linux")]
use crate::activation::wayland_activation;
use crate::gate::Guarded;
use crate::state::{InstalledApp, State};
use crate::text::{plain, plural};
use crate::{App, AppCard, AppWindow, Elsewhere, Section, Store};
use crumpet_fetch::model::{AppId, SourceKind};
use crumpet_fetch::Error;
use crumpet_fetch_install::install;
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::Arc;

impl App {
    /// Find what is installed on the device that the store did not install: Flatpaks,
    /// Steam games and the system's packages. Read from disk, in the background.
    pub fn scan_installed(self: &Arc<Self>, ui: &AppWindow) {
        let _ = ui;
        self.job(
            |app| {
                let os = app.platform.read().unwrap().os;
                // (A Flatpak the store installed from a bundle is in its library
                // under the project it came from, and is not listed again here.)
                let bundles: Vec<String> =
                    app.state().shared.library.iter().map(|entry| entry.flatpak.clone()).collect();
                let mut apps: Vec<(String, String)> =
                    crumpet_fetch::source::flathub::installed_apps(&app.dirs.flatpak_roots)
                        .into_iter()
                        .filter(|(id, _)| !bundles.iter().any(|bundle| bundle == id))
                        .map(|(id, name)| (format!("flathub:{id}"), name))
                        .collect();
                let libraries =
                    app.steam_libraries.clone().unwrap_or_else(|| crumpet_fetch::source::steam::default_libraries(os));
                apps.extend(
                    crumpet_fetch::source::steam::installed_games(&libraries)
                        .into_iter()
                        .map(|(id, name)| (format!("steam:{id}"), name)),
                );
                // What the system's package manager installed and shows in the app menu.
                let catalog = app.catalog();
                let mut entries = std::collections::HashMap::new();
                // Package files the store installed itself (a project's own build
                // from GitHub) have their place in the library already: the system's
                // package of that name is not listed a second time.
                let own_files: Vec<String> = app
                    .state()
                    .library
                    .iter()
                    .filter_map(|entry| entry.path.as_deref())
                    .filter_map(|path| Path::new(path).file_name().map(|name| name.to_string_lossy().into_owned()))
                    .filter(|file| file.contains(".pkg.tar")) // (not shown)
                    .collect();
                let own_package = |name: &str| own_files.iter().any(|file| file.starts_with(&format!("{name}-")));
                for (id, name, entry) in catalog.installed_programs() {
                    if own_package(&id.key) {
                        continue;
                    }
                    let id = id.to_string();
                    if !apps.iter().any(|(known, _)| known.eq_ignore_ascii_case(&id)) {
                        if let Some(entry) = entry {
                            entries.insert(id.to_ascii_lowercase(), entry);
                        }
                        apps.push((id, name));
                    }
                }
                let packages = catalog.installed_packages().iter().map(|name| plain(name)).collect();
                // What came from the AUR, and which of it the AUR has a newer version
                // of. Every one of them belongs in the Library, also a tool with no
                // entry in the app menu: it is there to be updated and removed.
                let mut aur = crate::Aur::default();
                if catalog.available_sources().contains(&SourceKind::Aur) {
                    let mut installed = install::aur::foreign(app.host.as_ref());
                    installed.retain(|(name, _)| !own_package(name));
                    let names: Vec<String> = installed.iter().map(|(name, _)| name.clone()).collect();
                    let newest = catalog.versions(SourceKind::Aur, &names);
                    aur.pending = install::aur::pending(app.host.as_ref(), &installed, &newest);
                    aur.installed =
                        installed.into_iter().filter(|(name, _)| newest.iter().any(|(n, _)| n == name)).collect();
                    for (name, _) in &aur.installed {
                        let id = format!("aur:{name}");
                        if !apps.iter().any(|(known, _)| known.eq_ignore_ascii_case(&id)) {
                            apps.push((id, name.clone()));
                        }
                    }
                }
                app.give_web_apps_their_own_windows();
                // On Android: an app Crumpet Store installed that has since been removed (from
                // Android's own settings, say) leaves the library.
                #[cfg(target_os = "android")]
                let gone: Vec<String> = app
                    .state()
                    .library
                    .iter()
                    .filter(|entry| entry.file.ends_with(".apk"))
                    .filter_map(|entry| crumpet_fetch::model::AppId::parse(&entry.id))
                    .filter(|id| id.source == SourceKind::FDroid)
                    .filter(|id| crate::android::has_package(&id.key) == Some(false))
                    .map(|id| id.to_string())
                    .collect();
                #[cfg(not(target_os = "android"))]
                let gone: Vec<String> = Vec::new();
                let ids = apps.iter().map(|(id, _)| id.to_ascii_lowercase()).collect();
                (Elsewhere { apps, ids, packages, entries }, aur, gone)
            },
            |app, ui, (found, aur, gone)| {
                *app.elsewhere.write().unwrap() = found;
                *app.aur.lock().unwrap() = aur;
                if !gone.is_empty() {
                    app.update_state(ui, |state| {
                        for id in &gone {
                            state.remove(id);
                        }
                    });
                }
                app.refresh(ui);
                // A page that is open may be one of them: it says so now.
                let store = ui.global::<Store>();
                if store.get_details_open() {
                    app.show_aur_installed(&store);
                    app.show_outside_update(&store);
                }
            },
        );
    }

    /// Web apps added while no browser here could give them a window of their own
    /// open as pages in the usual browser. Once such a browser is installed, their
    /// menu entries are written again to use it.
    pub(crate) fn give_web_apps_their_own_windows(&self) {
        if self.opens_sites_in_browser() || install::find_app_browser(&self.dirs).is_none() {
            return;
        }
        for app in self.state().shared.library.iter().filter(|app| app.id.starts_with("web:")) {
            let entry = install::menu_entry_path(&self.dirs, &app.id);
            let plain = std::fs::read_to_string(&entry).is_ok_and(|text| !text.contains("--app="));
            if let (true, Some(host)) = (plain, app.id.strip_prefix("web:")) {
                let url = crumpet_fetch::source::web::address(host);
                let _ = install::write_web_shortcut(&self.dirs, &app.id, &app.name, &url);
            }
        }
    }

    /// Is this app on the device although the store did not install it? Its own entry
    /// may be (a Flatpak, a Steam game), or the system's package of the same name: the
    /// VLC on Flathub's page is "installed" when the distribution's vlc is.
    pub(crate) fn installed_elsewhere(&self, id: &AppId, name: &str) -> bool {
        let known = self.elsewhere.read().unwrap();
        let text = id.to_string();
        if known.ids.contains(&text.to_ascii_lowercase()) {
            return true;
        }
        // By name, only when the app's name and the last part of its id agree on it,
        // so that somebody's unrelated project called "notes" is not marked.
        let tail = plain(id.key.rsplit(['/', '.']).next().unwrap_or(&id.key));
        tail.chars().count() >= 3 && tail == plain(name) && known.packages.contains(&tail)
    }

    /// The app on this device that is this one under another name for it: the system's
    /// own steam package when the page open is Steam's from its maker's website or
    /// from Flathub. Matched as `installed_elsewhere` matches, so that the page of an
    /// app marked "Installed" can also open it.
    pub(crate) fn same_app_here(&self, id: &str, name: &str) -> Option<String> {
        let app = AppId::parse(id)?;
        let tail_of = |key: &str| plain(key.rsplit(['/', '.']).next().unwrap_or(key));
        let tail = tail_of(&app.key);
        if tail.chars().count() < 3 || tail != plain(name) {
            return None;
        }
        let known = self.elsewhere.read().unwrap();
        known
            .apps
            .iter()
            .filter(|(other, _)| !other.eq_ignore_ascii_case(id))
            .find(|(other, other_name)| {
                plain(other_name) == tail || AppId::parse(other).is_some_and(|other| tail_of(&other.key) == tail)
            })
            .map(|(other, _)| other.clone())
    }

    /// What to start for the app whose page is open, and the id it is on the device
    /// under: its own, or that of the same app installed some other way.
    pub(crate) fn to_start(&self, id: &str, name: &str) -> Option<(String, PathBuf)> {
        if let Some(path) = self.launchable(id) {
            return Some((id.to_string(), path));
        }
        let twin = self.same_app_here(id, name)?;
        let path = self.launchable(&twin)?;
        Some((twin, path))
    }

    /// The file to run for an app the store placed itself, if it is still there.
    pub(crate) fn launchable(&self, id: &str) -> Option<PathBuf> {
        // The store itself is already open. Only a newer copy just placed can be
        // "opened": that restarts into it.
        if self.store_app.as_ref().is_some_and(|own| own.to_string().eq_ignore_ascii_case(id)) {
            return self.self_new.lock().unwrap().clone();
        }
        let state = self.state.lock().unwrap();
        // A web app is opened by starting Crumpet Browser on its address on a TV, and in
        // the person's own browser anywhere else.
        if id.starts_with("web:") {
            state.installed(id)?;
            if !self.opens_sites_in_browser() {
                return Some(PathBuf::from("browser"));
            }
            return install::find_tv_browser(&self.dirs).map(|browser| browser.program);
        }
        // A Flatpak is run by Flatpak, whoever installed it.
        if let Some(app_id) = id.strip_prefix("flathub:") {
            // (An add-on from Flathub has nothing to start: no Open for it.)
            return crumpet_fetch::source::flathub::can_be_started(&self.dirs.flatpak_roots, app_id)
                .then(|| self.dirs.flatpak.clone());
        }
        // So is one that arrived as a bundle from the developer's own page.
        if let Some(app_id) = state.installed(id).map(|a| a.flatpak.as_str()).filter(|f| !f.is_empty()) {
            return install::flatpak_app_installed(&self.dirs, app_id).then(|| self.dirs.flatpak.clone());
        }
        // Something Steam has installed is started by asking Steam.
        if let Some(number) = id.strip_prefix("steam:") {
            use crumpet_fetch::source::steam;
            let os = self.platform.read().unwrap().os;
            let libraries = self.steam_libraries.clone().unwrap_or_else(|| steam::default_libraries(os));
            return steam::is_installed(&libraries, number).then(|| steam::run_link(number)).flatten();
        }
        // What the system's package manager installed is started as its menu entry says.
        if state.installed(id).is_none() {
            if let Some(entry) = self.outside_entry(id) {
                return Some(entry);
            }
        }
        // A file found on the computer and taken on is started where it is.
        if let Some(found) = state.installed(id).filter(|a| !a.found_at.is_empty()) {
            let path = PathBuf::from(&found.found_at);
            return path.is_file().then_some(path);
        }
        let app = state.installed(id).filter(|a| a.store_managed)?;
        let path = PathBuf::from(app.path.as_deref()?);
        (path.starts_with(&self.dirs.applications) && path.is_file()).then_some(path)
    }

    /// The Flatpak app behind this entry, when Flatpak is what runs it: one from Flathub,
    /// or one the store installed from a downloaded bundle.
    pub(crate) fn flatpak_app(&self, id: &str) -> Option<String> {
        if let Some(app_id) = id.strip_prefix("flathub:") {
            return Some(app_id.to_string());
        }
        let state = self.state.lock().unwrap();
        state.installed(id).map(|a| a.flatpak.clone()).filter(|f| install::flatpak_app_id_ok(f))
    }

    /// Start the open app, when the store installed it as a file it can run.
    ///
    /// The window system is first asked for leave to bring another window to the
    /// front (see `install::grant_activation`), which takes a moment to arrive; the app
    /// is started when it has, or shortly after if it never does.
    pub fn launch(self: &Arc<Self>, ui: &AppWindow) {
        #[cfg(target_os = "linux")]
        if !self.inline && !self.launch_waiting.load(Ordering::SeqCst) {
            use slint::winit_030::winit::platform::startup_notify::WindowExtStartupNotify;
            use slint::winit_030::WinitWindowAccessor;
            // On Wayland the store asks itself, with the serial of the press that led
            // here, and has the answer at once.
            if let Some(token) = wayland_activation(ui, |activation| activation.token()).flatten() {
                install::grant_activation(token);
                self.launch_now(ui);
                return;
            }
            // Elsewhere (the X Window System) the windowing library asks, and the
            // answer arrives as an event a moment later.
            let asked = ui.window().with_winit_window(|window| window.request_activation_token().is_ok());
            if asked == Some(true) {
                self.launch_waiting.store(true, Ordering::SeqCst);
                let (app, weak) = (self.clone(), ui.as_weak());
                slint::Timer::single_shot(std::time::Duration::from_millis(600), move || {
                    if let Some(ui) = weak.upgrade() {
                        app.launch_granted(&ui, None);
                    }
                });
                return;
            }
        }
        self.launch_now(ui);
    }

    /// The window system answered (or took too long to): start what was waiting, once.
    pub(crate) fn launch_granted(self: &Arc<Self>, ui: &AppWindow, token: Option<String>) {
        if !self.launch_waiting.swap(false, Ordering::SeqCst) {
            return;
        }
        if let Some(token) = token {
            install::grant_activation(token);
        }
        self.launch_now(ui);
    }

    pub(crate) fn launch_now(self: &Arc<Self>, ui: &AppWindow) {
        let store = ui.global::<Store>();
        let page = store.get_app();
        let Some((id, path)) = self.to_start(page.id.as_str(), page.name.as_str()) else { return };
        // The store's own newer copy: start it and leave, so the person is in the new
        // version at once.
        if self.store_app.as_ref().is_some_and(|own| own.to_string().eq_ignore_ascii_case(&id)) {
            self.restart_into_new(ui);
            return;
        }
        let started = if let Some(host) = id.strip_prefix("web:").filter(|_| !self.opens_sites_in_browser()) {
            // A window of its own where a browser here can give it one; else a page
            // in the usual browser.
            let url = crumpet_fetch::source::web::address(host);
            match install::find_app_browser(&self.dirs) {
                Some(browser) => (self.runner)(&browser.program, &browser.args(&url)),
                None => (self.browser)(&url),
            }
        } else if let Some(host) = id.strip_prefix("web:") {
            match install::find_tv_browser(&self.dirs) {
                Some(browser) => (self.runner)(
                    &browser.program,
                    &browser.args(&[format!("--url={}", crumpet_fetch::source::web::address(host))]),
                ),
                None => Err(Error::Unsupported("Crumpet Browser is no longer on this device.".into())),
            }
        } else if let Some(app_id) = self.flatpak_app(&id) {
            (self.runner)(&path, &["run".to_string(), app_id])
        } else if id.starts_with("steam:") {
            // A link, handed to the system, which passes it to Steam.
            (self.opener)(&path)
        } else if self.outside_entry(&id).is_some_and(|entry| entry == path) {
            self.launch_outside(&path)
        } else {
            // A program is watched for a moment as it starts, away from the interface:
            // one that closes straight away says why.
            let requirement = self.needed.lock().unwrap().clone();
            // Only an AppImage needs FUSE; one already unpacked starts as it is.
            let lacks_fuse =
                self.lacks_fuse.load(Ordering::SeqCst) && crumpet_fetch_install::needs::as_appimage(&path).is_some();
            let layering = if lacks_fuse { self.layering.clone() } else { None };
            // Already added and waiting on a restart: starting it now would only fail.
            if layering.is_some() && self.fuse_staged.load(Ordering::SeqCst) {
                self.ask_restart(ui);
                return;
            }
            let said = match (lacks_fuse, &requirement) {
                _ if layering.is_some() => format!("Adding what {} needs to this system…", store.get_app().name),
                (true, Some(_)) => format!("Installing what {} needs, then opening it…", store.get_app().name),
                (true, None) => {
                    format!("Getting {} ready to run on this system, then opening it…", store.get_app().name)
                }
                _ => format!("Opening {}…", store.get_app().name),
            };
            self.toast(ui, &said, false);
            let launcher = self.launcher.clone();
            let app_id = id.clone();
            let (me, timed_id) = (self.clone(), id.clone());
            let app_name = store.get_app().name.to_string();
            self.job(
                move |app| {
                    // As when installing: FUSE where it can be had, else unpack the app.
                    let mut program = path.clone();
                    let mut unpack = lacks_fuse && requirement.is_none();
                    if let Some(tool) = &layering {
                        // Added: it runs after a restart, which is asked about next.
                        if app.stage_fuse(tool) {
                            return Ok(None);
                        }
                        unpack = true;
                    } else if let (true, Some(package)) = (lacks_fuse, &requirement) {
                        unpack = app.install_requirement(package).is_err();
                    }
                    if unpack {
                        program = install::unpack_appimage(&path)?;
                    }
                    // A GOG game's saves come from GOG's cloud first, where they changed
                    // there. Where they changed on both sides, it is not started: the
                    // person chooses on its page which to keep.
                    me.saves_before_play(&timed_id)?;
                    if app.times_play {
                        app.playing.lock().unwrap().insert(timed_id.clone());
                        // What a GOG game records goes to GOG through Comet, started
                        // first so that the game finds it at once.
                        me.galaxy_for(&timed_id, &program);
                    }
                    if app.times_play {
                        // Timed, minute by minute: how long it was played is the
                        // person's to see in their library. When it ends, its saves
                        // go to GOG's cloud.
                        // (Over within moments, nothing is left to watch, nor Comet
                        // to keep for it.)
                        let gone_at_once = timed_id.clone();
                        // A GOG game's time is told to GOG, as Galaxy does: written
                        // down as it goes, here rather than on the interface's
                        // thread, and told when it ends.
                        let mut session = me.gog_session_for(&timed_id);
                        let never_ran = session.clone();
                        let played = move |seconds: u64, ended: bool| {
                            if let Some(session) = session.as_mut() {
                                me.gog_played_more(session, seconds, ended);
                            }
                            let (app, id) = (me.clone(), timed_id.clone());
                            let _ = slint::invoke_from_event_loop(move || {
                                if let Some(ui) = app.ui.upgrade() {
                                    if seconds > 0 {
                                        app.note_played(&ui, &id, seconds);
                                    }
                                    if ended {
                                        app.playing.lock().unwrap().remove(&id);
                                        app.galaxy_done(&id);
                                        // Only sent: nothing here is replaced, in case
                                        // the game is in truth still writing.
                                        app.cloud_saves(
                                            &ui,
                                            &id,
                                            Some(crumpet_fetch_install::gog_saves::Keep::SendOnly),
                                        );
                                    }
                                }
                            });
                        };
                        match install::launch_timed(&program, Box::new(played)) {
                            Ok(true) => {}
                            Ok(false) => {
                                app.galaxy_done(&gone_at_once);
                                app.gog_session_over(never_ran.as_ref());
                            }
                            Err(e) => {
                                app.galaxy_done(&gone_at_once);
                                app.gog_session_over(never_ran.as_ref());
                                return Err(e);
                            }
                        }
                    } else {
                        launcher(&program)?;
                    }
                    Ok((program != path).then_some(program))
                },
                move |app, ui, started: crumpet_fetch::Result<Option<PathBuf>>| match started {
                    Ok(None) if app.fuse_just_staged.swap(false, Ordering::SeqCst) => {
                        app.show_app_sources(ui);
                        app.ask_restart(ui);
                    }
                    // It runs from its folder now: the library and the menu follow.
                    Ok(Some(program)) => {
                        let now = program.display().to_string();
                        app.update_state(ui, |state| {
                            if let Some(entry) = state.library.iter_mut().find(|a| a.id == app_id) {
                                entry.path = Some(now.clone());
                            }
                        });
                        let _ = install::add_menu_entry(&app.dirs, &app_id, &app_name, &program);
                        app.show_app_sources(ui);
                        app.note_played(ui, &app_id, 0);
                    }
                    Ok(None) => app.note_played(ui, &app_id, 0),
                    Err(e) => app.toast(ui, &format!("Couldn't open it. {e}"), true),
                },
            );
            return;
        };
        match started {
            Ok(()) => {
                self.toast(ui, &format!("Opening {}…", store.get_app().name), false);
                // Handed to something else to start (Flatpak, Steam, a browser): how
                // long it runs is not known here, but when it was last started is.
                self.note_played(ui, &id, 0);
            }
            Err(e) => self.toast(ui, &format!("Couldn't open it: {e}"), true),
        }
    }

    /// Is the app on the page one the store did not install, but can take off the
    /// device: a Flatpak, a Steam game, or something the system's own tools look after?
    pub(crate) fn can_uninstall(&self, state: &State, store: &Store) -> bool {
        let id = store.get_app().id.to_string();
        if id.is_empty() || state.installed(&id).is_some() {
            return false;
        }
        let Some(app) = AppId::parse(&id) else { return false };
        match app.source {
            SourceKind::Flathub => crumpet_fetch::source::flathub::is_installed(&self.dirs.flatpak_roots, &app.key),
            SourceKind::Steam => {
                self.elsewhere.read().unwrap().apps.iter().any(|(known, _)| known.eq_ignore_ascii_case(&id))
            }
            _ => {
                !store.get_installed_version().is_empty()
                    && install::removal(&app, &self.platform.read().unwrap()).is_some()
            }
        }
    }

    /// Take an app off the device that the store did not put there. Flatpak and Steam
    /// are asked to; what the system's own tools look after is removed with them, by
    /// itself or not at all.
    pub(crate) fn uninstall_outside(self: &Arc<Self>, ui: &AppWindow, id: &str) {
        let Some(app_id) = AppId::parse(id) else { return };
        let store = ui.global::<Store>();
        let shown = store.get_app();
        let name = if shown.id == id && !shown.name.is_empty() { shown.name.to_string() } else { app_id.key.clone() };
        let forget = |app: &App| {
            let mut known = app.elsewhere.write().unwrap();
            known.apps.retain(|(known, _)| !known.eq_ignore_ascii_case(id));
            known.ids.remove(&id.to_ascii_lowercase());
        };
        match app_id.source {
            SourceKind::Flathub => {
                let args = ["uninstall", "--noninteractive", "--assumeyes", app_id.key.as_str()].map(String::from);
                match (self.runner)(&self.dirs.flatpak, &args) {
                    Ok(()) => {
                        forget(self);
                        if shown.id == id {
                            store.set_installed_version(SharedString::new());
                        }
                        self.refresh(ui);
                        self.toast(ui, &format!("Uninstalling {name}…"), false);
                    }
                    Err(e) => self.toast(ui, &format!("{name} could not be uninstalled: {e}"), true),
                }
            }
            SourceKind::Steam => {
                // Steam removes its own games, and asks first.
                match (self.opener)(std::path::Path::new(&format!("steam://uninstall/{}", app_id.key))) {
                    Ok(()) => self.toast(ui, &format!("Steam asks whether to uninstall {name}"), false),
                    Err(e) => self.toast(ui, &format!("{name} could not be uninstalled: {e}"), true),
                }
            }
            _ => self.uninstall_with_system(ui, &app_id, &name),
        }
    }

    /// Have the system's own tool remove a package, a snap or a winget package.
    pub(crate) fn uninstall_with_system(self: &Arc<Self>, ui: &AppWindow, app_id: &AppId, name: &str) {
        let platform = self.platform.read().unwrap().clone();
        let Some(removal) = install::removal(app_id, &platform) else { return };
        let later = removal.command.contains("rpm-ostree");
        self.toast(ui, &format!("Uninstalling {name}…"), false);
        let (id, name) = (app_id.to_string(), name.to_string());
        self.job(
            move |app| install::remove_with(&removal, &app.dirs),
            move |app, ui, result| {
                let store = ui.global::<Store>();
                match result {
                    Ok(()) if later => app.toast(ui, &format!("{name} will be gone after a restart"), false),
                    Ok(()) => {
                        if store.get_app().id == id.as_str() {
                            store.set_installed_version(SharedString::new());
                        }
                        app.toast(ui, &format!("{name} uninstalled"), false);
                    }
                    Err(Error::Cancelled) => app.toast(ui, &format!("{name} was not uninstalled"), false),
                    Err(e) => app.toast(ui, &format!("{name} could not be uninstalled: {e}"), true),
                }
                app.scan_installed(ui);
                app.refresh(ui);
            },
        );
    }

    /// Something from the library was started from here just now (`seconds` is 0),
    /// or has run that many seconds more. Kept in the library, and said on its page
    /// where that is the one open.
    pub fn note_played(&self, ui: &AppWindow, id: &str, seconds: u64) {
        let mut known = false;
        self.update_state(ui, |state| known = state.note_played(id, seconds, crate::state::now_unix()));
        let store = ui.global::<Store>();
        if known && store.get_app().id.as_str().eq_ignore_ascii_case(id) {
            store.set_played(self.played_text(id));
        }
        // The Library's rows say it too: brought up to date when something is
        // started. (Not as it runs: the lists would be built anew under the person.)
        if known && seconds == 0 {
            self.refresh(ui);
        }
    }

    /// What Steam on this device says of how long its games were played: read from
    /// Steam's own files as the store starts, with nothing asked of anyone.
    pub(crate) fn read_steam_playtime(self: &Arc<Self>) {
        let os = self.platform.read().unwrap().os;
        let steamid = self.steam.read().unwrap().as_ref().map(|account| account.steamid.clone());
        // Steam's own files only on the person's own device: a demonstration or a
        // test has no Steam. What a sign-in learnt is the store's own file.
        let real = self.real_device;
        let kept = self.steam_played_file();
        self.job(
            move |_| {
                let learnt = crumpet_fetch_accounts::steam_played::kept(&kept);
                if !real {
                    return learnt;
                }
                let here = crumpet_fetch_accounts::steam_played::of(
                    &crumpet_fetch::source::steam::roots(os),
                    steamid.as_deref(),
                );
                crumpet_fetch_accounts::steam_played::longer(learnt, here)
            },
            |app, ui, found| app.take_steam_playtime(ui, found),
        );
    }

    /// Where what a Steam sign-in learnt of the account's playing is kept: with the
    /// store's own files on this device, apart from the settings and their backups.
    pub(crate) fn steam_played_file(&self) -> PathBuf {
        self.dirs.config.join("steam-played.json")
    }

    /// Steam's word on how long games were played, from wherever it came: put with
    /// what is known already (the longer time, the later day), and said on the page
    /// that is open.
    pub(crate) fn take_steam_playtime(
        &self,
        ui: &AppWindow,
        found: std::collections::HashMap<u32, crumpet_fetch_accounts::steam_played::Played>,
    ) {
        if found.is_empty() {
            return;
        }
        {
            let mut known = self.store_played.lock().unwrap();
            for (game, played) in found {
                let entry = known.entry(AppId::new(SourceKind::Steam, game.to_string()).to_string()).or_default();
                entry.seconds = entry.seconds.max(played.seconds);
                entry.last = entry.last.max(played.last);
            }
        }
        let store = ui.global::<Store>();
        store.set_played(self.played_text(store.get_app().id.as_str()));
    }

    /// A GOG game's page was opened: where the person owns it, GOG is asked, with
    /// their sign-in, how long they have played it. Once for each game while the
    /// store is open.
    pub(crate) fn ask_gog_playtime(self: &Arc<Self>, id: &str) {
        let Some(app_id) = AppId::parse(id).filter(|app| app.source == SourceKind::Gog && self.owns(app)) else {
            return;
        };
        let (Ok(game), Some(user)) =
            (app_id.key.parse::<u64>(), self.gog.read().unwrap().as_ref().map(|account| account.user.clone()))
        else {
            return;
        };
        let key = app_id.to_string();
        // Asked already (an entry with nothing in it says "and nothing known"), or
        // being asked: what is there stays as it is.
        {
            let mut known = self.store_played.lock().unwrap();
            if known.contains_key(&key) {
                return;
            }
            known.insert(key.clone(), Default::default());
        }
        let generation = self.gog_generation.load(Ordering::SeqCst);
        self.job(
            move |app| {
                let access = app.gog_working_key(std::time::Duration::from_secs(45 * 60), false)?;
                crumpet_fetch_accounts::gog_played::of(app.catalog().http().as_ref(), &access, &user, game)
            },
            move |app, ui, seconds: crumpet_fetch::Result<Option<u64>>| {
                // Signed out, or in as someone else, meanwhile: not theirs to show,
                // and not "asked" for whoever is signed in now.
                if app.gog_generation.load(Ordering::SeqCst) != generation {
                    app.store_played.lock().unwrap().remove(&key);
                    return;
                }
                match seconds {
                    Ok(Some(seconds)) => {
                        let played = crumpet_fetch_accounts::steam_played::Played { seconds, last: 0 };
                        app.store_played.lock().unwrap().insert(key.clone(), played);
                        let store = ui.global::<Store>();
                        if store.get_app().id.as_str().eq_ignore_ascii_case(&key) {
                            store.set_played(app.played_text(&key));
                        }
                    }
                    Ok(None) => {}
                    // GOG did not answer: asked again the next time its page is opened.
                    // Said where problems are written down, without the address
                    // asked, which holds the account's number.
                    Err(e) => {
                        let why = match e {
                            Error::Status { code, .. } => format!("it answered {code}"), // (not shown)
                            Error::Network(_) => "the network".to_string(),              // (not shown)
                            Error::Parse(_) => "an answer that could not be read".to_string(), // (not shown)
                            _ => "something else".to_string(),                           // (not shown)
                        };
                        eprintln!("crumpet-store: GOG did not say how long a game was played: {why}");
                        app.store_played.lock().unwrap().remove(&key);
                    }
                }
            },
        );
    }

    /// "3 h 20 min played  ·  Last played yesterday": how long something was played
    /// and when last. The longer of what its store says (Steam's own files, GOG's
    /// answer) and what was counted here when it was started from Crumpet Store; nothing
    /// where neither knows of any.
    pub(crate) fn played_text(&self, id: &str) -> SharedString {
        let of_store = self.store_played.lock().unwrap().get(&id.to_lowercase()).copied().unwrap_or_default();
        let counted = {
            let state = self.state.lock().unwrap();
            state.installed(id).map(|entry| (entry.played, entry.last_played)).unwrap_or_default()
        };
        let (played, last_played) = (of_store.seconds.max(counted.0), of_store.last.max(counted.1));
        if played < 60 && last_played == 0 {
            return SharedString::new();
        }
        let (hours, minutes) = (played / 3600, played % 3600 / 60);
        let long = match (hours, minutes) {
            (0, 0) => SharedString::new(),
            (0, minutes) => crate::l(format!("{minutes} min played")),
            (hours, minutes) => crate::l(format!("{hours} h {minutes} min played")),
        };
        let now = crate::state::now_unix();
        let when = crumpet_fetch::model::age_label(&crumpet_fetch::model::date_from_unix(last_played as i64), now);
        // "today" and "3 days ago" are put into the person's language first: filled
        // in as one word, they would be taken for a name and left as they are.
        // GOG says how long, and not when.
        if last_played == 0 {
            return long;
        }
        let last = crate::l(format!("Last played {}", crate::l(when)));
        if long.is_empty() {
            last
        } else {
            format!("{long}  ·  {last}").into()
        }
    }

    /// Ask the stores what the person's favourites cost now (those sold on Steam or
    /// GOG, and not already theirs): shown on the favourites, and the person told when
    /// one goes on sale. A minute after start and then every six hours, whether or not
    /// updates are looked for; never two looks at once.
    pub(crate) fn check_prices(self: &Arc<Self>) {
        const EVERY: std::time::Duration = std::time::Duration::from_secs(6 * 60 * 60);
        if self.prices_asked.lock().unwrap().is_some_and(|asked| asked.elapsed() < EVERY) {
            return;
        }
        let state = self.state();
        let all: Vec<String> = state.favourites.iter().map(|favourite| favourite.id.clone()).collect();
        // A game the person has, installed or owned in its store, is not watched.
        let wanted: Vec<crate::state::Favourite> = state
            .favourites
            .iter()
            .filter(|favourite| favourite.id.starts_with("steam:") || favourite.id.starts_with("gog:"))
            .filter(|favourite| state.installed(&favourite.id).is_none())
            .filter(|favourite| AppId::parse(&favourite.id).is_none_or(|id| !self.owns(&id)))
            .cloned()
            .collect();
        if wanted.is_empty() || self.asking_prices.swap(true, Ordering::SeqCst) {
            return;
        }
        *self.prices_asked.lock().unwrap() = Some(std::time::Instant::now());
        let told = self.dirs.config.join("sales-told.json");
        self.job(
            move |app| {
                let wanted: Vec<&crate::state::Favourite> = wanted.iter().collect();
                let prices = crumpet_fetch_accounts::price_watch::prices(&app.catalog(), &wanted);
                let new = crumpet_fetch_accounts::price_watch::newly_on_sale(&prices, &all, &told);
                app.asking_prices.store(false, Ordering::SeqCst);
                (prices, new)
            },
            |app, ui, (prices, new)| app.show_prices(ui, prices, new),
        );
    }

    /// What the favourites cost now, on their tiles; and the person told of those
    /// newly on sale: as a notice from the system while Crumpet Store is in the tray, else
    /// on screen.
    pub fn show_prices(
        &self,
        ui: &AppWindow,
        prices: Vec<crumpet_fetch_accounts::price_watch::Price>,
        new: Vec<crumpet_fetch_accounts::price_watch::Price>,
    ) {
        *self.fav_prices.lock().unwrap() = prices.into_iter().map(|price| (price.id.clone(), price)).collect();
        self.refresh(ui);
        let said = match new.as_slice() {
            [] => return,
            [one] => format!("{} is on sale: −{}%, now {}.", one.name, one.cut(), one.price),
            many => crate::i18n::trn(
                "{n} of your favourites is on sale.",
                "{n} of your favourites are on sale.",
                many.len(),
            ),
        };
        if self.in_tray.load(Ordering::SeqCst) {
            (self.notifier)("Crumpet Store", &crate::i18n::tr(&said));
        } else {
            self.toast(ui, &said, false);
        }
    }

    /// A new major version of an app the person has (2.8 to 3.0), worth more than the
    /// mark on its card: a banner of its own on the home page, which opens its page.
    /// The newest such of them, if any; a smaller update is only marked on its card.
    pub(crate) fn big_update_row(&self) -> Option<Section> {
        let state = self.state();
        let updates = self.updates.lock().unwrap();
        let (app, version) = state
            .library
            .iter()
            .filter_map(|app| match updates.get(&app.id) {
                Some(crumpet_fetch::catalog::UpdateStatus::Available { version, .. })
                    if crumpet_fetch::version::is_major_step(&app.version, version) =>
                {
                    Some((app, version.clone()))
                }
                _ => None,
            })
            .max_by_key(|(app, _)| app.installed_at)?;
        drop(updates);
        let card = self.library_card(app);
        let bare = |v: &str| v.trim_start_matches(['v', 'V']).to_string();
        Some(Section {
            title: crate::l(format!("{} {} is out", app.name, bare(&version))),
            note: crate::l(format!("You have {}.", bare(&app.version))),
            apps: ModelRc::new(VecModel::from(vec![crate::cards::at_the_top(card)])),
            look: 2,
            ..Default::default()
        })
    }

    /// "Continue playing": the person's games, by when they were last played, newest
    /// first: those in the library (Crumpet Store's own count, and what their store says) and
    /// those the Steam app installed (what Steam says). Each says how long it was
    /// played and when, and opens its page, where Open starts it. Nothing when no game
    /// has been played that anyone knows of.
    pub(crate) fn continue_row(&self) -> Option<Section> {
        const MOST: usize = 10;
        let state = self.state();
        // As the home page's other rows: nothing for adults in family mode, nor unless
        // the person asked for such things on the home page. A game the Steam app
        // installed says nothing of that here: in family mode, such games are left out.
        let settings = &state.settings;
        let adult_ok = !settings.family_mode && settings.adult_on_home;
        let of_store = self.store_played.lock().unwrap().clone();
        let elsewhere = self.elsewhere.read().unwrap().apps.clone();
        let last_by_store = |id: &str| of_store.get(&id.to_lowercase()).map_or(0, |played| played.last);
        let is_game = |id: &AppId| matches!(id.source, SourceKind::Steam | SourceKind::Gog);
        let mut found: Vec<(u64, AppCard)> = Vec::new();
        for app in &state.library {
            if !AppId::parse(&app.id).is_some_and(|id| is_game(&id)) || (app.adult && !adult_ok) {
                continue;
            }
            let last = app.last_played.max(last_by_store(&app.id));
            if last > 0 {
                let mut card = self.library_card(app);
                card.summary = self.played_text(&app.id);
                found.push((last, card));
            }
        }
        for (id, name) in elsewhere.iter().filter(|_| !settings.family_mode) {
            let Some(app_id) = AppId::parse(id).filter(|app_id| app_id.source == SourceKind::Steam) else { continue };
            let last = last_by_store(id);
            if last == 0 || found.iter().any(|(_, card)| card.id.as_str().eq_ignore_ascii_case(id)) {
                continue;
            }
            let mut card = self.card(&crumpet_fetch::model::AppSummary::new(app_id, name.clone()));
            card.summary = self.played_text(id);
            found.push((last, card));
        }
        found.sort_by_key(|(last, _)| std::cmp::Reverse(*last));
        // A game had at two stores is one game to carry on with: the copy played last.
        let mut once = crate::one::Shown::default();
        found.retain(|(_, card)| match AppId::parse(card.id.as_str()) {
            Some(id) => once.first(&crumpet_fetch::model::AppSummary::new(id, card.name.to_string())),
            None => true,
        });
        found.truncate(MOST);
        // (Cards were made for every played game before this; a library's played games
        // are few enough for that.)
        let cards: Vec<AppCard> = found.into_iter().map(|(_, card)| AppCard { recent: true, ..card }).collect();
        (!cards.is_empty()).then(|| Section {
            title: crate::l("Continue playing"),
            apps: ModelRc::new(VecModel::from(cards)),
            ..Default::default()
        })
    }

    /// Games the person's GOG account owns that are not on this device: each opens
    /// its page, where its installer is fetched with their sign-in.
    pub(crate) fn gog_owned_cards(&self, state: &crate::state::State) -> Vec<AppCard> {
        // A game that is on the device from the other store is in the library
        // already: owned here as well, it is that one card, not a second one below
        // it. (The two are remembered as one thing, so its page offers GOG's copy.)
        let here: std::collections::HashMap<String, crumpet_fetch::model::AppSummary> = state
            .library
            .iter()
            .filter_map(|app| {
                let id = AppId::parse(&app.id).filter(|id| id.source != SourceKind::Gog)?;
                let summary = crumpet_fetch::model::AppSummary::new(id, app.name.clone());
                Some((crumpet_fetch::merge::game_key(&summary)?, summary))
            })
            .collect();
        self.gog_titles
            .lock()
            .unwrap()
            .iter()
            .filter(|title| title.is_a_game())
            .map(|title| {
                let id = AppId::new(SourceKind::Gog, title.id.to_string());
                let mut app = crumpet_fetch::model::AppSummary::new(id, title.title.clone());
                app.categories = vec!["games"];
                app.icon_url = Some(title.picture.clone()).filter(|picture| !picture.is_empty());
                app
            })
            .filter(|app| state.installed(&app.id.to_string()).is_none())
            .filter(|app| match crumpet_fetch::merge::game_key(app).and_then(|key| here.get(&key)) {
                Some(installed) => {
                    crumpet_fetch::merge::remember([installed, app]);
                    false
                }
                None => true,
            })
            .map(|app| self.card(&app))
            .collect()
    }

    /// What is the person's and could be on this device but is not, the likeliest
    /// next install of all: games their GOG account owns first, then their
    /// favourites from sources this device can use. As little as is kept of each: see
    /// `yours_listed` for the rest. Nothing in family mode: favourites carry no word
    /// of whether they are for adults, and whoever is using the device then did not
    /// choose them.
    fn yours(&self) -> Vec<crumpet_fetch::model::AppSummary> {
        const MOST: usize = 12;
        let state = self.state();
        if state.settings.family_mode {
            return Vec::new();
        }
        let mut found: Vec<crumpet_fetch::model::AppSummary> = Vec::new();
        // (As the Library's list of them: a GOG sign-in is offered only where its games
        // can be played.)
        for title in self.gog_titles.lock().unwrap().iter().filter(|title| title.is_a_game()) {
            let id = AppId::new(SourceKind::Gog, title.id.to_string());
            if state.installed(&id.to_string()).is_some() {
                continue;
            }
            let mut app = crumpet_fetch::model::AppSummary::new(id, title.title.clone());
            app.categories = vec!["games"];
            app.icon_url = Some(title.picture.clone()).filter(|picture| !picture.is_empty());
            found.push(app);
        }
        let here = self.catalog().active_sources();
        // Games the Steam account owns, played last first: Steam gives only their
        // numbers, so each has no name until its store page is asked (`load_yours`),
        // and is shown only then. A few: each is a request to Steam.
        if here.contains(&SourceKind::Steam) {
            const STEAM_MOST: usize = 6;
            let owned = self.steam.read().unwrap().as_ref().map(|account| account.owned.clone()).unwrap_or_default();
            let on_device: std::collections::HashSet<String> =
                self.elsewhere.read().unwrap().apps.iter().map(|(id, _)| id.to_lowercase()).collect();
            let played = self.store_played.lock().unwrap().clone();
            let last = |id: &str| played.get(id).map_or(0, |played| played.last);
            let mut games: Vec<String> = owned
                .iter()
                .map(|number| format!("steam:{number}"))
                .filter(|id| state.installed(id).is_none() && !on_device.contains(id))
                .collect();
            // Played last first; then the newest on Steam, whose numbers are larger.
            games.sort_by_key(|id| std::cmp::Reverse((last(id), id.len(), id.clone())));
            for id in games.into_iter().take(STEAM_MOST) {
                let Some(id) = AppId::parse(&id) else { continue };
                let mut app = crumpet_fetch::model::AppSummary::new(id, String::new());
                app.categories = vec!["games"];
                found.push(app);
            }
        }
        for favourite in &state.favourites {
            // Crumpet Store itself is on this device: it is what is showing this.
            let Some(id) = AppId::parse(&favourite.id)
                .filter(|id| here.contains(&id.source) && !crumpet_fetch::model::is_itself(id))
            else {
                continue;
            };
            let known = |app: &crumpet_fetch::model::AppSummary| app.id.to_string().eq_ignore_ascii_case(&favourite.id);
            if state.installed(&favourite.id).is_some() || found.iter().any(known) {
                continue;
            }
            let mut app = crumpet_fetch::model::AppSummary::new(id, favourite.name.clone());
            app.author = favourite.author.clone();
            app.summary = favourite.summary.clone();
            // What its store asked at the last look, where it watches the price.
            if let Some(priced) = self.fav_prices.lock().unwrap().get(&favourite.id) {
                app.price = Some(priced.price.clone()).filter(|price| !price.is_empty());
                app.discount = priced.discount.clone();
            }
            found.push(app);
        }
        found.truncate(MOST);
        found
    }

    /// "Yours, not on this device" on Home, its cards as full as any other row's:
    /// once its source has been asked (see `load_yours`), each says what that says.
    pub(crate) fn yours_row(&self) -> Option<Section> {
        let listed = self.yours_listed.lock().unwrap().clone();
        let on_tv = self.platform.read().unwrap().form_factor == crumpet_fetch::platform::FormFactor::Tv;
        let cards: Vec<AppCard> = self
            .yours()
            .into_iter()
            .map(|mine| {
                let full = listed.get(&mine.id.to_string()).cloned().flatten();
                let mut app = full.unwrap_or_else(|| mine.clone());
                // The name the person knows it by, and its own picture where the
                // source gave none; the price watched, where the store said one.
                if !mine.name.is_empty() {
                    app.name = mine.name.clone();
                }
                if app.icon_url.is_none() {
                    app.icon_url = mine.icon_url.clone();
                }
                if mine.price.is_some() {
                    (app.price, app.discount) = (mine.price.clone(), mine.discount.clone());
                }
                if app.summary.is_empty() {
                    app.summary = mine.summary.clone();
                }
                app
            })
            // A TV recommends only what belongs on a TV, even of the person's own: by
            // what its source says of it, so a favourite waits for that.
            .filter(|app| !on_tv || app.suits_tv())
            // A game known so far only by its number waits for its name; one its
            // store says does not run here is not offered.
            .filter(|app| {
                !app.name.is_empty() && app.install_label.as_deref() != Some(crumpet_fetch::catalog::NOT_HERE)
            })
            .map(|app| self.card(&app))
            .filter(|card| !card.adult)
            .collect();
        (!cards.is_empty()).then(|| Section {
            title: crate::l("Yours, not on this device"),
            note: crate::l("Bought or saved, and not installed here yet"),
            apps: ModelRc::new(VecModel::from(cards)),
            ..Default::default()
        })
    }

    /// Ask the sources, in the background and once each, what the apps in "Yours,
    /// not on this device" are, then show the row again with what they said.
    pub(crate) fn load_yours(self: &Arc<Self>) {
        let wanted: Vec<AppId> = {
            let mut listed = self.yours_listed.lock().unwrap();
            self.yours()
                .into_iter()
                .map(|app| app.id)
                .filter(|id| match listed.entry(id.to_string()) {
                    std::collections::hash_map::Entry::Occupied(_) => false,
                    std::collections::hash_map::Entry::Vacant(asked) => {
                        asked.insert(None);
                        true
                    }
                })
                .collect()
        };
        if wanted.is_empty() {
            return;
        }
        self.job(
            move |app| {
                let catalog = app.catalog();
                wanted.into_iter().map(|id| (id.to_string(), catalog.source_summary(&id).ok())).collect::<Vec<_>>()
            },
            |app, ui, said| {
                app.yours_listed.lock().unwrap().extend(said);
                app.refresh(ui);
                app.load_pictures(ui);
            },
        );
    }

    /// Apps the person has that Home's "Side by side" could start from, the likeliest
    /// first: what Crumpet Store installed, then what came from another store (Flathub, a
    /// Snap), then the system's own packages, which are as often parts of the desktop
    /// as apps anyone chose. Within each, a different one first each day, so the
    /// table is not always about the same app. Crumpet Store itself is not one.
    fn side_by_side_seeds(&self) -> Vec<(AppId, String)> {
        let state = self.state();
        let elsewhere = self.elsewhere.read().unwrap().apps.clone();
        let day = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.as_secs() / 86_400);
        let system = |id: &AppId| {
            matches!(id.source, SourceKind::Pacman | SourceKind::Apt | SourceKind::Dnf | SourceKind::Zypper)
        };
        let by_bilby: Vec<(String, String)> =
            state.library.iter().filter(|app| !app.adult).map(|app| (app.id.clone(), app.name.clone())).collect();
        let mut seeds: Vec<(AppId, String)> = Vec::new();
        for (apps, packages) in [(&by_bilby, false), (&elsewhere, false), (&elsewhere, true)] {
            let mut these: Vec<(AppId, String)> = apps
                .iter()
                .filter_map(|(id, name)| Some((AppId::parse(id)?, name.clone())))
                .filter(|(id, _)| !crumpet_fetch::model::is_itself(id))
                // A torrent or a website says nothing of what it is like.
                .filter(|(id, _)| !matches!(id.source, SourceKind::Torrent | SourceKind::Web) && system(id) == packages)
                .filter(|(id, _)| !seeds.iter().any(|(seen, _)| seen == id))
                .collect();
            these.sort_by_key(|(id, _)| id.to_string());
            these.dedup_by(|a, b| a.0 == b.0);
            if !these.is_empty() {
                let first = day as usize % these.len();
                these.rotate_left(first);
            }
            seeds.extend(these);
        }
        seeds
    }

    /// Look for Home's "Side by side": the first of a few apps the person has whose
    /// sources file at least two others with it. Only what the sources say counts
    /// (Flathub's categories and keywords, Steam's "more like this"), never a guess
    /// from words. Each app is asked about once a run; the next few are asked when
    /// more of what is installed is known (the system's list comes later) and
    /// nothing was found yet.
    pub(crate) fn load_side_by_side(self: &Arc<Self>) {
        const AT_ONCE: usize = 3;
        // Each is a few requests to its sources: past this many, there is no table.
        const AT_MOST: usize = 9;
        const BESIDE: usize = 3;
        // One look at a time: the next few are asked only if these had nothing.
        // (Asked from the event loop only, so the flag is not raced for.)
        if self.state().settings.family_mode
            || self.side_by_side.lock().unwrap().is_some()
            || self.side_by_side_busy.load(Ordering::SeqCst)
        {
            return;
        }
        let seeds: Vec<(AppId, String)> = {
            let mut tried = self.side_by_side_tried.lock().unwrap();
            let room = AT_ONCE.min(AT_MOST.saturating_sub(tried.len()));
            let seeds: Vec<(AppId, String)> = self
                .side_by_side_seeds()
                .into_iter()
                .filter(|(id, _)| !tried.contains(&id.to_string()))
                .take(room)
                .collect();
            tried.extend(seeds.iter().map(|(id, _)| id.to_string()));
            seeds
        };
        if seeds.is_empty() {
            return;
        }
        self.side_by_side_busy.store(true, Ordering::SeqCst);
        let on_tv = self.platform.read().unwrap().form_factor == crumpet_fetch::platform::FormFactor::Tv;
        self.job(
            move |app| {
                let catalog = app.catalog();
                if !app.state().settings.hide_ratings {
                    catalog.load_ratings(&app.dirs.cache);
                }
                seeds.into_iter().find_map(|(id, name)| {
                    // An app its source no longer lists is still the one the person has.
                    let seed =
                        catalog.source_summary(&id).unwrap_or_else(|_| crumpet_fetch::model::AppSummary::new(id, name));
                    // On a TV, only something to watch or play: a file manager set
                    // beside others is no use from the sofa.
                    let for_tv = ["video", "music", "games"]; // (not shown)
                    if on_tv && !seed.categories.iter().any(|kind| for_tv.contains(kind)) {
                        return None;
                    }
                    let found = catalog.similar(&seed, &[], BESIDE);
                    (!found.guessed && found.apps.len() >= 2).then_some((seed, found))
                })
            },
            // (After this, the pictures are asked for, which asks about the next few
            // apps when these had nothing alike.)
            |app, ui, found| {
                app.side_by_side_busy.store(false, Ordering::SeqCst);
                let mut kept = app.side_by_side.lock().unwrap();
                if found.is_some() && kept.is_none() {
                    *kept = found;
                    drop(kept);
                    app.refresh(ui);
                }
            },
        );
    }

    /// Look for Home's "News from apps you have": what the makers of a few of the
    /// person's apps posted lately: a Steam game's announcements, and the release notes
    /// of what was installed from a code host. Again only when more of those are
    /// known (the system's list of what Steam has arrives after start-up).
    pub(crate) fn load_home_news(self: &Arc<Self>) {
        const ASKED: usize = 5;
        const SHOWN: usize = 3;
        // What is older than this is not news.
        const LATELY_DAYS: i64 = 90;
        if self.state().settings.family_mode {
            return;
        }
        let state = self.state();
        let elsewhere = self.elsewhere.read().unwrap().apps.clone();
        let mut games: Vec<(AppId, String)> = state
            .library
            .iter()
            .filter(|app| !app.adult)
            .map(|app| (app.id.clone(), app.name.clone()))
            .chain(elsewhere)
            .filter_map(|(id, name)| Some((AppId::parse(&id).filter(|id| id.source == SourceKind::Steam)?, name)))
            .collect();
        games.sort_by_key(|(id, _)| id.to_string());
        games.dedup_by(|a, b| a.0 == b.0);
        // The games played last are the ones whose news the person cares about.
        let played = self.store_played.lock().unwrap().clone();
        games
            .sort_by_key(|(id, _)| std::cmp::Reverse(played.get(&id.to_string().to_lowercase()).map_or(0, |p| p.last)));
        games.truncate(ASKED);
        // And what the person installed from a code host, newest installed first: its
        // makers' release notes are their news. Not Crumpet Store itself, whose own news is
        // its update.
        let mut projects: Vec<&crate::state::InstalledApp> = state
            .library
            .iter()
            .filter(|app| {
                AppId::parse(&app.id).is_some_and(|id| id.source.is_forge() && !crumpet_fetch::model::is_itself(&id))
            })
            .collect();
        projects.sort_by_key(|app| std::cmp::Reverse(app.installed_at));
        games.extend(
            projects.into_iter().take(ASKED).filter_map(|app| Some((AppId::parse(&app.id)?, app.name.clone()))),
        );
        if games.len() <= self.home_news_for.load(Ordering::SeqCst) {
            return;
        }
        self.home_news_for.store(games.len(), Ordering::SeqCst);
        self.job(
            move |app| {
                let catalog = app.catalog();
                let mut found: Vec<(crumpet_fetch::model::AppSummary, crumpet_fetch::model::News)> =
                    std::thread::scope(|scope| {
                        let asked: Vec<_> = games
                            .into_iter()
                            .map(|(id, name)| {
                                let catalog = &catalog;
                                scope.spawn(move || {
                                    let newest = if id.source.is_forge() {
                                        // A release: titled by its version, its notes made plain
                                        // and brief, as a banner says what a version brings.
                                        let (version, mut news) = catalog.release_news(&id)?;
                                        // ("v3.4.0" is a tag's name; the version is 3.4.0.)
                                        let version = version
                                            .strip_prefix(['v', 'V'])
                                            .filter(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
                                            .unwrap_or(&version);
                                        news.title = crate::l(format!("Version {version}")).to_string();
                                        news.text = crate::text::brief_notes(&news.text);
                                        if news.text.is_empty() {
                                            return None;
                                        }
                                        news
                                    } else {
                                        catalog.news(&id).into_iter().next()?
                                    };
                                    let summary = catalog
                                        .source_summary(&id)
                                        .unwrap_or_else(|_| crumpet_fetch::model::AppSummary::new(id, name));
                                    Some((summary, newest))
                                })
                            })
                            .collect();
                        asked.into_iter().filter_map(|answer| answer.join().ok().flatten()).collect()
                    });
                // (Under test, whatever the made-up posts' dates: the tests run on any day.)
                let now = crate::state::now_unix();
                found.retain(|(_, news)| {
                    app.inline
                        || crumpet_fetch::model::days_since(&news.date, now).is_some_and(|days| days <= LATELY_DAYS)
                });
                found.sort_by(|a, b| b.1.date.cmp(&a.1.date));
                found.truncate(SHOWN);
                found
            },
            |app, ui, found| {
                if !found.is_empty() {
                    *app.home_news.lock().unwrap() = found;
                    app.refresh(ui);
                }
            },
        );
    }

    /// "News from apps you have" on Home: the posts for the panel, and a row of the
    /// apps they are from, each card titled with its post (a TV shows the row).
    pub(crate) fn home_news_row(&self, ui: &AppWindow) -> Option<Section> {
        let found = self.home_news.lock().unwrap().clone();
        let now = crate::state::now_unix();
        let posts: Vec<crate::HomeNews> = found
            .iter()
            .map(|(app, news)| {
                let age = crumpet_fetch::model::age_label(&news.date, now);
                crate::HomeNews {
                    app: self.card(app),
                    title: news.title.clone().into(),
                    meta: [crate::l(age).to_string(), news.by.clone()]
                        .into_iter()
                        .filter(|part| !part.is_empty())
                        .collect::<Vec<_>>()
                        .join("  ·  ")
                        .into(),
                    text: news.text.clone().into(),
                }
            })
            .filter(|post| !post.app.adult)
            .collect();
        ui.global::<Store>().set_home_news(ModelRc::new(VecModel::from(posts.clone())));
        let cards: Vec<AppCard> = posts.into_iter().map(|post| AppCard { summary: post.title, ..post.app }).collect();
        (!cards.is_empty()).then(|| Section {
            title: crate::l("News from apps you have"),
            note: crate::l("Written by their makers"),
            apps: ModelRc::new(VecModel::from(cards)),
            look: 6,
            ..Default::default()
        })
    }

    /// Look for Home's "What people say": of the first few of the day's picks (or of
    /// Home's rows), the first with a review worth putting forward. The services give their reviews
    /// most helpful first [as they say; not checked for each], and the first is taken
    /// that is of four or five stars and came whole, short enough to show whole: a
    /// review is never cut here, where cutting could change what it says. Its app's
    /// average stands beside it. Not where ratings are hidden.
    pub(crate) fn load_home_review(self: &Arc<Self>, ui: &AppWindow) {
        const FROM_PICKS: usize = 3;
        const AT_ONCE: usize = 6;
        // Each is a request to a ratings service: past this many, there is no review.
        const AT_MOST: usize = 10;
        const LONGEST: usize = 420;
        // (Asked from the event loop only, so the flag is not raced for.)
        if self.state().settings.hide_ratings
            || self.home_review.lock().unwrap().is_some()
            || self.home_review_busy.load(Ordering::SeqCst)
        {
            return;
        }
        // Only from Home itself: a category being browsed has rows of its own.
        if self.browsing.lock().unwrap().is_some() {
            return;
        }
        // The day's first picks; then, where those have none (a website, a project on
        // GitHub: no reviews to be had), the first app of each of Home's rows.
        let store = ui.global::<Store>();
        let on_tv = self.platform.read().unwrap().form_factor == crumpet_fetch::platform::FormFactor::Tv;
        let rows: Vec<AppCard> = if on_tv { store.get_tv_rows() } else { store.get_sections() }
            .iter()
            .filter(|row| row.look == 0)
            .filter_map(|row| row.apps.row_data(0))
            .collect();
        let mut picks: Vec<AppId> = Vec::new();
        for card in store.get_picks().iter().take(FROM_PICKS).chain(rows) {
            if let Some(id) = AppId::parse(&card.id).filter(|id| !card.adult && !picks.contains(id)) {
                picks.push(id);
            }
        }
        // Those not asked about yet: Home's rows grow as the sources' lists arrive.
        let picks: Vec<AppId> = {
            let mut tried = self.home_review_tried.lock().unwrap();
            let room = AT_ONCE.min(AT_MOST.saturating_sub(tried.len()));
            let fresh: Vec<AppId> =
                picks.into_iter().filter(|id| !tried.contains(&id.to_string())).take(room).collect();
            tried.extend(fresh.iter().map(|id| id.to_string()));
            fresh
        };
        if picks.is_empty() {
            return;
        }
        self.home_review_busy.store(true, Ordering::SeqCst);
        self.job(
            move |app| {
                let catalog = app.catalog();
                catalog.load_ratings(&app.dirs.cache);
                picks.into_iter().find_map(|id| {
                    let review = catalog.reviews_in(&id, crate::i18n::language()).into_iter().find(|review| {
                        review.stars >= 4
                            && !review.cut
                            && !review.text.trim().is_empty()
                            && review.text.chars().count() <= LONGEST
                    })?;
                    let summary = catalog.source_summary(&id).ok()?;
                    Some((summary, review))
                })
            },
            // (After this, the pictures are asked for, which asks about apps Home has
            // shown since, where these had nothing.)
            |app, ui, found| {
                app.home_review_busy.store(false, Ordering::SeqCst);
                if found.is_some() {
                    *app.home_review.lock().unwrap() = found;
                    app.refresh(ui);
                }
            },
        );
    }

    /// "What people say" on Home, once a review was found: the review for the panel,
    /// and a row of its app's card with the review's words (a TV shows the row).
    pub(crate) fn home_review_row(&self, ui: &AppWindow) -> Option<Section> {
        let (app, review) = self.home_review.lock().unwrap().clone()?;
        let card = self.card(&app);
        if card.adult {
            return None;
        }
        let by = [review.author.clone(), review.date.clone()]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join("  ·  ");
        ui.global::<Store>().set_home_review(crate::HomeReview {
            app: card.clone(),
            stars: review.stars as i32,
            title: review.title.clone().into(),
            text: review.text.clone().into(),
            by: by.into(),
        });
        let words = if review.title.is_empty() { review.text.clone() } else { review.title.clone() };
        let quoted = AppCard { summary: format!("“{words}”").into(), ..card };
        Some(Section {
            title: crate::l("What people say"),
            note: crate::l("One review, as its writer put it"),
            apps: ModelRc::new(VecModel::from(vec![quoted])),
            look: 7,
            ..Default::default()
        })
    }

    /// Each of `kinds` as a tile: its name and colour, what it is in a line, and
    /// what it is doing for the person ("212 owned", "5 of yours", "Not signed in").
    /// `mine` is what the person has, from anywhere. A desk's and a phone's panel
    /// "Where your apps come from" and a TV's row "Browse one source" say the same
    /// of a source, from here.
    pub(crate) fn source_tiles(&self, ui: &AppWindow, kinds: &[SourceKind], mine: &[AppId]) -> Vec<crate::SourceTile> {
        let store = ui.global::<Store>();
        let steam = self.steam.read().unwrap().as_ref().map(|account| account.owned.len());
        let gog = self.gog.read().unwrap().as_ref().map(|account| account.owned.len());
        kinds
            .iter()
            .map(|&kind| {
                let yours = mine.iter().filter(|id| id.source == kind).count();
                let status = match (kind, steam, gog) {
                    (SourceKind::Steam, Some(owned), _) => crate::i18n::trn("{n} owned", "{n} owned", owned),
                    (SourceKind::Steam, None, _) if store.get_steam_available() => {
                        crate::l("Not signed in").to_string()
                    }
                    (SourceKind::Gog, _, Some(owned)) => crate::i18n::trn("{n} owned", "{n} owned", owned),
                    (SourceKind::Gog, _, None) if store.get_gog_available() => crate::l("Not signed in").to_string(),
                    _ if yours > 0 => crate::i18n::trn("{n} of yours", "{n} of yours", yours),
                    _ => crate::l("On").to_string(),
                };
                crate::SourceTile {
                    name: crate::l(kind.label()),
                    hue: crate::cards::source_hue(kind),
                    status: status.into(),
                    about: crate::l(kind.about()),
                    ..Default::default()
                }
            })
            .collect()
    }

    /// What the person has, from anywhere: the store's own library and what the
    /// system's tools installed.
    pub(crate) fn everything_mine(&self) -> Vec<AppId> {
        let elsewhere = self.elsewhere.read().unwrap().apps.clone();
        self.state()
            .library
            .iter()
            .map(|app| app.id.clone())
            .chain(elsewhere.into_iter().map(|(id, _)| id))
            .filter_map(|id| AppId::parse(&id))
            .filter(|id| !crumpet_fetch::model::is_itself(id))
            .collect()
    }

    /// "Where your apps come from" on Home: each source in use, in its colour, with
    /// what it does for the person. Teaches the colours the cards use, and leads to
    /// where sources are kept. [The design counts the apps each source has for this
    /// device; nothing here knows that without fetching each one's whole list, so
    /// each says what it is to the person instead.]
    pub(crate) fn home_sources_row(&self, ui: &AppWindow) -> Option<Section> {
        let store = ui.global::<Store>();
        let mine = self.everything_mine();
        let kinds: Vec<SourceKind> = self
            .catalog()
            .active_sources()
            .into_iter()
            // A torrent is no source of apps one keeps.
            .filter(|kind| *kind != SourceKind::Torrent)
            .collect();
        let tiles = self.source_tiles(ui, &kinds, &mine);
        if let Some(made) = crate::models::put_by(store.get_home_sources(), tiles.clone(), same_tile) {
            store.set_home_sources(made);
        }
        (!tiles.is_empty()).then(|| Section {
            title: crate::l("Where your apps come from"),
            note: format!("{}  ·  {}", store.get_device_name(), crate::l("Everything shown works here")).into(),
            look: 8,
            ..Default::default()
        })
    }

    /// Measure Home's "Room on this device": the room left on the disk Crumpet Store keeps
    /// its files on, and what each of the person's apps takes of its own (see
    /// `crate::room`). Again only when more of what is installed is known;
    /// reading folders takes a moment, so off the event loop.
    pub(crate) fn load_room(self: &Arc<Self>) {
        let state = self.state();
        let elsewhere = self.elsewhere.read().unwrap().apps.clone();
        let known = state.library.len() + elsewhere.len();
        if known <= self.room_measured_for.load(Ordering::SeqCst) {
            return;
        }
        self.room_measured_for.store(known, Ordering::SeqCst);
        let os = self.platform.read().unwrap().os;
        let libraries =
            self.steam_libraries.clone().unwrap_or_else(|| crumpet_fetch::source::steam::default_libraries(os));
        let mine: Vec<(String, String, String, Option<String>)> = state
            .library
            .iter()
            .filter(|app| {
                !crumpet_fetch::model::is_itself(&AppId::parse(&app.id).unwrap_or(AppId::new(SourceKind::Own, "")))
            })
            .map(|app| {
                (app.id.clone(), app.name.clone(), app.flatpak.clone(), app.path.clone().filter(|_| app.store_managed))
            })
            .chain(elsewhere.into_iter().map(|(id, name)| (id, name, String::new(), None)))
            .collect();
        self.job(
            move |app| {
                let roots = &app.dirs.flatpak_roots;
                let free = crate::room::free_space(&app.dirs.cache)
                    .or_else(|| app.dirs.cache.parent().and_then(crate::room::free_space));
                let games = crate::room::steam_game_sizes(&libraries);
                let mut sizes: Vec<(String, String, u64)> = Vec::new();
                for (id, name, flatpak, path) in mine {
                    if sizes.iter().any(|(seen, ..)| seen.eq_ignore_ascii_case(&id)) {
                        continue;
                    }
                    let parsed = AppId::parse(&id);
                    let bytes = match parsed.as_ref().map(|id| id.source) {
                        Some(SourceKind::Steam) => games
                            .iter()
                            .find(|(number, _)| parsed.as_ref().is_some_and(|id| id.key == *number))
                            .map(|(_, bytes)| *bytes),
                        Some(SourceKind::Flathub) => {
                            let key = if flatpak.is_empty() {
                                parsed.as_ref().map(|id| id.key.clone()).unwrap_or_default()
                            } else {
                                flatpak.clone()
                            };
                            crate::room::flatpak_app_size(roots, &key)
                        }
                        _ if !flatpak.is_empty() => crate::room::flatpak_app_size(roots, &flatpak),
                        _ => path.as_deref().map(|path| crate::room::size_on_disk(std::path::Path::new(path))),
                    };
                    if let Some(bytes) = bytes.filter(|bytes| *bytes > 0) {
                        sizes.push((id, name, bytes));
                    }
                }
                sizes.sort_by_key(|(.., bytes)| std::cmp::Reverse(*bytes));
                (free, sizes)
            },
            |app, ui, measured| {
                *app.room.lock().unwrap() = Some(measured);
                app.refresh(ui);
            },
        );
    }

    /// "Room on this device" on Home: how much is free and what the person's apps
    /// take, then the largest of them, each a way to its page (where it is removed).
    pub(crate) fn room_row(&self) -> Option<Section> {
        const SHOWN: usize = 5;
        let (free, sizes) = self.room.lock().unwrap().clone()?;
        if sizes.is_empty() {
            return None;
        }
        let total: u64 = sizes.iter().map(|(.., bytes)| bytes).sum();
        let take = crate::l(format!("Your apps take {}", crumpet_fetch::model::human_size(total)));
        let note = match free {
            Some(free) => {
                format!("{}  ·  {take}", crate::l(format!("{} free", crumpet_fetch::model::human_size(free))))
            }
            None => take.to_string(),
        };
        let cards: Vec<AppCard> = sizes
            .into_iter()
            .take(SHOWN)
            .filter_map(|(id, name, bytes)| {
                let mut app = crumpet_fetch::model::AppSummary::new(AppId::parse(&id)?, name);
                app.installed_size = Some(bytes);
                Some(self.card(&app))
            })
            .filter(|card| !card.adult)
            .collect();
        (!cards.is_empty()).then(|| Section {
            title: crate::l("Room on this device"),
            note: note.into(),
            apps: ModelRc::new(VecModel::from(cards)),
            look: 9,
            ..Default::default()
        })
    }

    /// Ask the stores for Home's "Top this week". Once a run: each store's ranking is
    /// a request or two, and the chart changes slowly.
    pub(crate) fn load_top_this_week(self: &Arc<Self>) {
        const ASKED: usize = 12;
        if self.top_asked.swap(true, Ordering::SeqCst) {
            return;
        }
        self.job(
            |app| {
                let catalog = app.catalog();
                if !app.state().settings.hide_ratings {
                    catalog.load_ratings(&app.dirs.cache);
                }
                catalog.top_this_week(ASKED)
            },
            |app, ui, top| {
                if !top.is_empty() {
                    *app.top_this_week.lock().unwrap() = top;
                    app.refresh(ui);
                }
            },
        );
    }

    /// "Top this week" on Home: the first few of the stores' rankings taken in turn,
    /// numbered. On a TV, only what belongs on a TV.
    pub(crate) fn top_row(&self) -> Option<Section> {
        const SHOWN: usize = 6;
        let top = self.top_this_week.lock().unwrap().clone();
        let on_tv = self.platform.read().unwrap().form_factor == crumpet_fetch::platform::FormFactor::Tv;
        let mut orders: Vec<String> = Vec::new();
        let cards: Vec<AppCard> = top
            .into_iter()
            .filter(|(app, _)| !crumpet_fetch::model::is_itself(&app.id) && (!on_tv || app.suits_tv()))
            .map(|(app, order)| {
                if !orders.contains(&order) {
                    orders.push(order);
                }
                self.card(&app)
            })
            .filter(|card| !card.adult)
            .take(SHOWN)
            .collect();
        if cards.len() < 3 {
            return None;
        }
        let from = orders.iter().map(|order| crate::i18n::tr(order)).collect::<Vec<_>>().join(", ");
        Some(Section {
            title: crate::l("Top this week"),
            note: crate::l(format!("{from}, taken in turn")),
            apps: ModelRc::new(VecModel::from(cards)),
            look: 10,
            ..Default::default()
        })
    }

    /// "Like Krita, side by side" on Home: the app the person has first, then the
    /// others, each with what people choose by. Three at least, or nothing.
    pub(crate) fn side_by_side_row(&self) -> Option<Section> {
        let (seed, found) = self.side_by_side.lock().unwrap().clone()?;
        let cards: Vec<AppCard> = std::iter::once(&seed)
            .chain(found.apps.iter())
            .map(|app| self.card(app))
            .filter(|card| !card.adult)
            .collect();
        (cards.len() >= 3).then(|| Section {
            title: crate::l(format!("Like {}, side by side", seed.name)),
            note: crate::l("Apps that do the same job as one you have"),
            apps: ModelRc::new(VecModel::from(cards)),
            look: 5,
            ..Default::default()
        })
    }

    /// Bring the games new to one of the person's store wishlists into their
    /// favourites (see `crumpet_fetch_accounts::wishlist`), named by the store, and say so. Not
    /// where the person switched it off; nor in family mode, where what is shown is
    /// not left to a list kept elsewhere.
    pub fn bring_in_wishlist(self: &Arc<Self>, kind: SourceKind, wished: Vec<String>) {
        let state = self.state();
        if state.settings.leave_wishlists || state.settings.family_mode {
            return;
        }
        // Whose wishlist it is: what was seen on it is kept apart from anyone else's.
        // And signed out, or in as someone else, by the time it is named: not theirs.
        let (whose, generation) = match kind {
            SourceKind::Steam => {
                (self.steam.read().unwrap().as_ref().map(|account| account.steamid.clone()), &self.steam_generation)
            }
            SourceKind::Gog => {
                (self.gog.read().unwrap().as_ref().map(|account| account.user.clone()), &self.gog_generation)
            }
            _ => return,
        };
        let Some(whose) = whose else { return };
        let list = format!("{}:{whose}", kind.prefix());
        let generation = (kind, generation.load(Ordering::SeqCst));
        let favourites = state.favourites.clone();
        let installed: Vec<String> = state.library.iter().map(|app| app.id.to_lowercase()).collect();
        let seen = self.dirs.config.join("wishlists-seen.json");
        self.job(
            {
                let (list, seen) = (list.clone(), seen.clone());
                move |app| {
                    // Not the person's own game: installed, or owned in its store.
                    let theirs = |id: &str| {
                        installed.contains(&id.to_lowercase()) || AppId::parse(id).is_some_and(|id| app.owns(&id))
                    };
                    // GOG's are named by its public listing, as the games the person
                    // owns there are, whether or not GOG is searched; Steam's by its
                    // source.
                    let names = |keys: &[String]| match kind {
                        SourceKind::Gog => {
                            let ids: Vec<u64> = keys.iter().filter_map(|key| key.parse().ok()).collect();
                            crumpet_fetch::gog_titles::names(app.catalog().http().as_ref(), &ids)
                                .into_iter()
                                .map(|title| (title.id.to_string(), title.title))
                                .collect()
                        }
                        _ => app.catalog().names(kind, keys),
                    };
                    crumpet_fetch_accounts::wishlist::bring(kind, &list, &wished, &favourites, &seen, theirs, names)
                }
            },
            move |app, ui, found: crumpet_fetch_accounts::wishlist::Found| {
                let now = match generation.0 {
                    SourceKind::Steam => app.steam_generation.load(Ordering::SeqCst),
                    _ => app.gog_generation.load(Ordering::SeqCst),
                };
                if now != generation.1 {
                    return;
                }
                app.show_brought(ui, found.favourites);
                // Noted only once they are among the favourites: a game noted and then
                // not kept (Crumpet Store closed meanwhile) would never be brought.
                crumpet_fetch_accounts::wishlist::note(&list, &found.seen, &seen);
            },
        );
    }

    /// Games from a wishlist, put with the favourites (last, in the wishlist's own
    /// order), priced at once, and the person told.
    pub fn show_brought(self: &Arc<Self>, ui: &AppWindow, brought: Vec<crate::state::Favourite>) {
        let mut added: Vec<String> = Vec::new();
        self.update_state(ui, |state| {
            for favourite in brought {
                if !state.is_favourite(&favourite.id) {
                    added.push(favourite.name.clone());
                    state.favourites.push(favourite);
                }
            }
        });
        let said = match added.as_slice() {
            [] => return,
            [one] => format!("{one} from your wishlist is now in your Favourites."),
            many => crate::i18n::trn(
                "{n} game from your wishlist is now in your Favourites.",
                "{n} games from your wishlist are now in your Favourites.",
                many.len(),
            ),
        };
        self.refresh(ui);
        *self.prices_asked.lock().unwrap() = None;
        self.check_prices();
        if self.in_tray.load(Ordering::SeqCst) {
            (self.notifier)("Crumpet Store", &crate::i18n::tr(&said));
        } else {
            self.toast(ui, &said, false);
        }
    }

    /// Look at the GOG wishlist now, not at the next look.
    pub(crate) fn look_at_wishlists_now(self: &Arc<Self>) {
        *self.gog_wishlist_asked.lock().unwrap() = None;
        self.check_gog_wishlist();
    }

    /// Ask GOG what is on the person's wishlist there, and bring what is new into the
    /// favourites: a minute after start, then every six hours, and when they sign in.
    /// (Steam's comes with what the account owns: see `take_steam_account`.)
    pub(crate) fn check_gog_wishlist(self: &Arc<Self>) {
        const EVERY: std::time::Duration = std::time::Duration::from_secs(6 * 60 * 60);
        let settings = self.state().settings;
        if self.gog.read().unwrap().is_none() || settings.leave_wishlists || settings.family_mode {
            return;
        }
        {
            let mut asked = self.gog_wishlist_asked.lock().unwrap();
            if asked.is_some_and(|asked| asked.elapsed() < EVERY) {
                return;
            }
            *asked = Some(std::time::Instant::now());
        }
        let generation = self.gog_generation.load(Ordering::SeqCst);
        self.job(
            |app| {
                let access = app.gog_working_key(std::time::Duration::from_secs(45 * 60), false)?;
                crumpet_fetch_accounts::gog_account::wishlist(app.catalog().http().as_ref(), &access)
            },
            move |app, _ui, wished: crumpet_fetch::Result<Vec<u64>>| {
                // Signed out, or in as someone else, meanwhile: not theirs.
                if app.gog_generation.load(Ordering::SeqCst) != generation {
                    return;
                }
                match wished {
                    Ok(ids) => app.bring_in_wishlist(SourceKind::Gog, ids.iter().map(u64::to_string).collect()),
                    // Asked again at the next look. Said where problems are written
                    // down, without what was asked.
                    Err(e) => {
                        let why = match e {
                            Error::Status { code, .. } => format!("it answered {code}"), // (not shown)
                            Error::Network(_) => "the network".to_string(),              // (not shown)
                            Error::Parse(_) => "an answer that could not be read".to_string(), // (not shown)
                            _ => "something else".to_string(),                           // (not shown)
                        };
                        eprintln!("crumpet-store: GOG did not say what is on the wishlist: {why}");
                    }
                }
            },
        );
    }

    pub fn remove_from_library(self: &Arc<Self>, ui: &AppWindow, id: &str) {
        if self.store_app.as_ref().is_some_and(|own| own.to_string().eq_ignore_ascii_case(id)) {
            self.toast(ui, "That is Crumpet Store itself, which you are using. To remove it, delete its file.", true);
            return;
        }
        if self.needs_pin_to_install(&format!("remove:{id}")) {
            let why = "Installing and removing apps on this device needs the PIN.";
            self.ask(ui, 2, "Enter the PIN to remove it", why, Guarded::Remove(id.to_string()));
            return;
        }
        let mut removed = None;
        // What was put into it (extra content for a game) leaves the library with it.
        let mut with_it: Vec<String> = Vec::new();
        self.update_state(ui, |state| {
            let inside = |app: &&InstalledApp| !app.inside.is_empty() && app.inside.eq_ignore_ascii_case(id);
            with_it = state.library.iter().filter(inside).map(|app| app.id.clone()).collect();
            removed = state.remove(id);
        });
        // Not the store's own: something else put it on the device.
        let Some(entry) = removed else { return self.uninstall_outside(ui, id) };
        // What is known of updates for it goes, and for anything that left with it.
        self.updates.lock().unwrap().remove(id);
        for id in &with_it {
            self.updates.lock().unwrap().remove(id);
        }
        let mut message = format!("{} removed from your library", entry.name);
        // Extra content that was put into a game: its files are among the game's
        // own now, and which were the game's before is not known. Said, not hidden.
        if !entry.inside.is_empty() {
            message = format!(
                "{} removed from your library. Its files stay in the game until the game is removed.",
                entry.name
            );
        }
        // Only files the store itself placed, and only inside its own Applications folder.
        if let (true, Some(path)) = (entry.store_managed, entry.path.as_deref()) {
            let path = PathBuf::from(path);
            if install::remove_placed(&self.dirs, &path) {
                message = format!("{} uninstalled", entry.name);
            }
        }
        // Whatever the store put in the app menu for it goes too (an AppImage, a web app).
        install::remove_menu_entry(&self.dirs, id);
        if id.starts_with("web:") {
            message = format!("{} removed from this TV's app list", entry.name);
        }
        // A Flatpak is removed by Flatpak; it carries on after this returns.
        let bundled = Some(entry.flatpak.as_str()).filter(|f| install::flatpak_app_id_ok(f));
        if let Some(app_id) = id.strip_prefix("flathub:").or(bundled) {
            let args = ["uninstall", "--noninteractive", "--assumeyes", app_id].map(String::from);
            message = match (self.runner)(&self.dirs.flatpak, &args) {
                Ok(()) => format!("Uninstalling {}…", entry.name),
                Err(_) => {
                    format!("{} removed from your library. Flatpak could not be started to uninstall it.", entry.name)
                }
            };
        }
        let store = ui.global::<Store>();
        if store.get_app().id == id {
            store.set_installed_version(SharedString::new());
        }
        self.refresh(ui);
        self.toast(ui, &message, false);
        // What the system's package manager installed for the store, it removes too.
        if let Some(app_id) = AppId::parse(id) {
            let there = self.catalog().installed_packages().contains(&app_id.key);
            if there || matches!(app_id.source, SourceKind::Snap | SourceKind::Winget) {
                self.uninstall_with_system(ui, &app_id, &entry.name);
            }
        }
    }
}

impl App {
    /// Where apps the store did not install are looked for: the folders people keep
    /// AppImages in, beside the one for downloads.
    fn folders_to_search(&self) -> Vec<PathBuf> {
        let mut folders = vec![self.dirs.applications.clone(), self.dirs.downloads.clone()];
        // The store's Applications folder is in the person's home; so are the rest.
        if let Some(home) = self.dirs.applications.parent() {
            // Folder names, as people and other tools make them.
            const USUAL: [&str; 6] = ["Downloads", "AppImages", "Apps", "Desktop", "bin", ".local/bin"]; // (not shown)
            for name in USUAL {
                folders.push(home.join(name));
            }
        }
        folders
    }

    /// Look through the person's folders for AppImages the store did not install, and
    /// take on each one that says where its updates come from: it joins the library,
    /// stays where it is, and is written over when it is updated.
    pub fn find_apps(self: &Arc<Self>, ui: &AppWindow) {
        let store = ui.global::<Store>();
        if store.get_finding_apps() {
            return;
        }
        store.set_finding_apps(true);
        let folders = self.folders_to_search();
        self.job(
            move |app| {
                let state = app.state();
                let catalog = app.catalog();
                let mut silent = 0;
                let mut taken: Vec<InstalledApp> = Vec::new();
                for found in crumpet_fetch::found::appimages(&folders) {
                    let Some(id) = found.id.clone() else {
                        silent += 1;
                        continue;
                    };
                    let known = id.to_string();
                    // Already in the library, or the same app found a second time.
                    let have = state.installed(&known).is_some() || taken.iter().any(|a| a.id.eq_ignore_ascii_case(&known));
                    let placed = state.library.iter().any(|a| a.path.as_deref().is_some_and(|p| Path::new(p) == found.path));
                    if have || placed {
                        continue;
                    }
                    // Its name as its source gives it; the file's own where that cannot be had.
                    let mut summary = catalog
                        .source_summary(&id)
                        .unwrap_or_else(|_| crumpet_fetch::model::AppSummary::new(id.clone(), found.name.clone()));
                    if summary.name.is_empty() {
                        summary.name = found.name.clone();
                    }
                    let file = found.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    let mut entry =
                        InstalledApp::new(&summary, &found.version, "AppImage", &file, crate::state::now_unix());
                    entry.path = Some(found.path.display().to_string());
                    entry.found_at = found.path.display().to_string();
                    taken.push(entry);
                }
                (taken, silent)
            },
            |app, ui, (taken, silent)| {
                ui.global::<Store>().set_finding_apps(false);
                let added = taken.len();
                if added > 0 {
                    app.update_state(ui, |state| {
                        for entry in taken {
                            state.record_install(entry);
                        }
                    });
                    app.refresh(ui);
                    app.toast(ui, &format!("{} added to your library from this computer.", plural(added, "app")), false);
                    // What it has found may already be out of date.
                    app.check_updates(ui, false);
                } else if silent > 0 {
                    app.toast(
                        ui,
                        "The AppImages on this computer do not say where their updates come from, so Crumpet Store cannot look after them.",
                        false,
                    );
                } else {
                    app.toast(ui, "No apps were found that are not already in your library.", false);
                }
            },
        );
    }
}

/// Are two tiles of a source the same to look at? (Their pictures are lists, which
/// are compared by what is in them.)
pub(crate) fn same_tile(was: &crate::SourceTile, is: &crate::SourceTile) -> bool {
    use slint::Model;
    (&was.name, was.hue, &was.status, &was.about, was.on) == (&is.name, is.hue, &is.status, &is.about, is.on)
        && was.icons.row_count() == is.icons.row_count()
        && was.icons.iter().zip(is.icons.iter()).all(|(was, is)| was == is)
}
