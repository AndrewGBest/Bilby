//! The Internet Archive's software, which it offers by torrent.
//!
//! The Archive is a library anyone can add to. An uploader may say under which
//! licence an item may be shared (a Creative Commons licence, the public domain, a
//! free software licence); most say nothing. What an uploader says is only that:
//! nobody at the Archive checks it, and things that are plainly somebody else's
//! are found marked "public domain". [Seen in a real search: a commercial
//! operating system and a commercial game, each marked with a licence.]
//!
//! So the store never says of anything there that it is free to share: it says
//! "Uploader-tagged free to share", and on the page which licence the uploader
//! named and that nobody has checked the tag. What is tagged this way is searched
//! unless the person switches that off. What names no licence is searched too,
//! each marked "Uploader stated no rights", unless the person switches that part
//! off (both are the maintainer's choices, 2026-11-29). Every
//! result's page leads to the Archive's own page for having something removed. The
//! store hosts none of it: the files are the Archive's.
//!
//! [Run against archive.org: searches with and without a stated licence, and a
//! result opened by its torrent.]

use crate::error::Result;
use crate::http::{url_encode, Http};
use crate::torrent_search::Found;
use serde::Deserialize;

/// What its results are filed under.
pub const SITE: &str = "Internet Archive"; // (not shown)

/// Where the Archive says how to have something taken down.
pub const REMOVAL: &str = "https://help.archive.org/help/how-do-i-request-to-remove-something-from-archive-org/";

/// What a torrent with no stated rights is marked with (see `Torrent::rights`).
pub const UNSTATED: &str = "?"; // (not shown)

/// The licence an address names, in the few words people know it by: `None` for
/// an address that is no licence the store knows to allow sharing.
pub fn licence(address: &str) -> Option<String> {
    let small = address.trim().to_lowercase();
    let after = |start: &str| small.split_once(start).map(|(_, rest)| rest.to_string());
    if let Some(rest) = after("creativecommons.org/licenses/") {
        // ".../licenses/by-nc-sa/4.0/" is "CC BY-NC-SA 4.0".
        let mut parts = rest.split('/').filter(|part| !part.is_empty());
        let kind = parts.next()?.to_uppercase();
        let allowed = kind.split('-').all(|word| matches!(word, "BY" | "NC" | "SA" | "ND"));
        let version = parts.next().filter(|v| v.chars().all(|c| c.is_ascii_digit() || c == '.')).unwrap_or("");
        return allowed.then(|| format!("CC {kind} {version}").trim().to_string());
    }
    if small.contains("creativecommons.org/publicdomain/zero") {
        return Some("CC0".to_string());
    }
    if small.contains("creativecommons.org/publicdomain/mark")
        || small.contains("creativecommons.org/licenses/publicdomain")
    {
        return Some("Public domain".to_string()); // (not shown)
    }
    if let Some(rest) = after("gnu.org/licenses/") {
        let name = rest.split(['.', '/', '#']).next().unwrap_or("").to_uppercase();
        return Some(match name.split('-').next().unwrap_or("") {
            "GPL" | "AGPL" | "LGPL" | "FDL" => format!("GNU {}", name.replace('-', " ")), // (not shown)
            _ => "GNU licence".to_string(),                                               // (not shown)
        });
    }
    if small.contains("opensource.org/licenses/") || small.contains("opensource.org/license/") {
        return Some("Open source".to_string()); // (not shown)
    }
    None
}

/// Search the Archive's software. Each result comes with what it may be shared
/// under: a licence's name, or [`UNSTATED`]. With `unstated` false, only what names
/// a licence the store knows is asked for and returned.
pub fn search(http: &dyn Http, query: &str, unstated: bool) -> Result<Vec<(Found, String)>> {
    #[derive(Deserialize)]
    struct Answer {
        response: Response,
    }
    #[derive(Deserialize)]
    struct Response {
        #[serde(default)]
        docs: Vec<Doc>,
    }
    #[derive(Deserialize)]
    struct Doc {
        identifier: String,
        #[serde(default)]
        title: serde_json::Value,
        #[serde(default)]
        licenseurl: serde_json::Value,
        #[serde(default)]
        item_size: i64,
        #[serde(default)]
        publicdate: String,
    }
    // Words only: nothing of the person's can add to the question asked.
    let words: Vec<String> = query
        .split_whitespace()
        .map(|word| word.chars().filter(|c| c.is_alphanumeric()).collect::<String>())
        .filter(|word| !word.is_empty())
        .take(8)
        .collect();
    if words.is_empty() {
        return Ok(Vec::new());
    }
    let mut asked = format!("({}) AND mediatype:software", words.join(" ")); // (not shown)
    if !unstated {
        asked.push_str(" AND licenseurl:[* TO *]"); // (not shown)
    }
    let fields: String =
        ["identifier", "title", "licenseurl", "item_size", "publicdate"].iter().map(|f| format!("&fl[]={f}")).collect(); // (not shown)
    let url = format!(
        "https://archive.org/advancedsearch.php?q={}{fields}&rows=40&output=json&sort[]=downloads+desc",
        url_encode(&asked)
    );
    let answer: Answer = serde_json::from_str(&http.get(&url)?)?;
    // A field is one value or a list of them.
    let first = |value: &serde_json::Value| -> String {
        match value {
            serde_json::Value::String(text) => text.clone(),
            serde_json::Value::Array(all) => all.first().and_then(|v| v.as_str()).unwrap_or("").to_string(),
            _ => String::new(),
        }
    };
    let mut found = Vec::new();
    for doc in answer.response.docs {
        let id = doc.identifier.trim();
        let plain =
            !id.is_empty() && id.len() <= 100 && id.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c));
        if !plain {
            continue;
        }
        let rights = match licence(&first(&doc.licenseurl)) {
            Some(name) => name,
            None if unstated => UNSTATED.to_string(),
            None => continue,
        };
        let published = doc.publicdate.get(..10).unwrap_or("");
        let line = format!(
            "https://archive.org/download/{id}/{id}_archive.torrent|{}|{}|-1|-1||https://archive.org/details/{id}|-1",
            first(&doc.title).replace('|', " "),
            doc.item_size,
        );
        if let Some(mut one) = crate::torrent_search::result(&line) {
            one.published = crate::indexers::unix_of_date(published);
            found.push((one, rights));
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn licences_that_allow_sharing_are_named_and_nothing_else_is() {
        assert_eq!(licence("http://creativecommons.org/licenses/by-nc-sa/4.0/").as_deref(), Some("CC BY-NC-SA 4.0"));
        assert_eq!(licence("https://creativecommons.org/licenses/by/3.0/us/").as_deref(), Some("CC BY 3.0"));
        assert_eq!(licence("https://creativecommons.org/publicdomain/zero/1.0/").as_deref(), Some("CC0"));
        assert_eq!(licence("http://creativecommons.org/publicdomain/mark/1.0/").as_deref(), Some("Public domain"));
        assert_eq!(licence("https://www.gnu.org/licenses/gpl-3.0.html").as_deref(), Some("GNU GPL 3"));
        assert_eq!(licence("https://opensource.org/licenses/MIT").as_deref(), Some("Open source"));
        for none in [
            "",
            "https://example.com/my-terms",
            "http://creativecommons.org/licenses/evil-thing/1.0/",
            "all rights reserved",
        ] {
            assert_eq!(licence(none), None, "{none}");
        }
    }

    struct Archive;
    impl Http for Archive {
        fn get(&self, url: &str) -> Result<String> {
            assert!(url.starts_with("https://archive.org/advancedsearch.php?q="), "{url}");
            let stated = url.contains("licenseurl%3A");
            let free = r#"{"identifier":"harbor-charts","title":"Harbor Charts","licenseurl":"http://creativecommons.org/licenses/by-sa/4.0/","item_size":48047,"publicdate":"2014-04-06T23:47:01Z"}"#;
            let silent = r#"{"identifier":"harbor-game","title":["Harbor | The Game"],"item_size":6851330},{"identifier":"bad id/../x","title":"No"}"#;
            let own_terms =
                r#"{"identifier":"harbor-own","title":"Harbor Own Terms","licenseurl":"https://example.com/terms"}"#;
            let docs = if stated { format!("{free},{own_terms}") } else { format!("{free},{silent},{own_terms}") };
            Ok(format!(r#"{{"response":{{"numFound":3,"docs":[{docs}]}}}}"#))
        }
        fn download(
            &self,
            url: &str,
            _: &std::path::Path,
            _: &mut dyn FnMut(u64, Option<u64>) -> bool,
        ) -> Result<String> {
            Err(crate::error::Error::NotFound(url.to_string()))
        }
    }

    #[test]
    fn only_what_names_a_licence_is_found_unless_the_rest_is_asked_for() {
        let found = search(&Archive, "harbor; charts\" OR x", false).unwrap();
        assert_eq!(found.len(), 1, "terms of its own are no licence the store knows");
        let (one, rights) = &found[0];
        assert_eq!((one.name.as_str(), rights.as_str()), ("Harbor Charts", "CC BY-SA 4.0"));
        assert_eq!(one.link, "https://archive.org/download/harbor-charts/harbor-charts_archive.torrent");
        assert_eq!((one.page.as_str(), one.size), ("https://archive.org/details/harbor-charts", Some(48047)));
        assert_eq!(one.published.map(crate::model::date_from_unix).as_deref(), Some("2014-04-06"));
        // Asked for, the rest comes too, each marked as saying nothing.
        let all = search(&Archive, "harbor", true).unwrap();
        let marks: Vec<(&str, &str)> = all.iter().map(|(one, rights)| (one.name.as_str(), rights.as_str())).collect();
        assert_eq!(
            marks,
            [("Harbor Charts", "CC BY-SA 4.0"), ("Harbor   The Game", UNSTATED), ("Harbor Own Terms", UNSTATED)]
        );
        assert!(search(&Archive, " ;; ", true).unwrap().is_empty());
    }
}
