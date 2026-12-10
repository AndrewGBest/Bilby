//! Posting a review on a store, as that store's own page.
//!
//! Steam and GOG take a review only from a browser that is signed in to them: there
//! is no way to hand them one from outside. The window this program shows for
//! signing in is such a browser, and what it is signed in to stays in the web
//! engine's own keeping, inside the folder the window was given, never in the store
//! that started it. So a review is posted from here: the window goes to the store's
//! page (unseen, when it is still signed in from before), and a few lines run in
//! that page send the review the way the page's own form would. If nobody is signed
//! in, the window shows itself on the store's sign-in page, and the review goes once
//! the person has signed in.
//!
//! What the store that started this hears back is one word: posted, refused (with
//! what the store said), or failed. No cookie, token or session id ever leaves the
//! page.
//!
//! [How each store's form sends a review was read from the script its own public
//! page loads (2026-11-29): Steam's `RecommendGame` in `main.js`, GOG's
//! `saveUserReview` and `getReviewPostObject` in its product page's bundle. Neither
//! has been run signed in by anyone here: a made-up review would sit on a real
//! game's page. The parts that can be tried without an account are tried: reading
//! the draft, what the page is told, what is believed of its answer, and that the
//! window finds nobody signed in and asks.]

use crate::https_host;
use std::path::Path;

/// The file the review waits in, inside the window's own folder. Read once and removed.
pub const DRAFT_FILE: &str = "review.json";

/// Which store's page posts the review.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Store {
    Steam,
    Gog,
}

/// What is posted. Checked here again, whoever wrote the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Draft {
    /// The app's number at the store.
    pub app: String,
    /// 1 to 5. Steam knows only "recommended" or not: four and five are.
    pub stars: u8,
    pub title: String,
    pub text: String,
    /// The language it is written in, as Crumpet Store names languages ("en", "pt").
    pub language: String,
    /// GOG: the game's own page, which is where the window goes.
    pub page: String,
}

impl Draft {
    /// Read a draft, refusing anything that is not plainly one.
    pub fn read(json: &str, store: Store) -> Option<Draft> {
        let value: serde_json::Value = serde_json::from_str(json).ok()?;
        let text_of = |key: &str| value.get(key).and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
        let draft = Draft {
            app: text_of("app"),
            stars: value.get("stars").and_then(|v| v.as_u64()).filter(|n| (1..=5).contains(n))? as u8,
            title: text_of("title"),
            text: text_of("text"),
            language: text_of("language"),
            page: text_of("page"),
        };
        let number = (1..=12).contains(&draft.app.len()) && draft.app.bytes().all(|b| b.is_ascii_digit());
        let words = !draft.text.is_empty() && draft.text.chars().count() <= 8000 && draft.title.chars().count() <= 200;
        let language =
            (2..=3).contains(&draft.language.len()) && draft.language.bytes().all(|b| b.is_ascii_lowercase());
        let page = match store {
            Store::Steam => true,
            Store::Gog => {
                draft.page.starts_with("https://www.gog.com/")
                    && https_host(&draft.page).as_deref() == Some("www.gog.com")
                    && !draft.page.chars().any(|c| c.is_whitespace() || c.is_control() || c == '"')
            }
        };
        (number && words && language && page).then_some(draft)
    }

    /// Where the window starts: the store's page for the app.
    pub fn start(&self, store: Store) -> String {
        match store {
            Store::Steam => format!("https://store.steampowered.com/app/{}/", self.app),
            Store::Gog => self.page.clone(),
        }
    }
}

/// Steam's name for a language, which its review form sends along.
pub fn steam_language(code: &str) -> &'static str {
    match code {
        "es" => "spanish",
        "fr" => "french",
        "de" => "german",
        "pt" => "brazilian",
        "it" => "italian",
        "ru" => "russian",
        "zh" => "schinese",
        "ja" => "japanese",
        "ko" => "koreana",
        "ar" => "arabic",
        _ => "english",
    }
}

/// Run in Steam's pages. On the store's own pages, signed in, it sends the review as
/// the page's own form does; signed out, it says so and goes to the sign-in page,
/// which leads back here.
const STEAM_POST: &str = r#"
(function () {
  var draft = __DRAFT__;
  if (window.top !== window || location.protocol !== 'https:' || location.hostname !== 'store.steampowered.com') return;
  function tell(what) { window.ipc.postMessage(JSON.stringify(what)); }
  var sent = false;
  function look() {
    if (sent) return;
    var config = document.getElementById('application_config');
    if (!config) return;
    var user;
    try { user = JSON.parse(config.getAttribute('data-userinfo') || '{}'); } catch (e) { return; }
    if (!user || !user.logged_in) {
      tell({ review: 'signin' });
      if (location.pathname.indexOf('/login') !== 0) {
        location.replace('https://store.steampowered.com/login/?redir=app%2F' + draft.app + '%2F&redir_ssl=1');
      }
      return;
    }
    var session = (typeof g_sessionID === 'string' && g_sessionID) ? g_sessionID : '';
    if (!session) return;
    sent = true;
    var form = new URLSearchParams();
    form.set('appid', draft.app);
    form.set('steamworksappid', draft.app);
    form.set('comment', draft.text);
    form.set('rated_up', draft.up ? 'true' : 'false');
    form.set('is_public', 'true');
    form.set('language', draft.language);
    form.set('received_compensation', 'false');
    form.set('disable_comments', 'false');
    form.set('sessionid', session);
    fetch('https://store.steampowered.com/friends/recommendgame', {
      method: 'POST',
      credentials: 'include',
      headers: { 'Content-Type': 'application/x-www-form-urlencoded; charset=UTF-8', 'X-Requested-With': 'XMLHttpRequest' },
      body: form.toString()
    })
      .then(function (answer) { return answer.json(); })
      .then(function (data) {
        if (data && data.success) tell({ review: 'posted' });
        else tell({ review: 'refused', why: String((data && data.strError) || '') });
      })
      .catch(function () { tell({ review: 'failed' }); });
  }
  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', look);
  else look();
  window.addEventListener('load', look);
})();
"#;

/// Run in GOG's pages. GOG's own page fetches a short-lived key for whoever is
/// signed in and keeps it in the page; with it the review is sent to GOG's reviews
/// service as the page's own form does. No key after a while means nobody is signed
/// in: it says so and opens GOG's sign-in form.
const GOG_POST: &str = r#"
(function () {
  var draft = __DRAFT__;
  if (window.top !== window || location.protocol !== 'https:' || location.hostname !== 'www.gog.com') return;
  function tell(what) { window.ipc.postMessage(JSON.stringify(what)); }
  var sent = false, looks = 0, asked = false;
  function look() {
    if (sent) return;
    var key = (typeof window.gogAccessToken === 'string' && window.gogAccessToken) ? window.gogAccessToken : '';
    if (!key) {
      looks += 1;
      if (looks > 16 && !asked) {
        asked = true;
        tell({ review: 'signin' });
        try { if (window.galaxyAccounts && window.galaxyAccounts.openLoginForm) window.galaxyAccounts.openLoginForm(); } catch (e) {}
      }
      return;
    }
    sent = true;
    var language = String(document.documentElement.lang || draft.language || 'en').slice(0, 2);
    fetch('https://reviews.gog.com/v1/products/' + draft.app + '/reviews', {
      method: 'PATCH',
      headers: { 'Content-Type': 'application/json', 'Authorization': 'Bearer ' + key },
      body: JSON.stringify({ rating: { value: draft.stars }, content: { title: draft.title, description: draft.text, language: language } })
    })
      .then(function (answer) {
        if (answer.ok) { tell({ review: 'posted' }); return; }
        return answer.text().then(function (said) {
          var why = '';
          try { var read = JSON.parse(said); why = String(read.message || read.error_description || read.error || ''); } catch (e) {}
          tell({ review: 'refused', why: why || ('GOG answered ' + answer.status) });
        });
      })
      .catch(function () { tell({ review: 'failed' }); });
  }
  setInterval(look, 500);
})();
"#;

/// The lines run in the store's pages, with the review written into them as a value
/// (never as code: it is put in as JSON, which a page reads as plain data).
pub fn script(store: Store, draft: &Draft) -> String {
    let value = serde_json::json!({
        "app": draft.app,
        "stars": draft.stars,
        "up": draft.stars >= 4,
        "title": draft.title,
        "text": draft.text,
        "language": match store {
            Store::Steam => steam_language(&draft.language).to_string(),
            Store::Gog => draft.language.clone(),
        },
    })
    .to_string()
    // "</script>" in someone's words must not end anything, wherever this is put.
    .replace('<', "\\u003c");
    let lines = match store {
        Store::Steam => STEAM_POST,
        Store::Gog => GOG_POST,
    };
    lines.replace("__DRAFT__", &value)
}

/// What a page said of the review, once checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Said {
    Posted,
    /// The store did not take it, and why in its own words (tidied, maybe empty).
    Refused(String),
    Failed,
    /// Nobody is signed in: the window shows itself.
    SignIn,
}

/// Believe only the store's own page, and only one of the four things it may say.
pub fn said(store: Store, page: &str, message: &str) -> Option<Said> {
    let host = match store {
        Store::Steam => "store.steampowered.com",
        Store::Gog => "www.gog.com",
    };
    if https_host(page).as_deref() != Some(host) {
        return None;
    }
    let value: serde_json::Value = serde_json::from_str(message).ok()?;
    match value.get("review")?.as_str()? {
        "posted" => Some(Said::Posted),
        "failed" => Some(Said::Failed),
        "signin" => Some(Said::SignIn),
        "refused" => {
            // The store's words, without any marks it wrapped them in, and not at length.
            let raw = value.get("why").and_then(|v| v.as_str()).unwrap_or("");
            let mut plain = String::new();
            let mut inside = false;
            for c in raw.chars() {
                match c {
                    '<' => inside = true,
                    '>' => inside = false,
                    c if !inside && !c.is_control() => plain.push(c),
                    _ => {}
                }
            }
            Some(Said::Refused(plain.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(300).collect()))
        }
        _ => None,
    }
}

/// The one line the store that started this reads.
pub fn line(said: &Said) -> Option<String> {
    match said {
        Said::Posted => Some("posted".to_string()),
        Said::Refused(why) => Some(format!("refused: {why}")),
        Said::Failed => Some("failed".to_string()),
        Said::SignIn => None,
    }
}

/// Take the draft out of the window's folder: read once, then gone.
pub fn take_draft(data_dir: &Path, store: Store) -> Option<Draft> {
    let file = data_dir.join(DRAFT_FILE);
    let json = std::fs::read_to_string(&file).ok();
    let _ = std::fs::remove_file(&file);
    Draft::read(&json?, store)
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str = r#"{"app":"413150","stars":5,"title":"Calm","text":"A farm, and time.","language":"fr","page":"https://www.gog.com/en/game/stardew_valley"}"#;

    #[test]
    fn a_draft_is_read_strictly() {
        let draft = Draft::read(GOOD, Store::Steam).unwrap();
        assert_eq!((draft.app.as_str(), draft.stars, draft.text.as_str()), ("413150", 5, "A farm, and time."));
        assert_eq!(draft.start(Store::Steam), "https://store.steampowered.com/app/413150/");
        assert_eq!(
            Draft::read(GOOD, Store::Gog).unwrap().start(Store::Gog),
            "https://www.gog.com/en/game/stardew_valley"
        );
        for bad in [
            GOOD.replace("413150", "413150/../x"),
            GOOD.replace("\"stars\":5", "\"stars\":9"),
            GOOD.replace("A farm, and time.", "  "),
            GOOD.replace("\"fr\"", "\"fr;x\""),
            "not json".to_string(),
        ] {
            assert_eq!(Draft::read(&bad, Store::Steam), None, "{bad}");
        }
        // GOG's page must be GOG's.
        assert_eq!(Draft::read(&GOOD.replace("www.gog.com", "www.gog.com.example"), Store::Gog), None);
        assert_eq!(Draft::read(&GOOD.replace("https://www.gog.com/", "https://x@www.gog.com/"), Store::Gog), None);
    }

    #[test]
    fn the_review_goes_into_the_page_as_data_never_as_code() {
        let nasty = r#"{"app":"620","stars":2,"title":"t","text":"it's \"fine\"); alert(1); </script><script>x()","language":"en","page":""}"#;
        let draft = Draft::read(nasty, Store::Steam).unwrap();
        let lines = script(Store::Steam, &draft);
        assert!(!lines.contains("</script>") && !lines.contains("__DRAFT__"));
        // The words are there once, inside one JSON value: quotes escaped, the mark cut.
        let cut = "\\u003c";
        let kept = format!(r#"it's \"fine\"); alert(1); {cut}/script>{cut}script>x()"#);
        assert!(lines.contains(&kept), "{lines}");
        assert!(lines.contains(r#""up":false"#) && lines.contains(r#""language":"english""#));
        assert!(lines.contains("friends/recommendgame") && lines.contains("sessionid"));
        // Four stars and more is "recommended" on Steam; GOG takes the stars and a title.
        let good = Draft::read(GOOD, Store::Gog).unwrap();
        assert!(script(Store::Steam, &good).contains(r#""up":true"#) && script(Store::Steam, &good).contains("french"));
        let gog = script(Store::Gog, &good);
        assert!(gog.contains("reviews.gog.com/v1/products/") && gog.contains("PATCH") && gog.contains(r#""stars":5"#));
    }

    #[test]
    fn only_the_stores_own_page_is_believed_and_only_for_what_it_may_say() {
        let steam = "https://store.steampowered.com/app/620/";
        assert_eq!(said(Store::Steam, steam, r#"{"review":"posted"}"#), Some(Said::Posted));
        assert_eq!(said(Store::Steam, steam, r#"{"review":"signin"}"#), Some(Said::SignIn));
        assert_eq!(
            said(
                Store::Steam,
                steam,
                r#"{"review":"refused","why":"<b>You do not own</b>\n this product","cookie":"secret"}"#
            ),
            Some(Said::Refused("You do not own this product".to_string()))
        );
        // Another site's page, another store's page, or anything else said: nothing.
        assert_eq!(said(Store::Steam, "https://steamcommunity.com/x", r#"{"review":"posted"}"#), None);
        assert_eq!(said(Store::Gog, steam, r#"{"review":"posted"}"#), None);
        assert_eq!(said(Store::Gog, "https://www.gog.com/en/game/x", r#"{"review":"posted"}"#), Some(Said::Posted));
        assert_eq!(said(Store::Steam, steam, r#"{"review":"anything","sessionid":"x"}"#), None);
        assert_eq!(said(Store::Steam, steam, "posted"), None);
        // What is passed on is one plain line, and nothing while signing in.
        assert_eq!(line(&Said::Refused("no".into())).as_deref(), Some("refused: no"));
        assert_eq!(line(&Said::SignIn), None);
    }

    #[test]
    fn the_draft_is_taken_out_of_the_folder_once() {
        let dir = std::env::temp_dir().join(format!("bilby-post-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(DRAFT_FILE), GOOD).unwrap();
        assert!(take_draft(&dir, Store::Steam).is_some());
        assert!(!dir.join(DRAFT_FILE).exists() && take_draft(&dir, Store::Steam).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
