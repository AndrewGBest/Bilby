//! Comet, standing in for GOG Galaxy while a GOG game the store started is running,
//! so that what the game records (achievements, statistics, leaderboards) reaches
//! the person's GOG account (see `bilby_core::galaxy`).

use crate::App;
use bilby_core::galaxy;
use std::collections::HashSet;
use std::sync::Arc;

/// Comet as the store runs it: running or not, for which games, and the name it
/// passes on as the person's (asked of GOG once for each sign-in).
#[derive(Default)]
pub(crate) struct Galaxy {
    running: Option<galaxy::Running>,
    games: HashSet<String>,
    name: Option<(u64, String)>,
}

impl App {
    /// A GOG game is about to start: Comet is started for it first, where the person
    /// is signed in to GOG and has not switched this off, unless it is running
    /// already for another game. Never in the game's way: where Comet cannot be had,
    /// the game starts all the same, and the install log says why its achievements
    /// may not reach GOG.
    pub(crate) fn galaxy_for(self: &Arc<Self>, id: &str) {
        if !id.starts_with("gog:") // (not shown)
            || galaxy::release().is_none()
            || self.state.lock().unwrap().settings.leave_galaxy
            || self.gog.read().unwrap().is_none()
        {
            return;
        }
        match self.start_galaxy() {
            Ok(()) => {
                self.galaxy.lock().unwrap().games.insert(id.to_string());
            }
            Err(e) => bilby_core::install::journal::note(format!(
                "Comet could not be started, so what this game records may not reach your GOG account: {e}"
            )),
        }
    }

    /// The game ended: Comet stops with the last game it was there for.
    pub(crate) fn galaxy_done(&self, id: &str) {
        let mut galaxy = self.galaxy.lock().unwrap();
        if galaxy.games.remove(id) && galaxy.games.is_empty() {
            if let Some(running) = galaxy.running.take() {
                running.stop();
            }
        }
    }

    /// Signed out of GOG: Comet, which holds the account's keys while it runs, stops
    /// now, games or not; and the name it was given is forgotten.
    pub(crate) fn galaxy_signed_out(&self) {
        let mut galaxy = self.galaxy.lock().unwrap();
        galaxy.games.clear();
        galaxy.name = None;
        if let Some(running) = galaxy.running.take() {
            running.stop();
        }
    }

    #[cfg(target_os = "linux")]
    fn start_galaxy(self: &Arc<Self>) -> bilby_core::Result<()> {
        use bilby_core::error::Error;
        use std::sync::atomic::Ordering;
        // One at a time, start to end: two games started together get one Comet.
        let mut galaxy = self.galaxy.lock().unwrap();
        if galaxy.running.as_mut().is_some_and(|running| running.alive()) {
            return Ok(());
        }
        let http = self.catalog().http();
        let program = match galaxy::find(&self.dirs) {
            Some(program) => program,
            None => galaxy::fetch(http.as_ref(), &self.dirs, &mut |_, _| true)?,
        };
        let generation = self.gog_generation.load(Ordering::SeqCst);
        // The working key first: having it may swap the lasting key for a new one,
        // and Comet must be given the one that works now.
        let access = self.gog_working_key(std::time::Duration::from_secs(30 * 60), false)?;
        let signed_out = || Error::Unsupported("Sign in to GOG in Settings.".into());
        let lasting = self.keeper.take(bilby_core::secrets::GOG).ok_or_else(signed_out)?;
        let user = self.gog.read().unwrap().as_ref().map(|account| account.user.clone()).ok_or_else(signed_out)?;
        let name = match galaxy.name.as_ref().filter(|(of, _)| *of == generation) {
            Some((_, name)) => name.clone(),
            None => {
                let name = galaxy::name(http.as_ref(), &access)?;
                galaxy.name = Some((generation, name.clone()));
                name
            }
        };
        // The pipe goes in the user's runtime folder, which lives in memory and only
        // they can enter; failing that, a folder of the store's own that only they can.
        let private = match std::env::var_os("XDG_RUNTIME_DIR").map(std::path::PathBuf::from) {
            Some(folder) if folder.is_absolute() && folder.is_dir() => folder,
            _ => {
                use std::os::unix::fs::DirBuilderExt;
                let folder = self.dirs.cache.join("comet-keys"); // (not shown)
                std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&folder)?;
                folder
            }
        };
        let account = galaxy::Account { access, lasting, user, name };
        let running = galaxy::start(&program, &account, &galaxy::home(&self.dirs).join("data"), &private)?;
        // Signed out, or in as someone else, while it was starting: not for them.
        if self.gog_generation.load(Ordering::SeqCst) != generation {
            running.stop();
            return Err(signed_out());
        }
        galaxy.running = Some(running);
        Ok(())
    }

    #[cfg(not(target_os = "linux"))]
    fn start_galaxy(self: &Arc<Self>) -> bilby_core::Result<()> {
        Err(bilby_core::error::Error::Unsupported("Comet is not made for this system.".into()))
    }
}
