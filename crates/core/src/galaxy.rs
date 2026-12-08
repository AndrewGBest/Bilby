//! What a GOG game asks of GOG's own program while it runs, for the games the store
//! starts itself.
//!
//! A GOG game that keeps achievements, statistics or leaderboards does not speak to
//! GOG itself. It speaks to GOG Galaxy's background service on the same computer, on
//! the local port 9977, and the service passes all of it on to the person's GOG
//! account. The store does not have Galaxy, and on Linux nobody does. So while a GOG
//! game the store started is running, it starts Comet in Galaxy's place: an open
//! program (Apache-2.0, by imLinguin, the one Heroic and Lutris use) that answers
//! those questions and passes what the game earns on to GOG, or keeps it to send
//! later where GOG cannot be reached.
//!
//! ```text
//! Applications/GOG/.comet/comet-<version>    the program, checked against a pinned SHA-256
//! Applications/GOG/.comet/data/comet/        what Comet keeps: GOG's files it fetches for
//!                                            games (about 100 MB) and what is still to send
//! ```
//!
//! **The person's GOG keys.** Comet needs the account's keys: the working one, and the
//! lasting one, with which it asks GOG for a key for the game alone. It is never given
//! them on its command line, where any program on the computer could read them. It is
//! told to read them as Heroic keeps them, from a file whose folder it is shown, and
//! that file is a pipe: the keys go through it once, from the store to Comet, and are
//! never written to a disk. Comet asks GOG for each game's key so that the lasting
//! key stays as it is (`without_new_session`, as `gog_saves` does), so it cannot sign
//! the person out of the store. Nothing Comet prints is kept: an error it reports
//! can carry the address it asked, keys and all.
//!
//! **Galaxy's service, for Windows games.** Some games for Windows (Cuphead, DOOM 3,
//! Kingdom Come, by Comet's list) first ask Windows to start Galaxy's service,
//! `GalaxyCommunication`, and give up when there is none. Galaxy installs it; under
//! Proton nothing has. So, once for each Windows game's own Windows, the store puts
//! in the stand-in Comet's makers publish for it (an empty service that does nothing
//! but be there) and registers it with Windows' own `sc`, as their script does.
//! The game then goes on to speak to Comet. The script's third program, which lets
//! people who are not administrators start the service, is not needed: under Proton
//! everyone is.
//!
//! **What it does not do.** It does not tell GOG how long a game was played (Galaxy
//! does that, not the service).
//!
//! [Comet 0.4.1's own source was read for all of the above on 2026-12-07: how it
//! reads Heroic's file, every place it asks GOG for a key, and what it logs. That a
//! real game finds it when the store starts it has not been seen yet.]

#[cfg(target_os = "linux")]
use crate::error::Error;
use crate::error::Result;
use crate::http::Http;
use crate::install::Dirs;
use std::path::{Path, PathBuf};

/// The version of Comet the store fetches.
pub const COMET_VERSION: &str = "0.4.1";

/// GOG's own number for Galaxy, under which Heroic keeps the account's keys, and so
/// where Comet looks for them.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
const GALAXY_CLIENT: &str = "46899977096215655"; // (not shown)

/// Comet's program for this computer, from its makers' release, and the SHA-256 it
/// must have: only for Linux, where the store starts GOG games itself.
pub fn release() -> Option<(String, &'static str)> {
    let (name, sha256) = if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        ("comet-x86_64-unknown-linux-gnu", "868dd0b510f2c1c63a524b8e0466dd92bb2aecdb697217a690bf9effd04d3a5a")
    // (not shown)
    } else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
        ("comet-aarch64-unknown-linux-gnu", "33c52a7f4747e4e3340b1de955683679e33d01ba1a4fd2f9d79d7eb4dc229fc8")
    // (not shown)
    } else {
        return None;
    };
    Some((format!("https://github.com/imLinguin/comet/releases/download/v{COMET_VERSION}/{name}"), sha256))
    // (not shown)
}

/// The stand-in for Galaxy's service, from the same release: a zip, of which only
/// the service is taken.
pub const SERVICE_URL: &str = "https://github.com/imLinguin/comet/releases/download/v0.4.1/dummy-service.zip"; // (not shown)
pub const SERVICE_SHA256: &str = "e89e837fb33d11e4757fe4ff46255ea35d95e1ed32750ef804a28bee8ef7de53"; // (not shown)
const SERVICE: &str = "GalaxyCommunication.exe"; // (not shown)
/// Where Galaxy keeps its service, and so where games' Windows has it.
const SERVICE_AT: &str = r"C:\ProgramData\GOG.com\Galaxy\redists\GalaxyCommunication.exe"; // (not shown)

/// Where Comet and what it keeps live: beside the GOG games the store set up.
pub fn home(dirs: &Dirs) -> PathBuf {
    dirs.applications.join("GOG").join(".comet")
}

/// Comet, where it has been fetched already.
pub fn find(dirs: &Dirs) -> Option<PathBuf> {
    Some(home(dirs).join(format!("comet-{COMET_VERSION}"))).filter(|path| path.is_file())
    // (not shown)
}

/// One fetch at a time (one after a GOG install and one as its game starts, say): the
/// second finds the first's.
static FETCHING: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Fetch Comet, check it is the file that was pinned, and put it in place. Older
/// versions are removed.
pub fn fetch(http: &dyn Http, dirs: &Dirs, progress: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<PathBuf> {
    let (url, sha256) =
        release().ok_or_else(|| crate::error::Error::Unsupported("Comet is not made for this system.".into()))?;
    fetch_from(http, dirs, &url, sha256, progress)
}

pub fn fetch_from(
    http: &dyn Http,
    dirs: &Dirs,
    url: &str,
    sha256: &str,
    progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<PathBuf> {
    let _one_at_a_time = FETCHING.lock().unwrap_or_else(|e| e.into_inner());
    let home = home(dirs);
    std::fs::create_dir_all(&home)?;
    let target = home.join(format!("comet-{COMET_VERSION}")); // (not shown)
    if target.is_file() {
        return Ok(target);
    }
    let part = home.join(format!(".fetching-{}", std::process::id())); // (not shown)
    let actual = http.download(url, &part, progress)?;
    if !actual.eq_ignore_ascii_case(sha256) {
        let _ = std::fs::remove_file(&part);
        return Err(crate::error::Error::DigestMismatch { expected: sha256.to_string(), actual });
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&part, std::fs::Permissions::from_mode(0o755))?;
    }
    std::fs::rename(&part, &target)?;
    for entry in std::fs::read_dir(&home)?.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with("comet-") && entry.path() != target {
            let _ = std::fs::remove_file(entry.path());
        }
    }
    Ok(target)
}

/// The stand-in for Galaxy's service, where it has been fetched already.
pub fn find_service(dirs: &Dirs) -> Option<PathBuf> {
    Some(home(dirs).join(format!("service-{COMET_VERSION}.exe"))).filter(|path| path.is_file())
    // (not shown)
}

/// Fetch the stand-in for Galaxy's service, check the zip it comes in is the one that
/// was pinned, and keep the service out of it, nothing else.
pub fn fetch_service(
    http: &dyn Http,
    dirs: &Dirs,
    progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<PathBuf> {
    fetch_service_from(http, dirs, SERVICE_URL, SERVICE_SHA256, progress)
}

pub fn fetch_service_from(
    http: &dyn Http,
    dirs: &Dirs,
    url: &str,
    sha256: &str,
    progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<PathBuf> {
    let _one_at_a_time = FETCHING.lock().unwrap_or_else(|e| e.into_inner());
    let home = home(dirs);
    std::fs::create_dir_all(&home)?;
    let target = home.join(format!("service-{COMET_VERSION}.exe")); // (not shown)
    if target.is_file() {
        return Ok(target);
    }
    let parcel = home.join(format!(".service-{}.zip", std::process::id())); // (not shown)
    let actual = http.download(url, &parcel, progress)?;
    let taken = (|| -> Result<()> {
        if !actual.eq_ignore_ascii_case(sha256) {
            return Err(crate::error::Error::DigestMismatch { expected: sha256.to_string(), actual: actual.clone() });
        }
        let unreadable = || crate::error::Error::Parse("The file that was fetched could not be read.".into());
        let mut zip = zip::ZipArchive::new(std::fs::File::open(&parcel)?).map_err(|_| unreadable())?;
        let mut service = zip.by_name(SERVICE).map_err(|_| unreadable())?;
        let part = home.join(format!(".service-{}.exe", std::process::id())); // (not shown)
        std::io::copy(&mut service, &mut std::fs::File::create(&part)?)?;
        std::fs::rename(&part, &target)?;
        Ok(())
    })();
    let _ = std::fs::remove_file(&parcel);
    taken.map(|()| target)
}

/// Has this Windows (a Proton prefix) Galaxy's service registered already? Read from
/// the registry Wine keeps as a file.
pub fn has_service(prefix: &Path) -> bool {
    std::fs::read_to_string(prefix.join("system.reg"))
        .is_ok_and(|registry| registry.contains("\\\\Services\\\\GalaxyCommunication]"))
}

/// Put the stand-in for Galaxy's service where Galaxy keeps it in this Windows (a
/// Proton prefix), and register it with Windows' own `sc`, run by `runner` as the
/// game's own launcher runs it: with the game's number, its run recipe and the Proton
/// chosen for it, so that no other Proton goes through its Windows. Once: a Windows
/// that has it registered is left as it is (its file put back if it went). Says
/// whether it was registered now.
///
/// Never in a game's way for long: what does not finish in a minute and a half is
/// stopped. Two at once in one Windows are fine: the second finds the first's.
///
/// \[Run for real on 2026-12-08 with umu-launcher 1.4.4 in a new prefix: registered
/// in about 40 seconds, most of it the prefix being made; `sc start` then left it
/// starting (it never says it is running, which is all a game waits for), and both
/// `sc` and Wine itself ended. That a game which needs it then finds Comet has not been
/// seen.\]
pub fn put_service(runner: &Path, prefix: &Path, service: &Path) -> Result<bool> {
    let redists = prefix.join("drive_c").join("ProgramData").join("GOG.com").join("Galaxy").join("redists"); // (not shown)
    std::fs::create_dir_all(&redists)?;
    if !redists.join(SERVICE).is_file() {
        std::fs::copy(service, redists.join(SERVICE))?;
    }
    if has_service(prefix) {
        return Ok(false);
    }
    let binpath = format!("binpath={SERVICE_AT}"); // (not shown)
    let args = ["create", "GalaxyCommunication", binpath.as_str()]; // (not shown)
    let said = prefix.parent().map(crate::winrun::kept_beside).unwrap_or_default();
    let began = std::time::Instant::now();
    let mut in_time = |_: u64, _: Option<u64>| began.elapsed() < std::time::Duration::from_secs(90);
    match crate::winrun::run_with(runner, prefix, Path::new("sc"), &args, &said, &mut in_time, &mut || false) {
        Ok(()) => Ok(true),
        // Another start of the same game registered it meanwhile.
        Err(_) if has_service(prefix) => Ok(false),
        Err(e) => Err(e),
    }
}

/// What Comet is given to stand in for Galaxy: the account's two keys and its
/// number, and the name the person goes by on GOG, which games may show.
/// (It cannot be printed, on purpose.)
pub struct Account {
    pub access: String,
    pub lasting: String,
    pub user: String,
    pub name: String,
}

/// What tells two keys apart without keeping either.
pub fn fingerprint(key: &str) -> Vec<u8> {
    use sha2::Digest;
    sha2::Sha256::digest(key.as_bytes()).to_vec()
}

/// The account's keys as Heroic keeps them, which is how Comet reads them.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn as_heroic_keeps(account: &Account) -> String {
    serde_json::json!({
        GALAXY_CLIENT: {
            "access_token": account.access,
            "refresh_token": account.lasting,
            "user_id": account.user,
            "expires_in": 3600,
        }
    })
    .to_string()
}

/// The name the person goes by on GOG, asked with a working key: what a game shows
/// as theirs. Only letters, digits and a few signs are taken.
pub fn name(http: &dyn Http, access: &str) -> Result<String> {
    let answer = http.get_signed(USER_DATA, &format!("Bearer {access}"))?;
    let said: serde_json::Value = serde_json::from_str(&answer)
        .map_err(|_| crate::error::Error::Parse("GOG's answer could not be read.".into()))?;
    said.get("username")
        .and_then(|name| name.as_str())
        .filter(|name| name_ok(name))
        .map(str::to_string)
        .ok_or_else(|| crate::error::Error::Parse("GOG's answer could not be read.".into()))
}

/// GOG's address for what it says of the signed-in account.
pub const USER_DATA: &str = "https://embed.gog.com/userData.json";

/// A name fit to be passed to Comet: one short word, as GOG's names are, that cannot
/// be taken for one of its options.
pub fn name_ok(name: &str) -> bool {
    (1..=64).contains(&name.len())
        && !name.starts_with('-')
        && name.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.'))
}

/// Comet, running for the games the store started. It is stopped when this is
/// dropped, and by the system when the store itself ends, however it ends: it never
/// outlives the store with the person's keys.
pub struct Running {
    ask: std::sync::mpsc::Sender<Ask>,
    alive: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

/// What the thread that watches Comet is asked to do: ask it to end, which it does
/// once it has sent what it holds, and end it outright if it is still there after
/// this long.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
struct Ask(std::time::Duration);

/// How long Comet is given to end once asked to stop now.
const ENDING: std::time::Duration = std::time::Duration::from_secs(3);

impl Running {
    /// Still there?
    pub fn alive(&self) -> bool {
        self.alive.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// The last game it was there for has ended: it is asked to end, and given up to
    /// `within` to send GOG what the games recorded first. Comet sends that only when
    /// it is asked to end (or after quiet moments while a game is still there, which
    /// a busy game may never leave it): ended outright, it sent a game's last
    /// achievements only when the game was next started. It does not end by itself
    /// when its games have gone, `--quit` notwithstanding: it waits on Galaxy's
    /// overlay, which nothing here starts. \[Read from Comet 0.4.1's source. Asked to end
    /// as a real game left, it ended within a second; sending an achievement then
    /// has not been watched.\]
    pub fn finish(&self, within: std::time::Duration) {
        let _ = self.ask.send(Ask(within));
    }

    /// Stop it now: it is asked to end, which it does once it has sent what it holds,
    /// and is ended outright if it has not within three seconds. Not waited for: the
    /// thread that watches it puts it away.
    pub fn stop(self) {
        let _ = self.ask.send(Ask(ENDING));
    }

    /// Stop it now, as [`Running::stop`] does, and wait until it has gone.
    pub fn stop_and_wait(self) {
        let alive = self.alive.clone();
        self.stop();
        let began = std::time::Instant::now();
        while alive.load(std::sync::atomic::Ordering::SeqCst) && began.elapsed() < ENDING * 2 {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }
}

/// Watch Comet until it has ended: by itself, or as asked through `asked` (the
/// `Running` that asks, dropped, asks for it to end now). Asked to end, it is
/// interrupted as Ctrl+C would, upon which it sends what it holds and ends; and it
/// is ended outright if it is still there when the time it was given is up.
#[cfg(target_os = "linux")]
fn watch(child: &mut std::process::Child, asked: std::sync::mpsc::Receiver<Ask>) {
    use std::sync::mpsc::RecvTimeoutError;
    use std::time::{Duration, Instant};
    let interrupt = |child: &std::process::Child| {
        if let Ok(pid) = libc::pid_t::try_from(child.id()) {
            // SAFETY: a signal to the program this thread started, which it has not
            // yet waited for, so the number is still its.
            unsafe { libc::kill(pid, libc::SIGINT) };
        }
    };
    let mut until: Option<Instant> = None;
    let mut asking = true;
    loop {
        let within = if asking {
            match asked.recv_timeout(Duration::from_millis(200)) {
                Ok(Ask(within)) => Some(within),
                Err(RecvTimeoutError::Disconnected) => {
                    asking = false;
                    Some(ENDING)
                }
                Err(RecvTimeoutError::Timeout) => None,
            }
        } else {
            std::thread::sleep(Duration::from_millis(200));
            None
        };
        if !matches!(child.try_wait(), Ok(None)) {
            return;
        }
        if let Some(within) = within {
            if until.is_none() {
                interrupt(child);
            }
            // Asked again, sooner: the sooner time holds.
            let by = Instant::now() + within;
            until = Some(until.map_or(by, |until| until.min(by)));
        }
        if until.is_some_and(|until| Instant::now() >= until) {
            let _ = child.kill();
            return;
        }
    }
}

/// Does something answer on Galaxy's port already: Galaxy itself, or a Comet that
/// another launcher started (perhaps for another GOG account)? \[Comet takes any
/// connection for a game's: one that another launcher started to end with its game
/// may then end 15 seconds after this, if its game has not yet spoken to it.\]
pub fn port_taken() -> bool {
    let galaxy = std::net::SocketAddr::from(([127, 0, 0, 1], 9977));
    std::net::TcpStream::connect_timeout(&galaxy, std::time::Duration::from_millis(300)).is_ok()
}

/// Start Comet, `program`, and hand it the account's keys through a pipe only this
/// user can open, in a folder of its own under `private` (the user's runtime folder,
/// which lives in memory). `data` is where Comet keeps what it keeps.
///
/// It is started from a thread of its own, which stays for as long as Comet runs, and
/// is told to end with that thread: so with the store, even where the store is killed
/// or crashes. It also ends by itself once every game that spoke to it has gone
/// (`--quit`). The name it is given shows in the list of running programs, as any
/// program's arguments do; the keys never do.
#[cfg(target_os = "linux")]
pub fn start(program: &Path, account: &Account, data: &Path, private: &Path) -> Result<Running> {
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};
    use std::sync::atomic::{AtomicBool, Ordering};
    if !name_ok(&account.name) || account.user.is_empty() || !account.user.bytes().all(|b| b.is_ascii_digit()) {
        return Err(Error::Unsupported("That is not a GOG account.".into()));
    }
    std::fs::create_dir_all(data)?;
    // A folder only this user can enter, named so that two never meet, and removed
    // whatever happens next.
    let mut unique = [0u8; 8];
    getrandom::fill(&mut unique).map_err(|e| Error::Unsupported(format!("No randomness to be had: {e}")))?;
    let unique: String = unique.iter().map(|b| format!("{b:02x}")).collect();
    struct Gone(PathBuf);
    impl Drop for Gone {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let folder = Gone(private.join(format!("bilby-comet-{unique}"))); // (not shown)
    let keys_in = folder.0.join("heroic").join("gog_store"); // (not shown)
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&keys_in)?;
    let pipe = keys_in.join("auth.json"); // (not shown)
    let c_path = std::ffi::CString::new(pipe.as_os_str().as_encoded_bytes())
        .map_err(|_| Error::Unsupported("That folder cannot be used.".into()))?;
    // SAFETY: a plain call with a path that ends in a nul, as `mkfifo` wants.
    if unsafe { libc::mkfifo(c_path.as_ptr(), 0o600) } != 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    let mut command = Command::new(program);
    // What an AppImage says about the store is not Comet's (the leave to come to the
    // front is not either: that is the game's).
    for name in crate::install::APPIMAGE_SAYS {
        command.env_remove(name);
    }
    command
        .args(["--from-heroic", "--username", &account.name, "--quit"]) // (not shown)
        // Comet looks for Heroic's file in this folder (the name is its own); and keeps
        // everything else in the store's folder, not the person's own.
        .env("XDG_CONFIG_PATH", &folder.0) // (not shown)
        .env("XDG_DATA_HOME", data) // (not shown)
        .env("XDG_CONFIG_HOME", data.join("config")) // (not shown)
        .env("XDG_CACHE_HOME", data.join("cache")) // (not shown)
        .env("COMET_LOG", "off") // (not shown)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let store = std::process::id() as libc::pid_t;
    // SAFETY: only calls that are safe between fork and exec.
    unsafe {
        command.pre_exec(move || {
            // Ended by the system when the thread that started it ends.
            if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM) != 0 {
                return Err(std::io::Error::last_os_error());
            }
            // The store ended already, before that was asked.
            // (An error made without allocating: nothing else is safe here.)
            if libc::getppid() != store {
                return Err(std::io::Error::from_raw_os_error(libc::ESRCH));
            }
            Ok(())
        });
    }
    // The thread starts Comet, watches it and stops it when told, or when the
    // `Running` that would tell it is dropped.
    let alive = std::sync::Arc::new(AtomicBool::new(true));
    let (ask, asked) = std::sync::mpsc::channel::<Ask>();
    let (started, spawned) = std::sync::mpsc::channel::<std::io::Result<()>>();
    let watching = alive.clone();
    std::thread::spawn(move || {
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(e) => {
                watching.store(false, Ordering::SeqCst);
                let _ = started.send(Err(e));
                return;
            }
        };
        let _ = started.send(Ok(()));
        watch(&mut child, asked);
        let _ = child.wait();
        watching.store(false, Ordering::SeqCst);
    });
    spawned.recv().map_err(|_| Error::Unsupported("Comet did not start.".into()))??;
    let running = Running { ask, alive };
    // The pipe can be written once Comet has opened it to read: until then, an
    // attempt is refused at once. Ten seconds, or until Comet has ended.
    let began = std::time::Instant::now();
    let opened = loop {
        match std::fs::OpenOptions::new().write(true).custom_flags(libc::O_NONBLOCK).open(&pipe) {
            Ok(file) => break Some(file),
            Err(e) if e.raw_os_error() == Some(libc::ENXIO) => {}
            Err(_) => break None,
        }
        if !running.alive() || began.elapsed() > std::time::Duration::from_secs(10) {
            break None;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    };
    let handed = opened.is_some_and(|file| {
        use std::io::Write;
        use std::os::fd::AsRawFd;
        // Written whole, waiting as a pipe does, then closed: Comet reads to the end.
        // SAFETY: the file is open; only its flags are changed.
        unsafe { libc::fcntl(file.as_raw_fd(), libc::F_SETFL, 0) };
        let mut file = file;
        file.write_all(as_heroic_keeps(account).as_bytes()).is_ok()
    });
    if !handed {
        // Stopped before the folder goes, so that Comet, not finding the file, does
        // not go looking for one Heroic keeps for the person.
        running.stop_and_wait();
        return Err(Error::Unsupported("Comet did not start.".into()));
    }
    drop(folder);
    Ok(running)
}

#[cfg(test)]
mod tests;
