//! Where Bilby's repositories went when Bilby became Crumpet Store: the OnCrumpet
//! organisation on GitHub. Until they move, the new addresses are not there and the
//! old ones answer; after, the new ones answer, and GitHub's redirects keep the old
//! ones working for the requests that follow them. Asked new first, then old.
//! [Written before the move: the new addresses were not there yet to try.]

use crate::error::{Error, Result};
use crate::http::Http;

/// Each repository's old place and its new one, as both appear in addresses.
const MOVES: [(&str, &str); 5] = [
    ("AndrewGBest/Bilby/", "OnCrumpet/Crumpet-Store/"),
    ("AndrewGBest/bilby-language-packs/", "OnCrumpet/Crumpet-Store-Language-Packs/"),
    ("AndrewGBest/bilby-recipes/", "OnCrumpet/Crumpet-Fetch-Recipes/"),
    ("AndrewGBest/bilby-run-recipes/", "OnCrumpet/Crumpet-Fetch-Run-Recipes/"),
    ("AndrewGBest/Longboard/", "OnCrumpet/Crumpet-Browser/"),
]; // (not shown)

/// The new address of `old`, where it names one of the repositories that moved.
pub fn new_home(old: &str) -> Option<String> {
    let with_end = if old.ends_with('/') { old.to_string() } else { format!("{old}/") };
    MOVES.iter().find(|(from, _)| with_end.contains(from)).map(|(from, to)| {
        let moved = with_end.replacen(from, to, 1);
        if old.ends_with('/') {
            moved
        } else {
            moved.trim_end_matches('/').to_string()
        }
    })
}

/// GET `old` from its new home first, then from where it was.
pub fn get(http: &dyn Http, old: &str) -> Result<String> {
    if let Some(new) = new_home(old) {
        if let Ok(text) = http.get(&new) {
            return Ok(text);
        }
    }
    http.get(old)
}

/// Send something to `old`'s new home first; only where it is not there yet (so
/// nothing was made), to where it was. Never sent twice.
pub fn post(old: &str, send: impl Fn(&str) -> Result<String>) -> Result<String> {
    if let Some(new) = new_home(old) {
        match send(&new) {
            Err(Error::NotFound(_)) | Err(Error::Status { code: 404, .. }) => {}
            other => return other,
        }
    }
    send(old)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_moved_repository_has_its_new_address() {
        assert_eq!(
            new_home("https://raw.githubusercontent.com/AndrewGBest/bilby-recipes/published/index.json").as_deref(),
            Some("https://raw.githubusercontent.com/OnCrumpet/Crumpet-Fetch-Recipes/published/index.json")
        );
        assert_eq!(
            new_home("https://api.github.com/repos/AndrewGBest/Bilby/issues").as_deref(),
            Some("https://api.github.com/repos/OnCrumpet/Crumpet-Store/issues")
        );
        // Not the start of another repository's name.
        assert_eq!(new_home("https://api.github.com/repos/AndrewGBest/Bilby-Web/issues"), None);
        assert_eq!(new_home("https://example.com/x"), None);
    }

    #[test]
    fn a_post_goes_to_the_old_place_only_when_the_new_one_is_not_there() {
        let sent = std::sync::Mutex::new(Vec::new());
        let answer = |to_new: Result<String>| {
            sent.lock().unwrap().clear();
            let to_new = std::sync::Mutex::new(Some(to_new));
            post("https://api.github.com/repos/AndrewGBest/Bilby/issues", |url| {
                sent.lock().unwrap().push(url.to_string());
                match url.contains("OnCrumpet") {
                    true => to_new.lock().unwrap().take().unwrap(),
                    false => Ok("old".into()),
                }
            })
        };
        assert_eq!(answer(Ok("new".into())).unwrap(), "new");
        assert_eq!(sent.lock().unwrap().len(), 1);
        assert_eq!(answer(Err(Error::NotFound("x".into()))).unwrap(), "old");
        assert_eq!(sent.lock().unwrap().len(), 2);
        // Any other failure may have made something: it is not sent again.
        assert!(answer(Err(Error::Network("x".into()))).is_err());
        assert_eq!(sent.lock().unwrap().len(), 1);
    }
}
