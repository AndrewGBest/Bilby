//! A Steam Web API key for the person's own account, read or made on Steam's page.
//!
//! The key lets Crumpet Store ask Steam what the account owns, how long each game was
//! played and which achievements it has, without the person signing in again. It
//! cannot buy or sell anything, nor change the account's settings; but whoever holds
//! one can also see the account's trade offers and decline them, which is why it is
//! kept where sign-ins are kept and nowhere else. Steam shows an account's key on one
//! page of its community site, to whoever is signed in there; and makes one there,
//! once the person has accepted Steam's Web API terms and approved it in the Steam
//! app on their phone.
//!
//! This window goes to that page signed in from before (unseen), and a few lines run
//! in the page do what its own form does. What the store that started it hears back
//! is the key, or one word for why there is none. No cookie or session id leaves the
//! page. The terms are accepted by the person, in Crumpet Store, before a key is asked for;
//! the phone's approval is theirs too: nothing here approves anything.
//!
//! [How the page shows a key, and how a key is asked for and confirmed, are as seven
//! maintained libraries read and write them (node-steamcommunity `createWebApiKey`
//! since its 3.48.0 of 2023-12-03, when Steam began asking for the phone's approval;
//! ArchiSteamFarm `RegisterApiKey`; aiosteampy). Not seen signed in by anyone here.]

/// Steam's page for the account's key, in English, so that its words can be read.
pub const PAGE: &str = "https://steamcommunity.com/dev/apikey?l=english";

/// What Steam is told the key is for: Crumpet Store's own site.
pub const DOMAIN: &str = "oncrumpet.github.io"; // (not shown)

/// What the window is to do on the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Task {
    /// Read the key, where the account has one.
    Read,
    /// Read it, or where there is none, ask Steam for one and wait for the phone.
    Make,
    /// Take the account's key away (one Crumpet Store made), and see that it is gone.
    Revoke,
}

impl Task {
    pub fn arg(self) -> &'static str {
        match self {
            Task::Read => "steam-key-read",
            Task::Make => "steam-key-make",
            Task::Revoke => "steam-key-revoke",
        }
    }

    /// How long the window waits, unseen, for the page to answer: making a key waits
    /// for the person to approve it on their phone.
    pub fn patience(self) -> std::time::Duration {
        std::time::Duration::from_secs(match self {
            Task::Make => 240,
            _ => 45,
        })
    }
}

/// The lines run in the key's page.
pub fn script(task: Task) -> String {
    let task = match task {
        Task::Read => "read",
        Task::Make => "make",
        Task::Revoke => "revoke",
    };
    SCRIPT.replace("__TASK__", task).replace("__DOMAIN__", DOMAIN)
}

const SCRIPT: &str = r#"
(function () {
  if (window.top !== window || location.protocol !== 'https:' || location.hostname !== 'steamcommunity.com') return;
  if (location.pathname.indexOf('/dev/apikey') !== 0) return;
  var task = '__TASK__';
  function say(what) { window.ipc.postMessage(JSON.stringify(what)); }
  function text() { return (document.body && document.body.innerText) || ''; }
  function keyIn(words) { var found = /Key:\s*([0-9A-F]{32})\b/.exec(words); return found ? found[1] : ''; }
  function session() {
    var cookie = /(?:^|;\s*)sessionid=([^;]+)/.exec(document.cookie);
    return (cookie && cookie[1]) || window.g_sessionID || '';
  }
  function look() {
    var words = text();
    var key = keyIn(words);
    var heading = ((document.querySelector('#mainContents h2') || {}).textContent || '');
    if (task === 'revoke') {
      if (!key) return say({ state: 'revoked' });
      var form = new URLSearchParams({ sessionid: session(), Revoke: 'Revoke My Steam Web API Key' });
      fetch('/dev/revokekey', { method: 'POST', credentials: 'same-origin', body: form, redirect: 'follow' })
        .then(function () { return fetch(location.href, { credentials: 'same-origin', cache: 'no-store' }); })
        .then(function (answer) { return answer.text(); })
        .then(function (page) { say({ state: /Key:\s*[0-9A-F]{32}\b/.test(page) ? 'refused' : 'revoked' }); })
        .catch(function () { say({ state: 'unknown' }); });
      return;
    }
    if (key) return say({ apikey: key });
    if (/Access Denied/i.test(heading) || /validated email/i.test(words)) return say({ state: 'not-allowed' });
    if (/Mobile Authenticator|does not meet the requirements/i.test(words) || /Something is wrong/i.test(heading)) {
      return say({ state: 'needs-authenticator' });
    }
    if (!/Registering for a Steam Web API Key/i.test(words)) return say({ state: 'unknown' });
    if (task !== 'make') return say({ state: 'none' });
    var sessionid = session();
    if (!sessionid) return say({ state: 'unknown' });
    function ask(requestId) {
      var form = new URLSearchParams({ domain: '__DOMAIN__', request_id: requestId, sessionid: sessionid, agreeToTerms: 'true' });
      fetch('/dev/requestkey', { method: 'POST', credentials: 'same-origin', body: form })
        .then(function (answer) { return answer.json(); })
        .then(function (said) {
          if (said.success === 1 && /^[0-9A-F]{32}$/.test(said.api_key || '')) return say({ apikey: said.api_key, made: true });
          if (said.success === 22) {
            say({ state: 'approve' });
            return setTimeout(function () { ask(String(said.request_id || requestId)); }, 4000);
          }
          say({ state: 'refused' });
        })
        .catch(function () { say({ state: 'unknown' }); });
    }
    ask('0');
  }
  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', look);
  else look();
})();
"#;

/// What the page said, checked: only from Steam's community site, and only a key of
/// 32 hexadecimal letters or one of a few known words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Said {
    Key {
        key: String,
        made: bool,
    },
    /// Waiting for the person to approve it in the Steam app.
    Approve,
    /// Why there is none: `none`, `not-allowed`, `needs-authenticator`, `refused`,
    /// `revoked`, `signed-out` or `unknown`.
    Word(&'static str),
}

pub fn said(page: &str, message: &str) -> Option<Said> {
    let path = page.strip_prefix("https://steamcommunity.com").unwrap_or("");
    if crate::https_host(page).as_deref() != Some("steamcommunity.com") || !path.starts_with("/dev/apikey") {
        return None;
    }
    let value: serde_json::Value = serde_json::from_str(message).ok()?;
    if let Some(key) = value.get("apikey").and_then(|key| key.as_str()) {
        let plain = key.len() == 32 && key.chars().all(|c| c.is_ascii_digit() || ('A'..='F').contains(&c));
        let made = value.get("made").and_then(|made| made.as_bool()).unwrap_or(false);
        return plain.then(|| Said::Key { key: key.to_string(), made });
    }
    const WORDS: [&str; 7] =
        ["none", "not-allowed", "needs-authenticator", "refused", "revoked", "signed-out", "unknown"]; // (not shown)
    match value.get("state").and_then(|state| state.as_str())? {
        "approve" => Some(Said::Approve),
        word => WORDS.iter().find(|known| **known == word).map(|known| Said::Word(known)),
    }
}

/// The one line printed for the store: the key, or the word.
pub fn line(said: &Said) -> Option<String> {
    match said {
        Said::Key { key, made } => Some(serde_json::json!({ "apikey": key, "made": made }).to_string()),
        Said::Word(word) => Some(serde_json::json!({ "state": word }).to_string()),
        Said::Approve => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_key_or_a_known_word_from_steams_own_page_is_taken() {
        let page = PAGE;
        let key = "0123456789ABCDEF0123456789ABCDEF";
        assert_eq!(
            said(page, &format!(r#"{{"apikey":"{key}","made":true}}"#)),
            Some(Said::Key { key: key.into(), made: true })
        );
        assert_eq!(
            line(&Said::Key { key: key.into(), made: false }).unwrap(),
            format!(r#"{{"apikey":"{key}","made":false}}"#)
        );
        assert_eq!(said(page, r#"{"state":"approve"}"#), Some(Said::Approve));
        assert_eq!(said(page, r#"{"state":"needs-authenticator"}"#), Some(Said::Word("needs-authenticator")));
        for odd in [
            r#"{"apikey":"0123456789abcdef0123456789abcdef"}"#,
            r#"{"apikey":"0123"}"#,
            r#"{"apikey":"0123456789ABCDEF0123456789ABCDEF\"}"}"#,
            r#"{"state":"something else"}"#,
            "not json",
        ] {
            assert_eq!(said(page, odd), None, "{odd}");
        }
        // Another site's word is not taken, nor a look-alike's.
        assert_eq!(said("https://store.steampowered.com/", &format!(r#"{{"apikey":"{key}"}}"#)), None);
        assert_eq!(said("https://steamcommunity.com.example.org/dev/apikey", r#"{"state":"none"}"#), None);
        // Nor another page of the same site's.
        assert_eq!(said("https://steamcommunity.com/id/someone", &format!(r#"{{"apikey":"{key}"}}"#)), None);
    }

    #[test]
    fn the_page_is_told_what_to_do_and_what_the_key_is_for() {
        let made = script(Task::Make);
        assert!(made.contains("var task = 'make'") && made.contains("domain: 'oncrumpet.github.io'"));
        assert!(script(Task::Read).contains("var task = 'read'"));
        assert!(script(Task::Revoke).contains("var task = 'revoke'"));
        // Nothing in it sends anything anywhere but Steam's own community site.
        assert!(!made.contains("http://") && !made.contains("https://"), "only the page's own addresses");
    }
}
