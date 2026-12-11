//! Comet, standing in for GOG Galaxy while a GOG game the store started is running,
//! so that what the game records (achievements, statistics, leaderboards) reaches
//! the person's GOG account (see `crumpet_fetch_install::galaxy`).

use crate::App;
use crumpet_fetch_install::galaxy;
use std::collections::HashMap;
use std::sync::{Arc, MutexGuard};

/// Comet as the store runs it: running or not, how many runs of which games it is
/// there for, whether one is being started, and what it was given.
///
/// Held only for a moment at a time: fetching Comet and asking GOG are done without
/// it, so that the interface, which takes it when a game ends or the person signs
/// out, never waits on the network.
#[derive(Default)]
pub(crate) struct Galaxy {
    running: Option<galaxy::Running>,
    /// One whose last game has ended, sending what the game recorded before it ends
    /// (see `galaxy_done`).
    finishing: Option<galaxy::Running>,
    games: HashMap<String, usize>,
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    starting: bool,
    /// The name it passes on as the person's, asked of GOG once for each sign-in.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    name: Option<(u64, String)>,
    /// A fingerprint of the lasting key Comet was given, to tell when the store has
    /// since been given a new one by GOG.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    given: Option<Vec<u8>>,
}

/// How long Comet is given, once its last game has ended, to send GOG what the game
/// recorded and end: time to renew its key for the game too, for one played over an
/// hour.
const FINISHING: std::time::Duration = std::time::Duration::from_secs(20);

impl App {
    fn galaxy(&self) -> MutexGuard<'_, Galaxy> {
        self.galaxy.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// A GOG game is about to start: Comet is started for it first, where the person
    /// is signed in to GOG and has not switched this off, unless it is running
    /// already for another game. Never in the game's way: where Comet cannot be had,
    /// the game starts all the same, and the install log says why what it records
    /// may not reach GOG.
    pub(crate) fn galaxy_for(self: &Arc<Self>, id: &str, program: &std::path::Path) {
        if !id.starts_with("gog:") || galaxy::release().is_none() || self.gog.read().unwrap().is_none() {
            return;
        }
        // Counted, so that the first of two games to end does not stop Comet under
        // the other (switched off since, it is still not stopped under it).
        let running = {
            let mut galaxy = self.galaxy();
            *galaxy.games.entry(id.to_string()).or_default() += 1;
            galaxy.running.as_ref().is_some_and(|running| running.alive())
        };
        if running {
            if !self.state.lock().unwrap().settings.leave_galaxy {
                self.galaxy_service_for(program);
            }
            self.galaxy_still_given();
            return;
        }
        if self.state.lock().unwrap().settings.leave_galaxy {
            return;
        }
        self.galaxy_service_for(program);
        if let Err(e) = self.start_galaxy() {
            crumpet_fetch_install::install::journal::note(format!(
                "Comet could not be started, so what this game records may not reach your GOG account: {e}"
            ));
        }
    }

    /// The game ended: Comet ends after the last game it was there for, once it has
    /// sent GOG what the game recorded last (see `galaxy::Running::finish`); it is
    /// ended outright if it is still there 20 seconds on.
    pub(crate) fn galaxy_done(&self, id: &str) {
        let mut galaxy = self.galaxy();
        let Some(runs) = galaxy.games.get_mut(id) else { return };
        *runs -= 1;
        if *runs == 0 {
            galaxy.games.remove(id);
        }
        if galaxy.games.is_empty() {
            if let Some(running) = galaxy.running.take() {
                running.finish(FINISHING);
                // (One still finishing from before is stopped as this takes its place.)
                galaxy.finishing = Some(running);
            }
        }
    }

    /// Signed out of GOG: Comet, which holds the account's keys while it runs, stops
    /// now, games or not; and what it was given is forgotten. One still starting is
    /// stopped when it is ready (by the sign-in's generation).
    pub(crate) fn galaxy_signed_out(&self) {
        let mut galaxy = self.galaxy();
        galaxy.games.clear();
        galaxy.name = None;
        galaxy.given = None;
        if let Some(running) = galaxy.running.take() {
            running.stop();
        }
        if let Some(finishing) = galaxy.finishing.take() {
            finishing.stop();
        }
    }

    /// A GOG game was installed: Comet is fetched now, quietly, so that the game's
    /// first start does not wait on it.
    pub(crate) fn galaxy_ahead(self: &Arc<Self>) {
        if self.inline || galaxy::release().is_none() || self.state.lock().unwrap().settings.leave_galaxy {
            return;
        }
        if galaxy::find(&self.dirs).is_some() && galaxy::find_service(&self.dirs).is_some() {
            return;
        }
        let app = self.clone();
        std::thread::spawn(move || {
            let http = app.catalog().http();
            if galaxy::find(&app.dirs).is_none() {
                let _ = galaxy::fetch(http.as_ref(), &app.dirs, &mut |_, _| true);
            }
            if galaxy::find_service(&app.dirs).is_none() {
                let _ = galaxy::fetch_service(http.as_ref(), &app.dirs, &mut |_, _| true);
            }
        });
    }

    /// A Windows game set up through Proton gets Galaxy's service in its own Windows,
    /// once, before it first starts with Comet: some games look for it before they
    /// look for Comet. Never in the game's way: where it cannot be put in, the game
    /// starts all the same, the install log says why, and it is not tried again for
    /// a day, so that a start is not held up each time.
    fn galaxy_service_for(&self, program: &std::path::Path) {
        use crumpet_fetch_install::winrun;
        let Some(folder) = winrun::folder_of(&self.dirs, program) else { return };
        let prefix = folder.join("prefix"); // (not shown)
        let failed = folder.join(".galaxy-service-failed"); // (not shown)
        let lately = std::fs::metadata(&failed)
            .and_then(|kept| kept.modified())
            .is_ok_and(|when| when.elapsed().is_ok_and(|ago| ago < std::time::Duration::from_secs(24 * 3600)));
        if galaxy::has_service(&prefix) || lately {
            return;
        }
        let put = (|| -> crumpet_fetch::Result<bool> {
            let runner = winrun::find_runner(&self.dirs).ok_or_else(|| {
                crumpet_fetch::error::Error::Unsupported("What runs Windows programs is not on this device.".into())
            })?;
            let service = match galaxy::find_service(&self.dirs) {
                Some(service) => service,
                None => galaxy::fetch_service(self.catalog().http().as_ref(), &self.dirs, &mut |_, _| true)?,
            };
            galaxy::put_service(&runner, &prefix, &service)
        })();
        match put {
            Ok(true) => {
                let _ = std::fs::remove_file(&failed);
                crumpet_fetch_install::install::journal::note(
                    "GOG Galaxy's service was set up in this game's Windows, for games that look for it before they look for Comet.",
                );
            }
            Ok(false) => {}
            Err(e) => {
                let _ = std::fs::write(&failed, e.to_string());
                crumpet_fetch_install::install::journal::note(format!(
                    "GOG Galaxy's service could not be set up in this game's Windows, so if the game looks for it, what it records may not reach your GOG account: {e}"
                ));
            }
        }
    }

    /// A second game, while Comet runs for a first: where GOG has since given the
    /// store a new lasting key, the one Comet holds no longer works, and the second
    /// game's achievements will not reach GOG. Comet is not stopped for it (the first
    /// game would lose it): the person is told, in the install log.
    #[cfg(target_os = "linux")]
    fn galaxy_still_given(&self) {
        let now = self.keeper.take(crumpet_fetch_accounts::secrets::GOG).map(|key| galaxy::fingerprint(&key));
        if now.is_some() && now != self.galaxy().given {
            crumpet_fetch_install::install::journal::note(
                "This game started while another GOG game was running, after GOG renewed your sign-in: what it records may not reach your GOG account. Start it again once the other has ended.",
            );
        }
    }

    #[cfg(not(target_os = "linux"))]
    fn galaxy_still_given(&self) {}

    #[cfg(target_os = "linux")]
    fn start_galaxy(self: &Arc<Self>) -> crumpet_fetch::Result<()> {
        use crumpet_fetch::error::Error;
        use std::sync::atomic::Ordering;
        // One start at a time; a game that comes while one is under way is served by it.
        let finishing = {
            let mut galaxy = self.galaxy();
            if galaxy.starting {
                return Ok(());
            }
            galaxy.starting = true;
            galaxy.finishing.take()
        };
        // One still finishing for an earlier game is ended first (it sends what it
        // holds as it does), so that a new one can listen where games look: a Comet
        // on its way out would leave this game without one.
        if let Some(finishing) = finishing {
            finishing.stop_and_wait();
        }
        let generation = self.gog_generation.load(Ordering::SeqCst);
        let started = self.prepare_galaxy(generation);
        let mut galaxy = self.galaxy();
        galaxy.starting = false;
        let (running, given) = started?;
        // Every game it was for ended, or the person signed out, while it started.
        if galaxy.games.is_empty() || self.gog_generation.load(Ordering::SeqCst) != generation {
            running.stop();
            return Err(Error::Unsupported("Sign in to GOG in Settings.".into()));
        }
        galaxy.running = Some(running);
        galaxy.given = Some(given);
        Ok(())
    }

    /// Everything that takes time, without holding `galaxy`: Comet fetched where it
    /// is not here yet, the keys and name had, and Comet started with them.
    #[cfg(target_os = "linux")]
    fn prepare_galaxy(self: &Arc<Self>, generation: u64) -> crumpet_fetch::Result<(galaxy::Running, Vec<u8>)> {
        use crumpet_fetch::error::Error;
        // Galaxy itself, or a Comet another launcher started (for which account is not
        // known): games will speak to that one, and a second cannot listen beside it.
        if galaxy::port_taken() {
            return Err(Error::Unsupported(
                "Another program already stands in for GOG Galaxy on this computer, such as Heroic's Comet: what games record goes to the GOG account it was given.".into(),
            ));
        }
        let http = self.catalog().http();
        let program = match galaxy::find(&self.dirs) {
            Some(program) => program,
            None => galaxy::fetch(http.as_ref(), &self.dirs, &mut |_, _| true)?,
        };
        // The working key first: having it may swap the lasting key for a new one,
        // and Comet must be given the one that works now.
        let access = self.gog_working_key(std::time::Duration::from_secs(30 * 60), false)?;
        let signed_out = || Error::Unsupported("Sign in to GOG in Settings.".into());
        let lasting = self.keeper.take(crumpet_fetch_accounts::secrets::GOG).ok_or_else(signed_out)?;
        let user = self.gog.read().unwrap().as_ref().map(|account| account.user.clone()).ok_or_else(signed_out)?;
        let known = self.galaxy().name.clone().filter(|(of, _)| *of == generation);
        let name = match known {
            Some((_, name)) => name,
            None => {
                let name = galaxy::name(http.as_ref(), &access)?;
                self.galaxy().name = Some((generation, name.clone()));
                name
            }
        };
        // The pipe goes in the user's runtime folder, which lives in memory and only
        // they can enter; failing that, a folder of the store's own that only they can.
        let private = match std::env::var_os("XDG_RUNTIME_DIR").map(std::path::PathBuf::from) {
            Some(folder) if folder.is_absolute() && folder.is_dir() => folder,
            _ => {
                use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
                let folder = self.dirs.cache.join("comet-keys"); // (not shown)
                std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&folder)?;
                std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o700))?;
                folder
            }
        };
        let given = galaxy::fingerprint(&lasting);
        let account = galaxy::Account { access, lasting, user, name };
        let running = galaxy::start(&program, &account, &galaxy::home(&self.dirs).join("data"), &private)?;
        Ok((running, given))
    }

    #[cfg(not(target_os = "linux"))]
    fn start_galaxy(self: &Arc<Self>) -> crumpet_fetch::Result<()> {
        Err(crumpet_fetch::error::Error::Unsupported("Comet is not made for this system.".into()))
    }
}
