//! Torrents: what a magnet link or a `.torrent` file says, and the ones the person
//! has brought to the store.
//!
//! The store carries no torrents and knows of no place that lists them. A torrent
//! gets here because the person pasted its link or opened its file; from then on it
//! has a page like any app's, and is handed to a torrent client to download.
//!
//! A torrent is known by the hash of its description (40 hexadecimal digits). That
//! hash is what makes the download checkable piece by piece: what arrives is what
//! the torrent describes. It says nothing about whether that is what its name claims.

use crate::error::{Error, Result};
use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Torrent {
    /// The hash of its description, in small hexadecimal letters.
    pub hash: String,
    pub name: String,
    /// Where a client asks who else has it.
    pub trackers: Vec<String>,
    /// Its files and their sizes, when a `.torrent` file said. A magnet link does not.
    pub files: Vec<(String, u64)>,
    pub size: u64,
    /// The address of its `.torrent` file, for one a search found that has not been
    /// read yet: until then `hash` is a stand-in made from this address.
    pub file: String,
    /// How many people had the whole of it, where a search said.
    pub seeds: Option<u64>,
    /// How many were fetching it then, and when it was published (in seconds
    /// since 1970), where a search said.
    pub leech: Option<u64>,
    pub published: Option<i64>,
    /// Where it was downloaded to, once all of it is here: the file itself for a
    /// torrent of one file, else the folder its files are in. Empty until then.
    pub place: String,
    /// For one from the Internet Archive: the licence its uploader names, or
    /// `archive::UNSTATED` where none is named. Empty for any other torrent.
    pub rights: String,
    /// The name of the site a search found it on, and its page there.
    pub site: String,
    pub page: String,
}

impl Torrent {
    /// The link that hands it to a torrent client.
    pub fn magnet(&self) -> String {
        let mut link = format!("magnet:?xt=urn:btih:{}", self.hash);
        if !self.name.is_empty() {
            link.push_str(&format!("&dn={}", crate::http::url_encode(&self.name)));
        }
        for tracker in &self.trackers {
            link.push_str(&format!("&tr={}", crate::http::url_encode(tracker)));
        }
        link
    }
}

/// Is this hash one a torrent can have: 40 hexadecimal digits?
pub fn valid_hash(hash: &str) -> bool {
    hash.len() == 40 && hash.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Where a file handed over by the desktop is: its place as typed, or, given as a
/// `file://` address (as "Open with" gives it), that address's path with its
/// `%20`s turned back into what they stand for.
pub fn local_path(input: &str) -> std::path::PathBuf {
    match input.trim().strip_prefix("file://") {
        // (A plus sign in a path is a plus sign, not the space it is in a magnet link.)
        Some(path) => std::path::PathBuf::from(percent_decoded(&path.replace('+', "%2B"))),
        None => std::path::PathBuf::from(input.trim()),
    }
}

pub(crate) fn percent_decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let pair = (bytes[at] == b'%').then(|| text.get(at + 1..at + 3)).flatten();
        match pair.and_then(|hex| u8::from_str_radix(hex, 16).ok()) {
            Some(byte) => {
                out.push(byte);
                at += 3;
            }
            None => {
                out.push(if bytes[at] == b'+' { b' ' } else { bytes[at] });
                at += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The 32 letters and digits some links write the hash in, as 40 hexadecimal digits.
fn hex_from_base32(text: &str) -> Option<String> {
    let mut bits: u64 = 0;
    let mut held = 0;
    let mut bytes = Vec::new();
    for c in text.bytes() {
        let value = match c.to_ascii_uppercase() {
            letter @ b'A'..=b'Z' => letter - b'A',
            digit @ b'2'..=b'7' => digit - b'2' + 26,
            _ => return None,
        };
        bits = (bits << 5) | u64::from(value);
        held += 5;
        if held >= 8 {
            held -= 8;
            bytes.push((bits >> held) as u8);
        }
    }
    (bytes.len() == 20).then(|| bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// A magnet link, read: `magnet:?xt=urn:btih:<hash>&dn=<name>&tr=<tracker>`.
pub fn from_magnet(link: &str) -> Option<Torrent> {
    let query = link.trim().strip_prefix("magnet:?")?;
    let mut torrent = Torrent::default();
    for pair in query.split('&') {
        let Some((key, value)) = pair.split_once('=') else { continue };
        match key {
            "xt" => {
                let Some(hash) = value.strip_prefix("urn:btih:") else { continue };
                torrent.hash = match hash.len() {
                    40 if valid_hash(hash) => hash.to_ascii_lowercase(),
                    32 => hex_from_base32(hash)?,
                    _ => return None,
                };
            }
            "dn" => torrent.name = clean(&percent_decoded(value)),
            "xl" => torrent.size = value.parse().unwrap_or(0),
            // Only addresses a client can ask: nothing else is kept from a link.
            "tr" => {
                let tracker = percent_decoded(value);
                let known = ["http://", "https://", "udp://", "wss://", "ws://"]; // (not shown)
                let fine = known.iter().any(|scheme| tracker.starts_with(scheme))
                    && tracker.len() <= 300
                    && !tracker.chars().any(|c| c.is_control() || c.is_whitespace());
                if fine && torrent.trackers.len() < 40 && !torrent.trackers.contains(&tracker) {
                    torrent.trackers.push(tracker);
                }
            }
            _ => {}
        }
    }
    if torrent.hash.is_empty() {
        return None;
    }
    if torrent.name.is_empty() {
        torrent.name = torrent.hash.clone();
    }
    Some(torrent)
}

/// A name as it may be shown: one line, of a sensible length.
fn clean(name: &str) -> String {
    let line: String = name.chars().filter(|c| !c.is_control()).take(200).collect();
    line.trim().to_string()
}

// ---- .torrent files ------------------------------------------------------------------

/// One value of a `.torrent` file, with where in the file it was written: the hash
/// is taken over the very bytes of the description, not over a rewriting of them.
#[derive(Debug)]
enum Value<'a> {
    Number(i64),
    Bytes(&'a [u8]),
    List(Vec<Value<'a>>),
    Dict(Vec<(&'a [u8], Value<'a>, std::ops::Range<usize>)>),
}

impl<'a> Value<'a> {
    fn get(&self, key: &str) -> Option<&Value<'a>> {
        match self {
            Value::Dict(entries) => entries.iter().find(|(k, _, _)| *k == key.as_bytes()).map(|(_, v, _)| v),
            _ => None,
        }
    }
    fn text(&self) -> Option<String> {
        match self {
            Value::Bytes(bytes) => Some(String::from_utf8_lossy(bytes).into_owned()),
            _ => None,
        }
    }
    fn number(&self) -> Option<u64> {
        match self {
            Value::Number(n) => u64::try_from(*n).ok(),
            _ => None,
        }
    }
}

/// Read one value starting at `at`; answers with it and where the next begins. A
/// file nested deeper than any real one is refused, not followed.
fn value(data: &[u8], at: usize, depth: usize) -> Option<(Value<'_>, usize)> {
    if depth > 32 {
        return None;
    }
    match *data.get(at)? {
        b'i' => {
            let end = at + data[at..].iter().position(|b| *b == b'e')?;
            let number = std::str::from_utf8(&data[at + 1..end]).ok()?.parse().ok()?;
            Some((Value::Number(number), end + 1))
        }
        b'l' => {
            let (mut items, mut next) = (Vec::new(), at + 1);
            while *data.get(next)? != b'e' {
                let (item, after) = value(data, next, depth + 1)?;
                items.push(item);
                next = after;
            }
            Some((Value::List(items), next + 1))
        }
        b'd' => {
            let (mut entries, mut next) = (Vec::new(), at + 1);
            while *data.get(next)? != b'e' {
                let (Value::Bytes(key), after) = value(data, next, depth + 1)? else { return None };
                let (item, end) = value(data, after, depth + 1)?;
                entries.push((key, item, after..end));
                next = end;
            }
            Some((Value::Dict(entries), next + 1))
        }
        b'0'..=b'9' => {
            let colon = at + data[at..].iter().position(|b| *b == b':')?;
            let length: usize = std::str::from_utf8(&data[at..colon]).ok()?.parse().ok()?;
            let end = colon.checked_add(1)?.checked_add(length)?;
            Some((Value::Bytes(data.get(colon + 1..end)?), end))
        }
        _ => None,
    }
}

/// A `.torrent` file, read.
pub fn from_file(data: &[u8]) -> Result<Torrent> {
    let not_one = || Error::Unsupported("That is not a torrent file.".to_string());
    let (whole, _) = value(data, 0, 0).ok_or_else(not_one)?;
    let Value::Dict(entries) = &whole else { return Err(not_one()) };
    let (_, info, written) = entries.iter().find(|(key, _, _)| *key == b"info").ok_or_else(not_one)?;
    let hash: String = Sha1::digest(&data[written.clone()]).iter().map(|b| format!("{b:02x}")).collect();
    let name = info.get("name").and_then(Value::text).map(|name| clean(&name)).unwrap_or_default();
    // Many files, each with the folders it is in; or one, which is the torrent.
    let mut files: Vec<(String, u64)> = Vec::new();
    if let Some(Value::List(listed)) = info.get("files") {
        for file in listed.iter().take(5000) {
            let parts: Vec<String> = match file.get("path") {
                Some(Value::List(parts)) => parts.iter().filter_map(Value::text).map(|part| clean(&part)).collect(),
                _ => continue,
            };
            files.push((parts.join("/"), file.get("length").and_then(Value::number).unwrap_or(0)));
        }
    } else if let Some(length) = info.get("length").and_then(Value::number) {
        files.push((name.clone(), length));
    }
    let mut trackers: Vec<String> = whole.get("announce").and_then(Value::text).into_iter().collect();
    if let Some(Value::List(tiers)) = whole.get("announce-list") {
        for tier in tiers {
            if let Value::List(addresses) = tier {
                trackers.extend(addresses.iter().filter_map(Value::text));
            }
        }
    }
    // Through the same door as a pasted link, so the same things are refused.
    let link = Torrent { hash, name, trackers, ..Torrent::default() }.magnet();
    let mut torrent = from_magnet(&link).ok_or_else(not_one)?;
    torrent.size = files.iter().map(|(_, size)| size).sum();
    torrent.files = files;
    Ok(torrent)
}

// ---- the ones the person has brought ---------------------------------------------------

fn known() -> &'static Mutex<HashMap<String, Torrent>> {
    static KNOWN: OnceLock<Mutex<HashMap<String, Torrent>>> = OnceLock::new();
    KNOWN.get_or_init(Mutex::default)
}

/// Keep a torrent the person brought, so that it has a page. One seen before keeps
/// what was known of it and gains what is new (a file's list of files, a tracker).
pub fn remember(torrent: Torrent) {
    let mut all = known().lock().unwrap();
    match all.get_mut(&torrent.hash) {
        Some(old) => {
            if old.name == old.hash && torrent.name != torrent.hash {
                old.name = torrent.name;
            }
            if old.files.is_empty() {
                old.files = torrent.files;
                old.size = old.size.max(torrent.size);
            }
            // What a search says of it is newer each time: who has it now.
            old.seeds = torrent.seeds.or(old.seeds);
            old.leech = torrent.leech.or(old.leech);
            old.published = torrent.published.or(old.published);
            if old.site.is_empty() {
                old.site = torrent.site;
            }
            if old.rights.is_empty() {
                old.rights = torrent.rights;
            }
            if old.page.is_empty() {
                old.page = torrent.page;
            }
            for tracker in torrent.trackers {
                if !old.trackers.contains(&tracker) && old.trackers.len() < 40 {
                    old.trackers.push(tracker);
                }
            }
        }
        None => {
            all.insert(torrent.hash.clone(), torrent);
        }
    }
}

/// All of a torrent has arrived: note where it is and what its files are, so that
/// its page can offer to install what the store knows how to. True when that was
/// news (the page is then worth showing again).
pub fn arrived(hash: &str, place: &str, files: &[(String, u64)]) -> bool {
    let mut all = known().lock().unwrap();
    let Some(torrent) = all.get_mut(&hash.to_ascii_lowercase()) else { return false };
    if torrent.place == place {
        return false;
    }
    torrent.place = place.to_string();
    if torrent.files.is_empty() {
        torrent.files = files.to_vec();
    }
    true
}

/// The start of an address that stands for a file a torrent brought, already in
/// the person's downloads folder (see `install::execute`).
pub const DOWNLOADED: &str = "bilby-downloaded:"; // (not shown)

pub fn remembered(hash: &str) -> Option<Torrent> {
    known().lock().unwrap().get(&hash.to_ascii_lowercase()).cloned()
}

/// Every torrent kept, for writing down between one run of the store and the next.
pub fn all_remembered() -> Vec<Torrent> {
    let mut all: Vec<Torrent> = known().lock().unwrap().values().cloned().collect();
    all.sort_by(|a, b| a.hash.cmp(&b.hash));
    all
}

/// What a downloaded file is, in a few plain words, going by its name alone: for
/// telling the person what a torrent brought, since the store opens none of it.
/// Empty for what it cannot say anything useful about.
pub fn what_is(name: &str) -> &'static str {
    let small = name.to_lowercase();
    let ends = |endings: &[&str]| endings.iter().any(|end| small.ends_with(end));
    if ends(&[".iso", ".img", ".img.xz", ".img.gz", ".raw.xz"]) {
        "A disc image. Write it to a USB stick, or open it in a virtual machine."
    } else if ends(&[".exe", ".msi", ".msix", ".bat", ".cmd", ".scr", ".com"]) {
        "A program for Windows. It runs with everything you can reach: open it only if you trust where it came from."
    } else if ends(&[".appimage", ".run", ".sh", ".bin"]) {
        "A program for Linux. It runs with everything you can reach: open it only if you trust where it came from."
    } else if ends(&[".deb", ".rpm", ".pkg.tar.zst", ".pkg.tar.xz", ".flatpak", ".snap"]) {
        "A package for Linux. Installing it changes the system: do so only if you trust where it came from."
    } else if ends(&[".dmg", ".pkg", ".app.zip"]) {
        "A program for macOS. Open it only if you trust where it came from."
    } else if ends(&[".apk", ".xapk", ".apks"]) {
        "An app for Android. Install it only if you trust where it came from."
    } else if ends(&[".zip", ".7z", ".rar", ".tar", ".tar.gz", ".tgz", ".tar.xz", ".tar.zst", ".tar.bz2", ".gz", ".xz"])
    {
        "An archive. Unpack it to see what is inside."
    } else if ends(&[".txt", ".nfo", ".md", ".pdf", ".html", ".htm", ".rtf"]) {
        "A document."
    } else if ends(&[".sha256", ".sha256sum", ".sha512", ".md5", ".sig", ".asc", ".sfv"]) {
        "A checksum or signature, for checking the other files against."
    } else {
        ""
    }
}

/// How far a torrent client has got with a torrent.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Progress {
    /// From 0 to 1.
    pub done: f32,
    /// Everything is here.
    pub finished: bool,
    /// Where its files are, or will be.
    pub path: String,
    /// The client says something is wrong.
    pub trouble: bool,
    /// Nothing has arrived yet: it is still looking for others who have it.
    pub waiting: bool,
    /// The client is looking over what is already on the disk (after a restart).
    pub checking: bool,
    pub name: String,
    /// How big all of it is, in bytes (0 while that is not known).
    pub size: u64,
    /// How fast it is arriving, in bytes a second.
    pub speed: u64,
    /// How long the rest will take at that speed, in seconds, where that can be said.
    pub left: Option<u64>,
    /// How many others it is connected to, where the client says.
    pub people: Option<u32>,
    /// How much of it has been given to others, in bytes.
    pub uploaded: u64,
    /// Its files and their sizes, once the client knows them.
    pub files: Vec<(String, u64)>,
    /// The torrent's own hash, where the client says it: what its page in the
    /// store goes by, whichever page it was started from.
    pub hash: String,
}

/// A torrent client the store drives itself, without another program: it is given
/// torrents, asked how far each has got, and told to let one go.
pub trait Client: Send + Sync {
    /// Start fetching a torrent, given by its magnet link, or by the address or
    /// the place of its `.torrent` file. One it already has is left as it is.
    /// `key` is what the store knows it by, which is what the other questions are
    /// asked with: the id of the page it was started from (`torrent:<hash>` for a
    /// torrent's own page, `github:owner/project` for a torrent a project offers).
    fn add(&self, key: &str, link: &str) -> crate::error::Result<()>;
    /// How far that torrent has got; `None` when it is not here.
    fn progress(&self, key: &str) -> Option<Progress>;
    /// Let a torrent go: no more is fetched or shared. What has arrived stays.
    fn forget(&self, key: &str);
    /// Every torrent it has, by what the store knows each by, with how far it is.
    fn all(&self) -> Vec<(String, Progress)>;
    /// Keep sharing a torrent with others once all of it is here, or stop then.
    fn share_when_done(&self, share: bool);
}

#[cfg(test)]
mod tests {
    use super::*;

    const HASH: &str = "c12fe1c06bba254a9dc9f519b335aa7c1367a88a";

    #[test]
    fn a_magnet_link_gives_the_hash_the_name_and_where_to_ask() {
        let link = format!(
            "magnet:?xt=urn:btih:{}&dn=Ubuntu+26.04%20Desktop&tr=udp%3A%2F%2Ftracker.example.org%3A1337&tr=javascript:alert(1)&xl=1024",
            HASH.to_uppercase()
        );
        let torrent = from_magnet(&link).unwrap();
        assert_eq!(torrent.hash, HASH);
        assert_eq!(torrent.name, "Ubuntu 26.04 Desktop");
        assert_eq!(torrent.trackers, ["udp://tracker.example.org:1337"], "only addresses a client can ask");
        assert_eq!(torrent.size, 1024);
        // Written out again, it is a link a client understands, and reads back the same.
        assert_eq!(from_magnet(&torrent.magnet()).map(|t| (t.hash, t.name)), Some((HASH.to_string(), torrent.name)));
        // The hash in its other spelling, 32 letters and digits.
        let other = from_magnet("magnet:?xt=urn:btih:YEX6DQDLXISUVHOJ6UM3GNNKPQJWPKEK").unwrap();
        assert_eq!(other.hash, HASH);
        assert_eq!(other.name, HASH, "with no name of its own it goes by its hash");
        for not_one in ["magnet:?dn=nothing", "magnet:?xt=urn:btih:short", "https://example.org", "magnet:"] {
            assert!(from_magnet(not_one).is_none(), "{not_one}");
        }
    }

    #[test]
    fn a_torrent_file_gives_its_hash_and_its_files() {
        // One folder with two files in it, as a client would write the file.
        let info = "d5:filesld6:lengthi300e4:pathl4:docs6:READMEeed6:lengthi700e4:pathl7:app.exeeee4:name6:My App12:piece lengthi16384e6:pieces20:aaaaaaaaaaaaaaaaaaaae";
        let file = format!("d8:announce30:udp://tracker.example.org:13374:info{info}e");
        let torrent = from_file(file.as_bytes()).unwrap();
        assert_eq!(torrent.name, "My App");
        assert_eq!(torrent.files, [("docs/README".to_string(), 300), ("app.exe".to_string(), 700)]);
        assert_eq!(torrent.size, 1000);
        assert_eq!(torrent.trackers, ["udp://tracker.example.org:1337"]);
        // The hash is over the description exactly as it stands in the file.
        let expected: String = Sha1::digest(info.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(torrent.hash, expected);
        assert!(valid_hash(&torrent.hash));
        // Anything else is not a torrent file, and a file nested without end is not followed.
        assert!(from_file(b"not a torrent").is_err());
        assert!(from_file(b"d4:name3:abce").is_err());
        assert!(from_file("l".repeat(5000).as_bytes()).is_err());
    }

    #[test]
    fn a_torrent_seen_twice_keeps_what_was_known_and_gains_what_is_new() {
        let hash = "00000000000000000000000000000000000000aa";
        remember(from_magnet(&format!("magnet:?xt=urn:btih:{hash}")).unwrap());
        assert_eq!(remembered(hash).unwrap().name, hash);
        let fuller = Torrent {
            hash: hash.to_string(),
            name: "Named".to_string(),
            trackers: vec!["udp://t.example:1".to_string()],
            files: vec![("a".to_string(), 5)],
            size: 5,
            ..Torrent::default()
        };
        remember(fuller);
        let now = remembered(&hash.to_uppercase()).unwrap();
        assert_eq!((now.name.as_str(), now.size, now.trackers.len(), now.files.len()), ("Named", 5, 1, 1));
        assert!(all_remembered().iter().any(|t| t.hash == hash));
    }
}
