//! Every layout can do what the others can.
//!
//! Bilby is one store on a desk, in a hand and on a TV. Whatever the interface can
//! show or do is declared once, in the `Store` of `ui/types.slint`, so what a layout
//! is able to do can be read off the names of the store it uses. This compares them:
//!
//! * the phone layout uses everything the desktop one does, and the other way round;
//! * the TV layout uses everything they do, except what `tests/tv-owed.txt` lists:
//!   things a TV shows another way, and things it still lacks. That list may only
//!   shrink: a new name missing from the TV layout fails here, so that a feature
//!   cannot be added to two layouts and forgotten in the third.
//!
//! [It sees that a layout uses a name, not that what it does with it is right:
//! that is for the interface tests of each layout.]

use std::collections::{BTreeMap, BTreeSet};

fn ui(file: &str) -> String {
    let path = format!("{}/ui/{file}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

/// The names of the store that these files use: every `Store.<name>`.
fn used(files: &[&str]) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    for file in files {
        let text = ui(file);
        for (at, _) in text.match_indices("Store.") {
            // Not the tail of a longer word ("AppStore.").
            if text[..at].chars().next_back().is_some_and(|c| c.is_alphanumeric() || c == '-' || c == '_') {
                continue;
            }
            let name: String = text[at + 6..]
                .chars()
                .take_while(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == '-')
                .collect();
            if name.starts_with(|c: char| c.is_ascii_lowercase()) {
                names.insert(name.trim_end_matches('-').to_string());
            }
        }
    }
    names
}

/// What the desktop and the phone layouts are both built from.
const SHARED: [&str; 5] = ["details.slint", "lists.slint", "settings.slint", "library.slint", "widgets.slint"];

fn with_shared(own: &str) -> BTreeSet<String> {
    let mut files = vec![own];
    files.extend(SHARED);
    used(&files)
}

#[test]
fn the_phone_and_the_desktop_can_do_the_same_things() {
    let (desktop, phone) = (with_shared("desktop.slint"), with_shared("mobile.slint"));
    // The big tile at the top of the home page is a desktop's way of showing the
    // first row; the question "is this a TV?" is asked from the desktop layout only.
    let desktop_only: BTreeSet<&str> = ["spotlight", "ask-tv"].into();
    let missing: Vec<&String> =
        desktop.difference(&phone).filter(|name| !desktop_only.contains(name.as_str())).collect();
    assert!(missing.is_empty(), "the phone layout does not use: {missing:?}");
    let missing: Vec<&String> = phone.difference(&desktop).collect();
    assert!(missing.is_empty(), "the desktop layout does not use: {missing:?}");
}

#[test]
fn the_tv_layout_falls_no_further_behind() {
    let tv = used(&["tv.slint"]);
    let others = with_shared("desktop.slint");
    let list = std::fs::read_to_string(format!("{}/tests/tv-owed.txt", env!("CARGO_MANIFEST_DIR"))).unwrap();
    let mut excused: BTreeMap<String, bool> = BTreeMap::new();
    for line in list.lines().map(str::trim).filter(|line| !line.is_empty() && !line.starts_with('#')) {
        let (name, why) = line.split_once('=').map_or((line, ""), |(name, why)| (name.trim(), why.trim()));
        assert!(excused.insert(name.to_string(), !why.is_empty()).is_none(), "{name} is listed twice");
    }
    let unlisted: Vec<&String> = others.difference(&tv).filter(|name| !excused.contains_key(*name)).collect();
    assert!(
        unlisted.is_empty(),
        "the TV layout does not use {unlisted:?}. Build it there too (reachable with a remote), \
         or say in tests/tv-owed.txt how a TV shows it another way."
    );
    let stale: Vec<&String> = excused.keys().filter(|name| tv.contains(*name) || !others.contains(*name)).collect();
    assert!(
        stale.is_empty(),
        "tests/tv-owed.txt lists {stale:?}, which the TV layout now uses (or nothing does): take them out"
    );
    // How far behind it is, said every time the tests are read.
    let owed = excused.values().filter(|own_form| !**own_form).count();
    println!("The TV layout owes {owed} things the other layouts have.");
}
