//! What a GOG account owns, once the person has signed in.
//!
//! GOG signs people in the way its own launcher does: its sign-in page is shown in a
//! browser window, and once the person has signed in there GOG sends that window to
//! an address carrying a one-time code. The store swaps the code for a key and asks
//! GOG which games the account owns. In the settings go the account's number and the
//! ids of what it owns: nothing that could act as the account. The key that lasts is
//! handed to whoever called, to be kept in the system's keyring (`secrets`), so that
//! the account's games can be fetched later without signing in again.
//!
//! The addresses and the launcher's public id are the ones Heroic, Lutris and
//! Minigalaxy use. The sign-in page and the refusal of a wrong code were tried
//! against GOG; the rest could not be without an account, and follows what those
//! launchers do.

use crate::error::{Error, Result};
use crate::http::{url_encode, Http};
use serde::{Deserialize, Serialize};

/// The id and secret of GOG's own launcher, which is what GOG offers other launchers
/// to sign in with. Neither is a secret in practice: both are published.
const CLIENT_ID: &str = "46899977096215655";
const CLIENT_SECRET: &str = "9d85c43b1482497dbbce61f6e4aa173a433796eeae2ca8c5f6129f2dc4de46d9";
const REDIRECT: &str = "https://embed.gog.com/on_login_success?origin=client";

pub const TOKEN_URL: &str = "https://auth.gog.com/token";
pub const OWNED_URL: &str = "https://embed.gog.com/user/data/games";
/// Where GOG says what is on the account's wishlist.
pub const WISHLIST_URL: &str = "https://embed.gog.com/user/wishlist.json";

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Account {
    /// The account's number, as GOG writes it.
    pub user: String,
    /// Ids of what the account owns, sorted.
    pub owned: Vec<u64>,
}

impl Account {
    /// Does the account own this game? `key` is the game's id at GOG.
    pub fn owns_key(&self, key: &str) -> bool {
        key.parse::<u64>().is_ok_and(|id| self.owned.binary_search(&id).is_ok())
    }
}

/// The one-time code in the line the sign-in window handed back.
pub fn code_of(line: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(line.trim()).ok()?;
    let code = value.get("code")?.as_str()?;
    let plain = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    ((8..=400).contains(&code.len()) && code.chars().all(plain)).then(|| code.to_string())
}

/// What Longboard is asked for, by name, to sign the person in to GOG on a TV: it
/// shows GOG's own sign-in page, which a remote can drive there, and with the
/// person's say-so hands back the one-time code that page ends with. Longboard
/// decides what the name means; the store cannot ask it for anything else.
pub const HAND_BACK: &str = "gog-sign-in"; // (not shown)

/// What to pass Longboard for that, the answer to be written to `to`.
pub fn longboard_args(to: &std::path::Path) -> Vec<String> {
    vec![format!("--hand-back={HAND_BACK}"), format!("--hand-back-to={}", to.display())]
}

/// How asking Longboard for a sign-in ended.
#[derive(Debug, PartialEq)]
pub enum HandedBack {
    /// The one-time code GOG's sign-in page ended with.
    Code(String),
    /// The person said no, closed Longboard, or stopped waiting.
    Declined,
    /// This Longboard never said it had taken the request up: it is one from before
    /// it knew how, and is showing a page the store will hear nothing from.
    NotUnderstood,
}

/// Wait for Longboard's answer in `file`. A Longboard that knows what was asked for
/// says so at once, with an empty file `<file>.asked`: one that has not within
/// `understood_within` is too old to answer at all, and the store is told so rather
/// than left waiting. `going` is asked now and then whether to keep waiting.
pub fn await_hand_back(
    file: &std::path::Path,
    understood_within: std::time::Duration,
    limit: std::time::Duration,
    going: &dyn Fn() -> bool,
) -> Result<HandedBack> {
    let started = std::time::Instant::now();
    let mark = std::path::PathBuf::from(format!("{}.asked", file.display()));
    let mut understood = false;
    loop {
        if let Ok(text) = std::fs::read_to_string(file) {
            if crate::steam_account::declined(&text) {
                return Ok(HandedBack::Declined);
            }
            if let Some(code) = code_of(&text) {
                return Ok(HandedBack::Code(code));
            }
            if !text.trim().is_empty() {
                return Err(Error::Parse("Longboard's answer could not be read.".into()));
            }
        }
        if !going() {
            return Ok(HandedBack::Declined);
        }
        understood = understood || mark.exists();
        if !understood && started.elapsed() >= understood_within {
            return Ok(HandedBack::NotUnderstood);
        }
        if started.elapsed() >= limit {
            return Err(Error::Unsupported("Longboard did not answer. Try signing in to GOG again.".into()));
        }
        std::thread::sleep(std::time::Duration::from_millis(300));
    }
}

/// Swap the code for a key and ask what the account owns. With the account comes the
/// key that lasts (GOG's "refresh token"), for whoever called to keep in the system's
/// keyring, and nowhere else: with it Crumpet Store can fetch what the account owns later
/// without asking the person to sign in again. An error where GOG gave none.
pub fn library(http: &dyn Http, code: &str) -> Result<(Account, String)> {
    #[derive(Deserialize)]
    struct Token {
        access_token: String,
        #[serde(default)]
        refresh_token: String,
        #[serde(default)]
        user_id: serde_json::Value,
    }
    #[derive(Deserialize)]
    struct Owned {
        #[serde(default)]
        owned: Vec<u64>,
    }
    let unreadable = || Error::Parse("GOG's answer could not be read.".into());
    let asked = format!(
        "{TOKEN_URL}?client_id={CLIENT_ID}&client_secret={CLIENT_SECRET}&grant_type=authorization_code&code={}&redirect_uri={}",
        url_encode(code),
        url_encode(REDIRECT)
    );
    // What goes wrong is said without the address, which holds the one-time code: an
    // error message is shown, and may be copied into a report.
    let answer = http.get_private(&asked).map_err(|e| match e {
        Error::Status { code, .. } => Error::Status { code, url: TOKEN_URL.to_string() },
        Error::NotFound(_) => Error::NotFound("GOG did not know that sign-in. Try signing in again.".into()),
        Error::PlainHttp { host, .. } => Error::PlainHttp { url: TOKEN_URL.to_string(), host },
        other @ (Error::Network(_) | Error::RateLimited { .. } | Error::Cancelled) => other,
        _ => unreadable(),
    })?;
    let token: Token = serde_json::from_str(&answer).map_err(|_| unreadable())?;
    let user = match &token.user_id {
        serde_json::Value::String(text) => text.clone(),
        serde_json::Value::Number(n) => n.to_string(),
        _ => String::new(),
    };
    if token.access_token.is_empty() || user.len() > 30 || !user.chars().all(|c| c.is_ascii_digit()) {
        return Err(unreadable());
    }
    let answer = http.get_signed(OWNED_URL, &format!("Bearer {}", token.access_token))?;
    let mut owned = serde_json::from_str::<Owned>(&answer).map_err(|_| unreadable())?.owned;
    owned.sort_unstable();
    owned.dedup();
    // Whatever letters and signs GOG writes its keys in, as long as it is one unbroken
    // word of them. With none, there is nothing to stay signed in with: said, not
    // passed over, or the person would be told they are signed in when they are not.
    let lasting = token.refresh_token;
    if lasting.is_empty() || lasting.len() > 4000 || !lasting.chars().all(|c| c.is_ascii_graphic()) {
        return Err(unreadable());
    }
    Ok((Account { user, owned }, lasting))
}

/// The ids of the games on the account's wishlist, asked with a working key.
pub fn wishlist(http: &dyn Http, access: &str) -> Result<Vec<u64>> {
    let answer = http.get_signed(WISHLIST_URL, &format!("Bearer {access}"))?;
    crate::wishlist::gog_ids(&answer).ok_or_else(|| Error::Parse("GOG's answer could not be read.".into()))
}

/// GOG's two keys to an account: the one that works for an hour, and the one that
/// lasts, with which the next pair is asked for.
/// (It cannot be printed, on purpose: a line written to find a fault would spill them.)
pub struct Keys {
    pub access: String,
    pub lasting: String,
}

/// Swap the key that lasts for a working one. GOG gives a new lasting key with every
/// such swap, and the old one stops working: whoever called keeps the new one in place
/// of the old (in the system's keyring, see `secrets`) before doing anything else, or
/// the person is signed out at the next start.
pub fn renew(http: &dyn Http, lasting: &str) -> Result<Keys> {
    #[derive(Deserialize)]
    struct Token {
        access_token: String,
        refresh_token: String,
    }
    let unreadable = || Error::Parse("GOG's answer could not be read.".into());
    let asked = format!(
        "{TOKEN_URL}?client_id={CLIENT_ID}&client_secret={CLIENT_SECRET}&grant_type=refresh_token&refresh_token={}",
        url_encode(lasting)
    );
    // (Said without the address, which holds the key.)
    let answer = http.get_private(&asked).map_err(|e| match e {
        // GOG no longer takes the key: signed out there, or the key was used elsewhere.
        Error::Status { code: 400 | 401, .. } => {
            Error::Unsupported("GOG no longer knows this sign-in. Sign in to GOG again in Settings.".into())
        }
        Error::Status { code, .. } => Error::Status { code, url: TOKEN_URL.to_string() },
        Error::PlainHttp { host, .. } => Error::PlainHttp { url: TOKEN_URL.to_string(), host },
        other @ (Error::Network(_) | Error::RateLimited { .. } | Error::Cancelled) => other,
        _ => unreadable(),
    })?;
    let token: Token = serde_json::from_str(&answer).map_err(|_| unreadable())?;
    let word = |key: &str| !key.is_empty() && key.len() <= 4000 && key.chars().all(|c| c.is_ascii_graphic());
    if !word(&token.access_token) || !word(&token.refresh_token) {
        return Err(unreadable());
    }
    Ok(Keys { access: token.access_token, lasting: token.refresh_token })
}

/// One file of an installer, as GOG lists it for anyone: what it is called there, how
/// large it is, and the address that, asked with the account's key, says where the
/// file itself is. The size is rounded up to whole megabytes [every one of the 589
/// sizes listed for one real account's games was, 2026-12-04]: good for saying how
/// much is to come, not for telling whether a file is whole.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Part {
    /// A text for an installer's files, a number for what comes with a game.
    #[serde(deserialize_with = "text_or_number")]
    pub id: String,
    #[serde(default)]
    pub size: u64,
    pub downlink: String,
}

fn text_or_number<'de, D: serde::Deserializer<'de>>(said: D) -> std::result::Result<String, D::Error> {
    match serde_json::Value::deserialize(said)? {
        serde_json::Value::String(text) => Ok(text),
        serde_json::Value::Number(number) => Ok(number.to_string()),
        _ => Err(serde::de::Error::custom("neither a text nor a number")),
    }
}

/// An installer of a game: for one system, in one language, in one or more files.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Installer {
    /// `windows`, `mac` or `linux`, as GOG writes them.
    #[serde(default)]
    pub os: String,
    /// `en`, `de`: GOG's own short names.
    #[serde(default)]
    pub language: String,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub total_size: u64,
    #[serde(default)]
    pub files: Vec<Part>,
}

/// GOG's own address for what it has to say of a game, downloads included. Public:
/// asked without any key.
pub fn product_url(id: u64) -> String {
    format!("https://api.gog.com/products/{id}?expand=downloads")
}

/// The installers of a game, from what [`product_url`] answered. Only files whose
/// address is GOG's own for that very game are kept: the account's key is sent to
/// that address, and to no other.
pub fn installers(id: u64, answer: &str) -> Result<Vec<Installer>> {
    #[derive(Deserialize)]
    struct Product {
        #[serde(default)]
        downloads: Option<Downloads>,
    }
    #[derive(Deserialize)]
    struct Downloads {
        #[serde(default)]
        installers: Vec<Installer>,
    }
    let product: Product =
        serde_json::from_str(answer).map_err(|_| Error::Parse("GOG's answer could not be read.".into()))?;
    let mut found = product.downloads.map(|d| d.installers).unwrap_or_default();
    for installer in &mut found {
        installer.files.retain(|part| is_downlink(id, &part.downlink));
    }
    found.retain(|installer| !installer.files.is_empty());
    Ok(found)
}

/// Something that comes with a game the account owns, to keep beside it: its
/// soundtrack, a manual, an artbook, wallpapers. Nothing to install.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Extra {
    pub id: u64,
    /// GOG's own words for it: "soundtrack (MP3)", "manual".
    #[serde(default)]
    pub name: String,
    /// What kind it is, as GOG groups them: "audio", "manuals", "wallpapers".
    #[serde(default, rename = "type")]
    pub kind: String,
    /// How many files it is, as GOG counts them (wallpapers come many to a file).
    #[serde(default)]
    pub count: u32,
    #[serde(default)]
    pub total_size: u64,
    #[serde(default)]
    pub files: Vec<Part>,
}

/// What comes with a game, from what [`product_url`] answered: as for its
/// installers, only files at GOG's own address for that very game are kept.
pub fn extras(id: u64, answer: &str) -> Result<Vec<Extra>> {
    #[derive(Deserialize)]
    struct Product {
        #[serde(default)]
        downloads: Option<Downloads>,
    }
    #[derive(Deserialize)]
    struct Downloads {
        #[serde(default)]
        bonus_content: Vec<serde_json::Value>,
    }
    let product: Product =
        serde_json::from_str(answer).map_err(|_| Error::Parse("GOG's answer could not be read.".into()))?;
    // One that GOG words oddly is passed over, not the rest.
    let mut found: Vec<Extra> = product
        .downloads
        .map(|d| d.bonus_content)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|one| serde_json::from_value::<Extra>(one).ok())
        .collect();
    for extra in &mut found {
        extra.files.retain(|part| is_downlink(id, &part.downlink));
        extra.name = extra.name.trim().chars().take(100).collect();
    }
    found.retain(|extra| !extra.files.is_empty() && !extra.name.is_empty());
    Ok(found)
}

/// Is this GOG's own address for a file of this game? The only kind the account's key
/// is ever sent to.
fn is_downlink(id: u64, address: &str) -> bool {
    let Some(rest) = address.strip_prefix(&format!("https://api.gog.com/products/{id}/downlink/")) else {
        return false;
    };
    let plain = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '/';
    !rest.is_empty() && rest.len() <= 200 && rest.chars().all(plain) && !rest.contains("//") && !rest.starts_with('/')
}

/// Where a file really is, and where GOG says what it should add up to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub url: String,
    /// The address of a small file naming the download's MD5; empty where GOG gave none.
    pub checksum: String,
}

/// Ask GOG, with the account's working key, where one file of an installer is. The
/// answer is good for a short while only: asked for just before the download.
pub fn place_of(http: &dyn Http, id: u64, part: &Part, access: &str) -> Result<Place> {
    #[derive(Deserialize)]
    struct Answer {
        downlink: String,
        #[serde(default)]
        checksum: String,
    }
    if !is_downlink(id, &part.downlink) {
        return Err(Error::Unsupported("That is not an address of GOG's for this game.".into()));
    }
    let answer = http.get_signed(&part.downlink, &format!("Bearer {access}")).map_err(|e| match e {
        Error::Status { code: 401 | 403, .. } => {
            Error::Unsupported("GOG says this account does not own that game, or is signed out.".into())
        }
        other => other,
    })?;
    let unreadable = || Error::Parse("GOG's answer could not be read.".into());
    let answer: Answer = serde_json::from_str(&answer).map_err(|_| unreadable())?;
    // Fetched over https like everything else; where it is, is GOG's to say (its files
    // are on several hosts of its own and of the networks that carry them).
    let fine = |url: &str| url.starts_with("https://") && url.len() <= 2000 && !url.chars().any(char::is_whitespace);
    if !fine(&answer.downlink) || !(answer.checksum.is_empty() || fine(&answer.checksum)) {
        return Err(unreadable());
    }
    Ok(Place { url: answer.downlink, checksum: answer.checksum })
}

/// The MD5 GOG's small checksum file gives for the whole download, in small letters:
/// `<file name="…" md5="…" chunks="…" …>`.
pub fn md5_in(checksums: &str) -> Option<String> {
    let file = &checksums[checksums.find("<file ")?..];
    let file = &file[..file.find('>')?];
    let said = &file[file.find(" md5=\"")? + 6..];
    let md5 = &said[..said.find('"')?];
    (md5.len() == 32 && md5.chars().all(|c| c.is_ascii_hexdigit())).then(|| md5.to_ascii_lowercase())
}

/// How long the download is, to the byte, where the same small file says
/// (`total_size="…"`). The listing's own sizes are rounded; this one is not.
pub fn size_in(checksums: &str) -> Option<u64> {
    let file = &checksums[checksums.find("<file ")?..];
    let file = &file[..file.find('>')?];
    let said = &file[file.find(" total_size=\"")? + 13..];
    said[..said.find('"')?].parse().ok().filter(|size| *size > 0)
}

/// What a download is called, from where it is: the last part of the address, before
/// any `?`, made safe to be a file's name. `None` where that leaves nothing usable.
///
/// The address writes some letters as `%28`: read back as what they stand for first.
/// [The first real Windows installer was refused without this: its name has brackets
/// in it, and GOG's address spells them `%28` and `%29`.] A letter that is then not
/// one of the plain ones becomes `_`; one that could lead out of the folder (a slash,
/// either way) is a name not taken at all.
pub fn file_name(url: &str) -> Option<String> {
    let path = url.split(['?', '#']).next()?;
    // (A `+` stays a `+` here: the decoder would make it a space.)
    let last = crate::torrent::percent_decoded(&path.rsplit('/').next()?.replace('+', "%2B"));
    if last.chars().any(|c| matches!(c, '/' | '\\') || c.is_control()) {
        return None;
    }
    let name: String = last
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '(' | ')') { c } else { '_' })
        .collect();
    // Not a name Windows keeps for itself, nor one that ends as Windows would cut it,
    // nor one Crumpet Store uses beside a download for what has come of it so far.
    let stem = name.split('.').next().unwrap_or_default().to_ascii_uppercase();
    let kept_by_windows = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.ends_with(|c: char| c.is_ascii_digit()));
    let ours = name.ends_with(".part") || name.ends_with(".coming");
    let fits = !name.is_empty() && name.len() <= 150 && !name.starts_with('.') && !name.ends_with('.');
    (fits && !kept_by_windows && !ours).then_some(name)
}

/// The account's working key, lent for the length of one install. An install is
/// carried out far from where sign-ins are kept (`secrets`), by a step that is given
/// the file to install and little else: whoever starts it renews the key, lends it
/// here, and takes it back when the install is over. Kept in memory only.
static LENT: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// Lend the working key to the install about to start.
pub fn lend(access: &str) {
    *LENT.lock().unwrap() = Some(access.to_string());
}

/// The install is over: the key is no longer there to be used.
pub fn take_back() {
    *LENT.lock().unwrap() = None;
}

/// The working key, while one is lent.
pub fn lent() -> Option<String> {
    LENT.lock().unwrap().clone()
}

/// The MD5 of a file, in small letters, read a piece at a time: these files run to
/// gigabytes. `going` is asked now and then whether to carry on.
fn md5_of(file: &std::path::Path, going: &mut dyn FnMut() -> bool) -> Result<String> {
    use md5::Digest;
    use std::io::Read;
    let mut opened = std::fs::File::open(file)?;
    let mut sum = md5::Md5::new();
    let mut piece = vec![0u8; 1024 * 1024];
    loop {
        let read = opened.read(&mut piece)?;
        if read == 0 {
            break;
        }
        sum.update(&piece[..read]);
        if !going() {
            return Err(Error::Cancelled);
        }
    }
    Ok(crate::http::hex(&sum.finalize()))
}

/// Fetch every file of an installer into `folder`, each checked against what GOG says
/// it adds up to, and say where they are, in GOG's order (the first is the one to
/// run). `progress` is told how much of the whole installer has come.
///
/// The sum is GOG's own, fetched from where GOG says, as the file is: it tells a
/// download that broke on the way, not one GOG itself got wrong or was made to send.
///
/// A file that is already there, whole and adding up, is not fetched again; one that
/// was cut off is carried on from where it stopped. So a download of many gigabytes
/// that fails near the end, or is paused, costs only what is still missing the next
/// time. One that does not add up is removed: half a game is worse than none.
pub fn fetch(
    http: &dyn Http,
    id: u64,
    installer: &Installer,
    access: &str,
    folder: &std::path::Path,
    progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<Vec<std::path::PathBuf>> {
    fetch_parts(http, id, installer, access, folder, progress, false)
}

/// The same for what comes with a game (see [`Extra`]): GOG names a sum for each of
/// its files, as for an installer's, but keeps none at that address for most of
/// them. [Seen 2026-12-07 for every one of a game's four extras.] A sum GOG has no
/// file for is taken as none: such a file is not a program, and comes over https
/// from GOG's own servers. One that is there and does not add up is still refused.
pub fn fetch_extra(
    http: &dyn Http,
    id: u64,
    extra: &Installer,
    access: &str,
    folder: &std::path::Path,
    progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<Vec<std::path::PathBuf>> {
    fetch_parts(http, id, extra, access, folder, progress, true)
}

fn fetch_parts(
    http: &dyn Http,
    id: u64,
    installer: &Installer,
    access: &str,
    folder: &std::path::Path,
    progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
    no_sum_is_none: bool,
) -> Result<Vec<std::path::PathBuf>> {
    std::fs::create_dir_all(folder)?;
    let listed = installer.files.iter().fold(0u64, |sum, part| sum.saturating_add(part.size));
    let whole = listed.max(installer.total_size).max(1);
    let mut before = 0u64;
    let mut fetched: Vec<std::path::PathBuf> = Vec::new();
    for part in &installer.files {
        // Asked for just before it is wanted: the answer is good for a short while.
        let place = place_of(http, id, part, access)?;
        let unnamed = || Error::Unsupported("GOG named a file in a way Crumpet Store will not save it under.".into());
        let name = file_name(&place.url).ok_or_else(unnamed)?;
        let dest = folder.join(&name);
        // Two files of one installer under one name: the second would take the
        // place of the first, or be taken for it.
        if fetched.contains(&dest) {
            return Err(unnamed());
        }
        // What goes wrong fetching is said without where the file is: that address
        // carries a pass good for a short while, and a message may be copied on.
        let quietly = |e: Error| match e {
            Error::Cancelled => Error::Cancelled,
            Error::Status { code, .. } => Error::Status { code, url: part.downlink.clone() },
            Error::NotFound(_) => Error::NotFound(format!("Nothing was found at {}", part.downlink)),
            other @ (Error::Network(_) | Error::RateLimited { .. }) => other,
            _ => Error::Unsupported(format!("{name} could not be fetched from GOG. Try again.")),
        };
        // A checksum GOG gave an address for and that cannot be read is not the same
        // as none: the file is not taken unchecked. With the sum comes the file's
        // length to the byte, which the listing does not give.
        let wanted = match place.checksum.is_empty() {
            true => None,
            false => match http.get(&place.checksum) {
                Err(Error::NotFound(_) | Error::Status { code: 404, .. }) if no_sum_is_none => None,
                said => {
                    let said = said.map_err(quietly)?;
                    let md5 = md5_in(&said).ok_or_else(|| Error::Parse("GOG's answer could not be read.".into()))?;
                    Some((md5, size_in(&said)))
                }
            },
        };
        let mut tell = |here: u64| progress(before.saturating_add(here).min(whole), Some(whole));
        // As long as GOG says it is, to the byte, and adding up: where GOG gives a sum.
        let whole_file = |file: &std::path::Path, tell: &mut dyn FnMut(u64) -> bool| -> Result<bool> {
            let size = file.metadata().map(|meta| meta.len()).unwrap_or(0);
            if size == 0 {
                return Ok(false);
            }
            match &wanted {
                Some((_, Some(exact))) if size != *exact => Ok(false),
                Some((md5, _)) => Ok(md5_of(file, &mut || tell(size))? == *md5),
                None => Ok(true),
            }
        };
        // Here already under its own name: only a file that was checked gets that
        // name (see below), so it is kept, once it is seen to be whole still.
        if !whole_file(&dest, &mut tell)? {
            // Fetched under another name, and given its own only when it has been
            // checked: stopped in between, nothing is left looking like the file.
            let coming = folder.join(format!("{name}.coming"));
            http.download_resuming(&place.url, &coming, &mut |done, _| tell(done)).map_err(quietly)?;
            let arrived = whole_file(&coming, &mut tell);
            if !matches!(arrived, Ok(true)) {
                let _ = std::fs::remove_file(&coming);
                arrived?;
                return Err(Error::Unsupported(format!(
                    "{name} did not arrive as GOG says it should be. It was removed; try again."
                )));
            }
            std::fs::rename(&coming, &dest)?;
        }
        before = before.saturating_add(part.size);
        fetched.push(dest);
    }
    progress(whole, Some(whole));
    Ok(fetched)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_comes_with_a_game_is_read_from_gogs_own_addresses_only() {
        let answer = r#"{"id":7,"downloads":{"installers":[],"bonus_content":[
            {"id":11,"name":" soundtrack (MP3) ","type":"audio","count":1,"total_size":314572800,
             "files":[{"id":11,"size":314572800,"downlink":"https://api.gog.com/products/7/downlink/product_bonus/11"}]},
            {"id":12,"name":"wallpapers","type":"wallpapers","count":18,"total_size":100663296,
             "files":[{"id":12,"size":100663296,"downlink":"https://example.org/products/7/downlink/product_bonus/12"}]},
            {"id":13,"name":"manual","type":"manuals","files":[
             {"id":13,"size":5,"downlink":"https://api.gog.com/products/8/downlink/product_bonus/13"}]},
            {"id":"odd"}]}}"#;
        let found = extras(7, answer).unwrap();
        // Another site's address, or another game's, is dropped with what it was for;
        // one GOG words oddly is passed over.
        assert_eq!(found.len(), 1);
        assert_eq!(
            (found[0].id, found[0].name.as_str(), found[0].kind.as_str(), found[0].count),
            (11, "soundtrack (MP3)", "audio", 1)
        );
        assert_eq!(found[0].total_size, 314_572_800);
        assert!(extras(7, r#"{"downloads":null}"#).unwrap().is_empty());
        assert!(extras(7, "<html>").is_err());
    }

    #[test]
    fn longboards_answer_is_a_code_a_no_or_silence_from_one_too_old() {
        use std::time::Duration;
        let dir = std::env::temp_dir().join(format!("bilby-gog-hand-back-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("gog.json");
        let (soon, long) = (Duration::from_millis(40), Duration::from_secs(5));
        assert_eq!(
            longboard_args(&file),
            ["--hand-back=gog-sign-in".to_string(), format!("--hand-back-to={}", file.display())]
        );
        // Never a word, not even that it was asked: a Longboard from before it knew how.
        assert_eq!(await_hand_back(&file, soon, long, &|| true).unwrap(), HandedBack::NotUnderstood);
        // It said it was asked, and the person is taking their time: waited for, until
        // whoever asked stops waiting.
        std::fs::write(dir.join("gog.json.asked"), b"").unwrap();
        let asked = std::cell::Cell::new(0);
        let still = || {
            asked.set(asked.get() + 1);
            asked.get() < 3
        };
        assert_eq!(await_hand_back(&file, soon, long, &still).unwrap(), HandedBack::Declined);
        assert!(asked.get() >= 3, "it went on waiting past the time a too-old one is given");
        // And then never answers at all.
        assert!(await_hand_back(&file, soon, Duration::from_millis(400), &|| true).is_err());
        // A yes, a no, and something that is neither.
        std::fs::write(&file, r#"{"code":"Abc_123-xyz"}"#).unwrap();
        assert_eq!(await_hand_back(&file, soon, long, &|| true).unwrap(), HandedBack::Code("Abc_123-xyz".to_string()));
        std::fs::write(&file, r#"{"declined":true}"#).unwrap();
        assert_eq!(await_hand_back(&file, soon, long, &|| true).unwrap(), HandedBack::Declined);
        std::fs::write(&file, r#"{"code":"x y"}"#).unwrap();
        assert!(await_hand_back(&file, soon, long, &|| true).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
    use std::path::Path;
    use std::sync::Mutex;

    #[derive(Default)]
    struct Gog {
        asked: Mutex<Vec<String>>,
        /// What a download holds, and what its checksum file says it adds up to.
        sends: Mutex<Vec<u8>>,
        md5: Mutex<String>,
    }

    impl Http for Gog {
        fn get(&self, url: &str) -> Result<String> {
            // The small file that says what a download adds up to.
            if url.ends_with(".xml?token=abc") {
                self.asked.lock().unwrap().push(url.to_string());
                let md5 = self.md5.lock().unwrap().clone();
                // As GOG answers for most extras: it names a sum it keeps no file of.
                if md5 == "none kept" {
                    return Err(Error::Status { code: 404, url: url.to_string() });
                }
                // The same, as Crumpet Store's own connection words a 404.
                if md5 == "nothing there" {
                    return Err(Error::NotFound(url.to_string()));
                }
                return Ok(format!(
                    r#"<file name="setup" available="1" md5="{md5}" chunks="1" total_size="11"></file>"#
                ));
            }
            Err(Error::NotFound(url.to_string()))
        }
        fn download(&self, url: &str, dest: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
            if url.starts_with("https://gog-cdn.example.net/") {
                self.asked.lock().unwrap().push(format!("download {}", url.split('?').next().unwrap_or(url)));
                std::fs::write(dest, self.sends.lock().unwrap().as_slice())?;
                return Ok(String::new());
            }
            Err(Error::NotFound(url.to_string()))
        }
        fn get_private(&self, url: &str) -> Result<String> {
            self.asked.lock().unwrap().push(url.to_string());
            if url.contains("grant_type=refresh_token") {
                return if url.contains("refresh_token=lasting-1") {
                    Ok(r#"{"expires_in":3600,"access_token":"WORKING","refresh_token":"lasting-2","user_id":"1"}"#
                        .into())
                } else {
                    Err(Error::Status { code: 400, url: url.to_string() })
                };
            }
            if url.contains("code=code-without-a-lasting-key") {
                return Ok(r#"{"access_token":"KEY","user_id":"48628349957132247"}"#.into());
            }
            if url.contains("code=good-code-1") {
                Ok(r#"{"expires_in":3600,"token_type":"bearer","access_token":"KEY","user_id":"48628349957132247","refresh_token":"R"}"#.into())
            } else {
                Err(Error::Status { code: 400, url: TOKEN_URL.to_string() })
            }
        }
        fn get_signed(&self, url: &str, authorization: &str) -> Result<String> {
            self.asked.lock().unwrap().push(format!("{url} as {authorization}"));
            if url.contains("/downlink/") {
                return match authorization {
                    "Bearer WORKING" => Ok(r#"{"downlink":"https://gog-cdn.example.net/secure/offline/game/setup_game_1.0_(64bit)_(12345).exe?token=abc","checksum":"https://gog-cdn.example.net/secure/offline/game/setup_game.exe.xml?token=abc"}"#.into()),
                    _ => Err(Error::Status { code: 403, url: url.to_string() }),
                };
            }
            Ok(r#"{"owned":[1207658924,1,1207658924,1495134320]}"#.into())
        }
    }

    #[test]
    fn a_code_becomes_the_list_of_what_the_account_owns() {
        let gog = Gog::default();
        let (account, lasting) = library(&gog, "good-code-1").unwrap();
        assert_eq!(lasting, "R", "the key that lasts is handed over, to be kept in the keyring");
        assert_eq!(account.user, "48628349957132247");
        assert_eq!(account.owned, [1, 1207658924, 1495134320]);
        assert!(account.owns_key("1207658924") && !account.owns_key("2") && !account.owns_key("x"));
        let asked = gog.asked.lock().unwrap();
        assert!(asked[0].starts_with("https://auth.gog.com/token?client_id=46899977096215655&"));
        assert!(asked[0].contains("redirect_uri=https%3A%2F%2Fembed.gog.com%2Fon_login_success%3Forigin%3Dclient"));
        assert_eq!(asked[1], "https://embed.gog.com/user/data/games as Bearer KEY");
        // Nothing that could act as the account is in what goes into the settings file:
        // the account's number and what it owns, and no more.
        let kept: serde_json::Value = serde_json::to_value(&account).unwrap();
        let fields: Vec<&String> = kept.as_object().unwrap().keys().collect();
        assert_eq!(fields, ["owned", "user"]);
    }

    #[test]
    fn a_refused_code_is_an_error_and_an_odd_line_is_no_code() {
        assert!(library(&Gog::default(), "wrong-code").is_err());
        // An answer with no lasting key is not a sign-in: there is nothing to keep.
        assert!(library(&Gog::default(), "code-without-a-lasting-key").is_err());
        assert_eq!(code_of(r#"{"code":"Abc_123-xyz"}"#).as_deref(), Some("Abc_123-xyz"));
        assert!(code_of(r#"{"code":"a b"}"#).is_none());
        assert!(code_of(r#"{"code":"short"}"#).is_none());
        assert!(code_of("not json").is_none());
    }

    #[test]
    fn the_lasting_key_is_swapped_for_a_working_one_and_a_new_lasting_one() {
        let gog = Gog::default();
        let keys = renew(&gog, "lasting-1").unwrap();
        assert_eq!((keys.access.as_str(), keys.lasting.as_str()), ("WORKING", "lasting-2"));
        assert!(gog.asked.lock().unwrap()[0].starts_with("https://auth.gog.com/token?client_id=46899977096215655&"));
        // A key GOG no longer takes: said in words, and never with the key in them.
        let refused = renew(&gog, "lasting-old").err().expect("refused").to_string();
        assert!(refused.contains("Sign in to GOG again"), "{refused}");
        assert!(!refused.contains("lasting-old") && !refused.contains("refresh_token"), "{refused}");
    }

    /// As GOG answers for a game, cut down: an installer in two files for Windows, one
    /// for Linux, and one whose file is said to be somewhere that is not GOG's.
    const PRODUCT: &str = r#"{"id":7,"title":"A Game","downloads":{"installers":[
        {"id":"installer_windows_en","os":"windows","language":"en","version":"1.5","total_size":4293918720,"files":[
            {"id":"en1installer0","size":1048576,"downlink":"https://api.gog.com/products/7/downlink/installer/en1installer0"},
            {"id":"en1installer1","size":4292870144,"downlink":"https://api.gog.com/products/7/downlink/installer/en1installer1"}]},
        {"id":"installer_linux_en","os":"linux","language":"en","version":"1.5","total_size":900,"files":[
            {"id":"en3installer0","size":900,"downlink":"https://api.gog.com/products/7/downlink/installer/en3installer0"}]},
        {"id":"installer_mac_en","os":"mac","language":"en","total_size":5,"files":[
            {"id":"x","size":5,"downlink":"https://example.org/products/7/downlink/installer/x"},
            {"id":"y","size":5,"downlink":"https://api.gog.com/products/8/downlink/installer/y"},
            {"id":"z","size":5,"downlink":"https://api.gog.com/products/7/downlink/../../user/data"}]}
    ],"patches":[],"language_packs":[]}}"#;

    #[test]
    fn a_games_installers_are_read_and_only_gogs_own_addresses_for_it_are_kept() {
        assert_eq!(product_url(7), "https://api.gog.com/products/7?expand=downloads");
        let found = installers(7, PRODUCT).unwrap();
        assert_eq!(
            found.iter().map(|i| (i.os.as_str(), i.files.len())).collect::<Vec<_>>(),
            [("windows", 2), ("linux", 1)]
        );
        assert_eq!(found[0].files[1].size, 4292870144);
        assert_eq!(found[0].version.as_deref(), Some("1.5"));
        // Read as another game's, none of these addresses is that game's own.
        assert!(installers(9, PRODUCT).unwrap().is_empty());
        assert!(installers(7, "not json").is_err());
        assert!(installers(7, r#"{"id":7}"#).unwrap().is_empty(), "a game with nothing to download");
    }

    #[test]
    fn the_accounts_key_goes_to_gogs_address_for_that_game_and_nowhere_else() {
        let gog = Gog::default();
        let part = installers(7, PRODUCT).unwrap().remove(0).files.remove(0);
        let place = place_of(&gog, 7, &part, "WORKING").unwrap();
        assert!(place.url.starts_with("https://gog-cdn.example.net/secure/offline/game/setup_game_1.0"));
        assert!(place.checksum.ends_with(".xml?token=abc"));
        assert_eq!(
            *gog.asked.lock().unwrap(),
            ["https://api.gog.com/products/7/downlink/installer/en1installer0 as Bearer WORKING"]
        );
        // An address that is not GOG's for this game is not asked at all.
        for elsewhere in [
            "https://example.org/products/7/downlink/installer/x",
            "https://api.gog.com/products/8/downlink/installer/y",
            "http://api.gog.com/products/7/downlink/installer/x",
            "https://api.gog.com/products/7/downlink/installer/x?to=https://example.org",
            "https://api.gog.com.example.org/products/7/downlink/installer/x",
        ] {
            let part = Part { id: "x".into(), size: 1, downlink: elsewhere.into() };
            assert!(place_of(&gog, 7, &part, "WORKING").is_err(), "{elsewhere}");
        }
        assert_eq!(gog.asked.lock().unwrap().len(), 1, "the key went nowhere else");
        // A game the account does not own: said in words.
        let refused = place_of(&gog, 7, &part, "ANOTHER").unwrap_err().to_string();
        assert!(refused.contains("does not own"), "{refused}");
    }

    #[test]
    fn the_checksum_and_the_name_of_a_download_are_read_carefully() {
        let xml = r#"<file name="setup_game_1.0.exe" available="1" notavailablemsg="" md5="0CC175B9C0F1B6A831C399E269772661" chunks="2" timestamp="2024-01-01 00:00:00" total_size="1048576">
            <chunk id="0" from="0" to="524287" method="md5">aaaa</chunk></file>"#;
        assert_eq!(md5_in(xml).as_deref(), Some("0cc175b9c0f1b6a831c399e269772661"));
        assert_eq!(md5_in(r#"<file name="x" md5="short">"#), None);
        assert_eq!(size_in(xml), Some(1048576));
        assert_eq!(size_in(r#"<file name="x" md5="0cc175b9c0f1b6a831c399e269772661">"#), None);
        assert_eq!(md5_in("<html>not it</html>"), None);
        assert_eq!(
            file_name("https://cdn.example.net/secure/a/setup_game_1.0_(64bit)_(12345).exe?token=abc").as_deref(),
            Some("setup_game_1.0_(64bit)_(12345).exe")
        );
        assert_eq!(file_name("https://cdn.example.net/a/game.sh").as_deref(), Some("game.sh"));
        // As GOG's addresses really spell a name with brackets in it.
        assert_eq!(
            file_name("https://cdn.example.net/a/setup_game_1.0_%28a%29_%2812345%29.exe?t=1").as_deref(),
            Some("setup_game_1.0_(a)_(12345).exe")
        );
        // What is not a plain letter is written as one.
        assert_eq!(file_name("https://cdn.example.net/a/na me+%E2%84%A2.exe").as_deref(), Some("na_me__.exe"));
        // Nothing that could leave the folder it is saved in, or hide there.
        for bad in [
            "https://cdn.example.net/a/..",
            "https://cdn.example.net/a/.hidden",
            "https://cdn.example.net/a/",
            "https://cdn.example.net/a/na%2Fme.exe",
            "https://cdn.example.net/a/na%5Cme.exe",
            "https://cdn.example.net/a/%2E%2E",
            "https://cdn.example.net/a/%2Ehidden",
            "https://cdn.example.net/a/na%00me.exe",
        ] {
            assert_eq!(file_name(bad), None, "{bad}");
        }
    }

    #[test]
    fn an_installer_is_fetched_checked_and_not_fetched_twice() {
        // MD5 of "hello world".
        const SUM: &str = "5eb63bbbe01eeed093cb22bb8f5acdc3";
        let gog = Gog::default();
        *gog.sends.lock().unwrap() = b"hello world".to_vec();
        *gog.md5.lock().unwrap() = SUM.to_string();
        let folder = std::env::temp_dir().join(format!("bilby-gog-fetch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let installer = Installer {
            os: "windows".into(),
            language: "en".into(),
            version: None,
            total_size: 11,
            files: vec![Part {
                id: "en1installer0".into(),
                size: 11,
                downlink: "https://api.gog.com/products/7/downlink/installer/en1installer0".into(),
            }],
        };
        let mut seen = Vec::new();
        let files = fetch(&gog, 7, &installer, "WORKING", &folder, &mut |done, of| {
            seen.push((done, of));
            true
        })
        .unwrap();
        assert_eq!(files, [folder.join("setup_game_1.0_(64bit)_(12345).exe")]);
        assert_eq!(std::fs::read(&files[0]).unwrap(), b"hello world");
        assert_eq!(seen.last(), Some(&(11, Some(11))));
        let downloads = |gog: &Gog| gog.asked.lock().unwrap().iter().filter(|a| a.starts_with("download ")).count();
        assert_eq!(downloads(&gog), 1);

        // Asked for again: it is here and adds up, so nothing is downloaded.
        fetch(&gog, 7, &installer, "WORKING", &folder, &mut |_, _| true).unwrap();
        assert_eq!(downloads(&gog), 1);

        // What arrives does not add up: said, and not left behind as if it were the game.
        *gog.sends.lock().unwrap() = b"hello wurld".to_vec();
        std::fs::remove_file(&files[0]).unwrap();
        let wrong = fetch(&gog, 7, &installer, "WORKING", &folder, &mut |_, _| true).expect_err("refused").to_string();
        assert!(wrong.contains("did not arrive as GOG says"), "{wrong}");
        assert!(!files[0].exists() && !folder.join("setup_game_1.0_(64bit)_(12345).exe.coming").exists());

        // An account that does not own the game gets nothing.
        assert!(fetch(&gog, 7, &installer, "ANOTHER", &folder, &mut |_, _| true).is_err());

        // A sum GOG keeps no file of: an installer is refused, what comes with a game
        // is taken as it comes.
        *gog.sends.lock().unwrap() = b"hello world".to_vec();
        *gog.md5.lock().unwrap() = "none kept".to_string();
        let _ = std::fs::remove_file(&files[0]);
        let unchecked = fetch(&gog, 7, &installer, "WORKING", &folder, &mut |_, _| true).expect_err("refused");
        assert!(
            matches!(unchecked, Error::Status { code: 404, .. }),
            "an installer is not taken unchecked: {unchecked}"
        );
        assert!(!files[0].exists());
        for answer in ["none kept", "nothing there"] {
            *gog.md5.lock().unwrap() = answer.to_string();
            let taken = fetch_extra(&gog, 7, &installer, "WORKING", &folder, &mut |_, _| true).unwrap();
            assert_eq!(std::fs::read(&taken[0]).unwrap(), b"hello world");
            std::fs::remove_file(&taken[0]).unwrap();
        }
        // A sum that is there and does not add up: refused for extras too.
        *gog.md5.lock().unwrap() = "0123456789abcdef0123456789abcdef".to_string();
        let mismatch = fetch_extra(&gog, 7, &installer, "WORKING", &folder, &mut |_, _| true).expect_err("refused");
        assert!(mismatch.to_string().contains("did not arrive as GOG says"), "{mismatch}");
        assert!(!files[0].exists());

        // A checksum GOG pointed to and that cannot be read: the file is not taken
        // unchecked, and nothing is left under its name.
        *gog.sends.lock().unwrap() = b"hello world".to_vec();
        *gog.md5.lock().unwrap() = "not a sum".to_string();
        let unread = fetch(&gog, 7, &installer, "WORKING", &folder, &mut |_, _| true).expect_err("refused").to_string();
        assert!(unread.contains("could not be read"), "{unread}");
        assert!(!files[0].exists());

        // Stopped while it is being checked: nothing is left looking like the file.
        *gog.md5.lock().unwrap() = SUM.to_string();
        let stopped = fetch(&gog, 7, &installer, "WORKING", &folder, &mut |_, _| false);
        assert!(matches!(stopped, Err(Error::Cancelled)), "{:?}", stopped.map(|_| ()));
        assert!(!files[0].exists());
        let left: Vec<String> = std::fs::read_dir(&folder)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().to_string())
            .collect();
        assert!(left.is_empty(), "{left:?}");

        // Shorter than GOG's checksum file says it is: not taken, whatever it adds up to.
        *gog.sends.lock().unwrap() = b"hello".to_vec();
        *gog.md5.lock().unwrap() = "5d41402abc4b2a76b9719d911017c592".to_string();
        assert!(fetch(&gog, 7, &installer, "WORKING", &folder, &mut |_, _| true).is_err());
        assert!(!files[0].exists());

        // GOG's listing rounds a file's size up to whole megabytes; the checksum file
        // has it to the byte. A file is whole by the second, whatever the first says.
        // [Found by the first real install: a 6 MB game was refused as not whole.]
        let mut rounded = installer.clone();
        rounded.total_size = 1024 * 1024;
        rounded.files[0].size = 1024 * 1024;
        *gog.sends.lock().unwrap() = b"hello world".to_vec();
        *gog.md5.lock().unwrap() = SUM.to_string();
        let files = fetch(&gog, 7, &rounded, "WORKING", &folder, &mut |_, _| true).unwrap();
        assert_eq!(std::fs::read(&files[0]).unwrap(), b"hello world");
        std::fs::remove_file(&files[0]).unwrap();

        // Two files that GOG gives one name: refused, not written one over the other.
        *gog.sends.lock().unwrap() = b"hello world".to_vec();
        *gog.md5.lock().unwrap() = SUM.to_string();
        let mut twice = installer.clone();
        twice.files.push(Part {
            id: "en1installer1".into(),
            size: 11,
            downlink: "https://api.gog.com/products/7/downlink/installer/en1installer1".into(),
        });
        let same = fetch(&gog, 7, &twice, "WORKING", &folder, &mut |_, _| true).expect_err("refused").to_string();
        assert!(same.contains("will not save it under"), "{same}");
        // A message about a fetch that failed never carries where the file is.
        for said in [wrong, unread, same] {
            assert!(!said.contains("token=") && !said.contains("gog-cdn"), "{said}");
        }
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn only_gogs_own_address_for_the_game_is_one_and_only_a_safe_name_is_a_name() {
        let own = "https://api.gog.com/products/7/downlink/installer/en1installer0";
        assert!(is_downlink(7, own));
        for not in [
            "https://api.gog.com/products/70/downlink/installer/en1installer0",
            "https://API.gog.com/products/7/downlink/installer/x",
            "https://user@api.gog.com/products/7/downlink/installer/x",
            "https://api.gog.com:8443/products/7/downlink/installer/x",
            "https://api.gog.com/products/7/downlink/installer/%2e%2e/x",
            "https://api.gog.com/products/7/downlink//x",
            "https://api.gog.com/products/7/downlink/",
            "https://api.gog.com/products/7/downlink/installer/x#y",
        ] {
            assert!(!is_downlink(7, not), "{not}");
        }
        for bad in ["CON", "nul.exe", "com1.bin", "LPT9", "setup.exe.", "setup.part", "game.sh.coming"] {
            assert_eq!(file_name(&format!("https://cdn.example.net/a/{bad}")), None, "{bad}");
        }
        assert_eq!(file_name("https://cdn.example.net/a/common.bin").as_deref(), Some("common.bin"));
    }
}
