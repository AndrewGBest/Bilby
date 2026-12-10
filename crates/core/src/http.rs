//! The only place that touches the network. Sources talk to the [`Http`] trait, so tests
//! and the demo mode can swap in canned responses.

use crate::error::{Error, Result};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// How much of a source's request allowance is left, as the source last reported it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Quota {
    pub remaining: u64,
    pub limit: u64,
    /// Unix time at which the allowance refills.
    pub resets_at: u64,
}

impl Quota {
    /// "42 of 60 GitHub requests left; refills in 23 minutes".
    pub fn describe(&self, now_unix: u64) -> String {
        let minutes = self.resets_at.saturating_sub(now_unix).div_ceil(60);
        let refill = match minutes {
            0 => "refills now".to_string(),
            1 => "refills in 1 minute".to_string(),
            m => format!("refills in {m} minutes"),
        };
        format!("{} of {} GitHub requests left; {refill}", self.remaining, self.limit)
    }
}

/// A file fetched with a person's key: its bytes, and the answer's headers asked for.
pub type Fetched = (Vec<u8>, Vec<(String, String)>);

pub trait Http: Send + Sync {
    /// GET a text (JSON) resource.
    fn get(&self, url: &str) -> Result<String>;

    /// GET a page, and say where it really came from: the address after any
    /// redirects, which is what the addresses inside the page are relative to.
    fn get_landed(&self, url: &str) -> Result<(String, String)> {
        Ok((self.get(url)?, url.to_string()))
    }

    /// Where an address leads once its redirects are followed, without fetching what
    /// is there. For finding out what a "latest" link currently points at.
    fn lands_at(&self, url: &str) -> Result<String> {
        Err(Error::Unsupported(format!("cannot follow {url}")))
    }

    /// Stream a file to `dest`, reporting `(bytes so far, total if known)`. The callback
    /// returns `false` to cancel; the partial file is removed and `Error::Cancelled` returned.
    /// Returns the SHA-256 of what was written, as lowercase hex.
    fn download(&self, url: &str, dest: &Path, progress: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String>;

    /// The same, for a download the person may pause and pick up again: what has come
    /// is kept beside `dest` (see [`resume_file`]) when it stops, for whatever reason,
    /// and the next download to `dest` asks only for the rest. (Throwing that away, on
    /// a cancel, is the caller's.) Where resuming is not built, an ordinary download.
    fn download_resuming(
        &self,
        url: &str,
        dest: &Path,
        progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
    ) -> Result<String> {
        self.download(url, dest, progress)
    }

    /// POST a JSON body and return the text answer. Only for sources whose search is a
    /// POST (Flathub); nothing here changes anything on the server.
    fn post_json(&self, url: &str, _body: &str) -> Result<String> {
        Err(Error::Unsupported(format!("cannot send a request to {url}")))
    }

    /// POST a form and return the JSON answer. Never cached: used for signing in, where
    /// the same question gets a different answer once the person has approved.
    fn post_form(&self, url: &str, _body: &str) -> Result<String> {
        Err(Error::Unsupported(format!("cannot send a request to {url}")))
    }

    /// GET something that must not be kept: the address carries a key, or the answer
    /// is one person's. Never cached, and never written anywhere.
    fn get_private(&self, url: &str) -> Result<String> {
        let _ = url;
        Err(Error::Unsupported("cannot send that request".into()))
    }

    /// GET one person's file, showing a key for their account: its bytes (at most
    /// `most` of them) and the answer's headers named in `wanted`, by lower-case name.
    /// Never cached, and neither the key nor the file is written anywhere.
    fn get_signed_bytes(
        &self,
        url: &str,
        _authorization: &str,
        _wanted: &[&str],
        _most: u64,
    ) -> Result<crate::http::Fetched> {
        Err(Error::Unsupported(format!("cannot send a request to {url}")))
    }

    /// PUT one person's file, showing a key for their account, with these headers.
    fn put_signed(&self, url: &str, _authorization: &str, _headers: &[(&str, &str)], _body: &[u8]) -> Result<()> {
        Err(Error::Unsupported(format!("cannot send a request to {url}")))
    }

    /// Send something under one person's account at their word (a report they
    /// asked to have filed, the time they played a game where they let the store
    /// tell it), showing a key for it. Never cached, and neither the key
    /// nor the answer is written anywhere.
    fn post_signed(&self, url: &str, _authorization: &str, _body: &str) -> Result<String> {
        Err(Error::Unsupported(format!("cannot send a request to {url}")))
    }

    /// GET one person's data, showing a key for their account. Never cached, and
    /// neither the key nor the answer is written anywhere.
    fn get_signed(&self, url: &str, _authorization: &str) -> Result<String> {
        Err(Error::Unsupported(format!("cannot send a request to {url}")))
    }

    /// Speak to a program the person runs themselves and signs in to (their torrent
    /// client): send a form, with the session's cookie once there is one. Answers
    /// with what it said, and the cookie it handed out, if it did. Never cached,
    /// and only ever sent to the address the person gave for that program.
    fn talk(&self, url: &str, _form: &str, _cookie: &str) -> Result<(String, Option<String>)> {
        Err(Error::Unsupported(format!("cannot send a request to {url}")))
    }

    /// POST JSON that changes something at the other end (a review someone wrote).
    /// Never cached and never repeated. What the server says is returned even when it
    /// refuses, since its answer says why.
    fn submit_json(&self, url: &str, _body: &str) -> Result<String> {
        Err(Error::Unsupported(format!("cannot send a request to {url}")))
    }

    /// GitHub's request allowance as of the last API response, if any was seen.
    fn quota(&self) -> Option<Quota> {
        None
    }
}

pub fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Whether an address is on the person's own device or network: `localhost`, a
/// private or link-local IP address, a name with no dot (`nas`), or one under
/// `.local`, `.lan`, `.internal` or `.home.arpa`. Only such addresses are asked over
/// plain http.
pub fn is_local(url: &str) -> bool {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let authority = authority.rsplit('@').next().unwrap_or(authority);
    // [::1]:8080, or 192.168.1.2:8080, or nas:8080.
    let host = match authority.strip_prefix('[') {
        Some(inside) => inside.split(']').next().unwrap_or(""),
        None => authority.split(':').next().unwrap_or(""),
    }
    .trim_end_matches('.')
    .to_ascii_lowercase();
    if host.is_empty() {
        return false;
    }
    if let Ok(ip) = host.parse::<std::net::IpAddr>() {
        return match ip {
            std::net::IpAddr::V4(v4) => v4.is_loopback() || v4.is_private() || v4.is_link_local(),
            std::net::IpAddr::V6(v6) => {
                let first = v6.segments()[0];
                // Unique local (fc00::/7) and link-local (fe80::/10).
                v6.is_loopback() || (first & 0xfe00) == 0xfc00 || (first & 0xffc0) == 0xfe80
            }
        };
    }
    host == "localhost"
        || !host.contains('.')
        || [".localhost", ".local", ".lan", ".internal", ".home.arpa"].iter().any(|end| host.ends_with(end))
    // (not shown)
}

/// Addresses the person said may be fetched over plain http although they are on
/// the internet, after being told what that means, for as long as Crumpet Store runs. An
/// https address here may also be led on to plain http.
static PLAIN_HTTP_ALLOWED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// Let `url` be fetched over plain http, the person having said so.
pub fn allow_plain_http(url: &str) {
    let mut allowed = PLAIN_HTTP_ALLOWED.lock().unwrap_or_else(|e| e.into_inner());
    if !allowed.iter().any(|known| known == url) {
        allowed.push(url.to_string());
    }
}

fn plain_http_allowed(url: &str) -> bool {
    PLAIN_HTTP_ALLOWED.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|known| known == url)
}

/// What `NO_PROXY` (or `no_proxy`) lists, as lowercase entries: `*`, or hosts and
/// domains (`example.com`, `.example.com`), with any port left off.
pub fn no_proxy_from_env() -> Vec<String> {
    let said = std::env::var("NO_PROXY").or_else(|_| std::env::var("no_proxy")).unwrap_or_default();
    no_proxy_list(&said)
}

fn no_proxy_list(said: &str) -> Vec<String> {
    said.split([',', ' '])
        .map(|entry| entry.trim().trim_start_matches("*.").trim_start_matches('.').to_ascii_lowercase())
        .map(|entry| match entry.strip_prefix('[') {
            Some(inside) => inside.split(']').next().unwrap_or("").to_string(),
            None if entry.matches(':').count() == 1 => entry.split(':').next().unwrap_or("").to_string(),
            None => entry,
        })
        .filter(|entry| !entry.is_empty())
        .collect()
}

/// Is `url`'s host one that `NO_PROXY` says to reach without the proxy: itself, or
/// within a domain listed? [Address ranges (`10.0.0.0/8`) are not read: private
/// addresses are never sent to the proxy anyway.]
fn bypasses_proxy(no_proxy: &[String], url: &str) -> bool {
    let host = host_of(url);
    let host = match host.strip_prefix('[') {
        Some(inside) => inside.split(']').next().unwrap_or(""),
        None => host.split(':').next().unwrap_or(""),
    }
    .to_ascii_lowercase();
    no_proxy.iter().any(|entry| entry == "*" || host == *entry || host.ends_with(&format!(".{entry}")))
}

/// Real HTTP over rustls.
#[cfg(feature = "net")]
pub struct NetHttp {
    /// For everything on the internet: https only, redirects included.
    agent: ureq::Agent,
    /// The same, but it stops at a redirect and shows it instead of following.
    stopping: ureq::Agent,
    /// For devices on the person's own network (their qBittorrent, Prowlarr, a list
    /// on their NAS), which often have no certificate: plain http allowed.
    local: ureq::Agent,
    /// The same, stopping at a redirect.
    local_stopping: ureq::Agent,
    /// For a host the person's `NO_PROXY` names: https only, without the proxy.
    direct: ureq::Agent,
    direct_stopping: ureq::Agent,
    /// For an address on the internet the person said may be fetched over plain
    /// http (see `allow_plain_http`): through the proxy, if there is one.
    plain: ureq::Agent,
    plain_stopping: ureq::Agent,
    /// What `NO_PROXY` says not to send through the proxy, as it was at start.
    no_proxy: Vec<String>,
    github_token: Option<String>,
    /// Requests to URLs starting with this get GitHub's headers and the token.
    github_api: String,
    quota: std::sync::Mutex<Option<Quota>>,
}

pub const GITHUB_API: &str = "https://api.github.com";

/// The longest one request for an answer (not a download) may take in all.
pub const ANSWER_DEADLINE: Duration = Duration::from_secs(45);

#[cfg(feature = "net")]
impl NetHttp {
    /// `github_token` raises GitHub's limit from 60 requests/hour per IP to 5,000/hour.
    pub fn new(github_token: Option<String>) -> NetHttp {
        NetHttp::with_options(github_token, GITHUB_API, true)
    }

    /// For tests and unusual setups: a different API host (GitHub Enterprise, a local
    /// test server) and whether to honour the proxy environment variables.
    pub fn with_options(github_token: Option<String>, github_api: &str, proxy_from_env: bool) -> NetHttp {
        // Each agent: whether through the proxy the environment names, whether only
        // https, and whether redirects are followed.
        let make = |proxy: bool, https_only: bool, follow: bool| -> ureq::Agent {
            ureq::Agent::config_builder()
                .timeout_connect(Some(Duration::from_secs(15)))
                // A server that goes quiet for this long, mid-answer or mid-download,
                // has stalled: the request fails rather than waiting for ever.
                .timeout_per_read(Some(Duration::from_secs(30)))
                .proxy(if proxy && proxy_from_env { ureq::Proxy::try_from_env() } else { None })
                .user_agent(concat!("bilby/", env!("CARGO_PKG_VERSION")))
                .https_only(https_only)
                .max_redirects(if follow { 10 } else { 0 })
                // A refusal's headers say why (GitHub's allowance), so every answer
                // comes back as an answer, and `status_of` sorts them.
                .http_status_as_error(false)
                .build()
                .new_agent()
        };
        // The person's own devices are never reached through a proxy: it is out on
        // the internet, and they are not.
        NetHttp {
            agent: make(true, true, true),
            stopping: make(true, true, false),
            // [A device on the network that redirects elsewhere over http is followed:
            // not seen done by any such program.]
            local: make(false, false, true),
            local_stopping: make(false, false, false),
            direct: make(false, true, true),
            direct_stopping: make(false, true, false),
            plain: make(true, false, true),
            plain_stopping: make(true, false, false),
            no_proxy: no_proxy_from_env(),
            github_token: github_token.filter(|t| !t.trim().is_empty()),
            github_api: format!("{}/", github_api.trim_end_matches('/')),
            quota: std::sync::Mutex::new(None),
        }
    }

    /// Plain http only to the person's own devices; anything else over it is
    /// refused (by `https_only`), since anyone on the way could change what comes.
    fn agent_for(&self, url: &str) -> &ureq::Agent {
        self.agents_for(url).0
    }

    fn stopping_for(&self, url: &str) -> &ureq::Agent {
        self.agents_for(url).1
    }

    /// Which agents ask `url`, following redirects and stopping at them.
    fn agents_for(&self, url: &str) -> (&ureq::Agent, &ureq::Agent) {
        let bypass = is_local(url) || bypasses_proxy(&self.no_proxy, url);
        match (plain_http_allowed(url) || (url.starts_with("http://") && is_local(url)), bypass) {
            (true, true) => (&self.local, &self.local_stopping),
            (true, false) => (&self.plain, &self.plain_stopping),
            (false, true) => (&self.direct, &self.direct_stopping),
            (false, false) => (&self.agent, &self.stopping),
        }
    }

    fn request(&self, url: &str) -> ureq::RequestBuilder<ureq::typestate::WithoutBody> {
        let mut req = self.agent_for(url).get(url);
        // The Snap Store asks every client which kind of device it is; 16 is "any".
        if url.starts_with("https://api.snapcraft.io/") {
            req = req.header("Snap-Device-Series", "16");
        }
        if url.starts_with(&self.github_api) {
            req = req.header("Accept", "application/vnd.github+json").header("X-GitHub-Api-Version", "2022-11-28");
            // The token is only ever sent to the API host, never to download redirects
            // or other sources.
            if let Some(token) = &self.github_token {
                req = req.header("Authorization", &format!("Bearer {token}"));
            }
        }
        req
    }

    /// Remember the allowance GitHub reports with every API response.
    fn note_quota(&self, url: &str, resp: &Answer) {
        if !url.starts_with(&self.github_api) {
            return;
        }
        let number = |name: &str| header(resp, name).and_then(|v| v.trim().parse::<u64>().ok());
        if let (Some(remaining), Some(limit)) = (number("x-ratelimit-remaining"), number("x-ratelimit-limit")) {
            let resets_at = number("x-ratelimit-reset").unwrap_or(0);
            *self.quota.lock().unwrap() = Some(Quota { remaining, limit, resets_at });
        }
    }

    /// GitHub said its allowance is spent until a time it gave: until then it is not
    /// asked at all. Every request past that point is refused, and counts against
    /// the next hour's allowance as well.
    fn github_spent(&self, url: &str) -> bool {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        url.starts_with(&self.github_api)
            && self.quota.lock().unwrap().as_ref().is_some_and(|quota| quota.remaining == 0 && quota.resets_at > now)
    }

    /// A request for an answer to read (not a file to download), held to
    /// [`ANSWER_DEADLINE`] in all: a server that trickles keeps a search waiting no
    /// longer than that, however it does it.
    fn ask(&self, url: &str) -> Result<Answer> {
        self.call_within(url, Some(ANSWER_DEADLINE))
    }

    fn call(&self, url: &str) -> Result<Answer> {
        self.call_within(url, None)
    }

    fn call_within(&self, url: &str, deadline: Option<Duration>) -> Result<Answer> {
        self.call_from(url, deadline, 0, None)
    }

    /// The same, asking only for what comes after the first `from` bytes (0: all), and
    /// only if the file is still the one `tag` named (its ETag or date): a server whose
    /// file has changed since then answers with the whole new one.
    fn call_from(&self, url: &str, deadline: Option<Duration>, from: u64, tag: Option<&str>) -> Result<Answer> {
        self.call_trying(url, deadline, from, tag, true)
    }

    /// The same, saying whether a request the server hung up on may be asked again.
    fn call_trying(
        &self,
        url: &str,
        deadline: Option<Duration>,
        from: u64,
        tag: Option<&str>,
        again: bool,
    ) -> Result<Answer> {
        if self.github_spent(url) {
            let hint = match self.github_token.is_some() {
                true => "Try again in a few minutes.",
                false => "Sign in to GitHub in Settings to raise the limit, or try again later.",
            };
            return Err(Error::RateLimited { source: "GitHub", hint: hint.to_string() });
        }
        let ask = || {
            let mut request = self.request(url);
            if from > 0 {
                // As it is, not packed: the bytes on disk are counted as the file's own.
                request = request.header("Range", &format!("bytes={from}-")).header("Accept-Encoding", "identity");
                if let Some(tag) = tag {
                    request = request.header("If-Range", tag);
                }
            }
            let request = match deadline {
                Some(deadline) => request.config().timeout_global(Some(deadline)).build(),
                None => request,
            };
            request.call()
        };
        // A connection kept from an earlier request is looked at before it is used
        // again, but the server may close it just after that look (many close one left
        // idle for five seconds): the request goes down it and nothing comes back. It is
        // asked again, once, on a new connection. Not a private request: one of those
        // hands over a code that works a single time, which must not be sent twice.
        let answered = match ask() {
            Err(ureq::Error::Io(lost)) if again && hung_up(&lost) => ask(),
            other => other,
        };
        match answered {
            Ok(resp) if resp.status().as_u16() < 400 => {
                self.note_quota(url, &resp);
                Ok(resp)
            }
            Ok(resp) => {
                let code = resp.status().as_u16();
                self.note_quota(url, &resp);
                let github = url.starts_with(&self.github_api);
                let exhausted =
                    header(&resp, "x-ratelimit-remaining") == Some("0") || header(&resp, "retry-after").is_some();
                if github && (code == 429 || (code == 403 && exhausted)) {
                    // Told to wait without being told until when: a minute, or what
                    // `retry-after` says.
                    let wait = header(&resp, "retry-after").and_then(|v| v.trim().parse::<u64>().ok()).unwrap_or(60);
                    let now =
                        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
                    let mut quota = self.quota.lock().unwrap();
                    let known = quota.as_ref().filter(|q| q.remaining == 0 && q.resets_at > now).is_some();
                    if !known {
                        let limit = quota.as_ref().map_or(60, |q| q.limit);
                        *quota = Some(Quota { remaining: 0, limit, resets_at: now + wait.min(3600) });
                    }
                    drop(quota);
                    let hint = if self.github_token.is_some() {
                        "Try again in a few minutes."
                    } else {
                        "Sign in to GitHub in Settings to raise the limit, or try again later."
                    };
                    Err(Error::RateLimited { source: "GitHub", hint: hint.to_string() })
                } else if code == 404 {
                    Err(Error::NotFound(format!("Nothing was found at {url}")))
                } else {
                    Err(Error::Status { code, url: url.to_string() })
                }
            }
            Err(ureq::Error::RequireHttpsOnly(went)) => {
                // Where it was sent: the address asked for, or one it led to.
                Err(Error::PlainHttp { url: url.to_string(), host: host_of(&went) })
            }
            Err(e) => Err(Error::Network(describe_transport_error(url, &e))),
        }
    }
}

/// Whether a request failed because the other end had closed the connection.
#[cfg(feature = "net")]
fn hung_up(error: &std::io::Error) -> bool {
    use std::io::ErrorKind::{BrokenPipe, ConnectionAborted, ConnectionReset, UnexpectedEof};
    matches!(error.kind(), UnexpectedEof | ConnectionReset | ConnectionAborted | BrokenPipe)
}

/// An answer from a server, whatever its status.
#[cfg(feature = "net")]
type Answer = ureq::http::Response<ureq::Body>;

/// One of an answer's headers, as text.
#[cfg(feature = "net")]
fn header<'a>(answer: &'a Answer, name: &str) -> Option<&'a str> {
    answer.headers().get(name).and_then(|value| value.to_str().ok())
}

/// The text of an answer, or the error its status is: what every request but the
/// main one (`call_within`) makes of what came back.
#[cfg(feature = "net")]
fn text_of(url: &str, sent: std::result::Result<Answer, ureq::Error>) -> Result<String> {
    match sent {
        Ok(mut resp) if resp.status().as_u16() < 400 => read_text(&mut resp),
        Ok(resp) if resp.status().as_u16() == 404 => Err(Error::NotFound(format!("Nothing was found at {url}"))),
        Ok(resp) => Err(Error::Status { code: resp.status().as_u16(), url: url.to_string() }),
        Err(e) => Err(Error::Network(describe_transport_error(url, &e))),
    }
}

/// An answer's body as text (at most 10 MB, as before).
#[cfg(feature = "net")]
fn read_text(answer: &mut Answer) -> Result<String> {
    answer.body_mut().read_to_string().map_err(|e| Error::Network(e.to_string()))
}

/// The host of an address, for saying where something comes from.
fn host_of(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    rest.split(['/', '?', '#']).next().unwrap_or(rest).rsplit('@').next().unwrap_or("").to_string()
}

/// A sentence a person can act on, instead of the HTTP library's internals.
#[cfg(feature = "net")]
fn describe_transport_error(url: &str, error: &ureq::Error) -> String {
    let host = url.split("://").nth(1).unwrap_or(url).split(['/', '?']).next().unwrap_or(url);
    match error {
        ureq::Error::StatusCode(..) => format!("{host} answered with an error"),
        ureq::Error::RequireHttpsOnly(_) => {
            format!(
                "{host} was asked for over plain http, which Crumpet Store uses only for devices on your own network."
            )
        }
        ureq::Error::HostNotFound => format!("couldn't find {host}. Check your internet connection."),
        ureq::Error::ConnectionFailed => format!("couldn't connect to {host}. Check your internet connection."),
        ureq::Error::Timeout(_) => format!("{host} took too long to answer. Try again."),
        ureq::Error::Io(e)
            if e.kind() == std::io::ErrorKind::TimedOut || e.kind() == std::io::ErrorKind::WouldBlock =>
        {
            format!("{host} took too long to answer. Try again.")
        }
        ureq::Error::Io(e) if e.kind() == std::io::ErrorKind::ConnectionRefused => {
            format!("couldn't connect to {host}. Check your internet connection.")
        }
        ureq::Error::Io(_) => format!("{host}: the connection was interrupted. Try again."),
        ureq::Error::ConnectProxyFailed(_) | ureq::Error::InvalidProxyUrl => {
            format!("{host}: the proxy refused the connection. Check your proxy settings.")
        }
        other => format!("couldn't reach {host} ({other})."),
    }
}

#[cfg(feature = "net")]
impl Http for NetHttp {
    fn quota(&self) -> Option<Quota> {
        *self.quota.lock().unwrap()
    }

    fn get(&self, url: &str) -> Result<String> {
        read_text(&mut self.ask(url)?)
    }

    fn get_landed(&self, url: &str) -> Result<(String, String)> {
        use ureq::ResponseExt;
        let mut answer = self.ask(url)?;
        let landed = answer.get_uri().to_string();
        Ok((read_text(&mut answer)?, landed))
    }

    fn lands_at(&self, url: &str) -> Result<String> {
        let mut here = url.to_string();
        // Each answer is asked for and dropped unread: only where it points matters.
        for _ in 0..8 {
            let answer = match self.stopping_for(&here).get(&here).call() {
                Ok(answer) if answer.status().as_u16() == 404 => {
                    return Err(Error::NotFound(format!("Nothing was found at {here}")))
                }
                Ok(answer) if answer.status().as_u16() >= 400 => {
                    return Err(Error::Status { code: answer.status().as_u16(), url: here })
                }
                Ok(answer) => answer,
                Err(e) => return Err(Error::Network(describe_transport_error(&here, &e))),
            };
            let next = match header(&answer, "location") {
                Some(next) if answer.status().is_redirection() => next.to_string(),
                _ => return Ok(here),
            };
            // A redirect may be written relative to the address that gave it.
            here = if next.contains("://") {
                next
            } else {
                let origin_end = here.find("://").map(|at| at + 3).unwrap_or(0);
                let path = here[origin_end..].find('/').map(|at| origin_end + at).unwrap_or(here.len());
                match next.strip_prefix("//") {
                    Some(rest) => format!("https://{rest}"),
                    None if next.starts_with('/') => format!("{}{next}", &here[..path]),
                    None => return Err(Error::Parse(format!("{here} redirects to something that is not an address"))), // (not shown)
                }
            };
        }
        Err(Error::Network(format!("{url} redirects too many times"))) // (not shown)
    }

    fn post_json(&self, url: &str, body: &str) -> Result<String> {
        text_of(url, self.agent_for(url).post(url).header("Content-Type", "application/json").send(body))
    }

    fn get_private(&self, url: &str) -> Result<String> {
        read_text(&mut self.call_trying(url, Some(ANSWER_DEADLINE), 0, None, false)?)
    }

    fn get_signed(&self, url: &str, authorization: &str) -> Result<String> {
        let request =
            self.agent_for(url).get(url).header("Authorization", authorization).header("Accept", "application/json");
        text_of(url, request.call()).map_err(|e| match e {
            // As before: a missing thing is a status like any other here.
            Error::NotFound(_) => Error::Status { code: 404, url: url.to_string() },
            other => other,
        })
    }

    fn get_signed_bytes(
        &self,
        url: &str,
        authorization: &str,
        wanted: &[&str],
        most: u64,
    ) -> Result<crate::http::Fetched> {
        let sent = self.agent_for(url).get(url).header("Authorization", authorization).call();
        match sent {
            Ok(mut resp) if resp.status().as_u16() < 400 => {
                let headers = wanted
                    .iter()
                    .filter_map(|name| header(&resp, name).map(|value| (name.to_string(), value.to_string())))
                    .collect();
                // Unpacked by the library where it came packed (gzip), as it does.
                let bytes = resp
                    .body_mut()
                    .with_config()
                    .limit(most)
                    .read_to_vec()
                    .map_err(|e| Error::Network(e.to_string()))?;
                Ok((bytes, headers))
            }
            Ok(resp) => Err(Error::Status { code: resp.status().as_u16(), url: url.to_string() }),
            Err(e) => Err(Error::Network(describe_transport_error(url, &e))),
        }
    }

    fn put_signed(&self, url: &str, authorization: &str, headers: &[(&str, &str)], body: &[u8]) -> Result<()> {
        let mut request = self.agent_for(url).put(url).header("Authorization", authorization);
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        match request.send(body) {
            Ok(resp) if resp.status().as_u16() < 400 => Ok(()),
            Ok(resp) => Err(Error::Status { code: resp.status().as_u16(), url: url.to_string() }),
            Err(e) => Err(Error::Network(describe_transport_error(url, &e))),
        }
    }

    fn post_signed(&self, url: &str, authorization: &str, body: &str) -> Result<String> {
        let request = self
            .agent_for(url)
            .post(url)
            .header("Authorization", authorization)
            // GitHub's own kind of answer from GitHub; plain JSON from anyone else.
            .header(
                "Accept",
                if host_of(url) == "api.github.com" { "application/vnd.github+json" } else { "application/json" },
            )
            .header("Content-Type", "application/json");
        text_of(url, request.send(body)).map_err(|e| match e {
            Error::NotFound(_) => Error::Status { code: 404, url: url.to_string() },
            other => other,
        })
    }

    fn submit_json(&self, url: &str, body: &str) -> Result<String> {
        match self.agent_for(url).post(url).header("Content-Type", "application/json").send(body) {
            Ok(mut resp) if resp.status().as_u16() < 400 => read_text(&mut resp),
            // A refusal comes with its reason, which is what the person needs to see.
            Ok(mut resp) => match read_text(&mut resp) {
                Ok(text) if text.trim_start().starts_with('{') => Ok(text),
                _ => Err(Error::Status { code: resp.status().as_u16(), url: url.to_string() }),
            },
            Err(e) => Err(Error::Network(describe_transport_error(url, &e))),
        }
    }

    fn post_form(&self, url: &str, body: &str) -> Result<String> {
        let request = self
            .agent_for(url)
            .post(url)
            .header("Content-Type", "application/x-www-form-urlencoded")
            .header("Accept", "application/json");
        text_of(url, request.send(body)).map_err(|e| match e {
            Error::NotFound(_) => Error::Status { code: 404, url: url.to_string() },
            other => other,
        })
    }

    fn talk(&self, url: &str, form: &str, cookie: &str) -> Result<(String, Option<String>)> {
        let mut request = self.agent_for(url).post(url).header("Content-Type", "application/x-www-form-urlencoded");
        // Such programs check where a request says it comes from: from themselves.
        if let Some(origin) = url.find("/api/").map(|at| &url[..at]) {
            request = request.header("Referer", origin).header("Origin", origin);
        }
        if !cookie.is_empty() {
            request = request.header("Cookie", cookie);
        }
        match request.send(form) {
            Ok(mut resp) if resp.status().as_u16() < 400 => {
                // "NAME=value; HttpOnly; path=/": the first part is the cookie.
                let handed =
                    header(&resp, "set-cookie").and_then(|all| all.split(';').next()).map(|c| c.trim().to_string());
                let text = read_text(&mut resp)?;
                Ok((text, handed.filter(|c| c.contains('='))))
            }
            Ok(resp) => Err(Error::Status { code: resp.status().as_u16(), url: url.to_string() }),
            Err(e) => Err(Error::Network(describe_transport_error(url, &e))),
        }
    }

    fn download_resuming(
        &self,
        url: &str,
        dest: &Path,
        progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
    ) -> Result<String> {
        use std::io::{Read, Write};
        let partial = resume_file(dest);
        let note_file = resume_tag(dest);
        // Carried on only from a part Crumpet Store itself left, of a file the server named (an
        // ETag, or its date), and only if the server still has that file. The note says
        // how long the part was and its checksum: a part that is not that (planted
        // beside it, or changed since) is not built on, nor is one of a file replaced
        // at the same address. Otherwise the download starts again.
        let mut hasher = Sha256::new();
        let note = Note::read(&note_file);
        let mut had = 0;
        if let Some(note) = &note {
            if let Ok(mut before) = std::fs::File::open(&partial) {
                let mut buf = vec![0u8; 64 * 1024];
                let mut length = 0u64;
                loop {
                    let n = before.read(&mut buf)?;
                    if n == 0 {
                        break;
                    }
                    hasher.update(&buf[..n]);
                    length += n as u64;
                }
                if length == note.length && length > 0 && hex(&hasher.clone().finalize()) == note.sha256 {
                    had = length;
                }
            }
        }
        if had == 0 {
            hasher = Sha256::new();
        }
        let tag = note.as_ref().map(|note| note.tag.as_str()).filter(|_| had > 0);
        let resp = match self.call_from(url, None, had, tag) {
            Ok(resp) => resp,
            // The server will not give the rest (the part is already the whole file, or
            // the file there is now shorter): from the start, once.
            // (Only that: a server in passing trouble does not cost the part.)
            Err(Error::Status { code: 416, .. }) if had > 0 => {
                forget_resume(dest);
                return self.download_resuming(url, dest, progress);
            }
            Err(e) => return Err(e),
        };
        // ("206", from where it stopped; anything else is the whole file again.)
        let carried_on = had > 0
            && resp.status().as_u16() == 206
            && header(&resp, "content-range").is_some_and(|range| range.starts_with(&format!("bytes {had}-"))); // (not shown)
        let rest = header(&resp, "content-length").and_then(|v| v.parse::<u64>().ok());
        let mut done = if carried_on { had } else { 0 };
        let total = rest.map(|rest| rest + done);
        if total.is_some_and(|total| total > MOST_DOWNLOADED) {
            return Err(Error::Unsupported(format!("{url} is larger than Crumpet Store downloads by itself.")));
        }
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)?;
        }
        // What the server calls this file, for the next try. A weak ETag ("W/…") does
        // not promise the same bytes, so the date is used; with neither, nothing is
        // kept to carry on from.
        let named = match (carried_on, &note) {
            (true, Some(note)) => Some(note.tag.clone()),
            _ => header(&resp, "etag")
                .filter(|tag| !tag.starts_with("W/")) // (not shown)
                .or_else(|| header(&resp, "last-modified"))
                .map(str::to_string),
        };
        let mut file = if carried_on {
            std::fs::OpenOptions::new().append(true).open(&partial)?
        } else {
            hasher = Sha256::new();
            let _ = std::fs::remove_file(&note_file);
            std::fs::File::create(&partial)?
        };
        // Stopped part way (paused, cancelled, cut off): what came is kept with its note.
        let keep = |file: std::fs::File, hasher: &Sha256, done: u64| {
            drop(file);
            match &named {
                Some(tag) if done > 0 => {
                    Note { tag: tag.clone(), length: done, sha256: hex(&hasher.clone().finalize()) }.write(&note_file)
                }
                _ => forget_resume(dest),
            }
        };
        let mut reader = resp.into_body().into_reader();
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            let n = match reader.read(&mut buf) {
                Ok(n) => n,
                Err(_) => {
                    keep(file, &hasher, done);
                    return Err(Error::Network(format!("{}: the download stopped. Try again.", host_of(url))));
                }
            };
            if n == 0 {
                break;
            }
            if let Err(e) = file.write_all(&buf[..n]) {
                // (A full disk: nothing half-written is kept to trip over.)
                drop(file);
                forget_resume(dest);
                return Err(e.into());
            }
            hasher.update(&buf[..n]);
            done += n as u64;
            if done > MOST_DOWNLOADED {
                drop(file);
                forget_resume(dest);
                return Err(Error::Unsupported(format!("{url} is larger than Crumpet Store downloads by itself.")));
            }
            if !progress(done, total) {
                keep(file, &hasher, done);
                return Err(Error::Cancelled);
            }
        }
        // Shorter than the server said it would be: cut off, not finished.
        if total.is_some_and(|total| done < total) {
            keep(file, &hasher, done);
            return Err(Error::Network(format!("{}: the download stopped. Try again.", host_of(url))));
        }
        file.flush()?;
        drop(file);
        std::fs::rename(&partial, dest)?;
        let _ = std::fs::remove_file(&note_file);
        Ok(hex(&hasher.finalize()))
    }

    fn download(&self, url: &str, dest: &Path, progress: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        let resp = self.call(url)?;
        let total = header(&resp, "content-length").and_then(|v| v.parse::<u64>().ok());
        if total.is_some_and(|total| total > MOST_DOWNLOADED) {
            return Err(Error::Unsupported(format!("{url} is larger than Crumpet Store downloads by itself.")));
        }
        let mut reader = resp.into_body().into_reader();
        // Write next to the destination and rename, so a cancelled download never
        // leaves something that looks complete. Named for this download alone:
        // `x.tar.gz` and `x.tar.xz` at once must not write into one file.
        let partial = part_beside(dest);
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)?;
        }
        use std::io::{Read, Write};
        let mut file = std::fs::File::create(&partial)?;
        let mut hasher = Sha256::new();
        let mut buf = vec![0u8; 64 * 1024];
        let mut done = 0u64;
        loop {
            let n = match reader.read(&mut buf) {
                Ok(n) => n,
                Err(_) => {
                    // Gone quiet for half a minute, or cut off: what was written is no use.
                    drop(file);
                    let _ = std::fs::remove_file(&partial);
                    return Err(Error::Network(format!("{}: the download stopped. Try again.", host_of(url))));
                }
            };
            if n == 0 {
                break;
            }
            file.write_all(&buf[..n])?;
            hasher.update(&buf[..n]);
            done += n as u64;
            // A server that says nothing of the size, or says too little, is held
            // to the same most.
            if done > MOST_DOWNLOADED {
                drop(file);
                let _ = std::fs::remove_file(&partial);
                return Err(Error::Unsupported(format!("{url} is larger than Crumpet Store downloads by itself.")));
            }
            if !progress(done, total) {
                drop(file);
                let _ = std::fs::remove_file(&partial);
                return Err(Error::Cancelled);
            }
        }
        file.flush()?;
        drop(file);
        std::fs::rename(&partial, dest)?;
        Ok(hex(&hasher.finalize()))
    }
}

/// The most one download may be: far more than any release file, and less than a
/// server sending without end could fill a disk with.
pub const MOST_DOWNLOADED: u64 = 32 << 30;

/// Where an unfinished download to `dest` is kept between tries (see
/// `Http::download_resuming`): beside it, `<name>.part`.
pub fn resume_file(dest: &Path) -> std::path::PathBuf {
    let mut name = dest.file_name().unwrap_or_default().to_os_string();
    name.push(".part");
    dest.with_file_name(name)
}

/// Where the note about that unfinished file is kept (see `Http::download_resuming`):
/// in the folder given to [`keep_resume_notes_in`], which is Crumpet Store's own and nobody
/// else's to write in, under a name made from where the part is; beside the part
/// (`<name>.part.tag`) only where no such folder was given.
pub fn resume_tag(dest: &Path) -> std::path::PathBuf {
    match RESUME_NOTES.get() {
        Some(folder) => {
            let part = resume_file(dest);
            folder.join(format!("{}.note", &hex(&Sha256::digest(part.to_string_lossy().as_bytes()))[..32]))
        }
        None => {
            let mut name = dest.file_name().unwrap_or_default().to_os_string();
            name.push(".part.tag");
            dest.with_file_name(name)
        }
    }
}

static RESUME_NOTES: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();

/// Keep the notes about unfinished downloads in this folder (Crumpet Store's own cache), made
/// if need be. Said once, at the start.
pub fn keep_resume_notes_in(folder: &Path) {
    if std::fs::create_dir_all(folder).is_ok() {
        let _ = RESUME_NOTES.set(folder.to_path_buf());
    }
}

/// What is kept about an unfinished download: what the server called the file, and how
/// long the part was and its checksum when Crumpet Store left it.
struct Note {
    tag: String,
    length: u64,
    sha256: String,
}

impl Note {
    fn read(file: &Path) -> Option<Note> {
        let text = std::fs::read_to_string(file).ok()?;
        let mut lines = text.lines();
        let (sha256, length, tag) = (lines.next()?, lines.next()?.parse().ok()?, lines.next()?);
        (!tag.trim().is_empty()).then(|| Note { tag: tag.trim().to_string(), length, sha256: sha256.to_string() })
    }

    fn write(&self, file: &Path) {
        // (The cache may have been cleared since the start.)
        if let Some(folder) = file.parent() {
            let _ = std::fs::create_dir_all(folder);
        }
        if std::fs::write(file, format!("{}\n{}\n{}\n", self.sha256, self.length, self.tag)).is_err() {
            let _ = std::fs::remove_file(file);
        }
    }
}

/// Throw away an unfinished download to `dest`, and what was kept about it.
pub fn forget_resume(dest: &Path) {
    let _ = std::fs::remove_file(resume_file(dest));
    let _ = std::fs::remove_file(resume_tag(dest));
}

/// A name beside `dest` for the download on its way there, its own among any
/// others going at once: `dest`'s whole name, this process and a count.
pub fn part_beside(dest: &Path) -> std::path::PathBuf {
    static COUNT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let mut name = dest.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".{}-{n}.part", std::process::id()));
    dest.with_file_name(name)
}

/// Remembers GET responses on disk for `ttl`. With 60 unauthenticated GitHub requests an
/// hour, not asking twice is the difference between a usable store and an error page.
pub struct CachedHttp<H> {
    inner: H,
    dir: PathBuf,
    ttl: Duration,
}

impl<H: Http> CachedHttp<H> {
    pub fn new(inner: H, dir: PathBuf, ttl: Duration) -> Self {
        CachedHttp { inner, dir, ttl }
    }

    fn path_for(&self, url: &str) -> PathBuf {
        self.dir.join(format!("{}.json", &hex(&Sha256::digest(url.as_bytes()))[..32]))
    }
}

impl<H: Http> CachedHttp<H> {
    /// Answer from the cache while it is fresh; otherwise ask, remember, and fall back
    /// to a stale answer when the network or the allowance fails.
    fn cached(&self, key: &str, ask: impl FnOnce() -> Result<String>) -> Result<String> {
        let path = self.path_for(key);
        // An empty file is not an answer: it is what a device that lost power in the
        // middle of writing one leaves behind.
        let cached = || std::fs::read_to_string(&path).ok().filter(|body| !body.is_empty());
        let fresh = std::fs::metadata(&path)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| SystemTime::now().duration_since(t).ok())
            .is_some_and(|age| age < self.ttl);
        if fresh {
            if let Some(body) = cached() {
                return Ok(body);
            }
        }
        match ask() {
            Ok(body) => {
                // Written beside it and moved into place, so that what is there is
                // always a whole answer or the one before it.
                if !body.is_empty() && std::fs::create_dir_all(&self.dir).is_ok() {
                    let partial = path.with_extension("part");
                    if std::fs::write(&partial, &body).is_ok() && std::fs::rename(&partial, &path).is_err() {
                        let _ = std::fs::remove_file(&partial);
                    }
                }
                Ok(body)
            }
            // Offline, rate limited, or the server in trouble of its own: a stale
            // answer beats no answer.
            Err(e @ (Error::Network(_) | Error::RateLimited { .. } | Error::Status { code: 429 | 500..=599, .. })) => {
                cached().ok_or(e)
            }
            Err(e) => Err(e),
        }
    }
}

impl<H: Http> Http for CachedHttp<H> {
    fn get(&self, url: &str) -> Result<String> {
        self.cached(url, || self.inner.get(url))
    }

    fn get_landed(&self, url: &str) -> Result<(String, String)> {
        self.inner.get_landed(url)
    }

    fn lands_at(&self, url: &str) -> Result<String> {
        self.cached(&format!("lands at\n{url}"), || self.inner.lands_at(url))
    }

    fn post_json(&self, url: &str, body: &str) -> Result<String> {
        self.cached(&format!("{url}\n{body}"), || self.inner.post_json(url, body))
    }

    fn post_form(&self, url: &str, body: &str) -> Result<String> {
        self.inner.post_form(url, body)
    }

    fn get_private(&self, url: &str) -> Result<String> {
        self.inner.get_private(url)
    }

    fn talk(&self, url: &str, form: &str, cookie: &str) -> Result<(String, Option<String>)> {
        self.inner.talk(url, form, cookie)
    }

    fn get_signed(&self, url: &str, authorization: &str) -> Result<String> {
        self.inner.get_signed(url, authorization)
    }

    fn get_signed_bytes(
        &self,
        url: &str,
        authorization: &str,
        wanted: &[&str],
        most: u64,
    ) -> Result<crate::http::Fetched> {
        self.inner.get_signed_bytes(url, authorization, wanted, most)
    }

    fn put_signed(&self, url: &str, authorization: &str, headers: &[(&str, &str)], body: &[u8]) -> Result<()> {
        self.inner.put_signed(url, authorization, headers, body)
    }

    fn post_signed(&self, url: &str, authorization: &str, body: &str) -> Result<String> {
        self.inner.post_signed(url, authorization, body)
    }

    fn submit_json(&self, url: &str, body: &str) -> Result<String> {
        self.inner.submit_json(url, body)
    }

    fn download(&self, url: &str, dest: &Path, progress: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        self.inner.download(url, dest, progress)
    }

    fn download_resuming(
        &self,
        url: &str,
        dest: &Path,
        progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
    ) -> Result<String> {
        self.inner.download_resuming(url, dest, progress)
    }

    fn quota(&self) -> Option<Quota> {
        self.inner.quota()
    }
}

impl<H: Http + ?Sized> Http for std::sync::Arc<H> {
    fn post_signed(&self, url: &str, authorization: &str, body: &str) -> Result<String> {
        (**self).post_signed(url, authorization, body)
    }

    fn quota(&self) -> Option<Quota> {
        (**self).quota()
    }

    fn post_json(&self, url: &str, body: &str) -> Result<String> {
        (**self).post_json(url, body)
    }

    fn talk(&self, url: &str, form: &str, cookie: &str) -> Result<(String, Option<String>)> {
        (**self).talk(url, form, cookie)
    }

    fn post_form(&self, url: &str, body: &str) -> Result<String> {
        (**self).post_form(url, body)
    }

    fn get_private(&self, url: &str) -> Result<String> {
        (**self).get_private(url)
    }

    fn get_signed(&self, url: &str, authorization: &str) -> Result<String> {
        (**self).get_signed(url, authorization)
    }

    fn get_signed_bytes(
        &self,
        url: &str,
        authorization: &str,
        wanted: &[&str],
        most: u64,
    ) -> Result<crate::http::Fetched> {
        (**self).get_signed_bytes(url, authorization, wanted, most)
    }

    fn put_signed(&self, url: &str, authorization: &str, headers: &[(&str, &str)], body: &[u8]) -> Result<()> {
        (**self).put_signed(url, authorization, headers, body)
    }

    fn submit_json(&self, url: &str, body: &str) -> Result<String> {
        (**self).submit_json(url, body)
    }

    fn get(&self, url: &str) -> Result<String> {
        (**self).get(url)
    }
    fn get_landed(&self, url: &str) -> Result<(String, String)> {
        (**self).get_landed(url)
    }
    fn lands_at(&self, url: &str) -> Result<String> {
        (**self).lands_at(url)
    }
    fn download(&self, url: &str, dest: &Path, progress: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        (**self).download(url, dest, progress)
    }
    fn download_resuming(
        &self,
        url: &str,
        dest: &Path,
        progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
    ) -> Result<String> {
        (**self).download_resuming(url, dest, progress)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_proxy_is_read_as_curl_and_wget_read_it() {
        let listed = no_proxy_list("example.com, .corp.example,*.lan.test, 10.1.2.3:8080,[::1]:80, ");
        assert_eq!(listed, ["example.com", "corp.example", "lan.test", "10.1.2.3", "::1"]);
        for bypassed in
            ["https://example.com/x", "https://dl.example.com/x", "https://a.corp.example/", "http://10.1.2.3:9/"]
        {
            assert!(bypasses_proxy(&listed, bypassed), "{bypassed}");
        }
        for proxied in ["https://notexample.com/x", "https://example.org/", "https://corp.example.net/"] {
            assert!(!bypasses_proxy(&listed, proxied), "{proxied}");
        }
        assert!(bypasses_proxy(&no_proxy_list("*"), "https://anything.example/"));
    }

    #[test]
    fn plain_http_is_only_for_the_persons_own_network() {
        for local in [
            "http://localhost:8080/api",
            "http://127.0.0.1:9696",
            "http://192.168.1.20/apps.json",
            "http://10.0.0.5",
            "http://172.20.1.1",
            "http://169.254.3.4",
            "http://[::1]:8080",
            "http://[fd12:3456::1]/x",
            "http://nas:8080/list.json",
            "http://nas.local/x",
            "http://media.lan/x",
            "http://box.home.arpa/x",
            "http://user@nas/x",
        ] {
            assert!(is_local(local), "{local}");
        }
        for public in [
            "http://example.com/x",
            "http://8.8.8.8/x",
            "http://172.32.0.1/x",
            "http://[2001:db8::1]/x",
            "http://nas.example.org/x",
            "http://localhost.example.com/x",
            "http://evil.com@8.8.8.8/x",
            "http:///x",
        ] {
            assert!(!is_local(public), "{public}");
        }
    }

    /// Once GitHub says its allowance is spent until a time, it is not asked again
    /// before then: the answer is "rate limited" at once, with nothing sent.
    #[cfg(feature = "net")]
    #[test]
    fn github_is_not_asked_again_until_its_allowance_comes_back() {
        // Nothing listens there: asking would be a network error, not this.
        let http = NetHttp::with_options(None, "http://127.0.0.1:9", false);
        let later = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() + 600;
        *http.quota.lock().unwrap() = Some(Quota { remaining: 0, limit: 60, resets_at: later });
        assert!(matches!(http.get("http://127.0.0.1:9/repos/a/b"), Err(Error::RateLimited { .. })));
        // Once the time has passed, it is asked again.
        *http.quota.lock().unwrap() = Some(Quota { remaining: 0, limit: 60, resets_at: 1 });
        assert!(matches!(http.get("http://127.0.0.1:9/repos/a/b"), Err(Error::Network(_))));
    }

    /// Asked over plain http, an address on the internet is refused before anything
    /// is sent, and the person is told why.
    #[cfg(feature = "net")]
    #[test]
    fn plain_http_to_the_internet_is_refused() {
        let http = NetHttp::with_options(None, GITHUB_API, false);
        let refused = http.get("http://example.com/list.json").unwrap_err();
        assert!(matches!(&refused, Error::PlainHttp { host, .. } if host == "example.com"), "{refused:?}");
        assert!(refused.to_string().contains("plain http"), "{refused}");
    }
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct Counting {
        calls: AtomicUsize,
        fail: std::sync::atomic::AtomicBool,
    }
    impl Http for Counting {
        fn get(&self, _url: &str) -> Result<String> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            if self.fail.load(Ordering::SeqCst) {
                Err(Error::Network("offline".into()))
            } else {
                Ok("{\"ok\":true}".to_string())
            }
        }
        fn download(&self, _: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
            unreachable!()
        }
    }

    #[test]
    fn encoding() {
        assert_eq!(url_encode("visual studio+code/bin"), "visual%20studio%2Bcode%2Fbin");
    }

    #[test]
    fn cache_serves_repeats_and_survives_outages() {
        let dir = std::env::temp_dir().join(format!("bilby-cache-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let inner = std::sync::Arc::new(Counting { calls: AtomicUsize::new(0), fail: false.into() });

        let cache = CachedHttp::new(inner.clone(), dir.clone(), Duration::from_secs(3600));
        assert_eq!(cache.get("https://x/a").unwrap(), "{\"ok\":true}");
        assert_eq!(cache.get("https://x/a").unwrap(), "{\"ok\":true}");
        assert_eq!(inner.calls.load(Ordering::SeqCst), 1, "second call is served from disk");

        // Expired entry + network down: stale copy is returned.
        let expired = CachedHttp::new(inner.clone(), dir.clone(), Duration::ZERO);
        inner.fail.store(true, Ordering::SeqCst);
        assert_eq!(expired.get("https://x/a").unwrap(), "{\"ok\":true}");
        assert!(expired.get("https://x/never-seen").is_err());

        // A device that lost power while writing leaves an empty file: that is not an
        // answer, however new it is. It is asked for again, and a whole one kept.
        inner.fail.store(false, Ordering::SeqCst);
        let before = inner.calls.load(Ordering::SeqCst);
        let written: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|entry| entry.path()).collect();
        assert_eq!(written.len(), 1, "nothing half-written is left beside the answer: {written:?}");
        std::fs::write(&written[0], "").unwrap();
        assert_eq!(cache.get("https://x/a").unwrap(), "{\"ok\":true}");
        assert_eq!(inner.calls.load(Ordering::SeqCst), before + 1);
        assert_eq!(std::fs::read_to_string(&written[0]).unwrap(), "{\"ok\":true}");
        // And with the network down, an empty file is no stale answer to fall back on.
        std::fs::write(&written[0], "").unwrap();
        inner.fail.store(true, Ordering::SeqCst);
        assert!(expired.get("https://x/a").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
