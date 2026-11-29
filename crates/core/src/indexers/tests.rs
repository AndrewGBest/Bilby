use super::*;
use std::sync::Mutex;

/// A Prowlarr or a Jackett that answers as their descriptions say, and notes what
/// it was asked.
struct Pretend {
    prowlarr: bool,
    asked: Mutex<Vec<String>>,
}

const FEED: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0" xmlns:torznab="http://torznab.com/schemas/2015/feed">
<channel><title>AggregateSearch</title>
<item>
  <title>Harbor Image 5 &amp; Tools</title>
  <guid>https://site.example/t/5</guid>
  <jackettindexer id="site">Site Example</jackettindexer>
  <comments>https://site.example/t/5#comments</comments>
  <pubDate>Sat, 14 Nov 2026 10:00:00 +0000</pubDate>
  <size>734003200</size>
  <link>http://localhost:9117/dl/site/?jackett_apikey=k&amp;path=abc&amp;file=Harbor</link>
  <enclosure url="http://localhost:9117/dl/site/?jackett_apikey=k&amp;path=abc&amp;file=Harbor" length="734003200" type="application/x-bittorrent" />
  <torznab:attr name="seeders" value="120" />
  <torznab:attr name="peers" value="124" />
  <torznab:attr name="infohash" value="C12FE1C06BBA254A9DC9F519B335AA7C1367A88A" />
</item>
<item>
  <title><![CDATA[Harbor <Old> Image]]></title>
  <link>https://other.example/get/4.torrent</link>
  <torznab:attr name="seeders" value="3" />
  <torznab:attr name="leechers" value="1" />
</item>
<item><title>Not a torrent</title><link>javascript:alert(1)</link></item>
</channel></rss>"#;

impl Http for Pretend {
    fn get(&self, url: &str) -> Result<String> {
        Err(Error::NotFound(url.to_string()))
    }
    fn download(&self, url: &str, _: &std::path::Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        Err(Error::NotFound(url.to_string()))
    }
    fn get_private(&self, url: &str) -> Result<String> {
        self.asked.lock().unwrap().push(url.to_string());
        if !url.contains("apikey=right%20key") {
            // Prowlarr refuses the request; Jackett answers it, with an error inside.
            return match self.prowlarr {
                true => Err(Error::Status { code: 401, url: url.to_string() }),
                false if url.contains("/api/v1/") => Err(Error::NotFound(url.to_string())),
                false => {
                    Ok("<?xml version=\"1.0\"?>\n<error code=\"100\" description=\"Invalid API Key\" />".to_string())
                }
            };
        }
        let path = url.split('?').next().unwrap_or("");
        match (self.prowlarr, path) {
            (true, p) if p.ends_with("/api/v1/system/status") => {
                Ok(r#"{"appName":"Prowlarr","version":"1.30.2.4939","instanceName":"Prowlarr"}"#.to_string())
            }
            (true, p) if p.ends_with("/api/v1/search") => Ok(r#"[
                {"title":"Harbor Image 5","size":734003200,"seeders":120,"leechers":4,"protocol":"torrent",
                 "magnetUrl":"magnet:?xt=urn:btih:c12fe1c06bba254a9dc9f519b335aa7c1367a88a&dn=Harbor",
                 "infoUrl":"https://site.example/t/5","indexer":"Site Example","publishDate":"2026-11-14T10:00:00Z"},
                {"title":"Harbor by its hash","size":1,"infoHash":"00000000000000000000000000000000000000AA","protocol":"torrent","indexer":""},
                {"title":"Harbor from Usenet","size":5,"downloadUrl":"https://news.example/5.nzb","protocol":"usenet"},
                {"title":"Harbor Image 5","size":734003200,"protocol":"torrent","indexer":"Second Site",
                 "magnetUrl":"magnet:?xt=urn:btih:c12fe1c06bba254a9dc9f519b335aa7c1367a88a&dn=Harbor"}
            ]"#
            .to_string()),
            (false, p) if p.ends_with("/torznab/api") && url.contains("t=caps") => Ok("<caps><server title=\"Jackett\"/></caps>".to_string()),
            (false, p) if p.ends_with("/torznab/api") && url.contains("q=nothing%20allowed") => {
                Ok(r#"<error code="201" description="Incorrect parameter" />"#.to_string())
            }
            (false, p) if p.ends_with("/torznab/api") => Ok(FEED.to_string()),
            _ => Err(Error::NotFound(url.to_string())),
        }
    }
}

fn at(address: &str, key: &str) -> Connection {
    Connection { address: address.to_string(), key: key.to_string() }
}

#[test]
fn prowlarr_is_recognised_and_searched_through_its_own_api() {
    let prowlarr = Pretend { prowlarr: true, asked: Mutex::default() };
    let here = at("localhost:9696/", "right key");
    assert_eq!(check(&prowlarr, &here).unwrap(), (Kind::Prowlarr, "Prowlarr 1.30.2.4939".to_string()));
    let found = search(&prowlarr, &here, Kind::Prowlarr, " harbor image ").unwrap();
    let asked = prowlarr.asked.lock().unwrap().last().unwrap().clone();
    assert_eq!(
        asked,
        "http://localhost:9696/api/v1/search?query=harbor%20image&type=search&categories=4000&categories=1000&limit=100&apikey=right%20key"
    );
    // Usenet is left out, and the same torrent from a second site is one.
    assert_eq!(found.len(), 2, "{found:?}");
    let (site, first) = &found[0];
    assert_eq!((site.as_str(), first.name.as_str()), ("Site Example", "Harbor Image 5"));
    assert_eq!((first.size, first.seeds, first.leech), (Some(734003200), Some(120), Some(4)));
    assert_eq!((first.page.as_str(), first.published), ("https://site.example/t/5", Some(1_794_614_400)));
    // One known only by its hash gets a magnet link made of it; a site with no name is Prowlarr's.
    let (site, second) = &found[1];
    assert_eq!(site, "Prowlarr");
    assert_eq!(second.link, "magnet:?xt=urn:btih:00000000000000000000000000000000000000aa&dn=Harbor%20by%20its%20hash");
    assert_eq!((second.seeds, second.leech), (None, None));
}

#[test]
fn jackett_is_recognised_and_its_torznab_feed_is_read() {
    let jackett = Pretend { prowlarr: false, asked: Mutex::default() };
    let here = at("http://localhost:9117", "right key");
    assert_eq!(check(&jackett, &here).unwrap(), (Kind::Jackett, "Jackett".to_string()));
    let found = search(&jackett, &here, Kind::Jackett, "harbor").unwrap();
    assert_eq!(
        jackett.asked.lock().unwrap().last().unwrap(),
        "http://localhost:9117/api/v2.0/indexers/all/results/torznab/api?t=search&cat=4000,1000&q=harbor&apikey=right%20key"
    );
    assert_eq!(found.len(), 2, "what is no torrent's link is dropped: {found:?}");
    let (site, first) = &found[0];
    assert_eq!((site.as_str(), first.name.as_str()), ("Site Example", "Harbor Image 5 & Tools"));
    assert_eq!(
        first.link,
        "magnet:?xt=urn:btih:c12fe1c06bba254a9dc9f519b335aa7c1367a88a&dn=Harbor%20Image%205%20%26%20Tools"
    );
    assert_eq!((first.size, first.seeds, first.leech), (Some(734003200), Some(120), Some(4)));
    assert_eq!((first.page.as_str(), first.published), ("https://site.example/t/5#comments", Some(1_794_614_400)));
    let (site, second) = &found[1];
    assert_eq!((site.as_str(), second.name.as_str()), ("Jackett", "Harbor <Old> Image"));
    assert_eq!(
        (second.link.as_str(), second.seeds, second.leech),
        ("https://other.example/get/4.torrent", Some(3), Some(1))
    );
    // An address given in full is asked as it stands.
    let full = at("http://localhost:9117/api/v2.0/indexers/all/results/torznab/api", "right key");
    assert_eq!(check(&jackett, &full).unwrap().0, Kind::Torznab);
    assert_eq!(search(&jackett, &full, Kind::Torznab, "harbor").unwrap().len(), 2);
    // What it says when it will not search is passed on.
    let refused = search(&jackett, &here, Kind::Jackett, "nothing allowed").unwrap_err().to_string();
    assert_eq!(refused, "It would not search: Incorrect parameter");
}

#[test]
fn a_wrong_key_or_address_says_so_without_repeating_the_key() {
    for prowlarr in [true, false] {
        let it = Pretend { prowlarr, asked: Mutex::default() };
        let said = check(&it, &at("localhost:9696", "wrong-secret")).unwrap_err().to_string();
        assert!(said.contains("turned the key away") && !said.contains("wrong-secret"), "{said}");
        let said = search(&it, &at("localhost:9696", "wrong-secret"), Kind::Prowlarr, "x").unwrap_err().to_string();
        assert!(!said.contains("wrong-secret") && !said.contains("apikey"), "{said}");
    }
    let it = Pretend { prowlarr: true, asked: Mutex::default() };
    assert!(check(&it, &at("", "right key")).is_err() && check(&it, &at("not an address", "k")).is_err());
    assert!(check(&it, &at("localhost:9696", " ")).unwrap_err().to_string().contains("API key"));
    assert!(it.asked.lock().unwrap().is_empty(), "nothing is asked without both");
    assert_eq!(Kind::named("jackett"), Some(Kind::Jackett));
}

#[test]
fn both_ways_of_writing_a_date_are_read() {
    assert_eq!(unix_of_date("1970-01-02T00:00:00Z"), Some(86_400));
    assert_eq!(unix_of_date("Fri, 02 Jan 1970 05:00:00 +0000"), Some(86_400));
    assert_eq!(unix_of_date("2 Jan 1970"), Some(86_400));
    assert_eq!(crate::model::date_from_unix(unix_of_date("2026-11-14").unwrap()), "2026-11-14");
    assert_eq!(unix_of_date("soon"), None);
}
