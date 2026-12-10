//! The network layer and both sources, exercised over real HTTP against a server on
//! localhost that answers in the shapes the GitHub REST API and the aurweb RPC document.
//!
//! The fixtures in `fixtures/` were written from the published API documentation, not
//! captured from the live services: they prove the client handles the documented shape
//! (including nulls, missing optional fields and fields it does not know), not that the
//! documentation matches production.

use crumpet_fetch::catalog::{Catalog, UpdateStatus};
use crumpet_fetch::compat::Level;
use crumpet_fetch::http::{CachedHttp, Http, NetHttp};
use crumpet_fetch::index::Index;
use crumpet_fetch::model::{AppId, SourceKind};
use crumpet_fetch::source::{aur::Aur, github::GitHub, Source};
use crumpet_fetch::{Error, Platform};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Clone)]
struct Reply {
    status: u16,
    headers: Vec<(&'static str, String)>,
    body: Vec<u8>,
    /// Send the body in pieces with pauses, so a download can be cancelled part-way.
    slow: bool,
}

impl Reply {
    fn json(body: &str) -> Reply {
        Reply {
            status: 200,
            headers: vec![("Content-Type", "application/json".into())],
            body: body.into(),
            slow: false,
        }
    }
    fn status(status: u16) -> Reply {
        Reply { status, headers: vec![], body: b"{\"message\":\"nope\"}".to_vec(), slow: false }
    }
    fn with(mut self, name: &'static str, value: &str) -> Reply {
        self.headers.push((name, value.to_string()));
        self
    }
}

/// What the server saw: `(path, lower-cased headers)` per request.
type Seen = Arc<Mutex<Vec<(String, HashMap<String, String>)>>>;

struct Server {
    base: String,
    seen: Seen,
}

impl Server {
    /// Serve `routes` (path with query -> reply) until the test ends. Unknown paths get 404.
    fn start(routes: Vec<(&str, Reply)>) -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let routes: HashMap<String, Reply> = routes.into_iter().map(|(p, r)| (p.to_string(), r)).collect();
        let seen: Seen = Arc::default();
        let log = seen.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let routes = routes.clone();
                let log = log.clone();
                std::thread::spawn(move || {
                    let _ = handle(stream, &routes, &log);
                });
            }
        });
        Server { base, seen }
    }

    fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base)
    }

    fn requests(&self) -> Vec<(String, HashMap<String, String>)> {
        self.seen.lock().unwrap().clone()
    }
}

fn handle(mut stream: TcpStream, routes: &HashMap<String, Reply>, log: &Seen) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut request_line = String::new();
    reader.read_line(&mut request_line)?;
    let path = request_line.split_whitespace().nth(1).unwrap_or("/").to_string();
    let mut headers = HashMap::new();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 || line.trim().is_empty() {
            break;
        }
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }
    // The body of a POST, read so the client is not cut off mid-send, and kept for the test.
    let length = headers.get("content-length").and_then(|v| v.parse::<usize>().ok()).unwrap_or(0);
    let mut body = vec![0u8; length];
    std::io::Read::read_exact(&mut reader, &mut body)?;
    headers.insert(":method".to_string(), request_line.split_whitespace().next().unwrap_or("").to_string());
    headers.insert(":body".to_string(), String::from_utf8_lossy(&body).to_string());
    log.lock().unwrap().push((path.clone(), headers));
    let reply = routes.get(&path).cloned().unwrap_or_else(|| Reply::status(404));
    let mut head =
        format!("HTTP/1.1 {} X\r\nContent-Length: {}\r\nConnection: close\r\n", reply.status, reply.body.len());
    for (k, v) in &reply.headers {
        head.push_str(&format!("{k}: {v}\r\n"));
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes())?;
    if reply.slow {
        for chunk in reply.body.chunks(reply.body.len().div_ceil(8).max(1)) {
            stream.write_all(chunk)?;
            stream.flush()?;
            std::thread::sleep(Duration::from_millis(40));
        }
    } else {
        stream.write_all(&reply.body)?;
    }
    stream.flush()
}

fn fixture(name: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name);
    std::fs::read_to_string(path).unwrap()
}

fn temp(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("bilby-http-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

/// A client whose "GitHub API" is the local server, ignoring any proxy in the environment.
fn client(server: &Server, token: Option<&str>) -> NetHttp {
    NetHttp::with_options(token.map(String::from), &server.url("/api"), false)
}

// ---- transport --------------------------------------------------------------------

#[test]
fn get_returns_the_body_and_identifies_itself() {
    let server = Server::start(vec![("/api/thing", Reply::json("{\"ok\":true}"))]);
    let http = client(&server, None);
    assert_eq!(http.get(&server.url("/api/thing")).unwrap(), "{\"ok\":true}");
    let (_, headers) = &server.requests()[0];
    assert!(headers["user-agent"].starts_with("bilby/"));
    assert_eq!(headers["accept"], "application/vnd.github+json");
    assert!(headers.contains_key("x-github-api-version"));
    assert!(!headers.contains_key("authorization"), "no token, no Authorization header");
}

#[test]
fn the_token_goes_to_the_api_and_nowhere_else() {
    let server = Server::start(vec![("/api/x", Reply::json("{}")), ("/elsewhere/x", Reply::json("{}"))]);
    let http = client(&server, Some("secret-token"));
    http.get(&server.url("/api/x")).unwrap();
    http.get(&server.url("/elsewhere/x")).unwrap();
    let dest = temp("token").join("file.bin");
    http.download(&server.url("/elsewhere/x"), &dest, &mut |_, _| true).unwrap();

    let requests = server.requests();
    assert_eq!(requests[0].1["authorization"], "Bearer secret-token");
    for (path, headers) in &requests[1..] {
        assert!(!headers.contains_key("authorization"), "token leaked to {path}");
        assert!(!headers.contains_key("x-github-api-version"), "{path}");
    }
    // A blank token is the same as none.
    let blank = client(&server, Some("   "));
    blank.get(&server.url("/api/x")).unwrap();
    assert!(!server.requests().last().unwrap().1.contains_key("authorization"));
}

#[test]
fn errors_are_told_apart() {
    let server = Server::start(vec![
        ("/api/limited", Reply::status(403).with("x-ratelimit-remaining", "0")),
        ("/api/secondary", Reply::status(429).with("retry-after", "30")),
        ("/api/forbidden", Reply::status(403).with("x-ratelimit-remaining", "41")),
        ("/api/broken", Reply::status(500)),
        ("/other/limited", Reply::status(403).with("x-ratelimit-remaining", "0")),
    ]);
    // Each asked by a client of its own: once GitHub says its allowance is spent, a
    // client does not ask it again until the time it gives.
    let err = |path: &str| client(&server, None).get(&server.url(path)).unwrap_err();

    match err("/api/limited") {
        Error::RateLimited { source, hint } => {
            assert_eq!(source, "GitHub");
            assert!(hint.contains("Sign in"), "without a token the hint says how to raise the limit: {hint}");
        }
        other => panic!("expected RateLimited, got {other:?}"),
    }
    assert!(matches!(err("/api/secondary"), Error::RateLimited { .. }));
    // Told to wait, a client waits: GitHub is not asked again meanwhile.
    let waiting = client(&server, None);
    assert!(waiting.get(&server.url("/api/secondary")).is_err());
    let asked = server.requests().len();
    assert!(matches!(waiting.get(&server.url("/api/other")), Err(Error::RateLimited { .. })));
    assert_eq!(server.requests().len(), asked, "nothing more was sent");
    assert!(
        matches!(err("/api/forbidden"), Error::Status { code: 403, .. }),
        "a 403 with quota left is not a rate limit"
    );
    assert!(matches!(err("/api/broken"), Error::Status { code: 500, .. }));
    assert!(matches!(err("/api/missing"), Error::NotFound(_)));
    assert!(matches!(err("/other/limited"), Error::Status { code: 403, .. }), "only the API host is read as GitHub");

    // With a token the advice changes: adding one would not help.
    match client(&server, Some("t")).get(&server.url("/api/limited")).unwrap_err() {
        Error::RateLimited { hint, .. } => assert!(!hint.contains("Add a GitHub token"), "{hint}"),
        other => panic!("{other:?}"),
    }

    // Nothing listening at all: a sentence a person can act on, no library internals.
    let dead = NetHttp::with_options(None, "http://127.0.0.1:1", false);
    match dead.get("http://127.0.0.1:1/x?secret=1").unwrap_err() {
        Error::Network(message) => {
            assert_eq!(message, "couldn't connect to 127.0.0.1:1. Check your internet connection.");
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_remaining_allowance_is_tracked() {
    let limits = |remaining: &str| {
        Reply::json("{}")
            .with("x-ratelimit-limit", "60")
            .with("x-ratelimit-remaining", remaining)
            .with("x-ratelimit-reset", "1700001380")
    };
    let server = Server::start(vec![
        ("/api/a", limits("59")),
        ("/api/b", limits("58")),
        (
            "/api/out",
            Reply::status(403)
                .with("x-ratelimit-limit", "60")
                .with("x-ratelimit-remaining", "0")
                .with("x-ratelimit-reset", "1700001380"),
        ),
        ("/other", limits("1")),
    ]);
    let http = client(&server, None);
    assert_eq!(http.quota(), None, "unknown until GitHub has answered once");
    http.get(&server.url("/api/a")).unwrap();
    http.get(&server.url("/api/b")).unwrap();
    http.get(&server.url("/other")).unwrap();
    let quota = http.quota().unwrap();
    assert_eq!((quota.remaining, quota.limit), (58, 60), "other hosts do not change it");
    assert_eq!(quota.describe(1_700_000_000), "58 of 60 GitHub requests left; refills in 23 minutes");
    assert_eq!(quota.describe(1_800_000_000), "58 of 60 GitHub requests left; refills now");

    let _ = http.get(&server.url("/api/out"));
    assert_eq!(http.quota().unwrap().remaining, 0, "an error response updates it too");

    // The cache passes it through.
    let cached = CachedHttp::new(http, temp("quota"), Duration::from_secs(60));
    assert_eq!(cached.quota().unwrap().remaining, 0);
}

#[test]
fn downloads_report_progress_and_hash_what_they_wrote() {
    let body: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8).collect();
    let reply = Reply { status: 200, headers: vec![], body: body.clone(), slow: false };
    let server = Server::start(vec![("/files/app.bin", reply)]);
    let http = client(&server, None);
    let dest = temp("download").join("deep").join("app.bin");

    let mut calls = Vec::new();
    let hash = http
        .download(&server.url("/files/app.bin"), &dest, &mut |done, total| {
            calls.push((done, total));
            true
        })
        .unwrap();
    assert_eq!(std::fs::read(&dest).unwrap(), body);
    use sha2::{Digest, Sha256};
    assert_eq!(hash, crumpet_fetch::http::hex(&Sha256::digest(&body)));
    assert!(calls.windows(2).all(|w| w[0].0 < w[1].0), "progress only moves forward");
    assert_eq!(calls.last().unwrap(), &(200_000, Some(200_000)));
    assert!(!dest.with_extension("part").exists(), "no leftovers");
}

#[test]
fn a_cancelled_download_leaves_nothing_behind() {
    let reply = Reply { status: 200, headers: vec![], body: vec![7u8; 400_000], slow: true };
    let server = Server::start(vec![("/files/big.bin", reply)]);
    let http = client(&server, None);
    let dest = temp("cancel").join("big.bin");
    let mut calls = 0;
    let err = http
        .download(&server.url("/files/big.bin"), &dest, &mut |_, _| {
            calls += 1;
            calls < 2
        })
        .unwrap_err();
    assert!(matches!(err, Error::Cancelled));
    assert!(!dest.exists(), "a cancelled download must not look finished");
    assert!(!dest.with_extension("part").exists());
}

#[test]
fn a_failed_download_does_not_create_the_file() {
    let server = Server::start(vec![]);
    let http = client(&server, None);
    let dest = temp("missing").join("x.bin");
    assert!(matches!(http.download(&server.url("/nope"), &dest, &mut |_, _| true), Err(Error::NotFound(_))));
    assert!(!dest.exists());
}

#[test]
fn the_cache_absorbs_a_rate_limit() {
    // First the API answers, then it starts refusing: the cached answer keeps the app usable.
    let good = Server::start(vec![("/api/data", Reply::json("{\"n\":1}"))]);
    let dir = temp("cache");
    let fresh = CachedHttp::new(client(&good, None), dir.clone(), Duration::from_secs(600));
    assert_eq!(fresh.get(&good.url("/api/data")).unwrap(), "{\"n\":1}");
    assert_eq!(fresh.get(&good.url("/api/data")).unwrap(), "{\"n\":1}");
    assert_eq!(good.requests().len(), 1, "the second read never reached the network");

    // Same URL, expired cache, server now rate limiting. The entry is keyed by URL, so
    // point a zero-TTL cache at a client whose requests fail.
    let dead = NetHttp::with_options(None, "http://127.0.0.1:1", false);
    let expired = CachedHttp::new(dead, dir, Duration::ZERO);
    assert_eq!(expired.get(&good.url("/api/data")).unwrap(), "{\"n\":1}", "stale beats nothing");
}

// ---- GitHub -----------------------------------------------------------------------

fn github(server: &Server) -> GitHub {
    GitHub::with_api(Arc::new(client(server, None)), &server.url("/api"))
}

#[test]
fn github_search_parses_the_documented_shape() {
    let query =
        "/api/search/repositories?q=tetris%20in%3Aname%2Cdescription%20fork%3Afalse%20archived%3Afalse&per_page=5";
    let server = Server::start(vec![(query, Reply::json(&fixture("github_search.json")))]);
    let hits = github(&server).search("tetris", 5).unwrap();
    assert_eq!(hits.len(), 2);
    assert_eq!(hits[0].id, AppId::new(SourceKind::GitHub, "dtrupenn/Tetris"));
    assert_eq!(hits[0].name, "Tetris");
    assert_eq!(hits[0].author, "dtrupenn");
    assert_eq!(hits[0].popularity, Some(1));
    assert_eq!(hits[0].license.as_deref(), Some("MIT"));
    assert_eq!(hits[0].homepage, "https://github.com/dtrupenn/Tetris");
    // Null description and null licence are fine.
    assert_eq!(hits[1].summary, "");
    assert_eq!(hits[1].license, None);
}

#[test]
fn github_releases_skip_drafts_and_keep_digests() {
    let server = Server::start(vec![(
        "/api/repos/octocat/Hello-World/releases?per_page=6",
        Reply::json(&fixture("github_releases.json")),
    )]);
    let releases = github(&server).releases("octocat/Hello-World").unwrap();
    let tags: Vec<&str> = releases.iter().map(|r| r.version.as_str()).collect();
    assert_eq!(tags, ["v2.0.0-rc.1", "v1.0.0"], "the draft is gone");
    assert!(releases[0].prerelease);
    assert_eq!(releases[0].notes, "", "a null body is empty notes");
    assert_eq!(releases[0].assets[0].digest, None);
    let stable = &releases[1];
    assert_eq!(stable.published, "2013-02-27");
    assert_eq!(stable.assets.len(), 3);
    assert_eq!(
        stable.assets[0].digest.as_deref(),
        Some("sha256:2151b604e3429bff440b9fbc03eb3617bc2603cda96c95b9bb05277f9ddba255")
    );
    assert_eq!(stable.assets[2].size, 0, "a missing size is tolerated");
    // How often each release's files were fetched, added up; a file without a count adds none.
    assert_eq!((releases[0].downloads, stable.downloads), (Some(3), Some(42)));
}

#[test]
fn an_archived_github_project_says_so() {
    let repo = |archived: bool| {
        format!(
            r#"{{"name":"old","full_name":"a/old","owner":{{"login":"a"}},"description":null,"html_url":"https://github.com/a/old","stargazers_count":9,"license":null,"archived":{archived}}}"#
        )
    };
    let server = Server::start(vec![
        ("/api/repos/a/old", Reply::json(&repo(true))),
        ("/api/repos/a/live", Reply::json(&repo(false))),
    ]);
    assert!(github(&server).summary("a/old").unwrap().warning.unwrap().contains("no longer maintained"));
    assert_eq!(github(&server).summary("a/live").unwrap().warning, None);
}

#[test]
fn github_details_end_to_end_over_http() {
    let repo = r#"{"name":"Hello-World","full_name":"octocat/Hello-World","owner":{"login":"octocat"},
        "description":"My first repository","html_url":"https://github.com/octocat/Hello-World","stargazers_count":80,"license":null}"#;
    let server = Server::start(vec![
        ("/api/repos/octocat/Hello-World", Reply::json(repo)),
        ("/api/repos/octocat/Hello-World/releases?per_page=6", Reply::json(&fixture("github_releases.json"))),
    ]);
    let catalog = |preset: &str| {
        let http: Arc<dyn Http> = Arc::new(client(&server, None));
        let source: Arc<dyn Source> = Arc::new(GitHub::with_api(http.clone(), &server.url("/api")));
        Catalog::with_sources(Platform::preset(preset).unwrap(), http, vec![source], Index::default())
    };
    let id = AppId::new(SourceKind::GitHub, "octocat/Hello-World");

    // Debian: the stable .deb wins over the newer release candidate's AppImage.
    let debian = catalog("linux-x64-debian").details(&id).unwrap();
    let release = debian.release.unwrap();
    assert_eq!(release.version, "v1.0.0");
    assert_eq!(release.options[0].asset.name, "hello_1.0.0_amd64.deb");
    assert_eq!(release.options[0].verdict.level, Level::Native);
    assert!(release.hidden.iter().any(|h| h.name == "hello-1.0.0-arm64.dmg" && h.reason == "Built for macOS"));
    assert!(release.hidden.iter().any(|h| h.name == "example.zip"), "an archive that names no system is hidden");

    // Fedora has no use for the .deb; only the pre-release has something, so it is offered.
    let fedora = catalog("linux-x64-fedora").details(&id).unwrap();
    let release = fedora.release.unwrap();
    assert_eq!(release.version, "v2.0.0-rc.1");
    assert!(release.prerelease);

    // Apple silicon gets the dmg; Windows gets an explanation.
    let mac = catalog("macos-arm64").details(&id).unwrap();
    assert_eq!(mac.release.unwrap().options[0].asset.name, "hello-1.0.0-arm64.dmg");
    let windows = catalog("windows-x64").details(&id).unwrap();
    assert!(windows.unavailable_reason.unwrap().contains("Windows"));

    assert_eq!(
        catalog("linux-x64-debian").check_update(&id, "v0.9.0"),
        UpdateStatus::Available { version: "v1.0.0".into(), label: "Debian package · x86_64".into() }
    );
}

#[test]
fn a_rate_limited_search_is_reported_not_swallowed() {
    let server = Server::start(vec![(
        "/api/search/repositories?q=anything%20in%3Aname%2Cdescription%20fork%3Afalse%20archived%3Afalse&per_page=8",
        Reply::status(403).with("x-ratelimit-remaining", "0"),
    )]);
    let http: Arc<dyn Http> = Arc::new(client(&server, None));
    let source: Arc<dyn Source> = Arc::new(GitHub::with_api(http.clone(), &server.url("/api")));
    let catalog =
        Catalog::with_sources(Platform::preset("linux-x64-debian").unwrap(), http, vec![source], Index::default());
    let outcome = catalog.search("anything");
    assert!(outcome.apps.is_empty());
    assert_eq!(outcome.errors.len(), 1);
    assert_eq!(
        outcome.errors[0],
        "GitHub's request limit for this device is used up for now. Sign in to GitHub in Settings to raise the limit, or try again later."
    );
}

// ---- AUR --------------------------------------------------------------------------

fn aur(server: &Server) -> Aur {
    Aur::with_rpc(Arc::new(client(server, Some("github-token"))), &server.url("/rpc/v5"))
}

#[test]
fn aur_search_and_info_parse_the_documented_shape() {
    let server = Server::start(vec![
        ("/rpc/v5/search/paru?by=name-desc", Reply::json(&fixture("aur_search.json"))),
        ("/rpc/v5/info?arg[]=paru", Reply::json(&fixture("aur_info.json"))),
        ("/rpc/v5/info?arg[]=ghost", Reply::json(r#"{"resultcount":0,"results":[],"type":"multiinfo","version":5}"#)),
    ]);
    let source = aur(&server);

    let hits = source.search("paru", 10).unwrap();
    assert_eq!(hits.iter().map(|h| h.name.as_str()).collect::<Vec<_>>(), ["paru", "paru-bin"], "most votes first");
    assert_eq!(hits[0].popularity, Some(1045));
    assert_eq!(hits[0].version.as_deref(), Some("2.0.4-1"));
    assert_eq!(hits[1].author, "orphaned", "a null maintainer");
    assert!(hits[1].warning.as_deref().unwrap().contains("out of date"));
    assert_eq!(hits[0].warning, None);
    // Recent interest: the AUR's own figure, on a scale of nought to one.
    let (paru, paru_bin) = (hits[0].momentum.unwrap(), hits[1].momentum.unwrap());
    assert!(paru > paru_bin && paru < 1.0 && paru_bin > 0.25, "{paru} {paru_bin}");
    assert_eq!((hits[0].downloads, hits[0].verified), (None, false), "the AUR counts no downloads");

    let summary = source.summary("paru").unwrap();
    assert_eq!(summary.license.as_deref(), Some("GPL-3.0-or-later"));
    let releases = source.releases("paru").unwrap();
    assert_eq!(releases[0].version, "2.0.4-1");
    assert_eq!(releases[0].published, "2024-07-09");
    assert_eq!(releases[0].assets[0].url, "https://aur.archlinux.org/cgit/aur.git/snapshot/paru.tar.gz");

    assert!(matches!(source.summary("ghost"), Err(Error::NotFound(_))));
    // The GitHub token is never sent to the AUR.
    assert!(server.requests().iter().all(|(_, headers)| !headers.contains_key("authorization")));
}

#[test]
fn an_aur_search_costs_one_request() {
    let server = Server::start(vec![("/rpc/v5/search/paru?by=name-desc", Reply::json(&fixture("aur_search.json")))]);
    let http: Arc<dyn Http> = Arc::new(client(&server, None));
    let source: Arc<dyn Source> = Arc::new(Aur::with_rpc(http.clone(), &server.url("/rpc/v5")));
    let on = |preset: &str| {
        Catalog::with_sources(Platform::preset(preset).unwrap(), http.clone(), vec![source.clone()], Index::default())
    };

    let outcome = on("linux-x64-arch").search("paru");
    assert!(outcome.errors.is_empty(), "{:?}", outcome.errors);
    let found: Vec<_> =
        outcome.apps.iter().map(|a| (a.name.as_str(), a.install_label.as_deref(), a.version.as_deref())).collect();
    assert_eq!(
        found,
        [("paru", Some("AUR package"), Some("2.0.4-1")), ("paru-bin", Some("AUR package"), Some("2.0.4-1"))]
    );
    assert_eq!(server.requests().len(), 1, "no per-package lookups: the search result is enough");

    // Not an Arch system: the AUR is not asked at all.
    assert!(on("linux-x64-debian").search("paru").apps.is_empty());
    assert_eq!(server.requests().len(), 1);
}

#[test]
fn aur_errors_and_short_queries() {
    let server = Server::start(vec![("/rpc/v5/search/zz?by=name-desc", Reply::json(&fixture("aur_error.json")))]);
    let source = aur(&server);
    assert!(source.search("z", 10).unwrap().is_empty(), "one letter never reaches the server");
    assert_eq!(server.requests().len(), 0);
    match source.search("zz", 10) {
        Err(Error::Parse(message)) => assert_eq!(message, "Query arg too small."),
        other => panic!("{other:?}"),
    }
    // Names that could change the URL are rejected before any request.
    assert!(source.summary("a/b").is_err());
    assert!(source.summary("x?arg[]=y").is_err());
    assert_eq!(server.requests().len(), 1);
}

#[test]
fn garbage_from_the_server_is_an_error_not_a_crash() {
    let server = Server::start(vec![
        ("/api/repos/a/b/releases?per_page=6", Reply::json("<html>502 Bad Gateway</html>")),
        ("/api/repos/a/c/releases?per_page=6", Reply::json("{\"message\":\"Not an array\"}")),
        ("/rpc/v5/info?arg[]=x", Reply::json("")),
    ]);
    assert!(matches!(github(&server).releases("a/b"), Err(Error::Parse(_))));
    assert!(matches!(github(&server).releases("a/c"), Err(Error::Parse(_))));
    assert!(matches!(aur(&server).summary("x"), Err(Error::Parse(_))));
}

// ---- Codeberg (Forgejo API) ----

const FORGEJO_SEARCH: &str = r#"{"ok":true,"data":[
  {"id":1,"name":"notes","full_name":"fern/notes","owner":{"id":7,"login":"fern","avatar_url":"x"},
   "description":"Plain notes","html_url":"https://codeberg.org/fern/notes","stars_count":321,"fork":false,"archived":false,"unknown_field":[1,2]},
  {"id":2,"name":"notes-fork","full_name":"other/notes-fork","owner":{"login":"other"},
   "description":"","html_url":"https://codeberg.org/other/notes-fork","stars_count":2,"fork":true,"archived":false},
  {"id":3,"name":"old-notes","full_name":"fern/old-notes","owner":{"login":"fern"},
   "html_url":"https://codeberg.org/fern/old-notes","archived":true}]}"#;

const FORGEJO_RELEASES: &str = r#"[
  {"id":9,"tag_name":"v2.0.0-draft","draft":true,"prerelease":false,"published_at":null,"body":null,"assets":[]},
  {"id":8,"tag_name":"v1.6.0","name":"1.6","draft":false,"prerelease":false,"published_at":"2026-10-19T08:00:00Z",
   "body":"Faster sync","assets":[
     {"id":1,"name":"notes_1.6.0_amd64.deb","size":1048576,"download_count":4,"browser_download_url":"https://codeberg.org/fern/notes/releases/download/v1.6.0/notes_1.6.0_amd64.deb"},
     {"id":2,"name":"notes-1.6.0-arm64-v8a.apk","size":2097152,"browser_download_url":"https://codeberg.org/fern/notes/releases/download/v1.6.0/notes-1.6.0-arm64-v8a.apk"}]}]"#;

#[test]
fn codeberg_search_and_releases_parse_the_documented_shape() {
    use crumpet_fetch::source::forgejo::Forgejo;
    let server = Server::start(vec![
        ("/forge/v1/repos/search?q=notes&limit=5&sort=stars&order=desc", Reply::json(FORGEJO_SEARCH)),
        (
            "/forge/v1/repos/fern/notes",
            Reply::json(
                r#"{"name":"notes","full_name":"fern/notes","owner":{"login":"fern"},"description":"Plain notes","html_url":"https://codeberg.org/fern/notes","stars_count":321}"#,
            ),
        ),
        ("/forge/v1/repos/fern/notes/releases?limit=6", Reply::json(FORGEJO_RELEASES)),
    ]);
    let source = Forgejo::with_api(Arc::new(client(&server, Some("github-token"))), &server.url("/forge/v1"));

    let hits = source.search("notes", 5).unwrap();
    assert_eq!(hits.len(), 1, "forks and archived repositories are left out");
    assert_eq!(hits[0].id, AppId::new(SourceKind::Codeberg, "fern/notes"));
    assert_eq!(hits[0].popularity, Some(321));
    assert_eq!(source.summary("fern/notes").unwrap().author, "fern");

    let releases = source.releases("fern/notes").unwrap();
    assert_eq!(releases.len(), 1, "drafts are skipped");
    assert_eq!((releases[0].version.as_str(), releases[0].published.as_str()), ("v1.6.0", "2026-10-19"));
    assert_eq!(releases[0].assets.len(), 2);
    assert_eq!(releases[0].assets[0].digest, None, "Forgejo publishes no checksum with a file");

    assert!(matches!(source.releases("../x"), Err(Error::NotFound(_))), "keys are checked before they reach a URL");
    for (path, headers) in server.requests() {
        assert!(!headers.contains_key("authorization"), "the GitHub token must not go to Codeberg ({path})");
    }
}

// ---- Flathub ----

#[test]
fn flathub_search_and_details_parse_the_shapes_its_source_code_describes() {
    use crumpet_fetch::source::flathub::Flathub;
    let search = r#"{"hits":[
      {"app_id":"org.example.Notes","id":"org_example_Notes","name":"Notes","summary":"Write things down",
       "icon":"https://dl.flathub.org/media/org/example/Notes/icon.png","developer_name":"Example","project_license":"MIT",
       "installs_last_month":1234,"arches":["x86_64"],"unknown":true,"verification_verified":true,"trending":3.5},
      {"app_id":"../../etc","name":"bad"}],
      "query":"notes","totalHits":2}"#;
    let appstream = r#"{"type":"desktop-application","id":"org.example.Notes","name":"Notes","summary":"Write things down",
      "description":"<p>Plain notes.</p><ul><li>Fast</li></ul>","developer_name":"Example",
      "icon":"https://evil.example/icon.png","project_license":"MIT",
      "releases":[{"version":"2.1","timestamp":1793750400,"description":"<p>Fixes</p>"},{"version":"2.0","timestamp":"1790000000"}],
      "screenshots":[{"sizes":[{"width":"224","src":"https://dl.flathub.org/media/a-small.png"},{"width":752,"src":"https://dl.flathub.org/media/a.png"}]},
                     {"sizes":[{"width":"1504","src":"https://dl.flathub.org/media/b.webp"}]},
                     {"sizes":[{"width":"752","src":"https://elsewhere.example/c.png"}]}],
      "urls":{"homepage":"https://example.org/notes","vcs_browser":"https://github.com/example/notes","donation":"http://plain.example/give","bugtracker":"https://example.org/notes/issues","help":null},
      "metadata":{"flathub::verification::verified":"true","flathub::verification::method":"website"}}"#;
    let server = Server::start(vec![
        ("/fh/search?locale=en", Reply::json(search)),
        ("/fh/appstream/org.example.Notes", Reply::json(appstream)),
        (
            "/fh/stats/org.example.Notes",
            Reply::json(r#"{"installs_total":98765,"installs_last_month":1234,"installs_per_day":{}}"#),
        ),
        (
            "/fh/summary/org.example.Notes",
            Reply::json(r#"{"arches":["x86_64"],"download_size":4096,"installed_size":9000}"#),
        ),
    ]);
    let roots = temp("flathub-roots");
    std::fs::create_dir_all(roots.join("app").join("org.example.Notes")).unwrap();
    let source = Flathub::with_api(Arc::new(client(&server, Some("github-token"))), &server.url("/fh"), vec![roots]);

    let hits = source.search("notes", 5).unwrap();
    assert_eq!(hits.len(), 1, "an id that could not be a real app is dropped");
    assert_eq!(hits[0].id, AppId::new(SourceKind::Flathub, "org.example.Notes"));
    assert_eq!(hits[0].popularity, Some(1234));
    assert!(hits[0].verified, "Flathub has confirmed the developer");
    assert_eq!(hits[0].momentum, Some(0.75), "being installed more than before");
    assert_eq!(hits[0].icon_url.as_deref(), Some("https://dl.flathub.org/media/org/example/Notes/icon.png"));
    assert_eq!(hits[0].installed_version.as_deref(), Some("installed"), "found in Flatpak's own folder");
    let sent = &server.requests()[0].1;
    assert_eq!(sent[":method"], "POST");
    assert!(sent[":body"].contains(r#""query":"notes""#), "{}", sent[":body"]);
    assert!(!sent.contains_key("authorization"), "the GitHub token must not go to Flathub");

    let summary = source.summary("org.example.Notes").unwrap();
    assert_eq!(summary.homepage, "https://example.org/notes");
    // The other pages its makers name, the safe ones only.
    assert_eq!(
        summary.links,
        [
            ("bugs", "https://example.org/notes/issues".to_string()),
            ("source", "https://github.com/example/notes".to_string())
        ]
    );
    assert_eq!((summary.popularity, summary.downloads, summary.verified), (Some(1234), Some(98765), true));
    assert_eq!(summary.icon_url, None, "an icon served from somewhere else is not fetched");

    let releases = source.releases("org.example.Notes").unwrap();
    assert_eq!((releases[0].version.as_str(), releases[0].published.as_str()), ("2.1", "2026-11-04"));
    assert_eq!(releases[0].notes, "Fixes");
    assert_eq!(releases[0].assets[0].size, 4096);
    assert_eq!(source.about("org.example.Notes").unwrap().as_deref(), Some("Plain notes.\n\n•  Fast"));
    assert_eq!(
        source.pictures("org.example.Notes"),
        ["https://dl.flathub.org/media/a.png"],
        "the size nearest a page; no WebP (cannot be drawn), nothing from another host"
    );
    assert!(matches!(source.summary("not-an-id"), Err(Error::NotFound(_))));
}

// ---- GitLab, Homebrew, the Snap Store and F-Droid ----
//
// Unlike the fixtures above, these were captured from the live services and trimmed.

#[test]
fn gitlab_projects_and_their_release_links_are_read() {
    use crumpet_fetch::source::gitlab::GitLab;
    let server = Server::start(vec![
        (
            "/gl/projects?search=inkscape&order_by=star_count&sort=desc&visibility=public&per_page=5",
            Reply::json(&fixture("gitlab_projects.json")),
        ),
        ("/gl/projects/fdroid%2Ffdroidclient/releases?per_page=6", Reply::json(&fixture("gitlab_releases.json"))),
        // A project whose owner turned its Releases off.
        ("/gl/projects/someone%2Fno-releases/releases?per_page=6", Reply::status(403)),
        ("/gl/projects/someone%2Fthrottled/releases?per_page=6", Reply::status(429)),
    ]);
    let source = GitLab::with_api(Arc::new(client(&server, Some("github-token"))), &server.url("/gl"));
    let hits = source.search("inkscape", 5).unwrap();
    assert_eq!(hits[0].id, AppId::new(SourceKind::GitLab, "inkscape/inkscape"));
    assert_eq!((hits[0].name.as_str(), hits[0].popularity), ("inkscape", Some(4029)));
    assert!(hits[0].icon_url.as_deref().unwrap().starts_with("https://gitlab.com/"));
    assert!(source.search("ab", 5).unwrap().is_empty(), "GitLab refuses searches under three letters");

    assert!(source.releases("someone/no-releases").unwrap().is_empty(), "Releases turned off: none, not a failure");
    assert!(matches!(source.releases("someone/throttled"), Err(crumpet_fetch::error::Error::RateLimited { .. })));
    let releases = source.releases("fdroid/fdroidclient").unwrap();
    assert_eq!(releases[0].version, "1.23.2");
    let names: Vec<&str> = releases[0].assets.iter().map(|a| a.name.as_str()).collect();
    assert!(names.contains(&"org.fdroid.fdroid_1023052.apk"), "a link's file name is what gets classified: {names:?}");
    assert!(matches!(source.releases("../x"), Err(Error::NotFound(_))));
    for (path, headers) in server.requests() {
        assert!(!headers.contains_key("authorization"), "the GitHub token must not go to GitLab ({path})");
    }
}

#[test]
fn a_homebrew_cask_becomes_a_checked_download_for_this_mac() {
    use crumpet_fetch::source::homebrew::Homebrew;
    let server = Server::start(vec![
        ("/brew/analytics/cask-install/30d.json", Reply::json(&fixture("brew_analytics.json"))),
        ("/brew/cask/firefox.json", Reply::json(&fixture("brew_cask.json"))),
    ]);
    let mac = Platform::preset("macos-arm64").unwrap();
    let source = Homebrew::with_api(Arc::new(client(&server, None)), &server.url("/brew"), &mac);
    assert!(source.available_on(&mac) && !source.available_on(&Platform::preset("windows-x64").unwrap()));

    // Names are matched against the list of installs; details come from the cask itself.
    let hits = source.search("firefox", 1).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].id, AppId::new(SourceKind::Homebrew, "firefox"));
    assert_eq!((hits[0].name.as_str(), hits[0].summary.as_str()), ("Mozilla Firefox", "Web browser"));
    assert!(hits[0].popularity.unwrap() > 1000, "installs in the last thirty days");

    let release = &source.releases("firefox").unwrap()[0];
    let file = &release.assets[0];
    assert!(file.name.ends_with(".dmg") && file.url.starts_with("https://"), "{}", file.name);
    assert!(file.digest.as_deref().unwrap().starts_with("sha256:"), "the cask's checksum is checked after download");
    assert_eq!(file.info.as_ref().unwrap().format, crumpet_fetch::asset::Format::Dmg);
    assert!(matches!(source.summary("../x"), Err(Error::NotFound(_))));
}

#[test]
fn the_snap_store_is_searched_and_installs_are_left_to_snapd() {
    use crumpet_fetch::source::snap::SnapStore;
    let fields = "title,summary,description,publisher,version,media,download,license,confinement,categories";
    let find = format!("/snap/find?q=vlc&fields={fields}");
    let info = format!("/snap/info/vlc?fields={fields}");
    let find_arm = format!("/snap/find?q=vlc&fields={fields}&architecture=arm64");
    let server = Server::start(vec![
        (find.as_str(), Reply::json(&fixture("snap_find.json"))),
        (info.as_str(), Reply::json(&fixture("snap_info.json"))),
        (find_arm.as_str(), Reply::json(r#"{"results": []}"#)),
    ]);
    let source = SnapStore::with_api(Arc::new(client(&server, None)), &server.url("/snap"));
    assert!(!source.available_on(&Platform::preset("linux-x64-debian").unwrap()), "only where snapd is set up");

    let hits = source.search("vlc", 5).unwrap();
    assert_eq!(hits[0].id, AppId::new(SourceKind::Snap, "vlc"));
    assert_eq!((hits[0].name.as_str(), hits[0].author.as_str()), ("VLC", "VideoLAN"));
    // Filed under Crumpet Store's kind for the Snap Store's "photo-and-video".
    assert_eq!(hits[0].categories, ["graphics"]);
    let release = &source.releases("vlc").unwrap()[0];
    assert!(!release.version.is_empty() && release.assets[0].size > 0);
    assert_eq!(release.assets[0].info.as_ref().unwrap().format, crumpet_fetch::asset::Format::SnapStore);
    assert!(source.about("vlc").unwrap().unwrap().starts_with("VLC is"));
    // On an arm64 machine: the store is asked for arm64 builds, and a snap built for
    // amd64 alone (as this one is) has nothing to install there.
    let arm = SnapStore::with_api(Arc::new(client(&server, None)), &server.url("/snap"))
        .for_arch(crumpet_fetch::platform::Arch::Aarch64);
    assert!(arm.search("vlc", 5).unwrap().is_empty(), "asked for arm64 builds only");
    assert!(arm.releases("vlc").unwrap().is_empty(), "no amd64 build offered on arm64");
    let amd = SnapStore::with_api(Arc::new(client(&server, None)), &server.url("/snap"))
        .for_arch(crumpet_fetch::platform::Arch::X86_64);
    assert_eq!(amd.releases("vlc").unwrap().len(), 1);
    // Nothing is installed where snapd has no folders. (Asked of an empty folder, not
    // of the computer the test runs on, which may well have snaps.)
    let nowhere = std::env::temp_dir().join(format!("bilby-no-snaps-{}", std::process::id()));
    let bare =
        SnapStore::with_api(Arc::new(client(&server, None)), &server.url("/snap")).installed_under(&nowhere, &nowhere);
    assert!(bare.installed_apps().is_empty() && bare.summary("vlc").unwrap().installed_version.is_none());
    // With VLC installed by snapd: it is one of the device's apps, by the name its
    // menu entry gives, and its page knows the version that is here.
    let root = std::env::temp_dir().join(format!("bilby-snaps-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let (snaps, menu) = (root.join("snap"), root.join("applications"));
    std::fs::create_dir_all(snaps.join("vlc/current/meta")).unwrap();
    std::fs::create_dir_all(snaps.join("core22/current/meta")).unwrap();
    std::fs::create_dir_all(&menu).unwrap();
    std::fs::write(snaps.join("vlc/current/meta/snap.yaml"), "name: vlc\nversion: '3.0.20'\n").unwrap();
    std::fs::write(snaps.join("core22/current/meta/snap.yaml"), "name: core22\nversion: '20240111'\ntype: base\n")
        .unwrap();
    // A terminal program has no menu entry of the kind that opens it, and is still listed.
    std::fs::create_dir_all(snaps.join("htop/current/meta")).unwrap();
    std::fs::write(snaps.join("htop/current/meta/snap.yaml"), "name: htop\nversion: 3.5.3\n").unwrap();
    std::fs::write(
        menu.join("vlc_vlc.desktop"),
        "[Desktop Entry]\nType=Application\nName=VLC media player\nExec=/snap/bin/vlc %U\n",
    )
    .unwrap();
    let source =
        SnapStore::with_api(Arc::new(client(&server, None)), &server.url("/snap")).installed_under(&snaps, &menu);
    let here = source.installed_apps();
    assert_eq!(here.len(), 2, "the runtime that came with them is not an app: {here:?}");
    assert_eq!((here[0].key.as_str(), here[0].name.as_str(), &here[0].entry), ("htop", "htop", &None));
    assert_eq!((here[1].key.as_str(), here[1].name.as_str()), ("vlc", "VLC media player"));
    assert_eq!(here[1].entry.as_deref(), Some(menu.join("vlc_vlc.desktop").as_path()));
    assert_eq!(source.summary("vlc").unwrap().installed_version.as_deref(), Some("3.0.20"));
    let _ = std::fs::remove_dir_all(&root);
    // Whether this snap is held in, as the store lists it for the stable channel.
    let safety = source.safety("vlc");
    assert_eq!(safety[0].text, "Sandboxed. This snap is confined to the access it declares.");
}

#[test]
fn f_droid_apps_are_found_and_each_version_is_one_apk() {
    use crumpet_fetch::source::fdroid::FDroid;
    let server = Server::start(vec![
        ("/fs/search_apps?q=newpipe", Reply::json(&fixture("fdroid_search.json"))),
        ("/fd/api/v1/packages/org.schabi.newpipe", Reply::json(&fixture("fdroid_package.json"))),
    ]);
    let source = FDroid::with_api(Arc::new(client(&server, None)), &server.url("/fs"), &server.url("/fd"));
    assert!(source.available_on(&Platform::preset("android-arm64").unwrap()));
    assert!(!source.available_on(&Platform::preset("linux-x64-debian").unwrap()));

    let hits = source.search("newpipe", 3).unwrap();
    assert_eq!(hits[0].id, AppId::new(SourceKind::FDroid, "org.schabi.newpipe"));
    assert_eq!(hits[0].name, "NewPipe");
    let releases = source.releases("org.schabi.newpipe").unwrap();
    assert_eq!(releases[0].version, "0.29.3", "the version F-Droid suggests comes first");
    assert!(releases[0].assets[0].url.ends_with("/repo/org.schabi.newpipe_1017.apk"));
    assert_eq!(releases.len(), 2, "the same version listed twice is offered once");
}

// ---- other stores, handed over to ----

#[test]
fn a_steam_game_lists_its_add_ons_and_is_ranked_by_how_many_reviewed_it() {
    use crumpet_fetch::source::steam::Steam;
    use crumpet_fetch::source::Source;
    let game = r#"{"10":{"success":true,"data":{"type":"game","name":"Night City","steam_appid":10,"is_free":false,
        "dlc":[11,12],"price_overview":{"currency":"USD","final":5999,"final_formatted":"$59.99"}}}}"#;
    let add_on = r#"{"11":{"success":true,"data":{"type":"dlc","name":"Night City: Dogtown","steam_appid":11,
        "is_free":false,"short_description":"A new district.","fullgame":{"appid":"10","name":"Night City"},
        "price_overview":{"currency":"USD","final":2999,"final_formatted":"$29.99"}}}}"#;
    let free = r#"{"12":{"success":true,"data":{"type":"dlc","name":"Night City Bonus","steam_appid":12,"is_free":true,
        "fullgame":{"appid":"10","name":"Night City"}}}}"#;
    let page = r#"{"results_html":"<a data-ds-appid=\"620\"><span data-tooltip-html=\"Overwhelmingly Positive&lt;br&gt;98% of the 380,123 user reviews for this game are positive.\"></span></a>"}"#;
    let server = Server::start(vec![
        ("/st/appdetails?appids=10&l=english&cc=US", Reply::json(game)),
        ("/st/appdetails?appids=11&l=english&cc=US", Reply::json(add_on)),
        ("/st/appdetails?appids=12&l=english&cc=US", Reply::json(free)),
        ("/st/storesearch/?term=portal&l=english&cc=US", Reply::json(&fixture("steam_search.json"))),
        (
            "/st/search/results/?term=portal&infinite=1&count=25&start=0&cc=US&l=english&category1=998",
            Reply::json(page),
        ),
    ]);
    let linux = Platform::preset("linux-x64-debian").unwrap();
    let steam = Steam::with_api(Arc::new(client(&server, None)), &server.url("/st"), &linux, vec![], true);
    // What is sold to add to the game, each with its price.
    let add_ons = steam.add_ons("10");
    let told: Vec<_> = add_ons.iter().map(|a| (a.id.to_string(), a.name.as_str(), a.price.as_deref())).collect();
    assert_eq!(
        told,
        [
            ("steam:11".to_string(), "Night City: Dogtown", Some("$29.99")),
            ("steam:12".to_string(), "Night City Bonus", Some("Free"))
        ]
    );
    // An add-on names the game it is for; a game names none.
    assert_eq!(
        steam.add_on_to("11").map(|game| (game.id.to_string(), game.name)),
        Some(("steam:10".into(), "Night City".into()))
    );
    assert!(steam.add_on_to("10").is_none() && steam.add_ons("11").is_empty());
    // A search hit carries how many players reviewed it, where Steam's page says.
    let hits = steam.search("portal", 10).unwrap();
    assert_eq!(hits[0].popularity, Some(380_123));
    assert!((hits[0].rating.unwrap().stars - 4.9).abs() < 0.01);
    assert_eq!(hits[1].popularity, None);
}

#[test]
fn steam_apps_are_found_and_handed_to_steam() {
    use crumpet_fetch::source::steam::Steam;
    let server = Server::start(vec![
        ("/st/storesearch/?term=portal&l=english&cc=US", Reply::json(&fixture("steam_search.json"))),
        ("/st/appdetails?appids=620&l=english&cc=US", Reply::json(&fixture("steam_app.json"))),
    ]);
    let http = || Arc::new(client(&server, Some("github-token")));
    let linux = Platform::preset("linux-x64-debian").unwrap();
    let mac = Platform::preset("macos-arm64").unwrap();
    let with_steam = Steam::with_api(http(), &server.url("/st"), &linux, vec![], true);

    // On Linux, Windows-only games are offered too (Steam runs them through Proton).
    let hits = with_steam.search("portal", 10).unwrap();
    assert_eq!(hits.iter().map(|h| h.name.as_str()).collect::<Vec<_>>()[..3], ["Portal 2", "Portal", "Portal Knights"]);
    assert_eq!(hits[0].id, AppId::new(SourceKind::Steam, "620"));
    assert_eq!(hits[0].price.as_deref(), Some("$9.99"));
    // On a Mac, only what Steam has for the Mac.
    let on_mac = Steam::with_api(http(), &server.url("/st"), &mac, vec![], true).search("portal", 10).unwrap();
    assert!(
        on_mac.iter().all(|h| h.name.starts_with("Bridge Constructor")),
        "{:?}",
        on_mac.iter().map(|h| &h.name).collect::<Vec<_>>()
    );

    let app = with_steam.summary("620").unwrap();
    assert_eq!((app.name.as_str(), app.author.as_str(), app.price.as_deref()), ("Portal 2", "Valve", Some("$9.99")));
    assert!(app.popularity.unwrap() > 100_000 && !app.summary.contains("&quot;"), "{}", app.summary);
    let release = &with_steam.releases("620").unwrap()[0];
    let links: Vec<&str> = release.assets.iter().map(|a| a.url.as_str()).collect();
    assert_eq!(links, ["steam://install/620", "steam://store/620"], "install first, its store page second");
    assert_eq!(app.warning, None, "Portal 2 has a Linux build and Steam is here: nothing to warn about");
    assert_eq!(with_steam.pictures("620").len(), 2);

    // Without Steam on the machine there is nothing to hand over to: the web page says how to get it.
    let without = Steam::with_api(http(), &server.url("/st"), &linux, vec![], false);
    let release = &without.releases("620").unwrap()[0];
    assert_eq!(release.assets[0].url, "https://store.steampowered.com/app/620");
    assert!(without.summary("620").unwrap().warning.unwrap().contains("Steam is not installed"));

    // A game made only for Windows: its page says how players find it on Linux, from
    // ProtonDB; where ProtonDB has nothing or cannot be reached, only that Proton is used.
    let windows_only = fixture("steam_app.json").replace("\"linux\": true", "\"linux\": false");
    assert_ne!(windows_only, fixture("steam_app.json"));
    let notice = |protondb: Option<&str>| {
        let mut routes = vec![("/st/appdetails?appids=620&l=english&cc=US", Reply::json(&windows_only))];
        if let Some(answer) = protondb {
            routes.push(("/st/protondb/reports/summaries/620.json", Reply::json(answer)));
        }
        let server = Server::start(routes);
        let steam = Steam::with_api(Arc::new(client(&server, None)), &server.url("/st"), &linux, vec![], true);
        steam.summary("620").unwrap().warning.unwrap()
    };
    let gold = notice(Some(
        r#"{"bestReportedTier":"platinum","confidence":"strong","score":0.79,"tier":"gold","total":2109}"#,
    ));
    assert!(gold.contains("Runs well on Linux, players say.") && gold.contains("2109 players reported"), "{gold}");
    let borked = notice(Some(r#"{"tier":"borked","total":412}"#));
    assert!(borked.contains("Does not run on Linux, players say."), "{borked}");
    for unsure in
        [None, Some(r#"{"tier":"pending","total":2}"#), Some(r#"{"tier":"platinum","total":1}"#), Some("not json")]
    {
        assert!(notice(unsure).contains("works for most games but not all"), "{unsure:?}");
    }

    // Valve's own test on SteamOS comes first, and says why when it fails; a game that
    // needs another company's account says so, without Steam's remarks in brackets.
    let tested = |report: &str| {
        let with_account = windows_only.replacen(
            "\"steam_appid\"",
            "\"ext_user_account_notice\": \"EA Account (Supports Linking to Steam Account)\", \"steam_appid\"",
            1,
        );
        let server = Server::start(vec![
            ("/st/appdetails?appids=620&l=english&cc=US", Reply::json(&with_account)),
            ("/st/protondb/reports/summaries/620.json", Reply::json(r#"{"tier":"gold","total":2109}"#)),
            ("/st/store/saleaction/ajaxgetdeckappcompatibilityreport?nAppID=620&l=english", Reply::json(report)),
        ]);
        let steam = Steam::with_api(Arc::new(client(&server, None)), &server.url("/st"), &linux, vec![], true);
        steam.summary("620").unwrap().warning.unwrap()
    };
    let blocked = tested(
        r##"{"success":1,"results":{"steamos_resolved_category":1,"steamos_resolved_items":[{"display_type":1,"loc_token":"#SteamOS_TestResult_UnsupportedAntiCheat_Other"}]}}"##,
    );
    assert!(blocked.starts_with(crumpet_fetch::source::steam::VALVE[1]), "{blocked}");
    assert!(blocked.contains("Runs well on Linux, players say."), "players' word stays beside Valve's: {blocked}");
    assert!(
        blocked.contains("Steam says it also needs: EA Account.") && !blocked.contains("Supports Linking"),
        "{blocked}"
    );
    let works = tested(r#"{"results":{"steamos_resolved_category":2,"steamos_resolved_items":[]}}"#);
    assert!(works.starts_with(crumpet_fetch::source::steam::VALVE[0]), "{works}");
    // Not tested by Valve, or an answer that is not one: players' word alone, as before.
    for untested in [r#"{"results":{"steamos_resolved_category":0}}"#, "<html>"] {
        let said = tested(untested);
        assert!(!crumpet_fetch::source::steam::VALVE.iter().any(|v| said.contains(v)), "{said}");
        assert!(said.contains("Runs well on Linux, players say."), "{said}");
    }

    assert!(!with_steam.available_on(&Platform::preset("android-arm64").unwrap()));
    assert!(matches!(with_steam.summary("620x"), Err(Error::NotFound(_))));
    for (path, headers) in server.requests() {
        assert!(!headers.contains_key("authorization"), "the GitHub token must not go to Steam ({path})");
    }
}

#[test]
fn mac_app_store_apps_are_found_and_handed_to_the_app_store() {
    use crumpet_fetch::source::appstore::MacAppStore;
    let fixture_text = fixture("appstore_search.json");
    let server = Server::start(vec![
        ("/as/search?term=pixelmator&entity=macSoftware&country=us&limit=5", Reply::json(&fixture_text)),
        ("/as/lookup?id=6746662575&entity=macSoftware&country=us", Reply::json(&fixture_text)),
        (
            "/as/us/rss/customerreviews/id=6746662575/sortBy=mostHelpful/json",
            Reply::json(&fixture("appstore_reviews.json")),
        ),
        ("/as/us/rss/customerreviews/id=1/sortBy=mostHelpful/json", Reply::json(r#"{"feed":{"author":{}}}"#)),
    ]);
    let source = MacAppStore::with_api(Arc::new(client(&server, None)), &server.url("/as"));
    assert!(source.available_on(&Platform::preset("macos-arm64").unwrap()));
    assert!(!source.available_on(&Platform::preset("windows-x64").unwrap()));

    let hits = source.search("pixelmator", 5).unwrap();
    assert_eq!(hits[0].id, AppId::new(SourceKind::MacAppStore, "6746662575"));
    assert_eq!(hits[0].price.as_deref(), Some("Free"));
    assert_eq!(hits[1].price.as_deref(), Some("$49.99"));
    let rating = hits[0].rating.unwrap();
    assert!(rating.stars > 4.0 && rating.count > 100);
    assert!(hits[0].icon_url.as_deref().unwrap().contains(".mzstatic.com/"));

    let release = &source.releases("6746662575").unwrap()[0];
    assert_eq!(release.assets[0].url, "macappstore://apps.apple.com/app/id6746662575");
    assert!(release.assets[0].size > 0 && release.published.len() == 10);
    // It needs macOS 26: a Mac on 15 is told so, not offered "Get".
    let older = MacAppStore::with_api(Arc::new(client(&server, None)), &server.url("/as")).on_macos(Some((15, 0)));
    let refused = older.releases("6746662575").unwrap_err().to_string();
    assert!(refused.contains("needs macOS 26.0 or later") && refused.contains("macOS 15.0"), "{refused}");
    let newer = MacAppStore::with_api(Arc::new(client(&server, None)), &server.url("/as")).on_macos(Some((26, 1)));
    assert_eq!(newer.releases("6746662575").unwrap().len(), 1);

    // What people wrote, from Apple's feed; an app nobody reviewed has none.
    let reviews = source.reviews("6746662575");
    assert_eq!(reviews.len(), 3);
    assert_eq!((reviews[0].stars, reviews[0].title.as_str()), (5, "The whole enchilada"));
    assert!(reviews.iter().all(|r| !r.text.is_empty() && !r.author.is_empty() && r.date.len() == 10));
    assert_eq!(reviews[0].version, "4.2");
    // Apple gives a review no page of its own: each leads to where they all are.
    assert!(reviews.iter().all(|r| r.link == "https://apps.apple.com/app/id6746662575?see-all=reviews" && !r.cut));
    assert!(source.reviews("1").is_empty() && source.reviews("../x").is_empty());
}

#[test]
fn microsoft_store_apps_and_games_are_found_and_handed_to_the_store_app() {
    use crumpet_fetch::source::msstore::MicrosoftStore;
    const WHERE: &str = "market=US&locale=en-US&deviceFamily=Windows.Desktop";
    let server = Server::start(vec![
        (&format!("/ms/search?{WHERE}&query=forza"), Reply::json(&fixture("msstore_search.json"))),
        (&format!("/ms/products/9NCBCSZSJRSB?{WHERE}"), Reply::json(&fixture("msstore_product.json"))),
        (&format!("/ms/ratings/product/9NCBCSZSJRSB?{WHERE}"), Reply::json(&fixture("msstore_reviews.json"))),
    ]);
    let source = MicrosoftStore::with_api(Arc::new(client(&server, None)), &server.url("/ms"));
    assert!(source.available_on(&Platform::preset("windows-x64").unwrap()));
    assert!(!source.available_on(&Platform::preset("macos-arm64").unwrap()));
    assert!(!source.available_on(&Platform::preset("linux-x64-debian").unwrap()));

    // A search finds apps and games; an add-on to a game is not something to install.
    let hits = source.search("forza", 10).unwrap();
    let names: Vec<&str> = hits.iter().map(|app| app.name.as_str()).collect();
    assert_eq!(hits[0].id, AppId::new(SourceKind::MicrosoftStore, "9NKX70BBCDRN"));
    assert!(names.contains(&"Asphalt 8: Airborne") && names.contains(&"Forza Horizon 6 Official Theme"), "{names:?}");
    assert!(!names.iter().any(|name| name.contains("Hot Wheels")), "{names:?}");
    assert_eq!(hits[0].author, "Xbox Game Studios");
    assert_eq!(hits[0].price.as_deref(), Some("Included with Xbox Game Pass"));
    let priced = hits.iter().find(|app| app.name.contains("Deluxe")).unwrap();
    assert_eq!(priced.price.as_deref(), Some("$31.99"));
    assert_eq!(hits.iter().find(|app| app.name.contains("Asphalt")).unwrap().price.as_deref(), Some("Free"));
    // "18K" ratings is eighteen thousand.
    let rating = hits[0].rating.unwrap();
    assert!(rating.stars > 4.0 && rating.count >= 1000, "{rating:?}");
    for app in &hits {
        let icon = app.icon_url.as_deref().unwrap_or_else(|| panic!("{} has no picture", app.name));
        assert!(icon.starts_with("https://store-images.s-microsoft.com/image/") && icon.ends_with("?w=256&h=256"));
        assert_eq!(app.homepage, format!("https://apps.microsoft.com/detail/{}", app.id.key));
    }

    // One app in full: its page, its pictures, and the link that opens the Store on it.
    let spotify = source.summary("9NCBCSZSJRSB").unwrap();
    assert_eq!((spotify.name.as_str(), spotify.author.as_str()), ("Spotify - Music and Podcasts", "Spotify AB"));
    assert_eq!(spotify.price.as_deref(), Some("Free"));
    assert_eq!(spotify.rating.unwrap().count, 34828);
    assert!(spotify.summary.starts_with("Love music and podcasts?") && !spotify.summary.contains('\n'));
    assert!(source.about("9NCBCSZSJRSB").unwrap().unwrap().len() > spotify.summary.len());
    let pictures = source.pictures("9NCBCSZSJRSB");
    assert_eq!(pictures.len(), 3);
    assert!(pictures.iter().all(|url| url.ends_with("?w=1280&format=jpg")));
    let release = &source.releases("9NCBCSZSJRSB").unwrap()[0];
    assert_eq!(release.assets[0].url, "ms-windows-store://pdp/?ProductId=9NCBCSZSJRSB");
    assert!(crumpet_fetch::install::store_link_ok(&release.assets[0].url));
    assert!(release.assets[0].size > 1_000_000 && release.published == "2026-11-18");

    // What people wrote there, with the Store's bare carriage returns made line breaks.
    let reviews = source.reviews("9NCBCSZSJRSB");
    assert_eq!(reviews.len(), 3);
    assert_eq!(
        (reviews[0].stars, reviews[0].title.as_str(), reviews[0].author.as_str()),
        (2, "Development Mandatory", "Jacob")
    );
    assert!(reviews.iter().all(|r| (1..=5).contains(&r.stars) && !r.text.contains('\r') && r.date.len() == 10));
    assert!(source.reviews("9ZZZZZZZZZZZ").is_empty());

    // Not an id, and an id the store does not have: neither is asked for as a path.
    assert!(matches!(source.summary("../secrets"), Err(Error::NotFound(_))));
    assert!(matches!(source.summary("9ZZZZZZZZZZZ"), Err(Error::NotFound(_))));
    for (path, headers) in server.requests() {
        assert!(!headers.contains_key("authorization"), "the GitHub token must not go to Microsoft ({path})");
    }
}

#[test]
fn gog_games_are_found_with_what_people_think_of_them_and_handed_to_gogs_website() {
    use crumpet_fetch::source::gog::Gog;
    // A game GOG no longer sells: it says the game runs nowhere, and still lists its
    // installers for those who own it.
    let unsold = fixture("gog_product.json")
        .replacen("\"id\": 1453375253", "\"id\": 7", 1)
        .replace("\"windows\": true", "\"windows\": false")
        .replace("\"osx\": true", "\"osx\": false")
        .replace("\"linux\": true", "\"linux\": false");
    assert!(unsold.contains("\"id\": 7") && !unsold.contains("\"linux\": true"), "the stand-in was not made");
    // Extra content for the game: the same record with another number, said to be "dlc".
    // And one GOG names no game for.
    let extra =
        |id: u64| {
            let made = fixture("gog_product.json")
                .replacen("\"id\": 1453375253", &format!("\"id\": {id}"), 1)
                .replacen("\"game_type\": \"game\"", "\"game_type\": \"dlc\"", 1);
            assert!(made.contains("\"dlc\"") && made.contains(&format!("\"id\": {id}")), "the stand-in was not made");
            made
        };
    let search = "/cat/catalog?limit=10&query=like:stardew&order=desc:score&productType=in:game,pack&countryCode=US&locale=en-US&currencyCode=USD";
    let server = Server::start(vec![
        (search, Reply::json(&fixture("gog_search.json"))),
        (
            "/api/products/1453375253?expand=description,screenshots,downloads",
            Reply::json(&fixture("gog_product.json")),
        ),
        ("/api/products/7?expand=description,screenshots,downloads", Reply::json(&unsold)),
        ("/api/products/9?expand=description,screenshots,downloads", Reply::json(&extra(9))),
        ("/api/products/10?expand=description,screenshots,downloads", Reply::json(&extra(10))),
        (
            "/api/v2/games/9",
            Reply::json(
                r#"{"_links":{"requiresGames":[{"href":"https://api.gog.com/v2/games/555?locale=en-US"},{"href":"https://api.gog.com/v2/games/1453375253?locale=en-US"}]}}"#,
            ),
        ),
        (
            "/api/v2/games/10",
            Reply::json(r#"{"_links":{"requiresGames":[{"href":"https://elsewhere.example/v2/games/../7"}]}}"#),
        ),
        (
            "/api/products/1453375253/prices?countryCode=US",
            Reply::json(
                r#"{"_embedded":{"prices":[{"currency":{"code":"USD"},"basePrice":"1499 USD","finalPrice":"1499 USD"}]}}"#,
            ),
        ),
        ("/rev/products/1453375253/averageRating", Reply::json(r#"{"value":4.7999999999999998,"count":4242}"#)),
        (
            "/api/v2/games/1453375253",
            Reply::json(
                r#"{"_embedded":{"developers":[{"name":"ConcernedApe"}],"publisher":{"name":"ConcernedApe"}}}"#,
            ),
        ),
        (
            "/rev/products/1453375253/reviews?language=in:en-US&limit=20&order=desc:votes",
            Reply::json(&fixture("gog_reviews.json")),
        ),
    ]);
    let http = || Arc::new(client(&server, None));
    let on = |preset: &str| {
        let platform = Platform::preset(preset).unwrap();
        Gog::with_apis(http(), &platform, &server.url("/cat"), &server.url("/api"), &server.url("/rev"))
    };
    let source = on("linux-x64-debian");
    // Two of the five listed are made for Windows alone. Linux is offered those too,
    // as it is Steam's: they run there through Proton. A Mac is not.
    assert_eq!(on("windows-x64").search("stardew", 10).unwrap().len(), 5);
    assert_eq!(source.search("stardew", 10).unwrap().len(), 5);
    assert_eq!(on("macos-arm64").search("stardew", 10).unwrap().len(), 3);
    for preset in ["windows-x64", "macos-arm64", "linux-x64-debian"] {
        assert!(source.available_on(&Platform::preset(preset).unwrap()), "{preset}");
    }
    assert!(!source.available_on(&Platform::preset("android-arm64").unwrap()));

    // A search: price, and the rating GOG gives out of fifty, as stars out of five.
    let hits = source.search("stardew", 10).unwrap();
    assert_eq!(hits[0].id, AppId::new(SourceKind::Gog, "1453375253"));
    assert_eq!((hits[0].name.as_str(), hits[0].price.as_deref()), ("Stardew Valley", Some("$14.99")));
    let rating = hits[0].rating.unwrap();
    assert!((rating.stars - 4.8).abs() < 0.01 && rating.count == 4242, "{rating:?}");
    assert_eq!(hits[0].popularity, Some(4242));
    assert!(hits[0].icon_url.as_deref().unwrap().starts_with("https://images.gog-statics.com/"));
    // Nobody has rated the second: no stars are made up for it. Add-ons are left out.
    assert!(hits[1].rating.is_none());
    assert!(hits.iter().all(|app| !app.name.contains("Soundtrack")));

    // Its own page: price and rating from where GOG keeps them, pictures, reviews.
    let game = source.summary("1453375253").unwrap();
    assert_eq!(game.price.as_deref(), Some("$14.99"));
    assert_eq!(game.author, "ConcernedApe");
    assert_eq!(game.rating.unwrap().count, 4242);
    assert_eq!(game.homepage, "https://www.gog.com/en/game/stardew_valley");
    assert!(!game.summary.is_empty() && !game.summary.contains('<'), "{}", game.summary);
    assert!(!source.about("1453375253").unwrap().unwrap().contains("<p"));
    let pictures = source.pictures("1453375253");
    assert_eq!(pictures.len(), 3);
    assert!(pictures.iter().all(|url| url.ends_with("_ggvgl_2x.jpg") && url.contains(".gog-statics.com/")));
    let reviews = source.reviews("1453375253");
    assert_eq!(reviews.len(), 3);
    assert!(reviews.iter().all(|r| (1..=5).contains(&r.stars) && !r.text.is_empty() && r.date.len() == 10));
    assert!(!reviews[0].author.is_empty() && !reviews[0].title.is_empty());
    // GOG's are read on the game's page: each leads there.
    assert!(reviews.iter().all(|r| r.link == "https://www.gog.com/en/game/stardew_valley" && !r.cut));

    // It runs on all three systems; each is offered its own, and all lead to GOG's page.
    let release = &source.releases("1453375253").unwrap()[0];
    assert_eq!(release.assets.len(), 3);
    for asset in &release.assets {
        assert_eq!(asset.url, "https://www.gog.com/en/game/stardew_valley");
        assert!(crumpet_fetch::install::store_link_ok(&asset.url) && asset.size > 1_000_000);
    }
    assert_eq!(release.published.len(), 10);

    // For an account that owns the game, each system's installer comes before GOG's
    // page: fetched from GOG with that account's sign-in, not opened in a browser.
    let owned = Arc::new(std::sync::RwLock::new(vec![7u64, 1453375253]));
    let mine = on("linux-x64-debian").owned_by(owned.clone());
    let release = &mine.releases("1453375253").unwrap()[0];
    let offered: Vec<(&str, &str)> = release.assets.iter().map(|a| (a.name.as_str(), a.url.as_str())).collect();
    let page = "https://www.gog.com/en/game/stardew_valley";
    assert_eq!(
        offered,
        [
            ("GOG installer", "gog-game://1453375253/windows"),
            ("Get it on GOG", page),
            ("GOG installer", "gog-game://1453375253/mac"),
            ("Get it on GOG", page),
            ("GOG installer", "gog-game://1453375253/linux"),
            ("Get it on GOG", page),
        ]
    );
    // On this Linux computer its plan is to fetch and unpack it, not to open a page.
    let linux = Platform::preset("linux-x64-debian").unwrap();
    let installer = &release.assets[4];
    let plan = crumpet_fetch::install::plan(installer, installer.info.as_ref().unwrap(), &linux);
    assert_eq!(plan.action, crumpet_fetch::install::Action::GogGame);
    assert!(crumpet_fetch::compat::evaluate(installer.info.as_ref().unwrap(), &linux).usable());
    // A game GOG no longer sells is offered to no one but those who own it: to them,
    // for every system it has an installer for.
    assert!(source.releases("7").unwrap()[0].assets.is_empty());
    let unsold = &mine.releases("7").unwrap()[0];
    assert_eq!(unsold.assets.iter().filter(|a| a.name == "GOG installer").count(), 3);
    assert!(unsold.assets.iter().any(|a| a.url == "gog-game://7/linux"));
    // Extra content the account owns is named with the game it goes into, which its
    // page also leads to. Not owned, or with no game GOG names for it properly, only
    // its page at GOG is offered.
    owned.write().unwrap().extend([9, 10]);
    owned.write().unwrap().sort_unstable();
    let extra = &mine.releases("9").unwrap()[0];
    assert!(extra.assets.iter().any(|a| a.url == "gog-game://9/linux/for/1453375253"), "{:?}", extra.assets);
    assert!(!extra.assets.iter().any(|a| a.url == "gog-game://9/linux"));
    assert_eq!(mine.add_on_to("9").map(|game| game.id.key), Some("1453375253".to_string()));
    assert!(mine.releases("10").unwrap()[0].assets.iter().all(|a| a.name != "GOG installer"));
    assert_eq!(mine.add_on_to("10"), None);
    assert!(source.releases("9").unwrap()[0].assets.iter().all(|a| a.name != "GOG installer"));
    // Signed out again (the list is the catalog's, and shared): GOG's page alone.
    owned.write().unwrap().clear();
    assert_eq!(mine.releases("1453375253").unwrap()[0].assets.len(), 3);
    assert!(matches!(source.summary("../secrets"), Err(Error::NotFound(_))));
    assert!(matches!(source.summary("42"), Err(Error::NotFound(_))));
    assert!(source.reviews("x/../y").is_empty());
}

#[test]
fn a_google_play_page_is_read_and_google_play_is_never_searched() {
    use crumpet_fetch::source::play::GooglePlay;
    let server = Server::start(vec![(
        "/gp/store/apps/details?id=com.mojang.minecraftpe&hl=en&gl=CA",
        Reply::json(&fixture("play_app.html")),
    )]);
    let source = GooglePlay::with_site(Arc::new(client(&server, None)), &server.url("/gp")).in_country("ca");
    assert!(source.available_on(&Platform::preset("android-arm64").unwrap()));
    assert!(!source.available_on(&Platform::preset("linux-x64-debian").unwrap()));

    // The page's own description of the app: who made it, what people think of it,
    // how many have installed it, and the price in the country asked for.
    let app = source.summary("com.mojang.minecraftpe").unwrap();
    assert_eq!(app.id, AppId::new(SourceKind::GooglePlay, "com.mojang.minecraftpe"));
    assert!(app.name.starts_with("Minecraft") && app.author == "Mojang", "{} by {}", app.name, app.author);
    assert_eq!(app.price.as_deref(), Some("$9.99"));
    let rating = app.rating.unwrap();
    assert!(rating.stars > 4.0 && rating.count > 1_000_000, "{rating:?}");
    assert_eq!(app.downloads, Some(100_000_000));
    assert_eq!(app.popularity, Some(100_000_000));
    // Its page files it under Google Play's "GAME_ARCADE".
    assert_eq!((app.categories.as_slice(), app.game_kind), (&["games"][..], Some("arcade")));
    assert!(app.icon_url.as_deref().unwrap().starts_with("https://play-lh.googleusercontent.com/"));
    let release = &source.releases("com.mojang.minecraftpe").unwrap()[0];
    assert_eq!(release.assets[0].url, "https://play.google.com/store/apps/details?id=com.mojang.minecraftpe");
    assert!(crumpet_fetch::install::store_link_ok(&release.assets[0].url));

    // A search asks Google nothing: it finds the names everyone knows in Crumpet Store's own list.
    let asked = server.requests().len();
    let hits = source.search("spotify", 10).unwrap();
    assert_eq!(hits[0].id, AppId::new(SourceKind::GooglePlay, "com.spotify.music"));
    assert!(source.search("some app nobody listed", 10).unwrap().is_empty());
    assert_eq!(server.requests().len(), asked, "no request was made for a search");
    for (path, _) in server.requests() {
        assert!(path.starts_with("/gp/store/apps/details?id="), "only an app's own page is read: {path}");
    }
    assert!(matches!(source.summary("../secrets"), Err(Error::NotFound(_))));
    assert!(matches!(source.summary("com.example.nothing"), Err(Error::NotFound(_))));
}

#[test]
fn where_a_latest_link_leads_is_found_without_fetching_the_file() {
    // The first hop is relative, as a site's own is; the second is written out in
    // full and leads to another server, as one to a CDN does.
    let cdn = Server::start(vec![("/files/tide-3.2.1.deb", Reply::json("the file"))]);
    let whole = cdn.url("/files/tide-3.2.1.deb");
    let server = Server::start(vec![
        ("/latest", Reply::status(302).with("Location", "/en/latest")),
        ("/en/latest", Reply::status(302).with("Location", &whole)),
        ("/loop", Reply::status(302).with("Location", "/loop")),
    ]);
    let http = NetHttp::with_options(None, "http://unused.invalid", false);
    assert_eq!(http.lands_at(&server.url("/latest")).unwrap(), whole);
    assert_eq!(http.lands_at(&whole).unwrap(), whole, "an address that does not redirect leads to itself");
    assert!(matches!(http.lands_at(&server.url("/gone")), Err(Error::NotFound(_))));
    assert!(http.lands_at(&server.url("/loop")).is_err(), "a loop is given up on");
}

#[test]
fn a_games_own_announcements_are_read_from_steam_as_plain_text() {
    use crumpet_fetch::source::steam::Steam;
    let linux = Platform::preset("linux-x64-arch").unwrap();
    let feed = r#"{"appnews":{"appid":620,"newsitems":[
        {"gid":"1849827110433709","title":"Patch 1.7 is on its way","author":"The Makers",
         "contents":"[h2]Hello[/h2][b]Thank you[/b] for playing. <a href=\"x\">More</a> soon.[img]{STEAM_CLAN_IMAGE}/a.png[/img]",
         "feedname":"steam_community_announcements","date":1795208545},
        {"gid":"not-a-number","title":"Dropped","contents":"x","date":1},
        {"gid":"12","title":"  ","contents":"x","date":1}]}}"#;
    let routes = vec![(
        "/st/browse/ISteamNews/GetNewsForApp/v2/?appid=620&count=5&maxlength=700&feeds=steam_community_announcements&format=json",
        Reply::json(feed),
    )];
    let server = Server::start(routes);
    let steam = Steam::with_api(Arc::new(client(&server, None)), &server.url("/st"), &linux, vec![], true);
    let news = steam.news("620");
    assert_eq!(news.len(), 1, "one with no proper number or no title is left out");
    assert_eq!((news[0].title.as_str(), news[0].by.as_str()), ("Patch 1.7 is on its way", "The Makers"));
    assert_eq!(news[0].date, "2026-11-20");
    assert_eq!(news[0].text, "Hello\n\nThank you for playing. More soon.");
    assert_eq!(news[0].link, "https://store.steampowered.com/news/app/620/view/1849827110433709");
    // Nothing is asked for a key that is not a number, and a feed that fails is no news.
    assert!(steam.news("620/../x").is_empty() && steam.news("999").is_empty());
}

/// When Flathub's service gives no list of a kind, the copy of its catalog Flatpak
/// keeps on the computer still fills the category: what is there, A to Z.
#[test]
fn flathubs_catalog_on_this_computer_fills_a_category_when_its_service_is_silent() {
    use crumpet_fetch::source::flathub::Flathub;
    let server = Server::start(vec![]);
    let roots = temp("flathub-catalog");
    let active = roots.join("appstream").join("flathub").join("x86_64").join("active");
    std::fs::create_dir_all(&active).unwrap();
    std::fs::create_dir_all(roots.join("app").join("org.example.Zither")).unwrap();
    std::fs::write(
        active.join("appstream.xml"),
        r#"<components>
  <component type="desktop-application"><id>org.example.Zither</id><name>Zither</name><summary>Plays music</summary>
    <categories><category>AudioVideo</category><category>Audio</category></categories></component>
  <component type="desktop-application"><id>org.example.Accordion</id><name>Accordion</name>
    <icon type="remote" width="128" height="128">https://dl.flathub.org/media/a.png</icon>
    <categories><category>AudioVideo</category><category>Audio</category></categories></component>
  <component type="desktop-application"><id>org.example.Chess</id><name>Chess</name>
    <categories><category>Game</category><category>BoardGame</category></categories></component>
</components>"#,
    )
    .unwrap();
    let source = Flathub::with_api(Arc::new(client(&server, None)), &server.url("/fh"), vec![roots])
        .for_arch(crumpet_fetch::platform::Arch::X86_64);
    let music = source.browse("music", None, 10).expect("from the catalog on disk");
    assert_eq!(music.order, "Flathub's catalog on this computer, A to Z");
    let names: Vec<&str> = music.apps.iter().map(|app| app.name.as_str()).collect();
    assert_eq!(names, ["Accordion", "Zither"]);
    assert_eq!(music.apps[0].icon_url.as_deref(), Some("https://dl.flathub.org/media/a.png"));
    assert_eq!(music.apps[1].installed_version.as_deref(), Some("installed"));
    let board = source.browse("games", Some("board"), 10).unwrap();
    assert_eq!((board.apps.len(), board.apps[0].game_kind), (1, Some("board")));
    assert!(source.browse("games", Some("racing"), 10).is_none());
}

/// An app built once per processor under one version (as VLC is): one release, with
/// a file for each processor, so that a phone is offered its own and not the one F-Droid
/// happens to suggest.
#[test]
fn an_f_droid_app_built_for_each_processor_offers_this_devices_build() {
    use crumpet_fetch::source::fdroid::FDroid;
    let package = r#"{"packageName":"org.videolan.vlc","suggestedVersionCode":13070208,"packages":[
        {"versionName":"3.7.2","versionCode":13070208},{"versionName":"3.7.2","versionCode":13070207},
        {"versionName":"3.7.2","versionCode":13070206},{"versionName":"3.7.1","versionCode":13070108}]}"#;
    let page = r#"<ul class="package-versions-list">
        <li class="package-version"><b>Version 3.7.2</b> (13070208)<code class="package-nativecode">x86_64</code></li>
        <li class="package-version"><b>Version 3.7.2</b> (13070207)<code class="package-nativecode">x86</code></li>
        <li class="package-version"><b>Version 3.7.2</b> (13070206)<code class="package-nativecode">arm64-v8a</code></li>
        <li class="package-version"><b>Version 3.7.1</b> (13070108)<code class="package-nativecode">x86_64</code></li>
    </ul>"#;
    let server = Server::start(vec![
        ("/fd/api/v1/packages/org.videolan.vlc", Reply::json(package)),
        ("/fd/en/packages/org.videolan.vlc/", Reply::json(page)),
    ]);
    let source = FDroid::with_api(Arc::new(client(&server, None)), &server.url("/fs"), &server.url("/fd"));
    let releases = source.releases("org.videolan.vlc").unwrap();
    assert_eq!(releases.len(), 2, "one release a version");
    assert_eq!(releases[0].assets.len(), 3, "a file for each of 3.7.2's builds");
    // On an arm64 phone, the build offered is the arm64 one.
    let catalog = crumpet_fetch::catalog::Catalog::demo(Platform::preset("android-arm64").unwrap());
    let resolved = catalog.resolve_release(&releases[0]);
    assert!(
        resolved.options[0].asset.url.ends_with("/repo/org.videolan.vlc_13070206.apk"),
        "{:?}",
        resolved.options[0].asset.url
    );
    assert_eq!(resolved.options.len(), 1, "the x86 builds are not offered on an ARM phone");
    // 3.7.1 has only an x86_64 build: nothing for this phone.
    assert!(catalog.resolve_release(&releases[1]).options.is_empty());
}

/// A download that stops partway (paused, or the connection broken) keeps what came,
/// and the next asks only for the rest: the file and its checksum are those of the whole.
#[test]
fn a_paused_download_carries_on_from_where_it_stopped() {
    use crumpet_fetch::http::Http;
    use std::io::{BufRead, BufReader, Write};
    let whole: Vec<u8> = (0..200_000u32).map(|n| (n % 251) as u8).collect();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let served = whole.clone();
    let asked = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let noted = asked.clone();
    std::thread::spawn(move || {
        for (n, stream) in listener.incoming().enumerate() {
            let mut stream = stream.unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let (mut range, mut if_range) = (None, String::new());
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if line.trim().is_empty() {
                    break;
                }
                if let Some(from) = line.to_ascii_lowercase().strip_prefix("range: bytes=") {
                    range = from.trim().trim_end_matches('-').parse::<usize>().ok();
                }
                if let Some(tag) = line.strip_prefix("If-Range: ").or_else(|| line.strip_prefix("if-range: ")) {
                    if_range = tag.trim().to_string();
                }
            }
            noted.lock().unwrap().push(format!("{range:?} {if_range}").trim().to_string());
            match (n, range) {
                // The first: half of it, then the connection is gone.
                (0, None) => {
                    let head = format!(
                        "HTTP/1.1 200 OK\r\nConnection: close\r\nETag: \"one\"\r\nContent-Length: {}\r\n\r\n",
                        served.len()
                    );
                    stream.write_all(head.as_bytes()).unwrap();
                    stream.write_all(&served[..80_000]).unwrap();
                }
                // Then the rest, from where it stopped.
                (_, Some(from)) => {
                    let head = format!(
                        "HTTP/1.1 206 Partial Content\r\nConnection: close\r\nContent-Length: {}\r\nContent-Range: bytes {from}-{}/{}\r\n\r\n",
                        served.len() - from,
                        served.len() - 1,
                        served.len()
                    );
                    stream.write_all(head.as_bytes()).unwrap();
                    stream.write_all(&served[from..]).unwrap();
                }
                _ => {
                    let head =
                        format!("HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n", served.len());
                    stream.write_all(head.as_bytes()).unwrap();
                    stream.write_all(&served).unwrap();
                }
            }
        }
    });
    let dir = temp("resume");
    let dest = dir.join("app.AppImage");
    let http = crumpet_fetch::http::NetHttp::with_options(None, "https://api.github.com", false);
    crumpet_fetch::http::allow_plain_http(&format!("http://127.0.0.1:{port}/app"));
    let url = format!("http://127.0.0.1:{port}/app");
    let first = http.download_resuming(&url, &dest, &mut |_, _| true);
    assert!(first.is_err(), "cut off");
    let kept = crumpet_fetch::http::resume_file(&dest);
    assert_eq!(std::fs::metadata(&kept).unwrap().len(), 80_000, "what came is kept");
    let mut seen = Vec::new();
    let hash = http
        .download_resuming(&url, &dest, &mut |done, total| {
            seen.push((done, total));
            true
        })
        .unwrap();
    assert_eq!(std::fs::read(&dest).unwrap(), whole, "the whole file");
    assert!(!kept.exists());
    use sha2::{Digest, Sha256};
    assert_eq!(hash, crumpet_fetch::http::hex(&Sha256::digest(&whole)), "the checksum of the whole");
    assert_eq!(seen.first().unwrap().1, Some(200_000), "the size is the whole's");
    assert!(seen.first().unwrap().0 > 80_000, "counted on from what was there");
    assert_eq!(
        *asked.lock().unwrap(),
        ["None", "Some(80000) \"one\""],
        "only the rest was asked for, and only of the file the first answer named"
    );
    assert!(!crumpet_fetch::http::resume_tag(&dest).exists(), "nothing is left beside it");
}

/// A part is carried on only where the server named the file it belongs to, and still
/// has that file: one replaced at the same address since comes whole, and a part
/// nothing vouches for is started again.
#[test]
fn a_download_is_not_joined_to_a_different_file() {
    use crumpet_fetch::http::Http;
    use std::io::{BufRead, BufReader, Write};
    let old: Vec<u8> = vec![b'a'; 100_000];
    let new: Vec<u8> = vec![b'b'; 120_000];
    let plain: Vec<u8> = vec![b'c'; 90_000];
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (was, now, untagged) = (old.clone(), new.clone(), plain.clone());
    let asked = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let noted = asked.clone();
    std::thread::spawn(move || {
        for (n, stream) in listener.incoming().enumerate() {
            let mut stream = stream.unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let (mut path, mut range, mut if_range) = (String::new(), false, String::new());
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if line.trim().is_empty() {
                    break;
                }
                if line.starts_with("GET ") {
                    path = line.split_whitespace().nth(1).unwrap_or("").to_string();
                }
                range |= line.to_ascii_lowercase().starts_with("range:");
                if let Some(tag) = line.strip_prefix("If-Range: ").or_else(|| line.strip_prefix("if-range: ")) {
                    if_range = tag.trim().to_string();
                }
            }
            noted.lock().unwrap().push(format!("{path} range={range} {if_range}").trim().to_string());
            let (head, body): (String, &[u8]) = match (path.as_str(), n) {
                // A tagged file, cut off half way.
                ("/app", 0) => (
                    format!(
                        "HTTP/1.1 200 OK\r\nConnection: close\r\nETag: \"one\"\r\nContent-Length: {}\r\n\r\n",
                        was.len()
                    ),
                    &was[..50_000],
                ),
                // It has been replaced since: the tag no longer holds, so the whole new one comes.
                ("/app", _) => (
                    format!(
                        "HTTP/1.1 200 OK\r\nConnection: close\r\nETag: \"two\"\r\nContent-Length: {}\r\n\r\n",
                        now.len()
                    ),
                    &now[..],
                ),
                // A file the server gives no name or date for, cut off; then whole.
                ("/plain", 2) => (
                    format!("HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n", untagged.len()),
                    &untagged[..40_000],
                ),
                _ => (
                    format!("HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n", untagged.len()),
                    &untagged[..],
                ),
            };
            stream.write_all(head.as_bytes()).unwrap();
            stream.write_all(body).unwrap();
        }
    });
    let dir = temp("resume-changed");
    let http = crumpet_fetch::http::NetHttp::with_options(None, "https://api.github.com", false);
    let url = format!("http://127.0.0.1:{port}/app");
    crumpet_fetch::http::allow_plain_http(&url);
    let dest = dir.join("app.AppImage");
    assert!(http.download_resuming(&url, &dest, &mut |_, _| true).is_err(), "cut off");
    http.download_resuming(&url, &dest, &mut |_, _| true).unwrap();
    assert_eq!(std::fs::read(&dest).unwrap(), new, "the new file alone, not the old one's start with its end");

    let url = format!("http://127.0.0.1:{port}/plain");
    crumpet_fetch::http::allow_plain_http(&url);
    let dest = dir.join("plain.AppImage");
    assert!(http.download_resuming(&url, &dest, &mut |_, _| true).is_err(), "cut off");
    http.download_resuming(&url, &dest, &mut |_, _| true).unwrap();
    assert_eq!(std::fs::read(&dest).unwrap(), plain);
    let asked = asked.lock().unwrap().clone();
    assert_eq!(asked[1], "/app range=true \"one\"", "{asked:?}");
    assert_eq!(asked[3], "/plain range=false", "nothing vouches for the part: asked for whole. {asked:?}");
}

/// A part that is not what Crumpet Store left (planted beside the download, or changed since)
/// is not built on; and a server that refuses the rest does not block the download.
#[test]
fn a_part_bilby_did_not_leave_is_not_carried_on_from() {
    use crumpet_fetch::http::Http;
    use std::io::{BufRead, BufReader, Write};
    let whole: Vec<u8> = (0..60_000u32).map(|n| (n % 241) as u8).collect();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let served = whole.clone();
    let asked = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let noted = asked.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let (mut path, mut range) = (String::new(), None);
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if line.trim().is_empty() {
                    break;
                }
                if line.starts_with("GET ") {
                    path = line.split_whitespace().nth(1).unwrap_or("").to_string();
                }
                if let Some(from) = line.to_ascii_lowercase().strip_prefix("range: bytes=") {
                    range = from.trim().trim_end_matches('-').parse::<usize>().ok();
                }
            }
            noted.lock().unwrap().push(format!("{path} {range:?}"));
            // Every answer says the connection ends with it, as it does here: unsaid,
            // the next request is now and then sent down the one just hung up on.
            let cut = path == "/cut"
                && range.is_none()
                && noted.lock().unwrap().iter().filter(|a| a.starts_with("/cut")).count() == 1;
            match range {
                // Nothing lies beyond the end of the file.
                Some(from) if from >= served.len() => {
                    stream
                        .write_all(
                            b"HTTP/1.1 416 Range Not Satisfiable\r\nConnection: close\r\nContent-Length: 0\r\n\r\n",
                        )
                        .unwrap();
                }
                Some(from) => {
                    let head = format!(
                        "HTTP/1.1 206 Partial Content\r\nConnection: close\r\nETag: \"one\"\r\nContent-Length: {}\r\nContent-Range: bytes {from}-{}/{}\r\n\r\n",
                        served.len() - from,
                        served.len() - 1,
                        served.len()
                    );
                    stream.write_all(head.as_bytes()).unwrap();
                    stream.write_all(&served[from..]).unwrap();
                }
                None => {
                    let head = format!(
                        "HTTP/1.1 200 OK\r\nConnection: close\r\nETag: \"one\"\r\nContent-Length: {}\r\n\r\n",
                        served.len()
                    );
                    stream.write_all(head.as_bytes()).unwrap();
                    stream.write_all(if cut { &served[..20_000] } else { &served[..] }).unwrap();
                }
            }
        }
    });
    let dir = temp("resume-planted");
    std::fs::create_dir_all(&dir).unwrap();
    let http = crumpet_fetch::http::NetHttp::with_options(None, "https://api.github.com", false);
    let asked_for =
        |path: &str| -> Vec<String> { asked.lock().unwrap().iter().filter(|a| a.starts_with(path)).cloned().collect() };

    // Planted: a part nobody left a note for.
    let url = format!("http://127.0.0.1:{port}/planted");
    crumpet_fetch::http::allow_plain_http(&url);
    let dest = dir.join("planted.AppImage");
    std::fs::write(crumpet_fetch::http::resume_file(&dest), b"someone else's start").unwrap();
    http.download_resuming(&url, &dest, &mut |_, _| true).unwrap();
    assert_eq!(std::fs::read(&dest).unwrap(), whole);
    assert_eq!(asked_for("/planted"), ["/planted None"]);

    // Cut off, then the part is changed behind Crumpet Store's back: not built on.
    let url = format!("http://127.0.0.1:{port}/cut");
    crumpet_fetch::http::allow_plain_http(&url);
    let dest = dir.join("cut.AppImage");
    assert!(http.download_resuming(&url, &dest, &mut |_, _| true).is_err());
    let part = crumpet_fetch::http::resume_file(&dest);
    assert_eq!(std::fs::metadata(&part).unwrap().len(), 20_000);
    std::fs::write(&part, vec![b'x'; 20_000]).unwrap();
    http.download_resuming(&url, &dest, &mut |_, _| true).unwrap();
    assert_eq!(std::fs::read(&dest).unwrap(), whole);
    assert_eq!(asked_for("/cut"), ["/cut None", "/cut None"], "the changed part was not carried on from");

    // Stopped by the person on the very last piece: the part is the whole file, the
    // server has nothing more to give, and the download still finishes.
    let url = format!("http://127.0.0.1:{port}/whole");
    crumpet_fetch::http::allow_plain_http(&url);
    let dest = dir.join("whole.AppImage");
    let stopped = http.download_resuming(&url, &dest, &mut |done, total| Some(done) != total);
    assert!(stopped.is_err(), "stopped as the last piece came");
    http.download_resuming(&url, &dest, &mut |_, _| true).unwrap();
    assert_eq!(std::fs::read(&dest).unwrap(), whole);
    assert_eq!(asked_for("/whole"), ["/whole None", "/whole Some(60000)", "/whole None"]);
}

/// A server may close a connection it had kept open, just as the next request goes down
/// it. That request is asked again on a new connection, once; a server that hangs up
/// every time is an error after the second try, not a loop.
#[test]
fn a_request_down_a_connection_the_server_closed_is_asked_again_once() {
    use crumpet_fetch::http::Http;
    use std::io::{BufRead, BufReader, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let asked = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let noted = asked.clone();
    std::thread::spawn(move || {
        for (nth, stream) in listener.incoming().enumerate() {
            let mut stream = stream.unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            // The path asked for, or nothing once the other end has gone.
            let mut request = |nth: usize| -> Option<String> {
                let mut path = None;
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 {
                        return None;
                    }
                    if line.starts_with("GET ") {
                        path = line.split_whitespace().nth(1).map(str::to_string);
                    }
                    if line.trim().is_empty() {
                        noted.lock().unwrap().push(format!("{} on connection {nth}", path.clone().unwrap_or_default()));
                        return path;
                    }
                }
            };
            let Some(path) = request(nth) else { continue };
            if path.starts_with("/never") {
                // Heard, and hung up on.
                continue;
            }
            if nth == 0 {
                // The first connection is kept: answered without a word about closing,
                // then closed as the next request arrives on it.
                stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nfirst").unwrap();
                let _ = request(nth);
                continue;
            }
            stream.write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: 6\r\n\r\nsecond").unwrap();
        }
    });
    let http = crumpet_fetch::http::NetHttp::with_options(None, "https://api.github.com", false);
    let at = |path: &str| {
        let url = format!("http://127.0.0.1:{port}{path}");
        crumpet_fetch::http::allow_plain_http(&url);
        url
    };
    assert_eq!(http.get(&at("/one")).unwrap(), "first");
    assert_eq!(http.get(&at("/two")).unwrap(), "second", "asked again on a new connection");
    assert_eq!(*asked.lock().unwrap(), ["/one on connection 0", "/two on connection 0", "/two on connection 1"]);

    let failed = http.get(&at("/never")).unwrap_err().to_string();
    assert!(failed.contains("interrupted"), "{failed}");
    let tries = |path: &str| asked.lock().unwrap().iter().filter(|a| a.starts_with(path)).count();
    assert_eq!(tries("/never"), 2, "twice, and no more");

    // A private request may carry a code that works once: it is never sent twice.
    assert!(http.get_private(&at("/never-private")).is_err());
    assert_eq!(tries("/never-private"), 1);
}
