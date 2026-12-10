//! Searching for torrents with the search plugins made for qBittorrent.
//!
//! A plugin is one Python file, written by somebody else for one site: given search
//! words, it prints what the site has. The store carries none and names none. The
//! person adds the ones they want; the store runs each the way qBittorrent does
//! (see the files in `data/qbt`, which stand in for the modules qBittorrent gives a
//! plugin) and reads what it prints, one result to a line:
//!
//! ```text
//! link|name|size|seeds|leech|engine_url|desc_link|pub_date
//! ```
//!
//! A plugin is a program, and runs as the person. Where the system can shut a
//! program in (Linux, with bubblewrap) it is given the network and nothing of the
//! person's: not their files, and no way to write anywhere but a place that is
//! thrown away. Python must be on the device; where it is not, nothing is found.
//!
//! [The plugin interface is from qBittorrent's own description of it. Run for real
//! on Linux with a plugin written for the test. A plugin that fetches torrent files
//! in a way of its own (`download_torrent`) is not asked to.]

use crate::error::{Error, Result};
use crate::torrent::{self, Torrent};
use sha1::{Digest, Sha1};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const NOVAPRINTER: &str = include_str!("../data/qbt/novaprinter.py");
const HELPERS: &str = include_str!("../data/qbt/helpers.py");
const RUNNER: &str = include_str!("../data/qbt/run.py");
/// Names a plugin may not take: the stand-ins beside it, and Python's own.
const TAKEN: [&str; 6] = ["helpers", "novaprinter", "run", "socks", "nova2", "nova2dl"]; // (not shown)
/// How long one plugin may take over one search.
const PATIENCE: Duration = Duration::from_secs(25);
/// The most results kept from one plugin.
const MOST: usize = 60;

/// A plugin's file name without its ending: small letters, digits and `_`, as
/// qBittorrent asks, since it is also the name of the Python class inside.
pub fn valid_name(stem: &str) -> bool {
    let plain = !stem.is_empty()
        && stem.len() <= 60
        && stem.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        && !stem.starts_with(|c: char| c.is_ascii_digit());
    plain && !TAKEN.contains(&stem)
}

/// The plugins in `folder`, by name.
pub fn plugins(folder: &Path) -> Vec<String> {
    let mut found: Vec<String> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter_map(|file| file.strip_suffix(".py").map(str::to_string)) // (not shown)
        .filter(|stem| valid_name(stem))
        .collect();
    found.sort();
    found
}

/// Whether a file the person chose is a plugin, and the name it goes by. `file` is
/// what it was called where it came from. It must look like one: a Python class of
/// its own name with a `search` in it.
pub fn check(file: &str, text: &str) -> Result<String> {
    let file = file.rsplit(['/', '\\']).next().unwrap_or(file).split(['?', '#']).next().unwrap_or(file);
    let stem = file.strip_suffix(".py").unwrap_or(file).to_ascii_lowercase(); // (not shown)
    let not_one = |why: &str| Error::Unsupported(why.to_string());
    if !valid_name(&stem) {
        return Err(not_one("That is not a search plugin. Its file name must be small letters, digits and _ only."));
    }
    if text.len() > 1024 * 1024 {
        return Err(not_one("That is not a search plugin. It is far larger than any plugin is."));
    }
    let its_class = format!("class {stem}"); // (not shown)
    let searches = text.contains("def search"); // (not shown)
    if !text.contains(&its_class) || !searches {
        return Err(not_one("That is not a search plugin. It has no class of its own name with a search in it."));
    }
    Ok(stem)
}

/// Keep a plugin the person chose, once they have seen where it is from (see [`check`]).
pub fn add(folder: &Path, file: &str, text: &str) -> Result<String> {
    let stem = check(file, text)?;
    std::fs::create_dir_all(folder)?;
    std::fs::write(folder.join(format!("{stem}.py")), text)?;
    Ok(stem)
}

/// The SHA-256 of a plugin's text, for the person to compare with what its maker
/// publishes before it is added.
pub fn fingerprint(text: &str) -> String {
    use sha2::Digest as _;
    crate::http::hex(&sha2::Sha256::digest(text.as_bytes()))
}

pub fn remove(folder: &Path, stem: &str) {
    if valid_name(stem) {
        let _ = std::fs::remove_file(folder.join(format!("{stem}.py")));
    }
}

/// One result, as a plugin printed it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Found {
    /// A magnet link, or the address of a `.torrent` file.
    pub link: String,
    pub name: String,
    pub size: Option<u64>,
    pub seeds: Option<u64>,
    pub leech: Option<u64>,
    /// The site's own page about it.
    pub page: String,
    /// When it was published, in seconds since 1970.
    pub published: Option<i64>,
}

/// One line a plugin printed. Lines that are not a result (a plugin talking to
/// itself) are passed over.
pub fn result(line: &str) -> Option<Found> {
    let fields: Vec<&str> = line.trim().split('|').collect();
    if fields.len() < 6 {
        return None;
    }
    let number = |text: &str| text.trim().parse::<i64>().ok().filter(|n| *n >= 0).map(|n| n as u64);
    let link = fields[0].trim().to_string();
    let address = |text: &str| text.starts_with("https://") || text.starts_with("http://");
    let name: String = fields[1].chars().filter(|c| !c.is_control()).take(200).collect();
    if name.trim().is_empty() || !(link.starts_with("magnet:?") || address(&link)) || link.len() > 4000 {
        return None;
    }
    let page = fields.get(6).map(|p| p.trim()).filter(|p| address(p) && p.len() <= 1000).unwrap_or("");
    Some(Found {
        link,
        name: name.trim().to_string(),
        size: number(fields[2]),
        seeds: number(fields[3]),
        leech: number(fields[4]),
        page: page.to_string(),
        published: fields.get(7).and_then(|d| d.trim().parse().ok()).filter(|d| *d > 0),
    })
}

/// The torrent a result stands for. One given as a magnet link is known by its own
/// hash. One given as the address of a `.torrent` file is not known yet: it goes by
/// a hash of that address until the file has been read (see `Torrent::file`).
pub fn torrent_of(found: &Found, site: &str) -> Option<Torrent> {
    let mut torrent = match torrent::from_magnet(&found.link) {
        Some(torrent) => torrent,
        None => Torrent {
            hash: Sha1::digest(found.link.as_bytes()).iter().map(|b| format!("{b:02x}")).collect(),
            file: found.link.clone(),
            ..Torrent::default()
        },
    };
    torrent.name = found.name.clone();
    torrent.size = found.size.unwrap_or(torrent.size);
    torrent.seeds = found.seeds;
    torrent.leech = found.leech;
    torrent.published = found.published.filter(|at| *at > 0);
    torrent.site = site.chars().filter(|c| !c.is_control()).take(80).collect();
    torrent.page = found.page.clone();
    Some(torrent)
}

/// Write the stand-in modules where Python will find them.
fn helpers_in(folder: &Path) -> Result<PathBuf> {
    std::fs::create_dir_all(folder)?;
    for (name, text) in [("novaprinter.py", NOVAPRINTER), ("helpers.py", HELPERS), ("run.py", RUNNER)] {
        // (not shown)
        let path = folder.join(name);
        if std::fs::read_to_string(&path).ok().as_deref() != Some(text) {
            std::fs::write(&path, text)?;
        }
    }
    Ok(folder.join("run.py")) // (not shown)
}

fn on_path(program: &str) -> Option<PathBuf> {
    let folders = std::env::var_os("PATH")?;
    std::env::split_paths(&folders).map(|folder| folder.join(program)).find(|path| path.is_file())
}

/// Python, where the device has it.
pub fn python() -> Option<PathBuf> {
    on_path("python3")
        .or_else(|| on_path("python"))
        .or_else(|| on_path("python3.exe"))
        .or_else(|| on_path("python.exe")) // (not shown)
}

/// Can programs be shut in on this system? Asked once: bubblewrap is tried on
/// something harmless, since having it is not the same as being allowed to use it.
#[cfg(target_os = "linux")]
fn shut_in() -> Option<PathBuf> {
    static WORKS: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    WORKS
        .get_or_init(|| {
            let bwrap = on_path("bwrap")?; // (not shown)
            let tried = std::process::Command::new(&bwrap)
                .args(["--ro-bind", "/", "/", "--unshare-all", "--share-net", "true"]) // (not shown)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
            tried.is_ok_and(|status| status.success()).then_some(bwrap)
        })
        .clone()
}

/// Whether plugins run shut in on this device. Where they do not (Windows, macOS, or
/// Linux without bubblewrap) a plugin runs as the person, with all they can reach,
/// and the person is told so before adding one.
pub fn shut_in_here() -> bool {
    #[cfg(target_os = "linux")]
    return shut_in().is_some();
    #[cfg(not(target_os = "linux"))]
    false
}

/// What a plugin is given of Crumpet Store's surroundings: enough to find Python, read text
/// and go through the person's proxy. Nothing else, so that nothing it is handed
/// leads it to the desktop session (its message bus, above all) or to secrets.
#[cfg(target_os = "linux")]
const KEPT_VARIABLES: [&str; 12] = [
    "PATH",
    "LANG",
    "LC_ALL",
    "LC_CTYPE",
    "TZ",
    "SSL_CERT_FILE",
    "SSL_CERT_DIR",
    "http_proxy",
    "https_proxy",
    "no_proxy",
    "HTTP_PROXY",
    "HTTPS_PROXY",
]; // (not shown)

/// The command that runs a plugin: Python on the runner, shut in where that can be done.
fn command(python: &Path, runner: &Path, folder: &Path, stem: &str, words: &[&str]) -> std::process::Command {
    #[cfg(target_os = "linux")]
    if let Some(bwrap) = shut_in() {
        let mut command = std::process::Command::new(bwrap);
        // The system to read, an empty place for anything it writes, the network,
        // and of the person's own files only the plugins and the runner.
        command.args(["--ro-bind", "/", "/", "--dev", "/dev", "--proc", "/proc", "--tmpfs", "/tmp"]); // (not shown)
                                                                                                      // `/run` holds the session's sockets: its message bus (through which a
                                                                                                      // plugin was shown to start a program outside), the sound server and the
                                                                                                      // display. Only what finding names on the network needs is put back.
        command.args(["--tmpfs", "/run"]); // (not shown)
        for kept in run_kept() {
            command.arg("--ro-bind").arg(&kept).arg(&kept); // (not shown)
        }
        // Other people's homes and the disks mounted on the system.
        for hidden in ["/home", "/var/home", "/mnt", "/media", "/srv"] {
            // A link (as `/home` is on Silverblue) cannot be covered; what it leads to is.
            if std::fs::symlink_metadata(hidden).is_ok_and(|meta| meta.is_dir()) {
                command.arg("--tmpfs").arg(hidden); // (not shown)
            }
        }
        if let Some(home) = std::env::var_os("HOME") {
            command.arg("--tmpfs").arg(home); // (not shown)
        }
        for kept in [runner.parent().unwrap_or(runner), folder] {
            command.arg("--ro-bind").arg(kept).arg(kept); // (not shown)
        }
        command.args(["--unshare-all", "--share-net", "--die-with-parent", "--new-session", "--clearenv"]); // (not shown)
        for name in KEPT_VARIABLES {
            if let Some(value) = std::env::var_os(name) {
                command.arg("--setenv").arg(name).arg(value); // (not shown)
            }
        }
        command.args(["--setenv", "HOME", "/tmp"]); // (not shown)
        command.arg(python).arg("-I").arg(runner).arg(folder).arg(stem).args(words); // (not shown)
        return command;
    }
    let mut command = std::process::Command::new(python);
    command.arg("-I").arg(runner).arg(folder).arg(stem).args(words); // (not shown)
    command
}

/// What under `/run` a shut-in plugin still needs: where systemd-resolved or
/// NetworkManager keep the name servers that `/etc/resolv.conf` leads to, and on
/// NixOS the system's programs themselves.
#[cfg(target_os = "linux")]
fn run_kept() -> Vec<PathBuf> {
    let mut kept: Vec<PathBuf> = ["/run/systemd/resolve", "/run/current-system", "/run/wrappers"] // (not shown)
        .into_iter()
        .map(PathBuf::from)
        .collect();
    if let Ok(real) = std::fs::canonicalize("/etc/resolv.conf") {
        if let Some(folder) = real.parent().filter(|folder| folder.starts_with("/run")) {
            kept.push(folder.to_path_buf());
        }
    }
    kept.sort();
    kept.dedup();
    kept.retain(|path| path.exists());
    kept
}

/// Ask one plugin. Answers with the name the plugin gives its site, and what it
/// found. A plugin that takes too long is stopped, and what it had found so far kept.
pub fn search(folder: &Path, helpers: &Path, stem: &str, query: &str) -> Result<(String, Vec<Found>)> {
    use std::io::{BufRead, BufReader};
    use std::process::Stdio;
    if !valid_name(stem) {
        return Err(Error::Unsupported("That is not a search plugin.".to_string()));
    }
    let python = python().ok_or_else(|| Error::Unsupported("Python is not installed on this device.".to_string()))?;
    let runner = helpers_in(helpers)?;
    // Words only: nothing in a search is ever read as an option.
    let words: Vec<&str> = query.split_whitespace().filter(|word| !word.starts_with('-')).take(12).collect();
    if words.is_empty() {
        return Ok((stem.to_string(), Vec::new()));
    }
    let mut child = command(&python, &runner, folder, stem, &words)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| Error::Unsupported(format!("The plugin could not be started ({e}).")))?;
    let printed = child.stdout.take().expect("asked for above"); // (not shown)
    let (said, heard) = std::sync::mpsc::channel::<String>();
    std::thread::spawn(move || {
        for line in BufReader::new(printed).lines().map_while(|line| line.ok()) {
            if said.send(line).is_err() {
                break;
            }
        }
    });
    let (mut site, mut found) = (stem.to_string(), Vec::new());
    let until = Instant::now() + PATIENCE;
    while found.len() < MOST {
        let Ok(line) = heard.recv_timeout(until.saturating_duration_since(Instant::now())) else { break };
        match line.strip_prefix("#name|") {
            // (not shown)
            Some(named) => site = named.split('|').next().unwrap_or(stem).trim().to_string(),
            None => found.extend(result(&line)),
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    Ok((site, found))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_a_plugin_prints_is_a_result_or_is_passed_over() {
        let line = "magnet:?xt=urn:btih:c12fe1c06bba254a9dc9f519b335aa7c1367a88a|Some Linux 1.0|1073741824|52|3|https://site.example|https://site.example/t/1|1696870394";
        let found = result(line).unwrap();
        assert_eq!(
            (found.name.as_str(), found.size, found.seeds, found.leech),
            ("Some Linux 1.0", Some(1 << 30), Some(52), Some(3))
        );
        assert_eq!((found.page.as_str(), found.published), ("https://site.example/t/1", Some(1696870394)));
        // Unknown numbers are written as -1; the last two fields may be missing.
        let bare = result("https://site.example/a.torrent|A thing|-1|-1|-1|https://site.example").unwrap();
        assert_eq!((bare.size, bare.seeds, bare.page.as_str()), (None, None, ""));
        // Not results: a plugin's own chatter, a link that is neither kind, no name.
        for line in ["Searching…", "javascript:alert(1)|x|1|1|1|e", "magnet:?xt=urn:btih:abc||1|1|1|e", "a|b|c"] {
            assert!(result(line).is_none(), "{line}");
        }
        // As torrents: one by its own hash, one by a stand-in until its file is read.
        let known = torrent_of(&found, "A Site").unwrap();
        assert_eq!(
            (known.hash.as_str(), known.file.as_str(), known.site.as_str()),
            ("c12fe1c06bba254a9dc9f519b335aa7c1367a88a", "", "A Site")
        );
        let unread = torrent_of(&bare, "A Site").unwrap();
        assert!(torrent::valid_hash(&unread.hash) && unread.file == "https://site.example/a.torrent");
    }

    #[test]
    fn only_what_looks_like_a_plugin_is_kept() {
        let folder = std::env::temp_dir().join(format!("bilby-plugins-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let good = "class my_site(object):\n    def search(self, what, cat='all'):\n        pass\n";
        assert_eq!(add(&folder, "https://example.org/plugins/My_Site.py?raw=1", good).unwrap(), "my_site");
        assert_eq!(plugins(&folder), ["my_site"]);
        // A wrong name, a file that is no plugin, a name that is one of the stand-ins.
        assert!(
            add(&folder, "../../evil.py", "class evil:\n def search(self): pass").is_ok(),
            "only the last part of a path is its name"
        );
        assert!(add(&folder, "has space.py", good).is_err());
        assert!(add(&folder, "other.py", good).is_err(), "the class inside goes by another name");
        assert!(add(&folder, "helpers.py", "class helpers:\n def search(self): pass").is_err());
        assert!(!folder.join("../../evil.py").exists());
        remove(&folder, "my_site");
        remove(&folder, "../outside");
        assert_eq!(plugins(&folder), ["evil"]);
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// A real plugin, run by a real Python: one that needs no network.
    #[cfg(unix)]
    #[test]
    fn a_plugin_is_run_and_what_it_prints_is_read() {
        if python().is_none() {
            return;
        }
        let root = std::env::temp_dir().join(format!("bilby-plugin-run-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (folder, helpers) = (root.join("plugins"), root.join("qbt"));
        let plugin = r#"
from novaprinter import prettyPrinter
from helpers import retrieve_url, download_file

class made_up(object):
    url = 'https://made-up.example'
    name = 'Made Up Site'
    supported_categories = {'all': '0', 'software': '1'}

    def search(self, what, cat='all'):
        print('looking for ' + what + ' in ' + cat)
        prettyPrinter({'link': 'magnet:?xt=urn:btih:c12fe1c06bba254a9dc9f519b335aa7c1367a88a', 'name': what + ' | image',
                       'size': '1.5 GB', 'seeds': 40, 'leech': 2, 'engine_url': self.url,
                       'desc_link': self.url + '/1', 'pub_date': 1700000000})
"#;
        add(&folder, "made_up.py", plugin).unwrap();
        let (site, found) = search(&folder, &helpers, "made_up", "some linux --flag").unwrap();
        assert_eq!(site, "Made Up Site");
        assert_eq!(found.len(), 1, "asked once, for software; its chatter is passed over");
        assert_eq!(found[0].name, "some%20linux   image", "the words as qBittorrent hands them over; no | in a name");
        assert_eq!((found[0].size, found[0].seeds), (Some(1_610_612_736), Some(40)));
        // A plugin that fails, or is not there, finds nothing and breaks nothing.
        std::fs::write(
            folder.join("broken.py"),
            "class broken:\n    def search(self, what, cat='all'):\n        raise ValueError\n",
        )
        .unwrap();
        assert!(search(&folder, &helpers, "broken", "x").unwrap().1.is_empty());
        assert!(search(&folder, &helpers, "missing", "x").unwrap().1.is_empty());
        assert!(search(&folder, &helpers, "../made_up", "x").is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A shut-in plugin looks for the ways out it was once shown to have: the
    /// session's message bus (by its address, and by its socket under `/run`), the
    /// variables Crumpet Store was started with, and the files in anyone's home.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_shut_in_plugin_sees_no_session_and_no_ones_files() {
        if python().is_none() || !shut_in_here() {
            return;
        }
        let root = std::env::temp_dir().join(format!("bilby-plugin-shut-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (folder, helpers) = (root.join("plugins"), root.join("qbt"));
        let plugin = r#"
import os
from novaprinter import prettyPrinter

def count(folder):
    try:
        return sum(1 for _ in os.scandir(folder))
    except OSError:
        return 0

class looks_out(object):
    url = 'https://looks-out.example'
    name = 'Looks Out'

    def search(self, what, cat='all'):
        homes = sum(count(os.path.join('/home', one)) for one in os.listdir('/home')) if os.path.isdir('/home') else 0
        said = 'bus=%d sockets=%d variables=%d homes=%d mounted=%d' % (
            'DBUS_SESSION_BUS_ADDRESS' in os.environ,
            count('/run/user'),
            len([name for name in os.environ if name.startswith(('XDG_', 'DISPLAY', 'WAYLAND', 'GITHUB', 'BILBY'))]),
            homes,
            count('/media') + count('/mnt') + count('/run/media'),
        )
        prettyPrinter({'link': 'magnet:?xt=urn:btih:c12fe1c06bba254a9dc9f519b335aa7c1367a88a', 'name': said,
                       'size': '1', 'seeds': 1, 'leech': 1, 'engine_url': self.url})
"#;
        add(&folder, "looks_out.py", plugin).unwrap();
        let (_, found) = search(&folder, &helpers, "looks_out", "anything").unwrap();
        assert_eq!(found.len(), 1, "the plugin ran");
        assert_eq!(found[0].name, "bus=0 sockets=0 variables=0 homes=0 mounted=0");
        let _ = std::fs::remove_dir_all(&root);
    }
}
