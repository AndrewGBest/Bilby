//! The page about this device, and the operating system's own updates.

use crate::gate::Guarded;
use crate::state::now_unix;
use crate::text::{counted, l, plural};
use crate::{i18n, App, AppWindow, Fact, Store, SystemUpdate};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use std::sync::Arc;

/// What an updater is doing, from a line it printed, in a few words for the screen:
/// "Updating through Flatpak…", or the name of the app or package it is on.
pub(crate) fn system_step(line: &str) -> Option<String> {
    let line = line.trim();
    if line.starts_with("Updating through ") {
        return Some(line.to_string());
    }
    // Flatpak: "Updating app/org.example.App/x86_64/stable".
    for start in ["Updating ", "Installing "] {
        if let Some(name) = line.strip_prefix(start).and_then(|rest| rest.split('/').nth(1)) {
            return Some(name.to_string());
        }
    }
    // pacman and dnf: "(3/12) upgrading foo", "[3/12] Upgrading foo-1.2".
    let rest = line.strip_prefix(['(', '['])?.split_once([')', ']'])?.1.trim();
    let (verb, name) = rest.split_once(' ')?;
    ["upgrading", "installing", "reinstalling"]
        .contains(&verb.to_ascii_lowercase().as_str())
        .then(|| name.split_whitespace().next().unwrap_or(name).to_string())
}

/// Which of the system's waiting updates to install.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SystemPart {
    /// Its packages and Flatpaks, and its firmware.
    Everything,
    /// Its packages and Flatpaks.
    Packages,
    /// Its firmware and that of what is plugged in.
    Firmware,
}

impl SystemPart {
    fn takes(self, manager: crumpet_fetch_install::os::Manager) -> bool {
        let firmware = manager == crumpet_fetch_install::os::Manager::Firmware;
        match self {
            SystemPart::Everything => true,
            SystemPart::Packages => !firmware,
            SystemPart::Firmware => firmware,
        }
    }
}

impl App {
    /// Put the system's details and the last look for updates on screen. `state` is
    /// what is going on right now: 0 for "as last found", 1 checking, 4 installing.
    pub(crate) fn show_system(&self, ui: &AppWindow, state: i32, log: &str) {
        let store = ui.global::<Store>();
        let report = &self.system;
        store.set_system_name(report.name.as_str().into());
        store.set_system_tagline(l(report.tagline.as_str()));
        let mut facts: Vec<Fact> = report.facts.iter().map(|f| Fact { name: l(f.name), value: l(&f.value) }).collect();
        // What draws the window: the first thing to know of a device it moves slowly on.
        let drawn_by = store.get_drawn_by();
        if !drawn_by.is_empty() {
            facts.push(Fact { name: l("Drawn with"), value: drawn_by });
        }
        store.set_system_facts(ModelRc::new(VecModel::from(facts)));
        store.set_system_supported(!report.managers.is_empty());
        store.set_system_note(l(report.note.as_str()));
        store.set_system_handoff(l(report.handoff.as_ref().map(|h| h.label).unwrap_or_default()));
        if !log.is_empty() {
            store.set_system_log(log.into());
        }
        let check = self.system_check.lock().unwrap().clone();
        // A whole new release, where moving to it is the system's own upgrader's work:
        // said under the updates, which are still worth installing first.
        if let Some(newer) = check.as_ref().and_then(|c| c.newer_release.as_deref()) {
            let said =
                l("A newer release of this system is out: {}. Ubuntu's own upgrader moves to it.").replace("{}", newer);
            let note = match report.note.is_empty() {
                true => said,
                false => format!("{} {said}", crate::i18n::tr(&report.note)),
            };
            store.set_system_note(note.into());
        }
        let pending = check.as_ref().map(|c| c.pending.clone()).unwrap_or_default();
        let rows: Vec<SystemUpdate> = pending
            .iter()
            .map(|p| SystemUpdate {
                name: p.name.as_str().into(),
                change: if p.from.is_empty() { p.to.clone() } else { format!("{} → {}", p.from, p.to) }.into(),
                via: p.manager.label().into(),
            })
            .collect();
        store.set_system_updates(ModelRc::new(VecModel::from(rows)));
        // How many of them are firmware, and how many the system's own: each has its
        // button.
        let firmware = pending.iter().filter(|p| p.manager == crumpet_fetch_install::os::Manager::Firmware).count();
        store.set_system_firmware(firmware as i32);
        store.set_system_packages((pending.len() - firmware) as i32);
        // (Kept in step here too: this is shown again whenever a check comes back.)
        let aur = self.aur.lock().unwrap().pending.len();
        store.set_all_waiting(store.get_updates_count() + (pending.len() + aur) as i32);
        // (A restart that did not take the update in is not asked for a second time:
        // it would go round again. What happened is said instead.)
        let not_applied = check.as_ref().and_then(|c| c.restart_failed.clone());
        store.set_system_restart(check.as_ref().is_some_and(|c| c.restart_needed) && not_applied.is_none());
        let repair = check.as_ref().and_then(|c| c.repair);
        store.set_system_repair(repair.is_some());
        let problems = check.as_ref().map(|c| c.problems.join(" ")).unwrap_or_default();
        let (state, headline) = match (state, &check) {
            (1, _) => (1, "Checking for updates…".to_string()),
            (4, _) => (4, "Installing updates…".to_string()),
            // Begun earlier and still going (Crumpet Store was closed and opened again).
            (_, Some(c)) if c.installing => (4, "Installing updates…".to_string()),
            (_, None) => (0, "Not checked yet".to_string()),
            // An update that was cut off comes before anything else can be installed.
            (_, Some(_)) if repair.is_some() => (5, "An earlier update did not finish".to_string()),
            // A whole new release of the system is named, not counted.
            (_, Some(_)) if pending.iter().any(|p| p.release.is_some()) => {
                let release = pending.iter().find(|p| p.release.is_some()).map(|p| p.name.clone()).unwrap_or_default();
                match pending.len() - 1 {
                    0 => (3, format!("{release} is available")),
                    more => (3, format!("{release} and {} available", plural(more, "update"))),
                }
            }
            (_, Some(_)) if pending.len() == 1 => (3, "1 update available".to_string()),
            (_, Some(_)) if !pending.is_empty() => (3, format!("{} updates available", pending.len())),
            (_, Some(_)) if not_applied.is_some() => {
                (5, "The update was not applied when this device restarted".to_string())
            }
            (_, Some(_)) if !problems.is_empty() => (5, "Could not check for updates".to_string()),
            (_, Some(c)) if c.restart_needed => (2, "Restart to finish updating".to_string()),
            (_, Some(_)) => (2, "Up to date".to_string()),
        };
        // Where a check relies on a list fetched earlier, say how old that list is.
        let age =
            check.as_ref().and_then(|c| c.lists_fetched).map(|then| match now_unix().saturating_sub(then) / 3600 {
                0 => "The list of updates was fetched within the last hour.".to_string(),
                hours if hours < 48 => counted(
                    hours,
                    "The list of updates was fetched {n} hour ago.",
                    "The list of updates was fetched {n} hours ago.",
                ),
                hours => counted(
                    hours / 24,
                    "The list of updates was fetched {n} day ago, so there may be more.",
                    "The list of updates was fetched {n} days ago, so there may be more.",
                ),
            });
        // Each sentence in the language in use by itself, then together.
        // First what has to be put right, and an update that did not go in at the
        // last restart, with the system's own word for why (its own, so as it wrote it).
        let mut first: Vec<String> = repair.iter().map(|repair| repair.why().to_string()).collect();
        if let Some(why) = &not_applied {
            if !pending.is_empty() || repair.is_some() {
                first.push("The last update was not applied when this device restarted.".to_string());
            }
            first.push(why.clone());
            first.push("Updating again has another try.".to_string());
        }
        let detail = first
            .iter()
            .chain(check.iter().flat_map(|c| c.problems.iter()))
            .chain(age.iter())
            .filter(|t| !t.is_empty())
            .map(|t| i18n::tr(t))
            .collect::<Vec<_>>()
            .join(" ");
        store.set_system_state(state);
        self.show_activity(ui);
        store.set_system_headline(l(headline));
        store.set_system_detail(detail.into());
    }

    /// Look for system updates. A quiet check (`asked` false) never asks for a
    /// password. One the person asked for first fetches a fresh list of updates where the
    /// one on disk is more than a day old (apt), which does.
    pub fn check_system(self: &Arc<Self>, ui: &AppWindow, asked: bool) {
        if self.system.managers.is_empty() || matches!(ui.global::<Store>().get_system_state(), 1 | 4) {
            return;
        }
        self.show_system(ui, 1, "");
        let fetched = self.system_check.lock().unwrap().as_ref().and_then(|c| c.lists_fetched);
        let stale = asked && fetched.is_some_and(|then| now_unix().saturating_sub(then) > 86_400);
        self.job(
            move |app| {
                let refreshed = match stale {
                    true => crumpet_fetch_install::os::refresh_lists(app.host.as_ref(), &app.system, &mut |_| {}),
                    false => Ok(()),
                };
                let check = crumpet_fetch_install::os::check_at(app.host.as_ref(), &app.system, &app.dirs.cache);
                // For "Update automatically": is this a moment an update can be left
                // to itself in? Not on the battery, nor short of room, nor beside
                // another updater; and never a move to a whole new release, which
                // somebody should be there for and have chosen.
                let own: Vec<_> = check
                    .pending
                    .iter()
                    .filter(|p| p.manager != crumpet_fetch_install::os::Manager::Firmware)
                    .cloned()
                    .collect();
                let settled = check.repair.is_none()
                    && check.restart_failed.is_none()
                    && own.iter().all(|p| p.release.is_none())
                    && crumpet_fetch_install::os::preflight(app.host.as_ref(), &app.system, &own, false).is_ok();
                (refreshed, check, settled)
            },
            move |app, ui, (refreshed, check, settled)| {
                // The Library's card for the device says what was found.
                let after = app.clone();
                let weak = ui.as_weak();
                slint::Timer::single_shot(std::time::Duration::from_millis(0), move || {
                    if let Some(ui) = weak.upgrade() {
                        after.refresh(&ui);
                    }
                });
                let installing = check.installing;
                *app.system_check.lock().unwrap() = Some(check);
                app.show_system(ui, 0, "");
                if installing {
                    let store = ui.global::<Store>();
                    store.set_system_progress(0.0);
                    store.set_system_step(l("Started earlier and still going"));
                    app.watch_system(ui);
                }
                if let Err(e) = refreshed {
                    app.toast(ui, &e.to_string(), true);
                }
                // "Update automatically": what needs no password is installed now; the
                // rest is the person's to finish.
                // (Firmware aside: it is never installed with nobody there, and its
                // waiting does not hold up what can be.)
                let waiting: Vec<crumpet_fetch_install::os::Manager> = {
                    let check = app.system_check.lock().unwrap();
                    check
                        .as_ref()
                        .map(|c| {
                            c.pending
                                .iter()
                                .map(|p| p.manager)
                                .filter(|manager| *manager != crumpet_fetch_install::os::Manager::Firmware)
                                .collect()
                        })
                        .unwrap_or_default()
                };
                let alone = !waiting.is_empty() && waiting.iter().all(|manager| !manager.asks_for_password());
                if app.state().settings.auto_update && !asked && !installing && alone && settled {
                    app.update_system(ui);
                } else {
                    app.offer_to_finish(ui);
                }
            },
        );
    }

    /// An update begun before Crumpet Store was opened is still being installed: look again
    /// every few seconds, without the page flickering, until it is over.
    pub(crate) fn watch_system(self: &Arc<Self>, ui: &AppWindow) {
        let (app, weak) = (self.clone(), ui.as_weak());
        slint::Timer::single_shot(std::time::Duration::from_secs(5), move || {
            if weak.upgrade().is_none() {
                return;
            }
            app.job(
                |app| crumpet_fetch_install::os::check_at(app.host.as_ref(), &app.system, &app.dirs.cache),
                |app, ui, check| {
                    // Something else took over meanwhile (an update started from here).
                    if !app.system_check.lock().unwrap().as_ref().is_some_and(|c| c.installing) {
                        return;
                    }
                    let (installing, restart) = (check.installing, check.restart_needed);
                    *app.system_check.lock().unwrap() = Some(check);
                    app.show_system(ui, 0, "");
                    if installing {
                        app.watch_system(ui);
                        return;
                    }
                    app.refresh(ui);
                    if restart {
                        app.toast(ui, "Updates installed. Restart this device to finish.", false);
                    }
                },
            );
        });
    }

    /// Install the system's own waiting updates (its packages, Flatpaks), firmware not
    /// among them.
    pub fn update_system(self: &Arc<Self>, ui: &AppWindow) {
        self.update_system_part(ui, SystemPart::Packages)
    }

    /// Install the firmware waiting, and nothing else.
    pub fn update_firmware(self: &Arc<Self>, ui: &AppWindow) {
        self.update_system_part(ui, SystemPart::Firmware)
    }

    /// Install what waits for the system: all of it, or one part.
    pub(crate) fn update_system_part(self: &Arc<Self>, ui: &AppWindow, part: SystemPart) {
        if self.system.managers.is_empty() || matches!(ui.global::<Store>().get_system_state(), 1 | 4) {
            return;
        }
        // Only what was asked for. (With nothing of that part waiting there is nothing
        // to do: an empty list would mean "run every tool".)
        let wanted: Vec<crumpet_fetch_install::os::Pending> = self
            .system_check
            .lock()
            .unwrap()
            .as_ref()
            .map(|c| c.pending.iter().filter(|p| part.takes(p.manager)).cloned().collect())
            .unwrap_or_default();
        if wanted.is_empty() {
            return;
        }
        self.show_system(ui, 4, "");
        let store = ui.global::<Store>();
        store.set_system_progress(0.0);
        store.set_system_step(SharedString::new());
        let pending = wanted;
        let waiting = pending.len();
        let (weak, inline) = (self.ui.clone(), self.inline);
        self.job(
            move |app| {
                let what = "Updating the system"; // (not shown)
                let mut log = UpdateLog::start(&app.dirs, what, inline, weak.clone());
                let mut progress = crumpet_fetch_install::os::Progress::new(waiting);
                let mut shown = (-1, String::new());
                let mut said = |line: &str| {
                    log.line(line);
                    // How far it has got and what it is on, sent to the screen when
                    // either changes.
                    let percent = (progress.line(line) * 100.0) as i32;
                    // What it is on: a name where one can be read, else what it
                    // just said, so that something is seen to be happening.
                    let said: String = line.trim().chars().take(70).collect();
                    let step = system_step(line)
                        .or_else(|| (said.chars().filter(|c| c.is_alphabetic()).count() > 3).then_some(said))
                        .unwrap_or_else(|| shown.1.clone());
                    if (percent, &step) == (shown.0, &shown.1) {
                        return;
                    }
                    shown = (percent, step.clone());
                    let set = move |ui: AppWindow| {
                        let store = ui.global::<Store>();
                        store.set_system_progress(percent as f32 / 100.0);
                        store.set_system_step(l(step.as_str()));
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
                };
                // Looked over first: an update likely to be cut off (a low battery, a
                // full disk, another updater at work) is not begun. What is only
                // worth knowing ("on battery") is said and it goes ahead.
                let ready = crumpet_fetch_install::os::preflight(app.host.as_ref(), &app.system, &pending, true);
                let result = ready.and_then(|notes| {
                    notes.iter().for_each(|note| said(&i18n::tr(note)));
                    crumpet_fetch_install::os::update_waiting(app.host.as_ref(), &app.system, &pending, &mut said)
                });
                log.end(&result);
                (
                    result,
                    log.tail(),
                    crumpet_fetch_install::os::check_at(app.host.as_ref(), &app.system, &app.dirs.cache),
                )
            },
            move |app, ui, (result, log, check)| {
                let restart = check.restart_needed;
                // Of the part that was asked for: the other part still waiting is not
                // something that failed.
                let left = check.pending.iter().filter(|p| part.takes(p.manager)).count();
                let others = check.pending.len() - left;
                *app.system_check.lock().unwrap() = Some(check);
                app.show_system(ui, 0, if log.is_empty() { " " } else { &log });
                // The Library's card and the top bar say what is waiting now.
                app.refresh(ui);
                match result {
                    // Said to have worked, and something is still waiting: said so, not
                    // "up to date" over a list that has not changed.
                    Ok(()) if left > 0 => app.toast(
                        ui,
                        &format!(
                            "{} could not be installed. The details show what the updater said.",
                            plural(left, "update")
                        ),
                        true,
                    ),
                    Ok(()) if restart => app.toast(ui, "Updates installed. Restart this device to finish.", false),
                    // (The firmware, or the system's own, is still to do: not "up to date".)
                    Ok(()) if others > 0 => app.toast(ui, "Updates installed.", false),
                    Ok(()) => app.toast(ui, "The system is up to date.", false),
                    Err(e) => app.toast(ui, &e.to_string(), true),
                }
                app.offer_to_finish(ui);
                // What came from the AUR waited for the system's own updates: both
                // work through pacman, one at a time.
                app.update_next_aur(ui);
                // And a restart into a newer Crumpet Store waited for all of it.
                app.when_idle(ui);
            },
        );
    }

    /// Put right what an update that was cut off left behind (see `os::Repair`), so
    /// that updates can be installed again. Asks for the password as an update does.
    pub fn repair_system(self: &Arc<Self>, ui: &AppWindow) {
        let store = ui.global::<Store>();
        let wanted = self.system_check.lock().unwrap().as_ref().and_then(|c| c.repair);
        let Some(repair) = wanted.filter(|_| !matches!(store.get_system_state(), 1 | 4)) else { return };
        self.show_system(ui, 4, "");
        store.set_system_progress(0.0);
        store.set_system_step(l("Repairing…"));
        let (weak, inline) = (self.ui.clone(), self.inline);
        self.job(
            move |app| {
                let what = "Repairing after an update that was cut off"; // (not shown)
                let mut log = UpdateLog::start(&app.dirs, what, inline, weak.clone());
                let result = crumpet_fetch_install::os::repair(app.host.as_ref(), repair, &mut |line| log.line(line));
                log.end(&result);
                (
                    result,
                    log.tail(),
                    crumpet_fetch_install::os::check_at(app.host.as_ref(), &app.system, &app.dirs.cache),
                )
            },
            move |app, ui, (result, log, check)| {
                let still = check.repair.is_some();
                *app.system_check.lock().unwrap() = Some(check);
                app.show_system(ui, 0, if log.is_empty() { " " } else { &log });
                app.refresh(ui);
                match result {
                    // Said to have worked, and it is still as it was: said so.
                    Ok(()) if still => {
                        app.toast(ui, "The repair did not put it right. The details show what it said.", true)
                    }
                    Ok(()) => app.toast(ui, "Repaired. Updates can be installed again.", false),
                    Err(e) => app.toast(ui, &e.to_string(), true),
                }
                app.offer_to_finish(ui);
                app.when_idle(ui);
            },
        );
    }

    /// Updates are in place and wait for a restart: offer one, and ask before doing it.
    pub fn ask_restart_for_updates(&self, ui: &AppWindow) {
        self.ask(
            ui,
            1,
            "Restart to finish updating",
            "Updates installed. Restart this device to finish.",
            Guarded::Restart,
        );
        let store = ui.global::<Store>();
        store.set_gate_no(l("Restart later"));
        store.set_gate_yes(l("Restart now"));
    }
}

/// What a system update prints, kept as it comes: all of it in a file of its own,
/// for the person to open or send to someone, and the end of it on the system's
/// page while the update is still going.
pub(crate) struct UpdateLog {
    lines: Vec<String>,
    file: Option<std::fs::File>,
    path: std::path::PathBuf,
    shown: std::time::Instant,
    inline: bool,
    ui: slint::Weak<AppWindow>,
}

/// How many of the last lines the page shows. The file has them all.
const SHOWN_LINES: usize = 300;

impl UpdateLog {
    /// Begin a log, in a new file named for the moment. Older ones are kept, up to
    /// ten. Where the file cannot be made, the update goes on without one.
    pub(crate) fn start(
        dirs: &crumpet_fetch_install::install::Dirs,
        what: &str,
        inline: bool,
        ui: slint::Weak<AppWindow>,
    ) -> UpdateLog {
        use std::io::Write;
        let folder = dirs.cache.join("logs");
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|since| since.as_secs() as i64)
            .unwrap_or(0);
        let day = crumpet_fetch::model::date_from_unix(now);
        let clock = now.rem_euclid(86_400);
        let (hours, minutes, seconds) = (clock / 3600, clock % 3600 / 60, clock % 60);
        let path = folder.join(format!("system-update-{day}-{hours:02}{minutes:02}{seconds:02}.log")); // (not shown)
        let _ = std::fs::create_dir_all(&folder);
        let mut kept: Vec<_> = std::fs::read_dir(&folder)
            .into_iter()
            .flatten()
            .flatten()
            .map(|file| file.path())
            .filter(|file| file.file_name().is_some_and(|name| name.to_string_lossy().starts_with("system-update-")))
            .collect();
        kept.sort();
        for old in kept.iter().rev().skip(9) {
            let _ = std::fs::remove_file(old);
        }
        let mut file = std::fs::File::create(&path).ok();
        if let Some(file) = file.as_mut() {
            let version = env!("CARGO_PKG_VERSION");
            let time = format!("{hours:02}:{minutes:02}:{seconds:02}"); // (not shown)
            let head = format!("{what}. {day} {time} UTC. Crumpet Store {version}"); // (not shown)
            let _ = writeln!(file, "{head}"); // (not shown)
        }
        let log = UpdateLog { lines: Vec::new(), file, path, shown: std::time::Instant::now(), inline, ui };
        log.show(String::from(" "));
        log
    }

    /// One more line the updater printed.
    pub(crate) fn line(&mut self, text: &str) {
        use std::io::Write;
        if let Some(file) = self.file.as_mut() {
            // Written through at once: it is there to read if the update stops badly.
            let _ = writeln!(file, "{text}");
            let _ = file.flush();
        }
        self.lines.push(text.to_string());
        // The page follows along, a couple of times a second at most.
        if self.inline || self.shown.elapsed() >= std::time::Duration::from_millis(400) {
            self.shown = std::time::Instant::now();
            self.show(self.tail());
        }
    }

    /// How it ended, as the file's last line.
    pub(crate) fn end(&mut self, result: &crumpet_fetch::Result<()>) {
        use std::io::Write;
        if let Some(file) = self.file.as_mut() {
            let _ = match result {
                Ok(()) => writeln!(file, "[finished]"),    // (not shown)
                Err(e) => writeln!(file, "[stopped] {e}"), // (not shown)
            };
        }
    }

    /// The end of it: where a failure explains itself.
    pub(crate) fn tail(&self) -> String {
        let from = self.lines.len().saturating_sub(SHOWN_LINES);
        self.lines[from..].join("\n")
    }

    fn show(&self, text: String) {
        let file = if self.file.is_some() { self.path.to_string_lossy().into_owned() } else { String::new() };
        let set = move |ui: AppWindow| {
            let store = ui.global::<Store>();
            store.set_system_log(text.as_str().into());
            store.set_system_log_file(file.as_str().into());
        };
        if self.inline {
            if let Some(ui) = self.ui.upgrade() {
                set(ui);
            }
        } else {
            let weak = self.ui.clone();
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(ui) = weak.upgrade() {
                    set(ui);
                }
            });
        }
    }
}

impl App {
    /// Open the file with everything the last system update printed.
    pub fn open_system_log(&self, ui: &AppWindow) {
        let file = ui.global::<Store>().get_system_log_file().to_string();
        if let Err(e) = (self.opener)(std::path::Path::new(&file)) {
            self.toast(ui, &e.to_string(), true);
        }
    }

    /// Crumpet Store's licence and the notices owed to everything it is built from and the
    /// lists it carries, as a file the system opens. Where nothing here can open one
    /// (a phone), the licence on Crumpet Store's own page.
    pub fn open_licences(&self, ui: &AppWindow) {
        const LICENCE: &str = include_str!("../../../LICENSE");
        const NOTICES: &str = include_str!(concat!(env!("OUT_DIR"), "/notices.md"));
        const ONLINE: &str = "https://github.com/OnCrumpet/Crumpet-Store/blob/main/LICENSE"; // (not shown)
        let file = self.dirs.cache.join("crumpet-store-licence-and-notices.txt"); // (not shown)
        let written = std::fs::create_dir_all(&self.dirs.cache)
            .and_then(|_| std::fs::write(&file, format!("{LICENCE}\n\n{NOTICES}")))
            .map_err(crumpet_fetch::Error::from);
        if written.and_then(|_| (self.opener)(&file)).is_err() {
            self.open_address(ui, ONLINE);
        }
    }

    /// Open the folder the logs of system updates are kept in.
    pub fn open_system_logs(&self, ui: &AppWindow) {
        let folder = self.dirs.cache.join("logs");
        let opened =
            std::fs::create_dir_all(&folder).map_err(crumpet_fetch::Error::from).and_then(|_| (self.opener)(&folder));
        if let Err(e) = opened {
            self.toast(ui, &e.to_string(), true);
        }
    }
}
