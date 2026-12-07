use super::*;
use std::path::Path;

fn keys(list: &[&str]) -> Vec<String> {
    list.iter().map(|key| key.to_string()).collect()
}

fn favourite(id: &str) -> Favourite {
    Favourite { id: id.into(), name: id.into(), author: String::new(), summary: String::new(), brought: false }
}

/// One look, as the app makes it: what is brought becomes a favourite, then is noted.
fn look(
    kind: SourceKind,
    list: &str,
    wished: &[&str],
    favourites: &mut Vec<Favourite>,
    seen: &Path,
    names: impl FnOnce(&[String]) -> Vec<(String, String)>,
) -> Vec<String> {
    let found = bring(kind, list, &keys(wished), favourites, seen, |id| id == "steam:3", names);
    let ids = found.favourites.iter().map(|favourite| favourite.id.clone()).collect();
    favourites.extend(found.favourites);
    note(list, &found.seen, seen);
    ids
}

fn named(asked: &[String]) -> Vec<(String, String)> {
    asked.iter().filter(|key| *key != "9").map(|key| (key.clone(), format!("Game {key}"))).collect()
}

#[test]
fn a_game_new_to_the_wishlist_is_brought_once() {
    let folder = std::env::temp_dir().join(format!("bilby-wishlist-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let seen = folder.join("wishlists-seen.json");
    let mut favourites = vec![favourite("steam:2")];
    let steam = SourceKind::Steam;

    // The first look brings the whole wishlist, in its order, named: but not what is
    // a favourite already, nor what the person owns (steam:3); and one the store
    // could not name (9) is given up, since it answered.
    assert_eq!(
        look(steam, "steam:a", &["5", "2", "3", "9", "1"], &mut favourites, &seen, named),
        ["steam:5", "steam:1"]
    );
    assert_eq!(favourites[1].name, "Game 5");

    // The person takes one out of their favourites: it is not brought back, though
    // it is still on the wishlist. A game new to the wishlist is.
    favourites.retain(|favourite| favourite.id != "steam:5");
    let asked = std::cell::RefCell::new(Vec::new());
    let again = look(steam, "steam:a", &["5", "2", "3", "9", "1", "8"], &mut favourites, &seen, |a: &[String]| {
        asked.borrow_mut().extend_from_slice(a);
        named(a)
    });
    assert_eq!(again, ["steam:8"]);
    assert_eq!(*asked.borrow(), keys(&["8"]));

    // An answer with nothing in it (a store's bad moment) forgets nothing: what was
    // taken out stays out when the wishlist comes back.
    assert!(look(steam, "steam:a", &[], &mut favourites, &seen, |_: &[String]| panic!("asked")).is_empty());
    assert!(look(steam, "steam:a", &["5", "8"], &mut favourites, &seen, |_: &[String]| panic!("asked")).is_empty());

    // The store not answering at all: nothing given up, asked again next time.
    assert!(look(steam, "steam:a", &["6"], &mut favourites, &seen, |_: &[String]| Vec::new()).is_empty());
    assert_eq!(look(steam, "steam:a", &["6"], &mut favourites, &seen, named), ["steam:6"]);

    // Each wishlist is its own: another store's, and another account's.
    assert_eq!(look(SourceKind::Gog, "gog:u", &["5"], &mut favourites, &seen, named), ["gog:5"]);
    favourites.retain(|favourite| favourite.id != "steam:5");
    assert_eq!(look(steam, "steam:b", &["5"], &mut favourites, &seen, named), ["steam:5"]);

    // A file that is not ours: as if never looked at.
    std::fs::write(&seen, "not json").unwrap();
    assert_eq!(look(SourceKind::Gog, "gog:u", &["7"], &mut Vec::new(), &seen, named), ["gog:7"]);
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn two_wishlists_noted_together_both_stay() {
    let folder = std::env::temp_dir().join(format!("bilby-wishlist-both-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let seen = folder.join("wishlists-seen.json");
    // Both looked at before either is noted, as when Steam and GOG answer together.
    let steam = bring(SourceKind::Steam, "steam:a", &keys(&["1"]), &[], &seen, |_| false, named);
    let gog = bring(SourceKind::Gog, "gog:u", &keys(&["2"]), &[], &seen, |_| false, named);
    note("steam:a", &steam.seen, &seen);
    note("gog:u", &gog.seen, &seen);
    assert!(bring(SourceKind::Steam, "steam:a", &keys(&["1"]), &[], &seen, |_| false, named).favourites.is_empty());
    assert!(bring(SourceKind::Gog, "gog:u", &keys(&["2"]), &[], &seen, |_| false, named).favourites.is_empty());
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn no_more_than_the_most_at_once() {
    let folder = std::env::temp_dir().join(format!("bilby-wishlist-most-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let seen = folder.join("wishlists-seen.json");
    let many: Vec<String> = (0..MOST + 5).map(|n| n.to_string()).collect();
    let mut favourites = Vec::new();
    let all = |asked: &[String]| asked.iter().map(|key| (key.clone(), key.repeat(100))).collect::<Vec<_>>();
    let wished: Vec<&str> = many.iter().map(String::as_str).collect();
    assert_eq!(look(SourceKind::Gog, "gog:u", &wished, &mut favourites, &seen, all).len(), MOST);
    assert!(favourites.iter().all(|favourite| favourite.name.chars().count() <= 200), "names are kept short");
    assert_eq!(look(SourceKind::Gog, "gog:u", &wished, &mut favourites, &seen, all).len(), 5);
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn wishlists_are_read_as_each_store_writes_them() {
    let steam = r#"{"response":{"items":[{"appid":620,"priority":2,"date_added":1},
        {"appid":440,"priority":1},{"appid":"x"},{"appid":99999999999},{"appid":570,"priority":0}]}}"#;
    assert_eq!(steam_ids(steam), Some(vec![570, 440, 620]));
    assert_eq!(steam_ids(r#"{"response":{}}"#), Some(vec![]));
    assert_eq!(steam_ids(r#"{"error":1}"#), None);
    assert_eq!(steam_ids("not json"), None);

    assert_eq!(
        gog_ids(r#"{"wishlist":{"7":true,"1207658924":true,"8":false,"x":true},"checksum":"a"}"#),
        Some(vec![7, 1207658924])
    );
    assert_eq!(gog_ids(r#"{"wishlist":[],"checksum":"a"}"#), Some(vec![]));
    assert_eq!(gog_ids(r#"{"error":"unauthorized"}"#), None);
}
