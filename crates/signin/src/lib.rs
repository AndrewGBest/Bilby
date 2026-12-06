//! A small browser window for signing in to another store on its own page.
//!
//! Steam will tell a signed-in browser which games the account owns, and nobody
//! else without a key that has to be kept secret. So the store shows Steam's own
//! sign-in page in a window, and once the person has signed in there it asks Steam,
//! as that browser, for the list. The password is typed into Steam's page and never
//! passes through this program; what comes back is the account's number and the ids
//! of what it owns, printed as one line for the store to read.
//!
//! It also asks Steam how long each game was played, with the key Steam's own page
//! carries for asking Steam as the signed-in account. That key stays in the window:
//! the line printed holds numbers only.
//!
//! \[Seen on 2026-12-06 without an account: Steam's front page has
//! `#application_config` with `data-userinfo` and `data-store_user_config`, and
//! Steam's interface answers a page of `store.steampowered.com` (it names that
//! origin as allowed). Not seen, by anyone here: `webapi_token` in a signed-in
//! page, or the answer with `playtime_forever` and `rtime_last_played`, which are as
//! Playnite's Steam plugin reads them.\]
//!
//! The window is deliberately not a browser: it goes to Steam's addresses and
//! nowhere else, opens no other windows, and shows which site it is on in its title.

use std::path::Path;

pub mod apikey;
pub mod post;

/// Where the window starts. Signed in already, Steam sends it on to the store's
/// front page, which is where the list is asked for.
pub const STEAM_START: &str = "https://store.steampowered.com/login/?redir=&redir_ssl=1";

/// The store's front page: where a window nobody sees starts, to ask again as
/// whoever signed in before.
pub const STEAM_FRONT: &str = "https://store.steampowered.com/";

/// The one page whose word is taken for who is signed in.
pub const STEAM_STORE_HOST: &str = "store.steampowered.com";

/// Run in Steam's pages. On the store's own pages, once Steam says someone is signed
/// in, it asks Steam for what the account owns and hands the answer to the window.
pub const STEAM_SCRIPT: &str = r#"
(function () {
  if (window.top !== window || location.protocol !== 'https:' || location.hostname !== 'store.steampowered.com') return;
  var sent = false;
  function look() {
    if (sent) return;
    var config = document.getElementById('application_config');
    if (!config) return;
    var user;
    try { user = JSON.parse(config.getAttribute('data-userinfo') || '{}'); } catch (e) { return; }
    // Steam says nobody is signed in: said once, for a window nobody sees, which
    // then has nothing to wait for. (A window that is seen goes on waiting.)
    if (user && user.logged_in === false && !window.__bilbySaidNobody) {
      window.__bilbySaidNobody = true;
      window.ipc.postMessage('{"nobody":true}');
    }
    if (!user || !user.logged_in || !user.steamid) return;
    sent = true;
    fetch('/dynamicstore/userdata/?t=' + Date.now(), { credentials: 'include', cache: 'no-store' })
      .then(function (answer) { return answer.json(); })
      .then(function (data) {
        var line = { steamid: String(user.steamid), owned: data.rgOwnedApps || [] };
        var handed = false;
        function hand() {
          if (handed) return;
          handed = true;
          window.ipc.postMessage(JSON.stringify(line));
        }
        // How long each game was played: Steam's own page carries a key for asking
        // Steam as this account, and this window asks with it. The key stays in the
        // window: only the numbers are handed on. Without the key, or with no
        // answer in a few seconds, the list goes on its own.
        var key = '';
        try { key = JSON.parse(config.getAttribute('data-store_user_config') || '{}').webapi_token || ''; } catch (e) {}
        if (!key) { hand(); return; }
        setTimeout(hand, 8000);
        fetch('https://api.steampowered.com/IPlayerService/GetOwnedGames/v1/?access_token=' + encodeURIComponent(key) +
              '&steamid=' + encodeURIComponent(user.steamid) + '&include_played_free_games=1&skip_unvetted_apps=0',
              { cache: 'no-store', credentials: 'omit', redirect: 'error', referrerPolicy: 'no-referrer' })
          .then(function (answer) { return answer.json(); })
          .then(function (said) {
            var games = (said && said.response && said.response.games) || [];
            line.played = games
              .filter(function (game) { return game.playtime_forever > 0 || game.rtime_last_played > 0; })
              .map(function (game) { return [game.appid, game.playtime_forever || 0, game.rtime_last_played || 0]; });
            hand();
          })
          .catch(hand);
      })
      .catch(function () { sent = false; });
  }
  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', look);
  else look();
  window.addEventListener('load', look);
})();
"#;

/// The host of an https address, lower-cased. Anything else has none.
pub fn https_host(url: &str) -> Option<String> {
    let rest = url.strip_prefix("https://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    // A name before an @ is a trick to make one address look like another.
    if authority.contains('@') || authority.is_empty() {
        return None;
    }
    let host = authority.split(':').next()?.to_ascii_lowercase();
    (!host.is_empty() && host.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')).then_some(host)
}

/// May the sign-in window go to this address? Steam's own sites, and the
/// "are you a robot" checks its sign-in page can show.
pub fn steam_may_visit(url: &str) -> bool {
    if url == "about:blank" {
        return true;
    }
    let Some(host) = https_host(url) else { return false };
    let within = |site: &str| host == site || host.ends_with(&format!(".{site}"));
    let path = url.strip_prefix("https://").and_then(|rest| rest.find('/').map(|at| &rest[at..])).unwrap_or("/");
    within("steampowered.com")
        || within("steamcommunity.com")
        || within("hcaptcha.com")
        || host == "www.recaptcha.net"
        || (host == "www.google.com" && path.starts_with("/recaptcha/"))
}

/// What the page handed over, checked: an account number and the ids it owns, as one
/// line of JSON. Nothing else a page says is passed on.
pub fn steam_result(page: &str, message: &str) -> Option<String> {
    if https_host(page).as_deref() != Some(STEAM_STORE_HOST) {
        return None;
    }
    let value: serde_json::Value = serde_json::from_str(message).ok()?;
    let id = value.get("steamid")?.as_str()?;
    if id.len() < 5 || id.len() > 20 || !id.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let owned: Vec<u64> =
        value.get("owned")?.as_array()?.iter().filter_map(|v| v.as_u64()).filter(|id| *id <= u32::MAX as u64).collect();
    // How long each was played, where the page said: a game's id, minutes, and when
    // last, each a plain number. Anything else in a row drops the row.
    let played: Vec<[u64; 3]> = value
        .get("played")
        .and_then(|played| played.as_array())
        .map(|rows| {
            rows.iter()
                .filter_map(|row| {
                    let row = row.as_array().filter(|row| row.len() == 3)?;
                    let numbers = [row[0].as_u64()?, row[1].as_u64()?, row[2].as_u64()?];
                    (numbers[0] <= u32::MAX as u64).then_some(numbers)
                })
                .take(50_000)
                .collect()
        })
        .unwrap_or_default();
    if played.is_empty() {
        return Some(serde_json::json!({ "steamid": id, "owned": owned }).to_string());
    }
    Some(serde_json::json!({ "steamid": id, "owned": owned, "played": played }).to_string())
}

/// Did Steam's own store page say that nobody is signed in?
pub fn nobody_signed_in(page: &str, message: &str) -> bool {
    https_host(page).as_deref() == Some(STEAM_STORE_HOST)
        && serde_json::from_str::<serde_json::Value>(message)
            .is_ok_and(|said| said.get("nobody").and_then(|nobody| nobody.as_bool()) == Some(true))
}

/// GOG's sign-in page, as its own launcher opens it. Once the person has signed in,
/// GOG sends the window to [`GOG_DONE`] with a one-time code in the address.
pub const GOG_START: &str = "https://auth.gog.com/auth?client_id=46899977096215655&redirect_uri=https%3A%2F%2Fembed.gog.com%2Fon_login_success%3Forigin%3Dclient&response_type=code&layout=client2";

/// Where GOG sends a browser that has signed in.
pub const GOG_DONE: &str = "https://embed.gog.com/on_login_success?";

/// May the sign-in window go to this address? GOG's own sites, and the "are you a
/// robot" check its sign-in page shows: Cloudflare's Turnstile since late 2026, in a
/// frame of its own (blocked, "Log in now" does nothing at all); Google's reCAPTCHA
/// before that, and still let through in case a page of GOG's uses it.
/// [Found out by a real sign-in on 2026-12-04, when the button did nothing.]
pub fn gog_may_visit(url: &str) -> bool {
    // A frame with no address of its own, or one the page writes in place
    // ("srcdoc"): Cloudflare's check is built in such a frame.
    if url == "about:blank" || url == "about:srcdoc" {
        return true;
    }
    let Some(host) = https_host(url) else { return false };
    let path = url.strip_prefix("https://").and_then(|rest| rest.find('/').map(|at| &rest[at..])).unwrap_or("/");
    host == "gog.com"
        || host.ends_with(".gog.com")
        // Only where Cloudflare keeps the check itself, not the whole of that host.
        || (host == "challenges.cloudflare.com" && path.starts_with("/cdn-cgi/challenge-platform/"))
        || host == "www.recaptcha.net"
        || (host == "www.google.com" && path.starts_with("/recaptcha/"))
}

/// The one-time code in the address GOG sends a signed-in browser to, as one line of
/// JSON. The code is good for a single question and only for a few minutes.
pub fn gog_result(url: &str) -> Option<String> {
    let query = url.strip_prefix(GOG_DONE)?;
    let query = query.split('#').next()?;
    let code = query.split('&').find_map(|pair| pair.strip_prefix("code="))?;
    let plain = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    ((8..=400).contains(&code.len()) && code.chars().all(plain))
        .then(|| serde_json::json!({ "code": code }).to_string())
}

/// Whose sign-in page the window shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Site {
    Steam,
    Gog,
}

impl Site {
    fn name(self) -> &'static str {
        match self {
            Site::Steam => "Steam",
            Site::Gog => "GOG",
        }
    }

    fn start(self) -> &'static str {
        match self {
            Site::Steam => STEAM_START,
            Site::Gog => GOG_START,
        }
    }

    fn may_visit(self, url: &str) -> bool {
        match self {
            Site::Steam => steam_may_visit(url),
            Site::Gog => gog_may_visit(url),
        }
    }
}

enum Happened {
    Done(String),
    At(String),
    /// Steam's page says nobody is signed in (heeded only by a window nobody sees).
    Nobody,
}

/// Show Steam's sign-in page and wait. Prints the result and ends the program: with 0
/// when the list was handed over, 3 when the person closed the window, 2 when the
/// window could not be made.
pub fn run_steam(data_dir: &Path) -> ! {
    run(Site::Steam, data_dir, false)
}

/// Show a store's sign-in page and wait. Prints what the store handed over and ends
/// the program: with 0 when it did, 3 when the person closed the window, 2 when the
/// window could not be made. `unseen` (Steam only): no window is shown, it starts on
/// the store's front page as whoever signed in before, and ends with 4 when Steam
/// says nobody is signed in, 5 when nothing came in time.
pub fn run(site: Site, data_dir: &Path, unseen: bool) -> ! {
    use tao::dpi::LogicalSize;
    use tao::event::{Event, WindowEvent};
    use tao::event_loop::{ControlFlow, EventLoopBuilder};
    use tao::window::WindowBuilder;
    use wry::{NewWindowResponse, PageLoadEvent, WebContext, WebViewBuilder};

    #[allow(unused_mut)]
    let mut event_loop = EventLoopBuilder::<Happened>::with_user_event().build();
    // Unseen on a Mac: no icon in the Dock, and it never comes to the front.
    // [Not run on a Mac: there is none here.]
    #[cfg(target_os = "macos")]
    if unseen {
        use tao::platform::macos::{ActivationPolicy, EventLoopExtMacOS};
        event_loop.set_activation_policy(ActivationPolicy::Accessory);
    }
    let window = match WindowBuilder::new()
        .with_title(format!("Sign in to {}", site.name()))
        .with_inner_size(LogicalSize::new(520.0, 760.0))
        .with_visible(!unseen)
        .build(&event_loop)
    {
        Ok(window) => window,
        Err(why) => {
            eprintln!("could not open a window: {why}");
            std::process::exit(2);
        }
    };

    let mut context = WebContext::new(Some(data_dir.to_path_buf()));
    let done = event_loop.create_proxy();
    let arrived = event_loop.create_proxy();
    let moved = event_loop.create_proxy();
    let builder = WebViewBuilder::new_with_web_context(&mut context)
        // Unseen, it goes straight to the store's front page: whoever was signed in
        // before still is, and is never shown a sign-in page nobody can see.
        .with_url(if unseen { STEAM_FRONT } else { site.start() })
        // Only Steam's pages are asked anything; GOG's answer is the address it sends
        // the window to.
        .with_initialization_script(if site == Site::Steam { STEAM_SCRIPT } else { "" })
        .with_devtools(false)
        .with_navigation_handler(move |url| {
            if site == Site::Gog {
                // [Any frame's move is seen here, not only the window's own: a frame
                // of the human check could send itself to this address with a code of
                // its maker's and have Bilby signed in to another account. The check's
                // makers are trusted not to. The window library says only where a
                // move goes, not which frame makes it.]
                if let Some(result) = gog_result(&url) {
                    let _ = arrived.send_event(Happened::Done(result));
                    return false;
                }
            }
            site.may_visit(&url)
        })
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_on_page_load_handler(move |event, url| {
            if matches!(event, PageLoadEvent::Finished) {
                let _ = moved.send_event(Happened::At(url));
            }
        })
        .with_ipc_handler(move |request| {
            if site != Site::Steam {
                return;
            }
            if let Some(result) = steam_result(&request.uri().to_string(), request.body()) {
                let _ = done.send_event(Happened::Done(result));
            } else if unseen && nobody_signed_in(&request.uri().to_string(), request.body()) {
                let _ = done.send_event(Happened::Nobody);
            }
        });

    #[cfg(any(target_os = "windows", target_os = "macos", target_os = "ios", target_os = "android"))]
    let built = builder.build(&window);
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "ios", target_os = "android")))]
    let built = {
        use tao::platform::unix::WindowExtUnix;
        use wry::WebViewBuilderExtUnix;
        match window.default_vbox() {
            Some(area) => builder.build_gtk(area),
            None => {
                eprintln!("could not open a window: nowhere to put the page");
                std::process::exit(2);
            }
        }
    };
    let _view = match built {
        Ok(view) => view,
        Err(why) => {
            eprintln!("could not show a web page: {why}");
            std::process::exit(2);
        }
    };

    // Unseen, it does not wait for ever: with no answer in time (no network, Steam
    // away for its weekly upkeep) it ends saying so (5), which is not "nobody".
    let patience = std::time::Instant::now() + std::time::Duration::from_secs(45);
    event_loop.run(move |event, _, flow| {
        *flow = if unseen { ControlFlow::WaitUntil(patience) } else { ControlFlow::Wait };
        match event {
            Event::NewEvents(tao::event::StartCause::ResumeTimeReached { .. }) if unseen => std::process::exit(5),
            Event::UserEvent(Happened::Done(result)) => {
                println!("{result}");
                std::process::exit(0);
            }
            Event::UserEvent(Happened::Nobody) => std::process::exit(4),
            // There is no address bar, so the title says whose page this is.
            Event::UserEvent(Happened::At(url)) => {
                let host = https_host(&url).unwrap_or_default();
                window.set_title(&if host.is_empty() {
                    format!("Sign in to {}", site.name())
                } else {
                    format!("Sign in to {}  ·  {host}", site.name())
                });
            }
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => std::process::exit(3),
            _ => {}
        }
    })
}

/// Post the review waiting in `data_dir` on a store, as its own page (see `post`).
/// The window stays unseen while the store still knows who is signed in from
/// before; it shows itself when someone has to sign in, or when nothing has come of
/// it after a while. Prints one line and ends the program: with 0 once the store has
/// answered, 3 when the person closed the window, 2 when there was nothing to post
/// or no window could be made.
pub fn run_post(store: post::Store, data_dir: &Path) -> ! {
    use std::time::{Duration, Instant};
    use tao::dpi::LogicalSize;
    use tao::event::{Event, StartCause, WindowEvent};
    use tao::event_loop::{ControlFlow, EventLoopBuilder};
    use tao::window::WindowBuilder;
    use wry::{NewWindowResponse, PageLoadEvent, WebContext, WebViewBuilder};

    let name = match store {
        post::Store::Steam => "Steam",
        post::Store::Gog => "GOG",
    };
    let Some(draft) = post::take_draft(data_dir, store) else {
        eprintln!("there is no review to post");
        std::process::exit(2);
    };
    let event_loop = EventLoopBuilder::<Posting>::with_user_event().build();
    let window = match WindowBuilder::new()
        .with_title(format!("Posting your review on {name}"))
        .with_inner_size(LogicalSize::new(520.0, 760.0))
        .with_visible(false)
        .build(&event_loop)
    {
        Ok(window) => window,
        Err(why) => {
            eprintln!("could not open a window: {why}");
            std::process::exit(2);
        }
    };
    let may_visit = move |url: &str| match store {
        post::Store::Steam => steam_may_visit(url),
        post::Store::Gog => gog_may_visit(url),
    };
    let mut context = WebContext::new(Some(data_dir.to_path_buf()));
    let heard = event_loop.create_proxy();
    let moved = event_loop.create_proxy();
    let builder = WebViewBuilder::new_with_web_context(&mut context)
        .with_url(draft.start(store))
        .with_initialization_script(post::script(store, &draft))
        .with_devtools(false)
        .with_navigation_handler(move |url| may_visit(&url))
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_on_page_load_handler(move |event, url| {
            if matches!(event, PageLoadEvent::Finished) {
                let _ = moved.send_event(Posting::At(url));
            }
        })
        .with_ipc_handler(move |request| {
            if let Some(said) = post::said(store, &request.uri().to_string(), request.body()) {
                let _ = heard.send_event(Posting::Said(said));
            }
        });

    #[cfg(any(target_os = "windows", target_os = "macos", target_os = "ios", target_os = "android"))]
    let built = builder.build(&window);
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "ios", target_os = "android")))]
    let built = {
        use tao::platform::unix::WindowExtUnix;
        use wry::WebViewBuilderExtUnix;
        match window.default_vbox() {
            Some(area) => builder.build_gtk(area),
            None => {
                eprintln!("could not open a window: nowhere to put the page");
                std::process::exit(2);
            }
        }
    };
    let _view = match built {
        Ok(view) => view,
        Err(why) => {
            eprintln!("could not show a web page: {why}");
            std::process::exit(2);
        }
    };

    // Unseen for this long at most: after that the person is shown what the page
    // is waiting on (a question about age, a check that they are no robot).
    let patience = Instant::now() + Duration::from_secs(40);
    event_loop.run(move |event, _, flow| {
        *flow = ControlFlow::WaitUntil(patience);
        match event {
            Event::UserEvent(Posting::Said(post::Said::SignIn)) => {
                window.set_title(&format!("Sign in to {name} to post your review"));
                window.set_visible(true);
            }
            Event::UserEvent(Posting::Said(said)) => {
                if let Some(line) = post::line(&said) {
                    println!("{line}");
                }
                std::process::exit(0);
            }
            Event::UserEvent(Posting::At(url)) => {
                let host = https_host(&url).unwrap_or_default();
                if window.is_visible() && !host.is_empty() {
                    window.set_title(&format!("Sign in to {name} to post your review  ·  {host}"));
                }
            }
            Event::NewEvents(StartCause::ResumeTimeReached { .. }) => window.set_visible(true),
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => std::process::exit(3),
            _ => {}
        }
    })
}

/// Read, make or take away the account's Steam Web API key (see `apikey`), on
/// Steam's own page in the window, unseen while it is signed in from before. Prints
/// one line and ends the program: with 0 once the page has answered, 5 when nothing
/// came in time, 2 when no window could be made. Where the page is not as expected
/// while a key is being made, the window shows itself, on Steam's own page, for the
/// person to do it there.
pub fn run_key(task: apikey::Task, data_dir: &Path) -> ! {
    use std::time::Instant;
    use tao::dpi::LogicalSize;
    use tao::event::{Event, StartCause, WindowEvent};
    use tao::event_loop::{ControlFlow, EventLoopBuilder};
    use tao::window::WindowBuilder;
    use wry::{NewWindowResponse, PageLoadEvent, WebContext, WebViewBuilder};

    #[allow(unused_mut)]
    let mut event_loop = EventLoopBuilder::<apikey::Said>::with_user_event().build();
    // Unseen on a Mac: no icon in the Dock. [Not run on a Mac: there is none here.]
    #[cfg(target_os = "macos")]
    {
        use tao::platform::macos::{ActivationPolicy, EventLoopExtMacOS};
        event_loop.set_activation_policy(ActivationPolicy::Accessory);
    }
    let window = match WindowBuilder::new()
        .with_title("Your Steam Web API key")
        .with_inner_size(LogicalSize::new(720.0, 760.0))
        .with_visible(false)
        .build(&event_loop)
    {
        Ok(window) => window,
        Err(why) => {
            eprintln!("could not open a window: {why}");
            std::process::exit(2);
        }
    };
    let mut context = WebContext::new(Some(data_dir.to_path_buf()));
    let heard = event_loop.create_proxy();
    let moved = event_loop.create_proxy();
    let builder = WebViewBuilder::new_with_web_context(&mut context)
        .with_url(apikey::PAGE)
        .with_initialization_script(apikey::script(task))
        .with_devtools(false)
        .with_navigation_handler(|url| steam_may_visit(&url))
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_on_page_load_handler(move |event, url| {
            // Sent to Steam's sign-in page: nobody is signed in any more.
            let path = url.strip_prefix("https://").and_then(|rest| rest.find('/').map(|at| rest[at..].to_string()));
            if matches!(event, PageLoadEvent::Finished) && path.is_some_and(|path| path.starts_with("/login")) {
                let _ = moved.send_event(apikey::Said::Word("signed-out"));
            }
        })
        .with_ipc_handler(move |request| {
            if let Some(said) = apikey::said(&request.uri().to_string(), request.body()) {
                let _ = heard.send_event(said);
            }
        });

    #[cfg(any(target_os = "windows", target_os = "macos", target_os = "ios", target_os = "android"))]
    let built = builder.build(&window);
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "ios", target_os = "android")))]
    let built = {
        use tao::platform::unix::WindowExtUnix;
        use wry::WebViewBuilderExtUnix;
        match window.default_vbox() {
            Some(area) => builder.build_gtk(area),
            None => {
                eprintln!("could not open a window: nowhere to put the page");
                std::process::exit(2);
            }
        }
    };
    let _view = match built {
        Ok(view) => view,
        Err(why) => {
            eprintln!("could not show a web page: {why}");
            std::process::exit(2);
        }
    };

    let mut patience = Instant::now() + task.patience();
    // Asked for in this run (Steam waited on the phone, or the person was shown the
    // page to do it there): a key that then appears is one Bilby made.
    let mut asked_for = false;
    event_loop.run(move |event, _, flow| {
        *flow = ControlFlow::WaitUntil(patience);
        match event {
            Event::UserEvent(apikey::Said::Approve) => asked_for = true,
            Event::UserEvent(apikey::Said::Key { key, made: false }) if asked_for => {
                if let Some(line) = apikey::line(&apikey::Said::Key { key, made: true }) {
                    println!("{line}");
                }
                std::process::exit(0);
            }
            // The page is not as expected while a key is being made: shown, on
            // Steam's own page, for the person to do it there; read once they have.
            Event::UserEvent(apikey::Said::Word("unknown")) if task == apikey::Task::Make && !window.is_visible() => {
                window.set_visible(true);
                asked_for = true;
                patience = Instant::now() + std::time::Duration::from_secs(600);
            }
            Event::UserEvent(said) => {
                if let Some(line) = apikey::line(&said) {
                    println!("{line}");
                }
                std::process::exit(0);
            }
            Event::NewEvents(StartCause::ResumeTimeReached { .. }) => std::process::exit(5),
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => std::process::exit(3),
            _ => {}
        }
    })
}

enum Posting {
    Said(post::Said),
    At(String),
}

/// The command line of the sign-in window: `steam --data-dir <dir>`, or `gog` in
/// place of `steam`; `post-steam` and `post-gog` post the review that waits in that
/// folder. Ends the program.
pub fn main_with(args: &[String]) -> ! {
    let dir = args.iter().position(|a| a == "--data-dir").and_then(|at| args.get(at + 1));
    match (args.first().map(String::as_str), dir) {
        (Some("steam"), Some(dir)) => run(Site::Steam, Path::new(dir), false),
        // Ask Steam again, unseen, as whoever signed in before: the same line, or
        // nothing (4) where nobody is signed in any more.
        (Some("steam-refresh"), Some(dir)) => run(Site::Steam, Path::new(dir), true),
        (Some("gog"), Some(dir)) => run(Site::Gog, Path::new(dir), false),
        (Some("post-steam"), Some(dir)) => run_post(post::Store::Steam, Path::new(dir)),
        (Some("steam-key-read"), Some(dir)) => run_key(apikey::Task::Read, Path::new(dir)),
        (Some("steam-key-make"), Some(dir)) => run_key(apikey::Task::Make, Path::new(dir)),
        (Some("steam-key-revoke"), Some(dir)) => run_key(apikey::Task::Revoke, Path::new(dir)),
        (Some("post-gog"), Some(dir)) => run_post(post::Store::Gog, Path::new(dir)),
        _ => {
            eprintln!("usage: steam|steam-refresh|steam-key-read|steam-key-make|steam-key-revoke|gog|post-steam|post-gog --data-dir <dir>");
            std::process::exit(2);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_only_goes_to_steam() {
        for ok in [
            STEAM_START,
            "https://store.steampowered.com/",
            "https://login.steampowered.com/jwt/finalizelogin",
            "https://steamcommunity.com/login/settoken",
            "https://help.steampowered.com/en/wizard/HelpWithLogin",
            "https://www.google.com/recaptcha/enterprise/anchor?k=x",
            "about:blank",
        ] {
            assert!(steam_may_visit(ok), "{ok}");
        }
        for no in [
            "http://store.steampowered.com/",
            "https://steampowered.com.example.org/login",
            "https://evilsteampowered.com/",
            "https://store.steampowered.com@example.org/",
            "https://www.google.com/search?q=steam",
            "https://example.org/?https://store.steampowered.com/",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "steam://run/440",
        ] {
            assert!(!steam_may_visit(no), "{no}");
        }
    }

    #[test]
    fn what_gogs_window_was_let_through_for_steams_is_not() {
        for no in ["about:srcdoc", "https://challenges.cloudflare.com/cdn-cgi/challenge-platform/h/g/turnstile/"] {
            assert!(gog_may_visit(no) && !steam_may_visit(no), "{no}");
        }
    }

    #[test]
    fn the_gog_window_only_goes_to_gog_and_hands_over_only_the_code() {
        for ok in [
            GOG_START,
            "https://login.gog.com/login",
            "https://www.gog.com/",
            "https://www.recaptcha.net/recaptcha/api2/anchor",
            "https://challenges.cloudflare.com/cdn-cgi/challenge-platform/h/g/turnstile/if/ov2/av0/rcv/x/0x4AAA/auto/",
            "about:srcdoc",
        ] {
            assert!(gog_may_visit(ok), "{ok}");
        }
        for no in [
            "http://login.gog.com/",
            "https://gog.com.example.org/",
            "https://evilgog.com/",
            "https://login.gog.com@example.org/",
            "https://cloudflare.com/",
            "https://challenges.cloudflare.com/",
            "https://challenges.cloudflare.com/somewhere/else",
            "http://challenges.cloudflare.com/cdn-cgi/challenge-platform/h/g/turnstile/",
            "https://challenges.cloudflare.com@example.org/cdn-cgi/challenge-platform/",
            "about:srcdoc#x",
            "about:srcdoc?x",
            "about:config",
            "blob:https://example.org/1",
            "https://challenges.cloudflare.com.example.org/",
        ] {
            assert!(!gog_may_visit(no), "{no}");
        }
        assert_eq!(
            gog_result("https://embed.gog.com/on_login_success?origin=client&code=Abc_123-xyz").unwrap(),
            r#"{"code":"Abc_123-xyz"}"#
        );
        assert!(gog_result("https://embed.gog.com/on_login_success?origin=client").is_none(), "no code");
        assert!(gog_result("https://embed.gog.com.example.org/on_login_success?code=Abc_123-xyz").is_none());
        assert!(gog_result("https://example.org/?https://embed.gog.com/on_login_success?code=Abc_123-xyz").is_none());
        assert!(gog_result("https://embed.gog.com/on_login_success?code=a%22b%3Cscript%3E").is_none(), "nothing odd");
    }

    #[test]
    fn only_the_stores_own_page_is_believed_and_only_for_ids() {
        let page = "https://store.steampowered.com/";
        let said = r#"{"steamid":"76561198000000001","owned":[440,570,"x",-1,99999999999],"cookie":"secret"}"#;
        assert_eq!(steam_result(page, said).unwrap(), r#"{"owned":[440,570],"steamid":"76561198000000001"}"#);
        // With how long each was played: rows of three plain numbers, and no others.
        let timed = r#"{"steamid":"76561198000000001","owned":[440],"played":[[440,125,1700000000],[570,"x",1],[1,2],[99999999999,1,1],"no"],"extra":1}"#;
        assert_eq!(
            steam_result(page, timed).unwrap(),
            r#"{"owned":[440],"played":[[440,125,1700000000]],"steamid":"76561198000000001"}"#
        );
        // "Nobody is signed in" is taken from the store's own page only, and is no list.
        assert!(nobody_signed_in(page, r#"{"nobody":true}"#) && steam_result(page, r#"{"nobody":true}"#).is_none());
        assert!(!nobody_signed_in("https://steamcommunity.com/", r#"{"nobody":true}"#));
        assert!(!nobody_signed_in(page, r#"{"nobody":"yes"}"#) && !nobody_signed_in(page, said));
        assert!(steam_result("https://steamcommunity.com/", said).is_none(), "another site's word is not taken");
        assert!(steam_result("https://store.steampowered.com.example.org/", said).is_none());
        assert!(steam_result(page, r#"{"steamid":"abc","owned":[]}"#).is_none());
        assert!(steam_result(page, r#"{"steamid":"76561198000000001"}"#).is_none());
        assert!(steam_result(page, "not json").is_none());
    }
}
