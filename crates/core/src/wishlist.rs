//! Games on the person's store wishlists, brought into their favourites, where
//! Crumpet Store shows what they cost and says when one goes on sale (see `price_watch`).
//!
//! Each game is brought once: what each wishlist has held is kept on this device,
//! by store and account, and only a game not seen on it before is brought. So a game
//! the person took out of their favourites stays out, though it is still on their
//! wishlist; and the first look brings the whole wishlist. What was seen is only
//! ever added to: an answer that says nothing (a store's bad moment) forgets nothing.
//!
//! [Run against Steam with a Web API key on 2026-12-06: `GetWishlist` answered and
//! `GetItems` named every game on a long wishlist. Steam's
//! `access_token=` way (a phone sign-in) not tried. GOG's `wishlist.json` with a
//! sign-in's key answered, with an empty list, for an account whose wishlist was
//! not seen otherwise.]

use crate::model::SourceKind;
use crate::state::Favourite;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Mutex;

/// The most games named from one look at one wishlist: the rest come at the next.
pub const MOST: usize = 300;

/// One change to the file of what was seen at a time: two stores may be looked at
/// together, and neither's must be lost.
static NOTING: Mutex<()> = Mutex::new(());

/// What each wishlist has held, by store and account (`steam:<account>`).
fn seen(file: &Path) -> BTreeMap<String, Vec<String>> {
    std::fs::read_to_string(file).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default()
}

/// What a look at a wishlist found: the games to bring, and what to note as seen
/// once they are among the favourites (see `note`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub favourites: Vec<Favourite>,
    pub seen: Vec<String>,
}

/// The games on a wishlist to bring into the favourites now, given what it holds
/// (`wished`, the store's own keys, in its order) and whose it is (`list`, as
/// `steam:<account>`). A game is brought when it was not seen on that wishlist
/// before, is not a favourite already, is not the person's own (`theirs`, by id),
/// and `names` knows what it is called (`names` is asked for at most `MOST` at once,
/// and answers with the key and the name of each it knows). Where `names` answered
/// at all, one it did not name (no longer sold, say) is given up; where it did not
/// (no network), all are asked for again at a later look, as is what is past `MOST`.
pub fn bring(
    kind: SourceKind,
    list: &str,
    wished: &[String],
    favourites: &[Favourite],
    seen_file: &Path,
    theirs: impl Fn(&str) -> bool,
    names: impl FnOnce(&[String]) -> Vec<(String, String)>,
) -> Found {
    let id_of = |key: &str| format!("{}:{key}", kind.prefix());
    let before = seen(seen_file).remove(list).unwrap_or_default();
    let mut fresh: Vec<&String> = Vec::new();
    for key in wished {
        let id = id_of(key);
        let held = favourites.iter().any(|favourite| favourite.id.eq_ignore_ascii_case(&id)) || theirs(&id);
        if !before.contains(key) && !fresh.contains(&key) && !held {
            fresh.push(key);
        }
    }
    let asked: Vec<String> = fresh.iter().take(MOST).map(|key| (*key).clone()).collect();
    let named = if asked.is_empty() { Vec::new() } else { names(&asked) };
    let favourites: Vec<Favourite> = asked
        .iter()
        .filter_map(|key| {
            let (_, name) = named.iter().find(|(named, name)| named == key && !name.trim().is_empty())?;
            Some(Favourite {
                id: id_of(key),
                name: name.trim().chars().take(200).collect(),
                author: String::new(),
                summary: String::new(),
                // The person put it on their own wishlist: not a list someone else wrote.
                brought: false,
            })
        })
        .collect();
    let later = |key: &String| {
        fresh.contains(&key)
            && !favourites.iter().any(|favourite| favourite.id == id_of(key))
            && (named.is_empty() || !asked.contains(key))
    };
    let seen = wished.iter().filter(|key| !later(key)).cloned().collect();
    Found { favourites, seen }
}

/// Note these as seen on a wishlist (`list`, as for `bring`), with what was seen there
/// before.
pub fn note(list: &str, seen_now: &[String], seen_file: &Path) {
    let _one_at_a_time = NOTING.lock().unwrap_or_else(|e| e.into_inner());
    let mut all = seen(seen_file);
    let kept = all.entry(list.to_string()).or_default();
    for key in seen_now {
        if !kept.contains(key) {
            kept.push(key.clone());
        }
    }
    if let Ok(text) = serde_json::to_string(&all) {
        let _ = crate::state::write_private(seen_file, text.as_bytes());
    }
}

/// A wishlist as Steam's Web API words it (`IWishlistService/GetWishlist`): the ids,
/// in the order the person ranked them. `None` for anything else.
pub fn steam_ids(text: &str) -> Option<Vec<u32>> {
    let value: serde_json::Value = serde_json::from_str(text).ok()?;
    let response = value.get("response")?.as_object()?;
    // An empty wishlist is an answer with nothing in it.
    let Some(items) = response.get("items") else { return Some(Vec::new()) };
    let mut items: Vec<(u64, u32)> = items
        .as_array()?
        .iter()
        .filter_map(|item| {
            let id = item.get("appid")?.as_u64().filter(|id| *id <= u32::MAX as u64)? as u32;
            Some((item.get("priority").and_then(|p| p.as_u64()).unwrap_or(u64::MAX), id))
        })
        .collect();
    items.sort_by_key(|(priority, _)| *priority);
    Some(items.into_iter().map(|(_, id)| id).collect())
}

/// A wishlist as GOG words it (`embed.gog.com/user/wishlist.json`): the ids of the
/// games on it. `None` for anything else.
pub fn gog_ids(text: &str) -> Option<Vec<u64>> {
    let value: serde_json::Value = serde_json::from_str(text).ok()?;
    let mut ids: Vec<u64> = match value.get("wishlist")? {
        // As `{"1207658924": true}`; with nothing on it, as `[]`.
        serde_json::Value::Object(map) => {
            map.iter().filter(|(_, on)| on.as_bool() != Some(false)).filter_map(|(id, _)| id.parse().ok()).collect()
        }
        serde_json::Value::Array(list) => list.iter().filter_map(|id| id.as_u64()).collect(),
        _ => return None,
    };
    ids.sort_unstable();
    ids.dedup();
    Some(ids)
}

#[cfg(test)]
mod tests;
