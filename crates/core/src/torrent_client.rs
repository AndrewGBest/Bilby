//! Crumpet Store's own torrent client, so that torrents need no other program.
//!
//! The work is the `librqbit` library's; this is the small part that fits it to
//! the store: one session for as long as the app runs, started the first time it
//! is needed, which puts files in the person's downloads folder and remembers
//! what it was fetching, so that a download goes on where it stopped the next
//! time the app is opened.
//!
//! A torrent is shared with others while it is being fetched, as every client
//! does. Once all of it is here it stops, unless the person asked to keep sharing.
//!
//! [Run on Linux: one session fetching from another on the same computer (the
//! test below), and Debian's own torrent from the internet. Not run on Windows or
//! macOS, and not built for Android.]

use crate::error::{Error, Result};
use crate::torrent::{Client, Progress};
use librqbit::api::TorrentIdOrHash;
use librqbit::dht::Id20;
use librqbit::{AddTorrent, AddTorrentOptions, Session, SessionOptions, SessionPersistenceConfig};
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub struct Own {
    /// Where the files go.
    folder: PathBuf,
    /// Where the session keeps what it was doing.
    notes: PathBuf,
    share: Arc<AtomicBool>,
    /// What was asked for since the app started, by what the store knows each
    /// by: the torrent's own hash once its description has arrived, `None` until.
    asked: Arc<Mutex<std::collections::HashMap<String, Option<Id20>>>>,
    /// The torrents all of which arrived, by hash: kept beside the session's notes,
    /// because one that was stopped from sharing is not looked over again when the
    /// client starts, and would read as not begun.
    arrived: Arc<Mutex<std::collections::HashSet<String>>>,
    /// Peers to try first, besides those the torrent's trackers name (a test's).
    first_peers: Vec<std::net::SocketAddr>,
    /// Find peers only among `first_peers`: no trackers, no DHT (a test's).
    alone: bool,
    running: Mutex<Option<Running>>,
}

struct Running {
    runtime: tokio::runtime::Runtime,
    session: Arc<Session>,
}

impl Own {
    /// A client that puts files in `folder` and keeps its notes in `notes`.
    /// Nothing is started, and nothing is sent, until a torrent is added (or
    /// `resume` finds one that was not finished).
    pub fn new(folder: &Path, notes: &Path) -> Own {
        Own {
            folder: folder.to_path_buf(),
            notes: notes.to_path_buf(),
            share: Arc::new(AtomicBool::new(false)),
            asked: Arc::new(Mutex::new(pages_kept(notes))),
            arrived: Arc::new(Mutex::new(arrived_kept(notes))),
            first_peers: Vec::new(),
            alone: false,
            running: Mutex::new(None),
        }
    }

    /// Go on with what was being fetched when the app was last closed. Does
    /// nothing, and starts nothing, where there was none.
    pub fn resume(&self) {
        let was_fetching = std::fs::read_to_string(self.notes.join("session.json")) // (not shown)
            .map(|notes| notes.contains("info_hash")) // (not shown)
            .unwrap_or(false);
        if was_fetching {
            let _ = self.with(|_, _| ());
        }
    }

    /// Where this client listens for other clients (a test's).
    pub fn listens_at(&self) -> Option<u16> {
        self.with(|_, session| session.listen_addr().map(|at| at.port())).ok().flatten()
    }

    /// Make a torrent of a file or folder and offer it to others: its magnet link.
    /// [Only a test uses this: the store makes no torrents.]
    pub fn offer(&self, what: &Path) -> Result<String> {
        self.with(|runtime, session| {
            let (made, _) = runtime
                .block_on(session.create_and_serve_torrent(what, Default::default()))
                .map_err(|e| Error::Unsupported(format!("{e:#}")))?;
            Ok(made.as_magnet().to_string())
        })?
    }

    /// Do something with the session, starting it first if this is the first time.
    fn with<T>(&self, work: impl FnOnce(&tokio::runtime::Runtime, &Arc<Session>) -> T) -> Result<T> {
        let mut running = self.running.lock().unwrap_or_else(|e| e.into_inner());
        if running.is_none() {
            *running = Some(self.start()?);
        }
        let running = running.as_ref().expect("just started");
        Ok(work(&running.runtime, &running.session))
    }

    fn start(&self) -> Result<Running> {
        std::fs::create_dir_all(&self.folder)?;
        std::fs::create_dir_all(&self.notes)?;
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("torrents") // (not shown)
            .enable_all()
            .build()
            .map_err(|e| Error::Unsupported(format!("Crumpet Store's torrent client could not start. ({e:#})")))?;
        let options = SessionOptions {
            // Its notes stay in Crumpet Store's own folder, not one of the library's choosing.
            persistence: Some(SessionPersistenceConfig::Json { folder: Some(self.notes.clone()) }),
            fastresume: true,
            dht: (!self.alone).then(|| librqbit::SessionOptions::default().dht).flatten().map(|mut dht| {
                dht.persistence = Some(librqbit::dht::DhtPersistenceConfig {
                    dump_interval: None,
                    config_filename: Some(self.notes.join("dht.json")),
                });
                dht
            }),
            // Others are reached out to and never let in: listening for them would
            // have the system's firewall ask the person about Crumpet Store, and fetching
            // does not need it. [A test's giver listens, to be fetched from.]
            listen: self.alone.then(|| librqbit::ListenerOptions {
                listen_addr: (std::net::Ipv4Addr::LOCALHOST, 0).into(),
                ..Default::default()
            }),
            disable_trackers: self.alone,
            // Never said to the local network which torrents this device has.
            disable_local_service_discovery: true,
            client_name_and_version: Some(format!("Crumpet Store {}", env!("CARGO_PKG_VERSION"))), // (not shown)
            ..Default::default()
        };
        let session = runtime
            .block_on(Session::new_with_opts(self.folder.clone(), options))
            .map_err(|e| Error::Unsupported(format!("Crumpet Store's torrent client could not start. ({e:#})")))?;
        // Once all of a torrent is here it is no longer shared, unless the person
        // asked for that: looked at every few seconds, for as long as the app runs.
        let (watched, share) = (session.clone(), self.share.clone());
        let (arrived, notes) = (self.arrived.clone(), self.notes.clone());
        runtime.spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(3)).await;
                if share.load(Ordering::SeqCst) {
                    continue;
                }
                let done: Vec<_> = watched.with_torrents(|all| {
                    all.filter(|(_, torrent)| torrent.stats().finished && !torrent.is_paused())
                        .map(|(_, torrent)| torrent.clone())
                        .collect()
                });
                for torrent in done {
                    {
                        let mut arrived = arrived.lock().unwrap_or_else(|e| e.into_inner());
                        if arrived.insert(torrent.info_hash().as_string()) {
                            keep_arrived(&notes, &arrived);
                        }
                    }
                    let _ = watched.pause(&torrent).await;
                }
            }
        });
        Ok(Running { runtime, session })
    }
}

impl Own {
    /// The torrent's own hash, for what the store knows it by: the same for a
    /// magnet link, and learnt once it was added for the address of a file.
    fn id(&self, key: &str) -> Option<Id20> {
        match self.asked.lock().unwrap_or_else(|e| e.into_inner()).get(key) {
            Some(known) => *known,
            // A torrent's own page is known by its hash (`torrent:<hash>`).
            None => Id20::from_str(key.strip_prefix("torrent:").unwrap_or(key)).ok(), // (not shown)
        }
    }
}

impl Client for Own {
    fn add(&self, key: &str, link: &str) -> Result<()> {
        let link = link.trim();
        let remote = ["magnet:", "http://", "https://"].iter().any(|start| link.starts_with(start)); // (not shown)
        let first_peers = (!self.first_peers.is_empty()).then(|| self.first_peers.clone());
        // A file on this computer is read now, so that one that cannot be says so.
        let file = match remote {
            true => None,
            false => Some(
                std::fs::read(link.trim_start_matches("file://")) // (not shown)
                    .map_err(|e| Error::Unsupported(format!("That torrent file could not be read. ({e})")))?,
            ),
        };
        let (key, link, asked) = (key.to_string(), link.to_string(), self.asked.clone());
        let notes = self.notes.clone();
        self.with(|runtime, session| {
            asked.lock().unwrap_or_else(|e| e.into_inner()).entry(key.clone()).or_insert(None);
            // Each torrent in a folder of its own in the downloads folder, named for
            // what it is (`torrent-<hash>`, `github-<owner>-<repo>`): what it brings
            // can never take the place of a file the person keeps there. Within that
            // folder, over what is there already: a download that was begun goes on.
            let own: String = key
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '_' { c } else { '-' })
                .take(80)
                .collect();
            let options = AddTorrentOptions {
                overwrite: true,
                sub_folder: Some(own.trim_start_matches(['.', '-']).to_string()),
                initial_peers: first_peers,
                ..Default::default()
            };
            // Without waiting for the torrent's description to arrive from others,
            // which can take a while: `progress` says how it is going.
            let session = session.clone();
            runtime.spawn(async move {
                let torrent = match file {
                    Some(bytes) => AddTorrent::from_bytes(bytes),
                    None => AddTorrent::from_url(link),
                };
                match session.add_torrent(torrent, Some(options)).await {
                    Ok(added) => {
                        if let Some(handle) = added.into_handle() {
                            let mut asked = asked.lock().unwrap_or_else(|e| e.into_inner());
                            asked.insert(key, Some(handle.info_hash()));
                            keep_pages(&notes, &asked);
                        }
                    }
                    Err(e) => {
                        asked.lock().unwrap_or_else(|e| e.into_inner()).remove(&key);
                        tracing_note(&format!("{e:#}"));
                    }
                }
            });
        })
    }

    fn progress(&self, key: &str) -> Option<Progress> {
        let waiting = Progress { waiting: true, ..Progress::default() };
        let asked = self.asked.lock().unwrap_or_else(|e| e.into_inner()).contains_key(key);
        // Asking must not start the client: before anything was added, nothing is here.
        let running = self.running.lock().unwrap_or_else(|e| e.into_inner());
        let found = self.id(key).and_then(|id| running.as_ref()?.session.get(TorrentIdOrHash::Hash(id)));
        match found {
            Some(torrent) => Some(progress_of(&torrent, &self.arrived.lock().unwrap_or_else(|e| e.into_inner()))),
            // Asked for, and its description has yet to arrive from others.
            None => asked.then_some(waiting),
        }
    }

    fn all(&self) -> Vec<(String, Progress)> {
        let asked = self.asked.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let arrived = self.arrived.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let running = self.running.lock().unwrap_or_else(|e| e.into_inner());
        let Some(running) = running.as_ref() else { return Vec::new() };
        let mut all: Vec<(String, Progress)> = running.session.with_torrents(|torrents| {
            torrents
                .map(|(_, torrent)| {
                    // By what the store asked for it as, where that was not its own hash.
                    let own = torrent.info_hash();
                    let key = asked.iter().find(|(_, id)| **id == Some(own)).map(|(key, _)| key.clone());
                    (key.unwrap_or_else(|| format!("torrent:{}", own.as_string())), progress_of(torrent, &arrived))
                    // (not shown)
                })
                .collect()
        });
        // And what was asked for and has yet to be found.
        for (key, id) in &asked {
            if id.is_none() {
                all.push((key.clone(), Progress { waiting: true, ..Progress::default() }));
            }
        }
        all.sort_by(|a, b| a.1.name.to_lowercase().cmp(&b.1.name.to_lowercase()).then(a.0.cmp(&b.0)));
        all
    }

    fn forget(&self, key: &str) {
        let id = self.id(key);
        if let Some(id) = &id {
            let mut arrived = self.arrived.lock().unwrap_or_else(|e| e.into_inner());
            if arrived.remove(&id.as_string()) {
                keep_arrived(&self.notes, &arrived);
            }
        }
        {
            let mut asked = self.asked.lock().unwrap_or_else(|e| e.into_inner());
            asked.remove(key);
            keep_pages(&self.notes, &asked);
        }
        let running = self.running.lock().unwrap_or_else(|e| e.into_inner());
        if let (Some(id), Some(running)) = (id, running.as_ref()) {
            let _ = running.runtime.block_on(running.session.delete(TorrentIdOrHash::Hash(id), false));
        }
    }

    fn share_when_done(&self, share: bool) {
        self.share.store(share, Ordering::SeqCst);
        // What had stopped is shared again, where the person now asks for that.
        let running = self.running.lock().unwrap_or_else(|e| e.into_inner());
        if let (true, Some(running)) = (share, running.as_ref()) {
            let stopped: Vec<_> = running.session.with_torrents(|all| {
                all.filter(|(_, torrent)| torrent.stats().finished && torrent.is_paused())
                    .map(|(_, torrent)| torrent.clone())
                    .collect()
            });
            for torrent in stopped {
                let _ = running.runtime.block_on(running.session.unpause(&torrent));
            }
        }
    }
}

const ARRIVED: &str = "arrived.json"; // (not shown)

fn arrived_kept(notes: &Path) -> std::collections::HashSet<String> {
    std::fs::read_to_string(notes.join(ARRIVED))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn keep_arrived(notes: &Path, arrived: &std::collections::HashSet<String>) {
    if let Ok(text) = serde_json::to_string(arrived) {
        let _ = std::fs::create_dir_all(notes);
        let _ = std::fs::write(notes.join(ARRIVED), text);
    }
}

/// Which page each torrent was started from, kept beside the session's own notes
/// so that the list of downloads still leads to the right page after a restart.
const PAGES: &str = "pages.json"; // (not shown)

fn pages_kept(notes: &Path) -> std::collections::HashMap<String, Option<Id20>> {
    let kept: std::collections::HashMap<String, String> = std::fs::read_to_string(notes.join(PAGES))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    kept.into_iter().filter_map(|(page, hash)| Some((page, Some(Id20::from_str(&hash).ok()?)))).collect()
}

fn keep_pages(notes: &Path, asked: &std::collections::HashMap<String, Option<Id20>>) {
    let known: std::collections::HashMap<&String, String> =
        asked.iter().filter_map(|(page, hash)| Some((page, hash.as_ref()?.as_string()))).collect();
    if let Ok(text) = serde_json::to_string(&known) {
        let _ = std::fs::create_dir_all(notes);
        let _ = std::fs::write(notes.join(PAGES), text);
    }
}

/// How far one torrent is, with its figures and its files.
fn progress_of(torrent: &librqbit::ManagedTorrent, arrived: &std::collections::HashSet<String>) -> Progress {
    let stats = torrent.stats();
    let name = torrent.name().unwrap_or_default();
    let folder = torrent.output_folder().to_path_buf();
    // One file sits in the folder under its own name; several have the folder.
    let single = folder.join(&name);
    let path = if !name.is_empty() && single.is_file() { single } else { folder };
    // Started afresh, it first looks over what is already there.
    let checking = stats.state.to_string() == "initializing"; // (not shown)
    let speed = stats.live.as_ref().map(|live| live.download_speed.as_bytes()).unwrap_or(0);
    let rest = stats.total_bytes.saturating_sub(stats.progress_bytes);
    let files = torrent
        .with_metadata(|known| {
            let files = known.file_infos.iter().take(2000);
            files.map(|file| (file.relative_filename.to_string_lossy().into_owned(), file.len)).collect()
        })
        .unwrap_or_default();
    let hash = torrent.info_hash().as_string();
    // All of it arrived before, it was stopped from sharing, and it is still there.
    if !stats.finished && torrent.is_paused() && arrived.contains(&hash) && path.exists() {
        return Progress {
            done: 1.0,
            finished: true,
            path: path.to_string_lossy().into_owned(),
            name,
            files,
            hash,
            ..Progress::default()
        };
    }
    Progress {
        size: stats.total_bytes,
        speed,
        left: (speed > 0 && rest > 0 && !stats.finished).then(|| rest / speed),
        people: stats.live.as_ref().map(|live| live.snapshot.peer_stats.live),
        uploaded: stats.uploaded_bytes,
        done: match stats.total_bytes {
            0 => 0.0,
            total => (stats.progress_bytes as f64 / total as f64).clamp(0.0, 1.0) as f32,
        },
        finished: stats.finished,
        path: path.to_string_lossy().into_owned(),
        trouble: stats.error.is_some(),
        checking,
        waiting: !checking && (stats.total_bytes == 0 || (stats.progress_bytes == 0 && stats.live.is_none())),
        name,
        files,
        hash,
    }
}

/// A torrent that could not be added says why where a developer can read it: the
/// page says only that nothing is arriving.
fn tracing_note(why: &str) {
    if std::env::var_os("BILBY_DEBUG").is_some() {
        // (not shown)
        eprintln!("torrent: {why}"); // (not shown)
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    /// One client offers a file and another, told only where the first is, fetches
    /// all of it: a whole download, with nothing from outside this computer.
    #[test]
    fn a_torrent_is_fetched_from_another_client_and_then_no_longer_shared() {
        let root = std::env::temp_dir().join(format!("bilby-torrent-client-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let offered = root.join("offered");
        std::fs::create_dir_all(&offered).unwrap();
        let contents: Vec<u8> = (0..3_000_000u32).map(|n| (n % 251) as u8).collect();
        std::fs::write(offered.join("harbor.img"), &contents).unwrap();

        let mut giver = Own::new(&offered, &root.join("giver-notes"));
        giver.alone = true;
        giver.share_when_done(true);
        let magnet = giver.offer(&offered.join("harbor.img")).unwrap();
        let hash = crate::torrent::from_magnet(&magnet).unwrap().hash;
        let port = giver.listens_at().expect("it listens");

        let mut taker = Own::new(&root.join("fetched"), &root.join("taker-notes"));
        taker.alone = true;
        taker.first_peers = vec![(std::net::Ipv4Addr::LOCALHOST, port).into()];
        assert_eq!(taker.progress(&hash), None, "nothing is here before it is added");
        taker.add(&hash, &magnet).unwrap();
        let mut last = None;
        for _ in 0..300 {
            last = taker.progress(&hash);
            if last.as_ref().is_some_and(|progress| progress.finished) {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let progress = last.expect("the torrent is known");
        assert!(progress.finished && progress.done == 1.0 && !progress.trouble && !progress.waiting, "{progress:?}");
        assert_eq!(progress.name, "harbor.img");
        assert_eq!(progress.files, [("harbor.img".to_string(), 3_000_000)]);
        assert_eq!(
            taker.all().iter().map(|(key, p)| (key.as_str(), p.finished)).collect::<Vec<_>>(),
            [(hash.as_str(), true)]
        );
        assert_eq!(std::fs::read(&progress.path).unwrap(), contents, "{}", progress.path);
        // In a folder of its own, never straight in the downloads folder.
        assert_eq!(std::path::Path::new(&progress.path).parent(), Some(root.join("fetched").join(&hash).as_path()));
        // All here, it is soon no longer shared: that is how the store is set.
        let stopped = || {
            taker
                .with(|_, session| session.with_torrents(|all| all.filter(|(_, t)| !t.is_paused()).count() == 0))
                .unwrap()
        };
        for _ in 0..80 {
            if stopped() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        assert!(stopped());
        // Started from an app's page, it is known by that page, also to a client
        // started afresh on the same notes.
        taker.forget(&hash);
        taker.add("recipe:harbor", &magnet).unwrap();
        for _ in 0..100 {
            if taker.progress("recipe:harbor").is_some_and(|progress| progress.finished) {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        assert!(taker.progress("recipe:harbor").is_some_and(|progress| progress.finished));
        assert_eq!(taker.all()[0].0, "recipe:harbor");
        // Stopped from sharing, it is noted as arrived, so that a client started
        // afresh on the same notes still says it is all here.
        for _ in 0..80 {
            if arrived_kept(&root.join("taker-notes")).len() == 1 {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        drop(taker);
        let again = Own::new(&root.join("fetched"), &root.join("taker-notes"));
        assert!(again.id("recipe:harbor").is_some(), "the page it came from is remembered");
        again.resume();
        let mut after = None;
        for _ in 0..100 {
            after = again.progress("recipe:harbor");
            if after.as_ref().is_some_and(|progress| progress.finished) {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        assert!(after.is_some_and(|progress| progress.finished && !progress.waiting), "still all here after a restart");
        let taker = again;
        let hash = "recipe:harbor".to_string();
        // Let go, it is no longer known, and what arrived stays.
        taker.forget(&hash);
        assert_eq!(taker.progress(&hash), None);
        assert!(std::path::Path::new(&progress.path).is_file());
        let _ = std::fs::remove_dir_all(&root);
    }
}
