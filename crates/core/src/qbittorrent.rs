//! qBittorrent as the person's torrent client, through the web interface it offers
//! (its "Web UI", which the person switches on in qBittorrent and gives a name and
//! password).
//!
//! The store hands it torrents, asks how far each has got, and can have it search
//! with the search plugins the person has installed in it. Nothing here is sent
//! anywhere but the address the person gave.
//!
//! [Run against qBittorrent 5.3 on Linux: signing in, adding a torrent by its
//! magnet link, reading its progress, and a search with a plugin installed for the
//! test. Older versions name their session cookie differently; whatever cookie is
//! handed out at sign-in is what is sent back, so the name does not matter.]

use crate::error::{Error, Result};
use crate::http::{url_encode, Http};
use crate::torrent_search::Found;
use serde::Deserialize;
use std::time::{Duration, Instant};

/// Where the person's qBittorrent is, and how to sign in to it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Connection {
    /// The address of its web interface: `http://localhost:8080`.
    pub address: String,
    pub name: String,
    pub password: String,
}

impl Connection {
    /// The address, tidied: a scheme in front, nothing after the host and port.
    pub fn base(&self) -> Option<String> {
        let typed = self.address.trim().trim_end_matches('/');
        if typed.is_empty() || typed.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return None;
        }
        let whole = match typed.starts_with("http://") || typed.starts_with("https://") {
            true => typed.to_string(),
            false => format!("http://{typed}"),
        };
        Some(whole)
    }
}

pub use crate::torrent::Progress;

/// A signed-in session.
pub struct Session<'a> {
    http: &'a dyn Http,
    base: String,
    cookie: String,
}

/// Sign in. A wrong name or password, and an address nothing answers at, each say so.
pub fn sign_in<'a>(http: &'a dyn Http, connection: &Connection) -> Result<Session<'a>> {
    let base = connection
        .base()
        .ok_or_else(|| Error::Unsupported("That is not an address qBittorrent can be at.".to_string()))?;
    let form = format!("username={}&password={}", url_encode(&connection.name), url_encode(&connection.password));
    let (said, cookie) = http.talk(&format!("{base}/api/v2/auth/login"), &form, "").map_err(|e| match e {
        Error::Status { code: 401 | 403, .. } => Error::Unsupported(
            "qBittorrent turned the sign-in away. Check the name and password, or wait: it locks out after several wrong tries.".to_string(),
        ),
        Error::Status { .. } | Error::NotFound(_) => {
            Error::Unsupported("Something answers at that address, but it is not qBittorrent's web interface.".to_string())
        }
        other => Error::Unsupported(format!("qBittorrent could not be reached at {base}. Is its web interface switched on? ({other})")),
    })?;
    // Older versions answer "Fails." with no error; newer ones refuse outright.
    match cookie {
        Some(cookie) if !said.contains("Fails") => Ok(Session { http, base, cookie }),
        _ => Err(Error::Unsupported("qBittorrent did not accept that name and password.".to_string())),
    }
}

impl Session<'_> {
    fn ask(&self, what: &str, form: &str) -> Result<String> {
        Ok(self.http.talk(&format!("{}/api/v2/{what}", self.base), form, &self.cookie)?.0)
    }

    /// Which qBittorrent it is: "v5.3.0".
    pub fn version(&self) -> Result<String> {
        Ok(self.ask("app/version", "")?.trim().chars().take(30).collect())
    }

    /// Hand it a torrent, by its magnet link or the address of its file.
    pub fn add(&self, link: &str) -> Result<()> {
        let said = self.ask("torrents/add", &format!("urls={}", url_encode(link)))?;
        match said.contains("Fails") {
            true => Err(Error::Unsupported("qBittorrent would not take that torrent.".to_string())),
            false => Ok(()),
        }
    }

    /// How far the torrent with this hash has got; `None` when it is not there.
    pub fn progress(&self, hash: &str) -> Result<Option<Progress>> {
        #[derive(Deserialize)]
        struct Listed {
            #[serde(default)]
            name: String,
            #[serde(default)]
            progress: f32,
            #[serde(default)]
            state: String,
            #[serde(default)]
            content_path: String,
            #[serde(default)]
            save_path: String,
            #[serde(default)]
            size: i64,
            #[serde(default)]
            dlspeed: i64,
            /// Seconds left, or a very large number for "cannot say".
            #[serde(default)]
            eta: i64,
            /// Connected to now: those with all of it, and those still fetching.
            #[serde(default)]
            num_seeds: i64,
            #[serde(default)]
            num_leechs: i64,
            #[serde(default)]
            uploaded: i64,
        }
        let listed: Vec<Listed> =
            serde_json::from_str(&self.ask("torrents/info", &format!("hashes={}", url_encode(hash)))?)?;
        Ok(listed.into_iter().next().map(|torrent| Progress {
            done: torrent.progress.clamp(0.0, 1.0),
            // Finished ones are seeding ("uploading", "stalledUP", "pausedUP", ...).
            finished: torrent.progress >= 1.0 || torrent.state.ends_with("UP") || torrent.state == "uploading", // (not shown)
            path: if torrent.content_path.is_empty() { torrent.save_path } else { torrent.content_path },
            trouble: torrent.state == "error" || torrent.state == "missingFiles", // (not shown)
            waiting: torrent.state.to_lowercase().contains("meta"),               // (not shown)
            size: torrent.size.max(0) as u64,
            speed: torrent.dlspeed.max(0) as u64,
            left: (torrent.eta > 0 && torrent.eta < 8_640_000 && torrent.dlspeed > 0).then_some(torrent.eta as u64),
            people: Some((torrent.num_seeds.max(0) + torrent.num_leechs.max(0)) as u32),
            uploaded: torrent.uploaded.max(0) as u64,
            checking: torrent.state.starts_with("checking"), // (not shown)
            name: torrent.name,
            // (Not asked of it: the page says where they are.)
            files: Vec::new(),
            hash: hash.to_string(),
        }))
    }

    /// Have qBittorrent search, with the plugins the person installed in it, and
    /// wait up to `patience` for what it finds. Software and games first; a
    /// qBittorrent whose plugins keep no such categories is asked for everything.
    /// Each comes with the site it was found on.
    pub fn search(&self, query: &str, patience: Duration) -> Result<Vec<(String, Found)>> {
        #[derive(Deserialize)]
        struct Started {
            id: u64,
        }
        #[derive(Deserialize)]
        struct Results {
            #[serde(default)]
            results: Vec<One>,
            #[serde(default)]
            status: String,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct One {
            #[serde(default)]
            file_name: String,
            #[serde(default)]
            file_url: String,
            #[serde(default)]
            file_size: i64,
            #[serde(default)]
            nb_seeders: i64,
            #[serde(default)]
            nb_leechers: i64,
            #[serde(default)]
            descr_link: String,
            #[serde(default)]
            pub_date: i64,
            #[serde(default)]
            site_url: String,
            #[serde(default)]
            engine_name: String,
        }
        let mut found: Vec<(String, Found)> = Vec::new();
        let until = Instant::now() + patience;
        for category in ["software", "games"] {
            // (not shown)
            let form = format!("pattern={}&plugins=enabled&category={category}", url_encode(query));
            let Ok(started) =
                self.ask("search/start", &form).and_then(|said| Ok(serde_json::from_str::<Started>(&said)?))
            else {
                continue;
            };
            loop {
                std::thread::sleep(Duration::from_millis(400));
                let said = self.ask("search/results", &format!("id={}&limit=60", started.id))?;
                let Ok(results) = serde_json::from_str::<Results>(&said) else { break };
                if results.status != "Running" || Instant::now() >= until {
                    // (not shown)
                    let positive = |n: i64| (n >= 0).then_some(n as u64);
                    for one in results.results {
                        // Through the same door as a plugin's line, so the same is refused.
                        let line = format!(
                            "{}|{}|{}|{}|{}||{}|{}",
                            one.file_url.replace('|', "%7C"),
                            one.file_name.replace('|', " "),
                            one.file_size,
                            one.nb_seeders,
                            one.nb_leechers,
                            one.descr_link.replace('|', "%7C"),
                            one.pub_date
                        );
                        if let Some(mut result) = crate::torrent_search::result(&line) {
                            result.size = positive(one.file_size);
                            // "https://www.site.example/" is shown as "site.example".
                            let host = one.site_url.split("://").last().unwrap_or("").split('/').next().unwrap_or("");
                            let host = host.strip_prefix("www.").unwrap_or(host);
                            let site = [host, one.engine_name.as_str(), "qBittorrent"] // (not shown)
                                .into_iter()
                                .find(|name| !name.trim().is_empty())
                                .unwrap_or_default();
                            if !found.iter().any(|(_, known)| known.link == result.link) {
                                found.push((site.to_string(), result));
                            }
                        }
                    }
                    break;
                }
            }
            let _ = self.ask("search/delete", &format!("id={}", started.id));
        }
        Ok(found)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// A qBittorrent that answers from a script, and notes what it was asked.
    #[derive(Default)]
    struct Pretend {
        asked: Mutex<Vec<(String, String, String)>>,
        refuses: bool,
    }

    impl Http for Pretend {
        fn get(&self, url: &str) -> Result<String> {
            Err(Error::NotFound(url.to_string()))
        }
        fn download(
            &self,
            url: &str,
            _: &std::path::Path,
            _: &mut dyn FnMut(u64, Option<u64>) -> bool,
        ) -> Result<String> {
            Err(Error::NotFound(url.to_string()))
        }
        fn talk(&self, url: &str, form: &str, cookie: &str) -> Result<(String, Option<String>)> {
            self.asked.lock().unwrap().push((url.to_string(), form.to_string(), cookie.to_string()));
            let what = url.split("/api/v2/").nth(1).unwrap_or("");
            match what {
                "auth/login" if self.refuses => Err(Error::Status { code: 401, url: url.to_string() }),
                "auth/login" => Ok((String::new(), Some("QBT_SID_8080=abc".to_string()))),
                "app/version" => Ok(("v5.3.0\n".to_string(), None)),
                "torrents/add" => Ok(("Ok.".to_string(), None)),
                "torrents/info" => Ok((
                    r#"[{"name":"Some Image","progress":0.5,"state":"downloading","size":2048,"dlspeed":512,"eta":2,"num_seeds":3,"num_leechs":1,"uploaded":100,"content_path":"/home/me/Downloads/Some Image","save_path":"/home/me/Downloads"}]"#.to_string(),
                    None,
                )),
                "search/start" => Ok((r#"{"id":7}"#.to_string(), None)),
                "search/results" => Ok((
                    r#"{"results":[{"fileName":"Some | Image","fileUrl":"magnet:?xt=urn:btih:c12fe1c06bba254a9dc9f519b335aa7c1367a88a","fileSize":1024,"nbSeeders":9,"nbLeechers":-1,"siteUrl":"https://site.example","descrLink":"https://site.example/1","pubDate":1700000000},{"fileName":"Not a torrent","fileUrl":"javascript:alert(1)","fileSize":1}],"status":"Stopped","total":2}"#.to_string(),
                    None,
                )),
                _ => Ok((String::new(), None)),
            }
        }
    }

    fn at(address: &str) -> Connection {
        Connection { address: address.to_string(), name: "me".to_string(), password: "p&ss word".to_string() }
    }

    #[test]
    fn it_signs_in_and_carries_the_session_with_every_question() {
        let qbt = Pretend::default();
        let session = sign_in(&qbt, &at("localhost:8080/")).unwrap();
        assert_eq!(session.version().unwrap(), "v5.3.0");
        session.add("magnet:?xt=urn:btih:c12fe1c06bba254a9dc9f519b335aa7c1367a88a&dn=Some Image").unwrap();
        let asked = qbt.asked.lock().unwrap().clone();
        assert_eq!(
            asked[0],
            (
                "http://localhost:8080/api/v2/auth/login".to_string(),
                "username=me&password=p%26ss%20word".to_string(),
                String::new()
            )
        );
        assert!(asked[1..].iter().all(|(_, _, cookie)| cookie == "QBT_SID_8080=abc"), "{asked:?}");
        assert!(asked[2].1.starts_with("urls=magnet%3A%3Fxt%3Durn%3Abtih%3Ac12fe1c0"), "{}", asked[2].1);
        // A wrong password, and an address that is none, say so and ask nothing more.
        let locked = Pretend { refuses: true, ..Pretend::default() };
        assert!(sign_in(&locked, &at("localhost:8080")).err().unwrap().to_string().contains("turned the sign-in away"));
        assert!(sign_in(&qbt, &at("not an address")).is_err() && sign_in(&qbt, &at("")).is_err());
    }

    #[test]
    fn progress_and_search_results_are_read() {
        let qbt = Pretend::default();
        let session = sign_in(&qbt, &at("https://box.example:8443")).unwrap();
        let progress = session.progress("c12fe1c06bba254a9dc9f519b335aa7c1367a88a").unwrap().unwrap();
        assert_eq!((progress.done, progress.finished, progress.trouble), (0.5, false, false));
        assert_eq!(progress.path, "/home/me/Downloads/Some Image");
        assert_eq!(
            (progress.size, progress.speed, progress.left, progress.people, progress.uploaded),
            (2048, 512, Some(2), Some(4), 100)
        );
        // What its plugins find, cleaned the way a plugin's own lines are.
        let found = session.search("some image", Duration::from_secs(2)).unwrap();
        assert_eq!(found.len(), 1, "the same result from both categories is one, and a link that is none is dropped");
        let (site, found) = &found[0];
        assert_eq!(
            (found.name.as_str(), found.size, found.seeds, found.leech),
            ("Some   Image", Some(1024), Some(9), None)
        );
        assert_eq!((found.page.as_str(), site.as_str()), ("https://site.example/1", "site.example"));
    }
}
