use super::*;

fn keys(list: &[&str]) -> Vec<String> {
    list.iter().map(|key| key.to_string()).collect()
}

fn favourite(id: &str) -> Favourite {
    Favourite { id: id.into(), name: id.into(), author: String::new(), summary: String::new(), brought: false }
}

#[test]
fn a_game_new_to_the_wishlist_is_brought_once() {
    let folder = std::env::temp_dir().join(format!("bilby-wishlist-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let seen = folder.join("wishlists-seen.json");
    let named = |asked: &[String]| -> Vec<(String, String)> {
        asked.iter().filter(|key| *key != "9").map(|key| (key.clone(), format!("Game {key}"))).collect()
    };
    let ids = |found: Vec<Favourite>| found.into_iter().map(|favourite| favourite.id).collect::<Vec<_>>();
    let owned = |id: &str| id == "steam:3";
    let mut favourites = vec![favourite("steam:2")];

    // The first look brings the whole wishlist, in its order: but not what is a
    // favourite already, nor what the person owns, nor what nobody could name.
    let first = bring(SourceKind::Steam, &keys(&["5", "2", "3", "9", "1"]), &favourites, &seen, owned, named);
    assert_eq!(first[0].name, "Game 5");
    assert_eq!(ids(first.clone()), ["steam:5", "steam:1"]);
    favourites.extend(first);

    // The person takes one out of their favourites: it is not brought back, though
    // it is still on the wishlist. A game new to the wishlist is; and the one that
    // could not be named is asked for again.
    favourites.retain(|favourite| favourite.id != "steam:5");
    let asked = std::cell::RefCell::new(Vec::new());
    let again = bring(SourceKind::Steam, &keys(&["5", "2", "3", "9", "1", "8"]), &favourites, &seen, owned, |a| {
        asked.borrow_mut().extend_from_slice(a);
        named(a)
    });
    assert_eq!(ids(again), ["steam:8"]);
    assert_eq!(*asked.borrow(), keys(&["9", "8"]));

    // Nothing new: nobody is asked for names.
    let none = bring(SourceKind::Steam, &keys(&["5", "8"]), &favourites, &seen, owned, |_| panic!("asked"));
    assert!(none.is_empty());
    // Taken off the wishlist and put back on it: brought again.
    assert_eq!(ids(bring(SourceKind::Steam, &keys(&["5", "8", "1"]), &[], &seen, owned, named)), ["steam:1"]);

    // Each store's wishlist is its own.
    assert_eq!(ids(bring(SourceKind::Gog, &keys(&["5"]), &favourites, &seen, |_| false, named)), ["gog:5"]);

    // A file that is not ours: as if never looked at.
    std::fs::write(&seen, "not json").unwrap();
    assert_eq!(ids(bring(SourceKind::Gog, &keys(&["5"]), &[], &seen, |_| false, named)), ["gog:5"]);
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn no_more_than_the_most_at_once() {
    let folder = std::env::temp_dir().join(format!("bilby-wishlist-most-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let seen = folder.join("wishlists-seen.json");
    let many: Vec<String> = (0..MOST + 5).map(|n| n.to_string()).collect();
    let named = |asked: &[String]| asked.iter().map(|key| (key.clone(), key.clone())).collect::<Vec<_>>();
    assert_eq!(bring(SourceKind::Gog, &many, &[], &seen, |_| false, named).len(), MOST);
    assert_eq!(bring(SourceKind::Gog, &many, &[], &seen, |_| false, named).len(), 5);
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
