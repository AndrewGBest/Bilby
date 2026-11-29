//! Prowlarr and Jackett: programs the person runs themselves, which search the
//! torrent sites the person set up in them and answer in one voice.
//!
//! The store asks the person's own one, at the address and with the key the person
//! gave, and nowhere else. It carries no sites and names none: which are searched
//! is decided in that program.
//!
//! Three ways of asking are known:
//! - Prowlarr's own search (`/api/v1/search`), which answers in JSON for every site
//!   set up in it at once.
//! - Jackett's "all" address, which answers in Torznab (an RSS feed with a few more
//!   fields) for every site set up in it at once.
//! - Any Torznab address given in full (one ending in `/api`), for one site in
//!   either program or for anything else that speaks Torznab.
//!
//! [Run against Jackett 0.25.57 and Prowlarr 3.1.0 on Linux, each with one site set
//! up: telling which of the two it is, a wrong key, a search, a Torznab address
//! given in full (Jackett's for one site, Prowlarr's for one site), and results that
//! come with only the address of a torrent file. Not tried: a result whose
//! address leads on to a magnet link instead of a file.]

use crate::error::{Error, Result};
use crate::http::{url_encode, Http};
use crate::torrent_search::Found;
use regex::Regex;
use serde::Deserialize;

/// The categories asked for: programs for a computer (which holds its games) and
/// for consoles, by the numbers Newznab and Torznab give them.
const CATEGORIES: [u32; 2] = [4000, 1000];

/// Where the person's Prowlarr or Jackett is, and the key it asks for.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Connection {
    pub address: String,
    pub key: String,
}

/// Which way of asking the address answers to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Prowlarr,
    Jackett,
    /// A Torznab address given in full.
    Torznab,
}

impl Kind {
    /// As it is kept in the settings.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Prowlarr => "prowlarr", // (not shown)
            Kind::Jackett => "jackett",   // (not shown)
            Kind::Torznab => "torznab",   // (not shown)
        }
    }

    pub fn named(name: &str) -> Option<Kind> {
        [Kind::Prowlarr, Kind::Jackett, Kind::Torznab].into_iter().find(|kind| kind.name() == name)
    }

    /// What the person calls it.
    pub fn label(self) -> &'static str {
        match self {
            Kind::Prowlarr => "Prowlarr",
            Kind::Jackett => "Jackett",
            Kind::Torznab => "Torznab",
        }
    }
}

impl Connection {
    /// The address, tidied: a scheme in front, no slash at the end.
    fn base(&self) -> Result<String> {
        let typed = self.address.trim().trim_end_matches('/');
        if typed.is_empty() || typed.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err(Error::Unsupported("That is not an address Prowlarr or Jackett can be at.".to_string()));
        }
        Ok(match typed.starts_with("http://") || typed.starts_with("https://") {
            true => typed.to_string(),
            false => format!("http://{typed}"),
        })
    }

    /// The Torznab address to ask: Jackett's for every site at once, or the one
    /// the person gave in full.
    fn torznab(&self, kind: Kind) -> Result<String> {
        let base = self.base()?;
        Ok(match kind {
            Kind::Jackett => format!("{base}/api/v2.0/indexers/all/results/torznab/api"),
            _ => base,
        })
    }

    fn key(&self) -> String {
        url_encode(self.key.trim())
    }
}

/// Why asking did not work, in words that never hold the address asked: the key is
/// part of it.
fn trouble(e: Error, what: &str) -> Error {
    Error::Unsupported(match e {
        Error::Status { code: 401 | 403, .. } => {
            format!("{what} turned the key away. Copy the API key from its settings.")
        }
        Error::Status { code, .. } => format!("{what} answered with an error ({code})."),
        Error::NotFound(_) => format!("Something answers at that address, but not as {what} does."),
        _ => format!("{what} could not be reached at that address. Is it running?"),
    })
}

/// Find out which of the three the address is, and that the key is right. Answers
/// with what it is and a word on it for the person ("Prowlarr 1.30").
pub fn check(http: &dyn Http, connection: &Connection) -> Result<(Kind, String)> {
    let base = connection.base()?;
    if connection.key.trim().is_empty() {
        return Err(Error::Unsupported("It needs the API key, which is in the program's own settings.".to_string()));
    }
    // An address given in full is asked as it stands, for what it can do.
    if base.ends_with("/api") {
        let said = http
            .get_private(&format!("{base}?t=caps&apikey={}", connection.key()))
            .map_err(|e| trouble(e, Kind::Torznab.label()))?;
        refused(&said)?;
        return match said.contains("<caps") {
            true => Ok((Kind::Torznab, "Torznab".to_string())),
            false => Err(Error::Unsupported("Something answers at that address, but not in Torznab.".to_string())),
        };
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Status {
        #[serde(default)]
        app_name: String,
        #[serde(default)]
        version: String,
    }
    let prowlarr = http.get_private(&format!("{base}/api/v1/system/status?apikey={}", connection.key()));
    match prowlarr {
        Ok(said) => {
            if let Ok(status) = serde_json::from_str::<Status>(&said) {
                if status.app_name.eq_ignore_ascii_case("prowlarr") {
                    let version: String = status.version.chars().filter(|c| !c.is_control()).take(20).collect();
                    let named = format!("Prowlarr {version}"); // (not shown)
                    return Ok((Kind::Prowlarr, named.trim().to_string()));
                }
            }
        }
        // It is there and says no: the key is wrong. Anything else may be Jackett.
        Err(e @ Error::Status { code: 401 | 403, .. }) => return Err(trouble(e, Kind::Prowlarr.label())),
        Err(_) => {}
    }
    let jackett = connection.torznab(Kind::Jackett)?;
    let said = http
        .get_private(&format!("{jackett}?t=caps&apikey={}", connection.key()))
        .map_err(|e| trouble(e, "Prowlarr or Jackett"))?;
    refused(&said)?;
    match said.contains("<caps") {
        true => Ok((Kind::Jackett, "Jackett".to_string())),
        false => {
            Err(Error::Unsupported("Something answers at that address, but it is not Prowlarr or Jackett.".to_string()))
        }
    }
}

/// Search every site set up in it. Each result comes with the site it is from.
pub fn search(http: &dyn Http, connection: &Connection, kind: Kind, query: &str) -> Result<Vec<(String, Found)>> {
    let query = query.trim();
    let mut found = match kind {
        Kind::Prowlarr => {
            let categories: String = CATEGORIES.iter().map(|c| format!("&categories={c}")).collect();
            let url = format!(
                "{}/api/v1/search?query={}&type=search{categories}&limit=100&apikey={}",
                connection.base()?,
                url_encode(query),
                connection.key()
            );
            from_prowlarr(&http.get_private(&url).map_err(|e| trouble(e, kind.label()))?)?
        }
        Kind::Jackett | Kind::Torznab => {
            let categories = CATEGORIES.map(|c| c.to_string()).join(",");
            let url = format!(
                "{}?t=search&cat={categories}&q={}&apikey={}",
                connection.torznab(kind)?,
                url_encode(query),
                connection.key()
            );
            let said = http.get_private(&url).map_err(|e| trouble(e, kind.label()))?;
            refused(&said)?;
            from_torznab(&said, kind.label())
        }
    };
    // The same torrent from two sites is one, under the first that had it.
    let mut seen = std::collections::HashSet::new();
    found.retain(|(_, one)| seen.insert(one.link.clone()));
    Ok(found)
}

/// A Torznab answer that is an error says so in one element.
fn refused(said: &str) -> Result<()> {
    let error = Regex::new(r#"<error\s[^>]*description="([^"]*)""#).expect("a fixed pattern");
    match error.captures(said) {
        Some(why) => {
            let why: String = unescape(&why[1]).chars().filter(|c| !c.is_control()).take(120).collect();
            // Jackett answers a wrong key this way, not by refusing the request.
            // [Seen from Jackett 0.25.57: "Invalid API Key".]
            let small = why.to_lowercase().replace(' ', "");
            let about_the_key = small.contains("apikey"); // (not shown)
            if about_the_key {
                return Err(trouble(Error::Status { code: 401, url: String::new() }, "Jackett"));
            }
            Err(Error::Unsupported(format!("It would not search: {why}")))
        }
        None => Ok(()),
    }
}

/// One result, through the same door as a search plugin's line: what that turns
/// away (a link that is no torrent's, a name of nothing) is turned away here.
#[allow(clippy::too_many_arguments)]
fn one(link: &str, name: &str, size: i64, seeds: i64, leech: i64, page: &str, published: i64) -> Option<Found> {
    let clean = |text: &str| text.replace('|', "%7C");
    let line = format!(
        "{}|{}|{size}|{seeds}|{leech}||{}|{published}",
        clean(link.trim()),
        name.replace('|', " "),
        clean(page.trim())
    );
    crate::torrent_search::result(&line)
}

/// The link a client can take: the magnet link where there is one, one made from
/// the torrent's hash where that is known, else the address of its file.
fn link_of(magnet: &str, hash: &str, name: &str, file: &str) -> String {
    let hash = hash.trim().to_lowercase();
    if magnet.trim().starts_with("magnet:?") {
        magnet.trim().to_string()
    } else if crate::torrent::valid_hash(&hash) {
        format!("magnet:?xt=urn:btih:{hash}&dn={}", url_encode(name))
    } else {
        file.trim().to_string()
    }
}

fn from_prowlarr(said: &str) -> Result<Vec<(String, Found)>> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Release {
        #[serde(default)]
        title: String,
        #[serde(default)]
        size: i64,
        #[serde(default)]
        seeders: Option<i64>,
        #[serde(default)]
        leechers: Option<i64>,
        #[serde(default)]
        magnet_url: Option<String>,
        #[serde(default)]
        download_url: Option<String>,
        #[serde(default)]
        info_hash: Option<String>,
        #[serde(default)]
        info_url: Option<String>,
        #[serde(default)]
        indexer: Option<String>,
        #[serde(default)]
        publish_date: Option<String>,
        #[serde(default)]
        protocol: Option<String>,
    }
    let releases: Vec<Release> = serde_json::from_str(said).map_err(|_| {
        Error::Unsupported("Prowlarr answered with something that is not a list of results.".to_string())
    })?;
    Ok(releases
        .into_iter()
        // It also searches Usenet, which is nothing a torrent client can take.
        .filter(|release| release.protocol.as_deref().is_none_or(|p| p.eq_ignore_ascii_case("torrent")))
        .filter_map(|release| {
            let link = link_of(
                release.magnet_url.as_deref().unwrap_or(""),
                release.info_hash.as_deref().unwrap_or(""),
                &release.title,
                release.download_url.as_deref().unwrap_or(""),
            );
            let published = release.publish_date.as_deref().and_then(unix_of_date).unwrap_or(-1);
            let found = one(
                &link,
                &release.title,
                release.size,
                release.seeders.unwrap_or(-1),
                release.leechers.unwrap_or(-1),
                release.info_url.as_deref().unwrap_or(""),
                published,
            )?;
            Some((site_name(release.indexer.as_deref().unwrap_or(""), "Prowlarr"), found))
        })
        .collect())
}

fn from_torznab(said: &str, from: &str) -> Vec<(String, Found)> {
    let pattern = |text: &str| Regex::new(text).expect("a fixed pattern");
    let item = pattern(r"(?s)<item\b.*?</item>");
    let attr = pattern(r#"<(?:torznab|newznab):attr\s+name="([^"]+)"\s+value="([^"]*)""#);
    let enclosure = pattern(r#"<enclosure\s[^>]*url="([^"]*)""#);
    let element = |name: &str, inside: &str| -> String {
        let found =
            pattern(&format!(r"(?s)<{name}(?:\s[^>]*)?>(.*?)</{name}>")).captures(inside).map(|c| c[1].to_string());
        let text = found.unwrap_or_default();
        let text = text.trim().strip_prefix("<![CDATA[").and_then(|t| t.strip_suffix("]]>")).map(str::to_string);
        match text {
            Some(literal) => literal,
            None => unescape(found_text(name, inside, &pattern).trim()),
        }
    };
    item.find_iter(said)
        .filter_map(|item| {
            let inside = item.as_str();
            let attrs: std::collections::HashMap<String, String> =
                attr.captures_iter(inside).map(|c| (c[1].to_lowercase(), unescape(&c[2]))).collect();
            let number = |name: &str| attrs.get(name).and_then(|v| v.trim().parse::<i64>().ok());
            let title = element("title", inside);
            let file = enclosure.captures(inside).map(|c| unescape(&c[1])).unwrap_or_else(|| element("link", inside));
            let link = link_of(
                attrs.get("magneturl").map(String::as_str).unwrap_or(""),
                attrs.get("infohash").map(String::as_str).unwrap_or(""),
                &title,
                &file,
            );
            let seeds = number("seeders").unwrap_or(-1);
            // "peers" counts those with all of it too, where "leechers" is not given.
            let leech =
                number("leechers").or_else(|| number("peers").map(|all| (all - seeds.max(0)).max(0))).unwrap_or(-1);
            let size = number("size").or_else(|| element("size", inside).parse().ok()).unwrap_or(-1);
            let page = [element("comments", inside), element("guid", inside)]
                .into_iter()
                .find(|address| address.starts_with("http"))
                .unwrap_or_default();
            let published = unix_of_date(&element("pubDate", inside)).unwrap_or(-1);
            let found = one(&link, &title, size, seeds, leech, &page, published)?;
            let site = [element("jackettindexer", inside), element("prowlarrindexer", inside)]
                .into_iter()
                .find(|name| !name.is_empty())
                .unwrap_or_default();
            Some((site_name(&site, from), found))
        })
        .collect()
}

/// The text of an element, as written (see `from_torznab`, which unwraps it).
fn found_text(name: &str, inside: &str, pattern: &dyn Fn(&str) -> Regex) -> String {
    pattern(&format!(r"(?s)<{name}(?:\s[^>]*)?>(.*?)</{name}>"))
        .captures(inside)
        .map(|c| c[1].to_string())
        .unwrap_or_default()
}

fn site_name(given: &str, otherwise: &str) -> String {
    let name: String = given.chars().filter(|c| !c.is_control()).take(80).collect();
    match name.trim() {
        "" => otherwise.to_string(),
        name => name.to_string(),
    }
}

fn unescape(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
}

/// A date as these programs write it, in seconds since 1970 (to the day): either
/// "2026-11-14T10:00:00Z" or "Sat, 14 Nov 2026 10:00:00 +0000".
pub(crate) fn unix_of_date(text: &str) -> Option<i64> {
    let text = text.trim();
    let (year, month, day) = if text.len() >= 10 && text.as_bytes()[4] == b'-' && text.as_bytes()[7] == b'-' {
        (text[..4].parse::<i64>().ok()?, text[5..7].parse::<i64>().ok()?, text[8..10].parse::<i64>().ok()?)
    } else {
        let mut words = text.split_whitespace().skip_while(|word| word.ends_with(','));
        let day = words.next()?.parse::<i64>().ok()?;
        let month = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"] // (not shown)
            .iter()
            .position(|m| words.clone().next().is_some_and(|word| word.to_lowercase().starts_with(m)))?
            as i64
            + 1;
        let year = words.nth(1)?.parse::<i64>().ok()?;
        (year, month, day)
    };
    if !(1970..=9999).contains(&year) || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    // Days from the calendar date (Howard Hinnant's days-from-civil).
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some((era * 146_097 + doe - 719_468) * 86_400)
}

#[cfg(test)]
mod tests;
