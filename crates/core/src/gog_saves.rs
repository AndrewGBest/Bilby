//! Saved games kept in GOG's cloud, for GOG games the store runs through Proton.
//!
//! GOG keeps a person's saved games for many games, as its own program (Galaxy) puts
//! them there. Which games, and in which folders their saves are, GOG says in public
//! (each game's "client" and its settings). Reading and writing a person's saves takes
//! a key for that one game, asked for with the person's GOG sign-in.
//!
//! What it does differently from launchers before it, to keep saves safe:
//!
//! - Files are compared by what is in them: two copies that are the same are never a
//!   disagreement, whenever they were written.
//! - When this device and the cloud both changed since they last agreed, nothing is
//!   moved: the person is asked which to keep.
//! - Before anything is replaced, on either side, a copy of it is kept on this
//!   device: copies less than 30 days old, and the newest ten, are never removed.
//! - Nothing is ever removed from the cloud, nor from this device.
//! - Only places this device has are kept in step: a file in the cloud for another
//!   (a Mac's own folder, say) is left as it is, and holds nothing up.
//!
//! GOG has cloud saves for the Windows and Mac versions of games only: a game
//! installed in its Linux version has none (GOG's own service says it knows no such
//! system).
//!
//! [The addresses, the per-game key, the packed (gzip) files and their checksums are
//! as Heroic's gogdl reads and writes them (`saves.py`, `auth.py`). The public parts
//! were asked of GOG on 2026-12-06 for 140 games: a game's client and secret are in
//! its newest build's description, and where its saves are in its settings.]

use crate::error::{Error, Result};
use crate::http::{url_encode, Http};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const BUILDS: &str = "https://content-system.gog.com/products";
const SETTINGS: &str = "https://remote-config.gog.com/components/galaxy_client/clients";
const TOKEN: &str = "https://auth.gog.com/token";
const STORAGE: &str = "https://cloudstorage.gog.com/v1";

/// The most a single save file may be, and the most files a game's saves may hold:
/// far more than any game keeps, and a bound on what a wrong folder could cost.
const MOST_BYTES: u64 = 128 * 1024 * 1024;
const MOST_FILES: usize = 20_000;

/// A checksum GOG gives some entries that are not saves of the person's (its own
/// "do not sync" marks): passed over, as Galaxy and gogdl pass them over.
const NOT_A_SAVE: &str = "aadd86936a80ee8a369579c3926f1b3c"; // (not shown)

/// A game's own client at GOG: what its saves are kept under, and what its key is
/// asked for with. Both are public (they are in every copy of the game).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Client {
    pub id: String,
    pub secret: String,
}

/// Letters and digits only, as GOG's clients are named: never anything that could
/// change an address it is put into.
fn plain(word: &str) -> bool {
    !word.is_empty() && word.len() <= 128 && word.chars().all(|c| c.is_ascii_alphanumeric())
}

/// The game's client, from its newest build for Windows: `None` where GOG lists no
/// such build. The build's description comes packed (zlib); it is unpacked here,
/// in `scratch`, a folder of the store's own.
pub fn client_of(http: &dyn Http, scratch: &Path, game: u64) -> Result<Option<Client>> {
    #[derive(Deserialize)]
    struct Builds {
        #[serde(default)]
        items: Vec<Build>,
    }
    #[derive(Deserialize)]
    struct Build {
        link: String,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Meta {
        #[serde(default)]
        client_id: String,
        #[serde(default)]
        client_secret: String,
    }
    let unreadable = || Error::Parse("GOG's answer could not be read.".into());
    let builds: Builds = match http.get(&format!("{BUILDS}/{game}/os/windows/builds?generation=2")) {
        Ok(text) => serde_json::from_str(&text).map_err(|_| unreadable())?,
        Err(Error::NotFound(_)) | Err(Error::Status { code: 404, .. }) => return Ok(None),
        Err(e) => return Err(e),
    };
    let Some(build) = builds.items.first() else { return Ok(None) };
    // Only GOG's own addresses are fetched.
    let host = build.link.strip_prefix("https://").and_then(|rest| rest.split('/').next()).unwrap_or("");
    if !(host == "gog.com" || host.ends_with(".gog.com") || host.ends_with(".gog-statics.com")) {
        return Err(unreadable());
    }
    std::fs::create_dir_all(scratch)?;
    let packed = scratch.join(format!("build-{game}"));
    http.download(&build.link, &packed, &mut |_, _| true)?;
    let unpacked = (|| -> Result<Vec<u8>> {
        use std::io::Read;
        let mut out = Vec::new();
        flate2::read::ZlibDecoder::new(std::fs::File::open(&packed)?)
            .take(32 * 1024 * 1024)
            .read_to_end(&mut out)
            .map_err(|_| unreadable())?;
        Ok(out)
    })();
    let _ = std::fs::remove_file(&packed);
    let meta: Meta = serde_json::from_slice(&unpacked?).map_err(|_| unreadable())?;
    if !plain(&meta.client_id) || !plain(&meta.client_secret) {
        return Ok(None);
    }
    Ok(Some(Client { id: meta.client_id, secret: meta.client_secret }))
}

/// What GOG says of a game's saves, kept so that it is asked once: its client, and
/// where it keeps saves (nothing where it has no cloud saves).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Setup {
    pub client: Option<Client>,
    pub locations: Option<Vec<Location>>,
}

/// One place a game keeps saves in: GOG's name for it, and where it is, as GOG
/// writes it (`<?SAVED_GAMES?>/Studio/Game`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Location {
    pub name: String,
    pub path: String,
}

/// Where the game keeps its saves, from its settings at GOG: `None` where it has no
/// cloud saves. A game that has them and names no place keeps them where Galaxy
/// puts saves it was handed.
pub fn locations(http: &dyn Http, client: &Client) -> Result<Option<Vec<Location>>> {
    let unreadable = || Error::Parse("GOG's answer could not be read.".into());
    let text = match http.get(&format!("{SETTINGS}/{}?component_version=2.0.45", client.id)) {
        Ok(text) => text,
        Err(Error::NotFound(_)) | Err(Error::Status { code: 404, .. }) => return Ok(None),
        Err(e) => return Err(e),
    };
    let said: serde_json::Value = serde_json::from_str(&text).map_err(|_| unreadable())?;
    let storage = &said["content"]["Windows"]["cloudStorage"];
    if storage["enabled"].as_bool() != Some(true) {
        return Ok(None);
    }
    let mut found: Vec<Location> = storage["locations"]
        .as_array()
        .map(|all| {
            all.iter()
                .filter_map(|one| {
                    let name = one["name"].as_str()?;
                    let path = one["location"].as_str()?;
                    let named = !name.is_empty()
                        && name.len() <= 64
                        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
                    (named && path.len() <= 512).then(|| Location { name: name.into(), path: path.into() })
                })
                .take(16)
                .collect()
        })
        .unwrap_or_default();
    if found.is_empty() {
        found.push(Location {
            name: "__default".into(), // (not shown)
            path: format!("<?APPLICATION_DATA_LOCAL?>/GOG.com/Galaxy/Applications/{}/Storage/Shared/Files", client.id), // (not shown)
        });
    }
    Ok(Some(found))
}

/// Where a place GOG names is, in the Windows a game runs in: `install` is the
/// game's own folder, `user` the folder of Windows' user there (`…/users/steamuser`,
/// as Proton names it). `None` for a place it does not know, or one that would lead
/// out of that Windows.
pub fn resolve(path: &str, install: &Path, user: &Path) -> Option<PathBuf> {
    let (start, rest) = match path.strip_prefix("<?").and_then(|rest| rest.split_once("?>")) {
        Some((name, rest)) => {
            let start = match name {
                "INSTALL" => install.to_path_buf(),
                "SAVED_GAMES" => user.join("Saved Games"), // (not shown)
                "DOCUMENTS" => user.join("Documents"),
                "APPLICATION_DATA_LOCAL" => user.join("AppData").join("Local"),
                "APPLICATION_DATA_LOCAL_LOW" => user.join("AppData").join("LocalLow"),
                "APPLICATION_DATA_ROAMING" => user.join("AppData").join("Roaming"),
                _ => return None,
            };
            (start, rest)
        }
        None => return None,
    };
    // The game's whole folder is not a place of saves: only something inside it.
    if path.starts_with("<?INSTALL?>") && rest.split(['/', '\\']).all(|part| part.is_empty() || part == ".") {
        return None;
    }
    let mut at = start;
    for part in rest.split(['/', '\\']).filter(|part| !part.is_empty() && *part != ".") {
        if part == ".." || part.contains(':') {
            return None;
        }
        at = at.join(same_but_for_case(&at, part));
    }
    Some(at)
}

/// The name of what is in `folder` as `name`, spelt as it is on disk: Windows does
/// not tell capitals from small letters, and a game's folders are often spelt
/// otherwise than its settings write them. The name itself where nothing is there.
fn same_but_for_case(folder: &Path, name: &str) -> String {
    // Looked for in the folder itself, not asked of the system: some systems find a
    // name whatever its capitals, and would hand back the name as it was asked.
    let Ok(entries) = std::fs::read_dir(folder) else { return name.to_string() };
    let names: Vec<String> = entries.flatten().map(|entry| entry.file_name().to_string_lossy().to_string()).collect();
    if names.iter().any(|there| there == name) {
        return name.to_string();
    }
    names.into_iter().find(|there| there.eq_ignore_ascii_case(name)).unwrap_or_else(|| name.to_string())
}

/// A key for one game's saves, and the account's number: asked for with the
/// person's lasting GOG key, which GOG leaves as it is for this (`without_new_session`).
/// What goes wrong is said without the address, which holds the key.
pub fn game_key(http: &dyn Http, client: &Client, lasting: &str) -> Result<(String, String)> {
    #[derive(Deserialize)]
    struct Token {
        access_token: String,
        #[serde(default)]
        user_id: serde_json::Value,
    }
    let unreadable = || Error::Parse("GOG's answer could not be read.".into());
    let asked = format!(
        "{TOKEN}?client_id={}&client_secret={}&grant_type=refresh_token&refresh_token={}&without_new_session=1",
        client.id,
        client.secret,
        url_encode(lasting)
    );
    let answer = http.get_private(&asked).map_err(|e| match e {
        Error::Status { code: 400 | 401, .. } => {
            Error::Unsupported("GOG no longer knows this sign-in. Sign in to GOG again in Settings.".into())
        }
        Error::Status { code, .. } => Error::Status { code, url: TOKEN.to_string() },
        other @ (Error::Network(_) | Error::RateLimited { .. } | Error::Cancelled) => other,
        _ => unreadable(),
    })?;
    let token: Token = serde_json::from_str(&answer).map_err(|_| unreadable())?;
    let user = match &token.user_id {
        serde_json::Value::String(text) => text.clone(),
        serde_json::Value::Number(n) => n.to_string(),
        _ => String::new(),
    };
    let word = |key: &str| !key.is_empty() && key.len() <= 4000 && key.chars().all(|c| c.is_ascii_graphic());
    if !word(&token.access_token) || user.is_empty() || user.len() > 30 || !user.bytes().all(|b| b.is_ascii_digit()) {
        return Err(unreadable());
    }
    Ok((token.access_token, user))
}

/// What one game's saves are kept under in the cloud, for one account.
pub struct Cloud {
    pub access: String,
    pub user: String,
    pub client: Client,
}

impl Cloud {
    fn base(&self) -> String {
        format!("{STORAGE}/{}/{}", self.user, self.client.id)
    }

    fn address(&self, name: &str) -> String {
        let parts: Vec<String> = name.split('/').map(url_encode).collect();
        format!("{}/{}", self.base(), parts.join("/"))
    }

    fn bearer(&self) -> String {
        format!("Bearer {}", self.access)
    }
}

/// A file of saves in the cloud: its name (`<place>/<path inside it>`) and GOG's
/// checksum of it as it is kept there (packed).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CloudFile {
    pub name: String,
    pub hash: String,
}

/// A name of a file of saves that stays where it should: a place, then a path of
/// plain parts inside it.
fn sound_name(name: &str) -> bool {
    let parts: Vec<&str> = name.split('/').collect();
    name.len() <= 1024
        && parts.len() >= 2
        && parts
            .iter()
            .all(|part| !part.is_empty() && *part != "." && *part != ".." && !part.contains(['\\', ':', '\0']))
}

/// What the cloud holds of the game's saves. Nothing yet is no error.
pub fn list(http: &dyn Http, cloud: &Cloud) -> Result<Vec<CloudFile>> {
    #[derive(Deserialize)]
    struct Entry {
        name: String,
        #[serde(default)]
        hash: String,
    }
    let text = match http.get_signed(&cloud.base(), &cloud.bearer()) {
        Ok(text) => text,
        Err(Error::NotFound(_)) | Err(Error::Status { code: 404, .. }) => return Ok(Vec::new()),
        Err(Error::Status { code, .. }) => {
            return Err(Error::Status { code, url: format!("{STORAGE}/…") }); // (not shown)
        }
        Err(e) => return Err(e),
    };
    let entries: Vec<Entry> =
        serde_json::from_str(&text).map_err(|_| Error::Parse("GOG's answer could not be read.".into()))?;
    Ok(entries
        .into_iter()
        .filter(|entry| entry.hash != NOT_A_SAVE && sound_name(&entry.name))
        .take(MOST_FILES)
        .map(|entry| CloudFile { name: entry.name, hash: entry.hash })
        .collect())
}

/// One file of saves from the cloud, as it was on the device that sent it, with the
/// time that device said it was last written, where it said.
pub fn fetch(http: &dyn Http, cloud: &Cloud, name: &str) -> Result<(Vec<u8>, Option<String>)> {
    let wanted = ["x-object-meta-locallastmodified"]; // (not shown)
    let (bytes, headers) = http.get_signed_bytes(&cloud.address(name), &cloud.bearer(), &wanted, MOST_BYTES)?;
    Ok((bytes, headers.into_iter().next().map(|(_, value)| value)))
}

/// Packed as GOG keeps files (gzip, always the same way, so that the same file
/// always has the same checksum), and that checksum.
pub fn pack(bytes: &[u8]) -> (Vec<u8>, String) {
    use std::io::Write;
    let mut packer = flate2::GzBuilder::new().mtime(0).write(Vec::new(), flate2::Compression::new(6));
    let _ = packer.write_all(bytes);
    let packed = packer.finish().unwrap_or_default();
    let sum = md5_hex(&packed);
    (packed, sum)
}

fn md5_hex(bytes: &[u8]) -> String {
    use md5::Digest;
    md5::Md5::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// A time as GOG's programs write it, to the second, in UTC (`2026-12-06T12:00:00Z`).
pub fn utc_time(unix: u64) -> String {
    // The day, from the days since 1970 (as calendars count them since the year 0).
    let days = (unix / 86_400) as i64 + 719_468;
    let era = days.div_euclid(146_097);
    let day_of_era = days.rem_euclid(146_097);
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 { shifted_month + 3 } else { shifted_month - 9 };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    let seconds = unix % 86_400;
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z", seconds / 3600, seconds % 3600 / 60, seconds % 60)
}

/// Send one file of saves to the cloud. Says the checksum it is now kept under.
pub fn send(http: &dyn Http, cloud: &Cloud, name: &str, bytes: &[u8], written: &str) -> Result<String> {
    let (packed, sum) = pack(bytes);
    let agent = "GOGGalaxyCommunicationService/2.0.13.27 (Windows_32bit) dont_sync_marker/true installation_source/gog"; // (not shown)
    let headers = [
        ("Etag", sum.as_str()),
        ("Content-Encoding", "gzip"),
        ("X-Object-Meta-LocalLastModified", written),
        ("X-Object-Meta-User-Agent", agent),
    ];
    http.put_signed(&cloud.address(name), &cloud.bearer(), &headers, &packed)?;
    Ok(sum)
}

/// A file of saves on this device: its name as the cloud would have it, where it
/// is, and the checksum of what is in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalFile {
    pub name: String,
    pub path: PathBuf,
    pub sum: String,
}

/// The checksum of a file, read a piece at a time.
fn sum_of(path: &Path) -> Result<String> {
    use md5::Digest;
    use std::io::Read;
    let mut file = std::fs::File::open(path)?;
    let mut sum = md5::Md5::new();
    let mut piece = vec![0u8; 256 * 1024];
    loop {
        let read = file.read(&mut piece)?;
        if read == 0 {
            break;
        }
        sum.update(&piece[..read]);
    }
    Ok(sum.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// The files of saves on this device, in each place (`(name, folder)`), with the
/// checksum of each. Links are not followed: a link in a save folder is not a save.
pub fn on_device(places: &[(String, PathBuf)]) -> Result<Vec<LocalFile>> {
    fn walk(at: &Path, name: &str, found: &mut Vec<LocalFile>, depth: usize) -> Result<()> {
        if depth > 32 {
            return Ok(());
        }
        let Ok(entries) = std::fs::read_dir(at) else { return Ok(()) };
        for entry in entries.flatten() {
            if found.len() >= MOST_FILES {
                return Err(Error::Unsupported("There are too many files where this game keeps its saves.".into()));
            }
            let kind = entry.file_type()?;
            let part = entry.file_name().to_string_lossy().to_string();
            let named = format!("{name}/{part}");
            if kind.is_dir() {
                walk(&entry.path(), &named, found, depth + 1)?;
            } else if kind.is_file() && entry.metadata()?.len() <= MOST_BYTES && sound_name(&named) {
                found.push(LocalFile { name: named, path: entry.path(), sum: sum_of(&entry.path())? });
            }
        }
        Ok(())
    }
    let mut found = Vec::new();
    for (name, folder) in places {
        walk(folder, name, &mut found, 0)?;
    }
    found.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(found)
}

/// How a name is known in what both sides agreed: without regard to capitals, as
/// Windows reads names, so that `Slot1.sav` here and `slot1.sav` there are one file.
fn key(name: &str) -> String {
    name.to_lowercase()
}

/// What both sides held of a file the last time they agreed: the checksum of it on
/// this device, and the one it is kept under in the cloud. An empty one says that
/// side has none of it, and that this was settled.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Agreed {
    #[serde(default)]
    pub files: BTreeMap<String, (String, String)>,
}

impl Agreed {
    pub fn read(file: &Path) -> Agreed {
        let read: Agreed =
            std::fs::read_to_string(file).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default();
        Agreed { files: read.files.into_iter().map(|(name, sums)| (key(&name), sums)).collect() }
    }

    pub fn write(&self, file: &Path) -> Result<()> {
        crate::state::write_private(file, serde_json::to_string(self).unwrap_or_default().as_bytes())
    }
}

/// One file, as each side has it.
struct Pair<'a> {
    here: Option<&'a LocalFile>,
    there: Option<&'a CloudFile>,
}

/// Which files changed on which side since the last agreement.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Changes {
    /// Changed on this device only, or new here.
    pub here: Vec<String>,
    /// Changed in the cloud only, or new there.
    pub there: Vec<String>,
    /// Changed on both sides since they agreed (or new on both with nothing agreed
    /// of them yet: whether they are the same, only their contents can tell).
    pub both: Vec<String>,
}

/// Every file either side has, by [`key`], of the places this device has: a file in
/// the cloud for a place this device has no folder for is not this device's to
/// keep in step, and is left as it is.
fn pairs<'a>(
    places: &[(String, PathBuf)],
    local: &'a [LocalFile],
    remote: &'a [CloudFile],
) -> BTreeMap<String, Pair<'a>> {
    let mut all: BTreeMap<String, Pair> = BTreeMap::new();
    for file in local {
        all.entry(key(&file.name)).or_insert(Pair { here: None, there: None }).here = Some(file);
    }
    let here_too = |name: &str| name.split_once('/').is_some_and(|(place, _)| places.iter().any(|(p, _)| p == place));
    for file in remote.iter().filter(|file| here_too(&file.name)) {
        all.entry(key(&file.name)).or_insert(Pair { here: None, there: None }).there = Some(file);
    }
    all
}

fn changes_of(pairs: &BTreeMap<String, Pair>, agreed: &Agreed) -> Changes {
    let mut found = Changes::default();
    for (name, pair) in pairs {
        let was = agreed.files.get(name);
        let here = pair.here.is_some_and(|file| was.is_none_or(|(sum, _)| *sum != file.sum));
        let there = pair.there.is_some_and(|file| was.is_none_or(|(_, hash)| *hash != file.hash));
        match (here, there) {
            (true, true) => found.both.push(name.clone()),
            (true, false) => found.here.push(name.clone()),
            (false, true) => found.there.push(name.clone()),
            (false, false) => {}
        }
    }
    found
}

/// What there is of a game's saves on each side, and what changed, without moving
/// anything: for saying how things stand.
pub fn look(http: &dyn Http, cloud: &Cloud, places: &[(String, PathBuf)], agreed_file: &Path) -> Result<Looked> {
    let local = on_device(places)?;
    let remote = list(http, cloud)?;
    let pairs = pairs(places, &local, &remote);
    let changes = changes_of(&pairs, &Agreed::read(agreed_file));
    let there = pairs.values().filter(|pair| pair.there.is_some()).count();
    Ok(Looked { here: local.len(), there, changes })
}

/// How a game's saves stand, as [`look`] found them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Looked {
    /// Files of saves on this device, and in the cloud.
    pub here: usize,
    pub there: usize,
    pub changes: Changes,
}

/// The game's folder in the Windows it was set up in (`…/drive_c/GOG Games/<game>`),
/// found by the file GOG's installer leaves in it.
pub fn install_folder(prefix: &Path, game: u64) -> Option<PathBuf> {
    let games = prefix.join("drive_c").join("GOG Games"); // (not shown)
    std::fs::read_dir(games)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .find(|folder| folder.join(format!("goggame-{game}.info")).is_file())
}

/// The folder of Windows' user in a Windows set up through Proton.
pub fn windows_user(prefix: &Path) -> PathBuf {
    prefix.join("drive_c").join("users").join("steamuser") // (not shown)
}

/// How a sync goes about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keep {
    /// Each side's changes go to the other; where both changed, nothing at all is
    /// moved, and the person is to be asked.
    Ask,
    /// Of the files that changed on both sides, this device's are kept: they go to
    /// the cloud, and what the cloud had in their place is copied here first. Every
    /// other file goes where it would anyway.
    ThisDevice,
    /// Of the files that changed on both sides, the cloud's are kept: they come
    /// here, and what was here in their place is copied first. Every other file goes
    /// where it would anyway.
    TheCloud,
    /// Only what changed here alone is sent, and nothing here is replaced: after a
    /// game has ended, when it may still be writing.
    SendOnly,
}

/// How a sync ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Synced {
    /// This many files went to the cloud, and this many came here. Where anything
    /// was put aside first, `kept_aside` says where.
    Moved { sent: usize, fetched: usize, kept_aside: Option<PathBuf> },
    /// Both changed: nothing was moved, and the person is to be asked.
    BothChanged { files: usize },
}

/// Bring this device's saves of one game and the cloud's into step.
///
/// `places` are the game's save folders on this device by GOG's names for them;
/// `agreed_file` is where what both last held is kept, written after each file that
/// moves (a sync cut short leaves no false disagreement behind); `aside` is the
/// folder copies are put in, before anything on either side is replaced. Nothing is
/// removed on either side.
#[allow(clippy::too_many_arguments)]
pub fn sync(
    http: &dyn Http,
    cloud: &Cloud,
    places: &[(String, PathBuf)],
    agreed_file: &Path,
    aside: &Path,
    keep: Keep,
    now: &str,
) -> Result<Synced> {
    let mut agreed = Agreed::read(agreed_file);
    let local = on_device(places)?;
    let remote = list(http, cloud)?;
    let pairs = pairs(places, &local, &remote);
    let found = changes_of(&pairs, &agreed);
    let mut copies = Copies { into: aside.to_path_buf(), stamp: None };
    let mut moved = (0, 0);
    let result = (|| -> Result<Option<Synced>> {
        // Changed on both sides: the same after all (new on both, or changed to the
        // same) is agreed at once, with nothing moved.
        let mut both = Vec::new();
        for name in &found.both {
            let pair = &pairs[name];
            let (Some(here), Some(there)) = (pair.here, pair.there) else { continue };
            if same(http, cloud, here, there)? {
                agreed.files.insert(name.clone(), (here.sum.clone(), there.hash.clone()));
            } else {
                both.push(name.clone());
            }
        }
        if !both.is_empty() && keep == Keep::Ask {
            return Ok(Some(Synced::BothChanged { files: both.len() }));
        }
        // What goes which way. A file that changed on one side only goes to the
        // other, as always; the person's choice decides only the files that changed
        // on both, and nothing else. (After a game ends, only what changed here.)
        let (mut sending, mut fetching) = (found.here.clone(), Vec::new());
        match keep {
            Keep::SendOnly => {}
            Keep::Ask => fetching.extend(found.there.iter().cloned()),
            Keep::ThisDevice => {
                fetching.extend(found.there.iter().cloned());
                sending.extend(both.iter().cloned());
            }
            Keep::TheCloud => {
                fetching.extend(found.there.iter().chain(&both).cloned());
            }
        }
        for name in &sending {
            let pair = &pairs[name];
            let Some(here) = pair.here else { continue };
            // Something of the cloud's is replaced: a copy of it comes here first.
            if let Some(there) = pair.there {
                let (bytes, _) = fetch(http, cloud, &there.name)?;
                copies.put("cloud", &there.name, &bytes)?; // (not shown)
            }
            let named = pair.there.map_or(here.name.as_str(), |there| there.name.as_str());
            let bytes = std::fs::read(&here.path)?;
            let hash = send(http, cloud, named, &bytes, now)?;
            agreed.files.insert(name.clone(), (here.sum.clone(), hash));
            agreed.write(agreed_file)?;
            moved.0 += 1;
        }
        for name in &fetching {
            let pair = &pairs[name];
            let Some(there) = pair.there else { continue };
            // Written over this device's own copy where there is one (spelt as it is
            // here), else where the cloud's name says.
            let dest = match pair.here {
                Some(here) => here.path.clone(),
                None => match place_of(places, &there.name) {
                    Some(dest) => dest,
                    None => continue,
                },
            };
            let (bytes, _) = fetch(http, cloud, &there.name)?;
            // Whatever is where it goes is copied first: this device's save, or a file
            // there that was not taken for one (too large to send, say).
            if std::fs::symlink_metadata(&dest).is_ok() {
                let named = pair.here.map_or(there.name.as_str(), |here| here.name.as_str());
                copies.put_file("here", named, &dest)?; // (not shown)
            }
            write_beside(places, &dest, &bytes)?;
            agreed.files.insert(name.clone(), (md5_hex(&bytes), there.hash.clone()));
            agreed.write(agreed_file)?;
            moved.1 += 1;
        }
        Ok(None)
    })();
    // What was agreed so far is kept, whatever happened: a sync cut short leaves
    // only true disagreements behind.
    agreed.write(agreed_file)?;
    copies.prune();
    match result? {
        Some(both) => Ok(both),
        None => Ok(Synced::Moved { sent: moved.0, fetched: moved.1, kept_aside: copies.stamp }),
    }
}

/// Are this device's file and the cloud's the same? By the cloud's checksum where
/// this device's, packed as GOG keeps files, has it; else by fetching the cloud's
/// (a file another program sent may be packed otherwise).
fn same(http: &dyn Http, cloud: &Cloud, here: &LocalFile, there: &CloudFile) -> Result<bool> {
    if pack(&std::fs::read(&here.path)?).1 == there.hash {
        return Ok(true);
    }
    let (bytes, _) = fetch(http, cloud, &there.name)?;
    Ok(md5_hex(&bytes) == here.sum)
}

/// Where a file of the cloud's goes on this device: its place's folder, and the
/// rest of its name inside it, each part spelt as it already is here. `None` for a
/// place this game does not have here.
fn place_of(places: &[(String, PathBuf)], name: &str) -> Option<PathBuf> {
    let (place, rest) = name.split_once('/')?;
    let (_, folder) = places.iter().find(|(named, _)| named == place)?;
    sound_name(name).then(|| rest.split('/').fold(folder.clone(), |at, part| at.join(same_but_for_case(&at, part))))
}

/// Written beside and moved into place: a file half written is never a save. Only
/// inside one of the game's save folders as they really are on disk: never through
/// a link that leads somewhere else.
fn write_beside(places: &[(String, PathBuf)], dest: &Path, bytes: &[u8]) -> Result<()> {
    let outside = || Error::Unsupported("A save would have been written outside the game's save folder.".into());
    let (_, folder) = places.iter().find(|(_, folder)| dest.starts_with(folder)).ok_or_else(outside)?;
    std::fs::create_dir_all(folder)?;
    let real_folder = std::fs::canonicalize(folder)?;
    // The nearest part of the way that is there already must really be inside it.
    let mut nearest = dest.parent().ok_or_else(outside)?.to_path_buf();
    while !nearest.exists() {
        nearest = nearest.parent().ok_or_else(outside)?.to_path_buf();
    }
    if !std::fs::canonicalize(&nearest)?.starts_with(&real_folder) {
        return Err(outside());
    }
    // Not over a link (it could lead anywhere), nor over a folder.
    if std::fs::symlink_metadata(dest).is_ok_and(|there| !there.is_file()) {
        return Err(outside());
    }
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)?;
    }
    // Written under a name of its own, made new (never one that is there already,
    // nor through a link), then moved into place.
    let name = dest.file_name().map(|name| name.to_string_lossy().to_string()).unwrap_or_default();
    let beside = dest.with_file_name(format!(".{name}.{}.from-cloud", std::process::id()));
    let written = (|| -> Result<()> {
        use std::io::Write;
        let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(&beside)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        Ok(())
    })();
    if let Err(e) = written {
        let _ = std::fs::remove_file(&beside);
        return Err(e);
    }
    std::fs::rename(&beside, dest)?;
    Ok(())
}

/// Copies of what is replaced, on either side, kept on this device: in a folder
/// named for the time of the sync (made only when there is something to copy),
/// under `here/` for this device's and `cloud/` for the cloud's.
struct Copies {
    into: PathBuf,
    stamp: Option<PathBuf>,
}

impl Copies {
    fn put(&mut self, side: &str, name: &str, bytes: &[u8]) -> Result<()> {
        let dest = self.place(side, name);
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(dest, bytes)?;
        Ok(())
    }

    /// A copy of a file on disk, however large (copied as it is, not read in whole).
    fn put_file(&mut self, side: &str, name: &str, file: &Path) -> Result<()> {
        let dest = self.place(side, name);
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::copy(file, dest)?;
        Ok(())
    }

    /// Where a copy of `name` goes, the folder for this sync made at the first.
    fn place(&mut self, side: &str, name: &str) -> PathBuf {
        let folder = match &self.stamp {
            Some(folder) => folder.clone(),
            None => {
                let millis =
                    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
                // Of one length, so that their order by name is their order in time.
                let folder = self.into.join(format!("{millis:020}"));
                self.stamp = Some(folder.clone());
                folder
            }
        };
        name.split('/').fold(folder.join(side), |at, part| at.join(part))
    }

    /// Old copies go, but none less than 30 days old, and never the newest ten:
    /// saves are small, and a copy is the only way back from a wrong choice.
    fn prune(&self) {
        const KEPT_DAYS: u128 = 30;
        let Ok(entries) = std::fs::read_dir(&self.into) else { return };
        let mut copies: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
        copies.sort();
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
        // Old by both its name and the folder's own time: a clock once set wrong
        // makes a copy look younger, never older, than it is to both at once.
        let month = KEPT_DAYS * 24 * 60 * 60 * 1000;
        let old = |copy: &PathBuf| {
            let named: Option<u128> =
                copy.file_name().and_then(|name| name.to_str()).and_then(|name| name.parse().ok());
            let touched = std::fs::metadata(copy)
                .and_then(|meta| meta.modified())
                .ok()
                .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|since| since.as_millis());
            match (named, touched) {
                (Some(named), Some(touched)) => {
                    named <= now && touched <= now && now - named > month && now - touched > month
                }
                _ => false,
            }
        };
        let count = copies.len();
        for (at, copy) in copies.iter().enumerate() {
            if count - at > 10 && old(copy) {
                let _ = std::fs::remove_dir_all(copy);
            }
        }
    }
}

#[cfg(test)]
mod tests;
