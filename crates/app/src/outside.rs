//! Apps on the device that the store did not install: whether one has an update
//! waiting, bringing that update in, and starting what the system's packages put in
//! the app menu.
//!
//! Such an app is looked after by the tool that installed it (Flatpak, the system's
//! package manager). The store never keeps a second record of it: what is waiting is
//! what the last look for system updates found, and updating is asking that tool.

use crate::gate::Guarded;
use crate::text::l;
use crate::{App, AppWindow, Store};
use crumpet_fetch::model::{AppId, SourceKind};
use crumpet_fetch_install::os::{self, Manager, Pending};
use slint::ComponentHandle;
use std::path::PathBuf;
use std::sync::Arc;

/// "1.2 → 1.3", as much of it as the tool said.
pub(crate) fn change_of(pending: &Pending) -> String {
    match (pending.from.is_empty(), pending.to.is_empty()) {
        (false, false) => format!("{} → {}", pending.from, pending.to),
        _ => pending.to.clone(),
    }
}

impl App {
    /// The name the device knows an app by, when the store did not install it.
    fn outside_name(&self, id: &str) -> Option<String> {
        let known = self.elsewhere.read().unwrap();
        known.apps.iter().find(|(app, _)| app.eq_ignore_ascii_case(id)).map(|(_, name)| name.clone())
    }

    /// The update waiting for an app the store did not install, as the last look for
    /// system updates found it. `None` for an app in the library: the store looks
    /// after those itself.
    pub(crate) fn outside_update(&self, id: &str) -> Option<Pending> {
        if self.state.lock().unwrap().installed(id).is_some() {
            return None;
        }
        self.outside_name(id)?;
        let app = AppId::parse(id)?;
        // The AUR's are found by comparing what is installed with what the AUR has.
        if app.source == SourceKind::Aur {
            return self.aur.lock().unwrap().pending.iter().find(|p| p.name == app.key).cloned();
        }
        let manager = match app.source {
            SourceKind::Flathub => Manager::Flatpak,
            SourceKind::Pacman => Manager::Pacman,
            SourceKind::Apt => Manager::Apt,
            SourceKind::Dnf => Manager::Dnf,
            SourceKind::Zypper => Manager::Zypper,
            _ => return None,
        };
        let check = self.system_check.lock().unwrap();
        check
            .as_ref()?
            .pending
            .iter()
            .find(|p| p.manager == manager && p.release.is_none() && p.name == app.key)
            .cloned()
    }

    /// Say on the open app's page whether an update is waiting for it outside the store.
    pub(crate) fn show_outside_update(&self, store: &Store) {
        let waiting = self.outside_update(store.get_app().id.as_str());
        store.set_outside_change(waiting.as_ref().map(change_of).unwrap_or_default().into());
        store.set_outside_update(waiting.is_some());
    }

    /// Bring in the update waiting for an app the store did not install, by asking the
    /// tool that looks after it. Where that tool only updates everything together,
    /// the person is asked whether to do that.
    pub(crate) fn update_outside(self: &Arc<Self>, ui: &AppWindow, id: &str, pending: Pending) {
        let store = ui.global::<Store>();
        // From the AUR: built again from its newer script, on its own page, where
        // the progress and the log of the build are.
        if id.starts_with("aur:") {
            *self.install_when_loaded.lock().unwrap() = Some(id.to_string());
            return self.open(ui, id);
        }
        let name = self.outside_name(id).unwrap_or_else(|| pending.name.clone());
        // One change to the system at a time: two would wait on each other's lock.
        if matches!(store.get_system_state(), 1 | 4) {
            self.toast(ui, "The system is being updated. Try again when that has finished.", false);
            return;
        }
        if os::update_one_command(&pending).is_none() {
            let why = format!(
                "{name} is updated together with everything else {} looks after, so that all of it keeps working together.",
                pending.manager.label()
            );
            self.ask(ui, 1, "Update the whole system?", &why, Guarded::UpdateSystem);
            store.set_gate_no(l("Later"));
            store.set_gate_yes(l("Update everything"));
            return;
        }
        self.show_system(ui, 4, "");
        store.set_system_progress(0.0);
        store.set_system_step(name.as_str().into());
        self.toast(ui, &format!("Updating {name}…"), false);
        let id = id.to_string();
        let (weak, inline) = (self.ui.clone(), self.inline);
        self.job(
            move |app| {
                let what = format!("Updating {}", pending.name); // (not shown)
                let mut log = crate::device::UpdateLog::start(&app.dirs, &what, inline, weak.clone());
                // Looked over first, as before any change to the system (`os::preflight`).
                let one = std::slice::from_ref(&pending);
                let result = os::preflight(app.host.as_ref(), &app.system, one, true).and_then(|notes| {
                    notes.iter().for_each(|note| log.line(&crate::i18n::tr(note)));
                    os::update_one(app.host.as_ref(), &pending, &mut |line| log.line(line))
                });
                log.end(&result);
                (result, log.tail(), os::check_at(app.host.as_ref(), &app.system, &app.dirs.cache))
            },
            move |app, ui, (result, log, check)| {
                *app.system_check.lock().unwrap() = Some(check);
                app.show_system(ui, 0, if log.is_empty() { " " } else { &log });
                // Whether it is still waiting is asked of the tool, not assumed.
                let left = app.outside_update(&id).is_some();
                app.refresh(ui);
                match result {
                    Ok(()) if left => app.toast(
                        ui,
                        &format!("{name} could not be updated. The system's details show what the updater said."),
                        true,
                    ),
                    Ok(()) => app.toast(ui, &format!("{name} updated"), false),
                    Err(e) => app.toast(ui, &format!("{name} was not updated. {e}"), true),
                }
                app.offer_to_finish(ui);
                app.when_idle(ui);
            },
        );
    }

    /// The version of an AUR package that is on this computer, on its page: so the
    /// page can say it is installed, update it and take it off again.
    pub(crate) fn show_aur_installed(&self, store: &Store) {
        let Some(name) = store.get_app().id.strip_prefix("aur:").map(str::to_string) else { return };
        let have = self.aur.lock().unwrap().installed.iter().find(|(known, _)| *known == name).map(|(_, v)| v.clone());
        if let Some(version) = have {
            store.set_installed_version(version.as_str().into());
            store.set_can_uninstall(self.can_uninstall(&self.state(), store));
        }
    }

    /// Every AUR package with an update waiting, one build after another.
    pub(crate) fn update_aur_packages(self: &Arc<Self>, ui: &AppWindow) {
        let waiting: Vec<String> = self.aur.lock().unwrap().pending.iter().map(|p| format!("aur:{}", p.name)).collect();
        *self.aur_queue.lock().unwrap() = waiting.into();
        self.update_next_aur(ui);
    }

    /// The next AUR package in line, once nothing else is being installed.
    pub(crate) fn update_next_aur(self: &Arc<Self>, ui: &AppWindow) {
        let system_busy = matches!(ui.global::<Store>().get_system_state(), 1 | 4);
        if system_busy || self.installing.lock().unwrap().is_some() {
            return;
        }
        let Some(id) = self.aur_queue.lock().unwrap().pop_front() else { return };
        *self.install_when_loaded.lock().unwrap() = Some(id.clone());
        self.open(ui, &id);
    }

    /// The app-menu entry of an app the system's package manager installed.
    pub(crate) fn outside_entry(&self, id: &str) -> Option<PathBuf> {
        let entry = self.elsewhere.read().unwrap().entries.get(&id.to_ascii_lowercase()).cloned()?;
        entry.is_file().then_some(entry)
    }

    /// Start an app the system's package manager installed, the way its menu entry
    /// says to.
    pub(crate) fn launch_outside(&self, entry: &std::path::Path) -> crumpet_fetch::Result<()> {
        let text = std::fs::read_to_string(entry)?;
        let (program, args) = crumpet_fetch::source::system::menu_entry_command(&text)
            .ok_or_else(|| crumpet_fetch::Error::Unsupported("Its menu entry does not say how to start it.".into()))?;
        (self.runner)(std::path::Path::new(&program), &args)
    }
}
