//! Watching the person's favourites for a price cut.
//!
//! A favourite is something the person marked to come back to: for a game sold on
//! Steam or GOG, that is a wish to buy it. Its store is asked its price now and
//! then (as its page would ask, with no sign-in), and the person is told when it
//! goes on sale, once for each cut: again only when the cut is deeper, or after it
//! ended and came back.

use crate::catalog::Catalog;
use crate::model::{AppId, Discount, SourceKind};
use crate::state::Favourite;
use std::collections::BTreeMap;
use std::path::Path;

/// The most favourites of each store asked about each time: more than a long
/// wishlist brought in (see `wishlist`), asked fifty at a time.
const MOST: usize = 1000;

/// What a favourite costs now, by its store's word.
#[derive(Debug, Clone, PartialEq)]
pub struct Price {
    pub id: String,
    pub name: String,
    /// As the store words it: "$9.99". Empty where the store gave none (a free game).
    pub price: String,
    pub discount: Option<Discount>,
}

impl Price {
    /// How much is off, out of a hundred; 0 where it is not on sale.
    pub fn cut(&self) -> u8 {
        self.discount.as_ref().map_or(0, |discount| discount.percent)
    }
}

/// Of these favourites, those sold on Steam or GOG: what each costs now, asked of
/// each store only for prices, many at once. One its store did not answer for is
/// left out, which is not the same as "not on sale" (see [`newly_on_sale`]).
pub fn prices(catalog: &Catalog, favourites: &[&Favourite]) -> Vec<Price> {
    let mut found = Vec::new();
    for kind in [SourceKind::Steam, SourceKind::Gog] {
        let of_kind: Vec<(&Favourite, AppId)> = favourites
            .iter()
            .filter_map(|favourite| {
                AppId::parse(&favourite.id).filter(|id| id.source == kind).map(|id| (*favourite, id))
            })
            .take(MOST)
            .collect();
        if of_kind.is_empty() {
            continue;
        }
        let keys: Vec<String> = of_kind.iter().map(|(_, id)| id.key.clone()).collect();
        for (key, price, discount) in catalog.prices(kind, &keys) {
            if let Some((favourite, _)) = of_kind.iter().find(|(_, id)| id.key == key) {
                let price = price.unwrap_or_default();
                found.push(Price { id: favourite.id.clone(), name: favourite.name.clone(), price, discount });
            }
        }
    }
    found
}

/// Which of these are on sale and not yet told of: a cut never told, or deeper than
/// the deepest told while that sale lasts. `told` is a file of the store's own: by
/// favourite, the deepest cut told of a sale still on. A favourite found not on
/// sale is forgotten there, so that its next sale is told; one its store did not
/// answer for this time is kept as it was; one no longer a favourite goes.
pub fn newly_on_sale(prices: &[Price], favourites: &[String], told: &Path) -> Vec<Price> {
    let before: BTreeMap<String, u8> =
        std::fs::read_to_string(told).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default();
    let mut now: BTreeMap<String, u8> =
        before.iter().filter(|(id, _)| favourites.contains(id)).map(|(id, cut)| (id.clone(), *cut)).collect();
    let mut new = Vec::new();
    for price in prices {
        let told = before.get(&price.id).copied().unwrap_or(0);
        if price.cut() == 0 {
            now.remove(&price.id);
            continue;
        }
        if price.cut() > told {
            new.push(price.clone());
        }
        now.insert(price.id.clone(), price.cut().max(told));
    }
    if now != before {
        if let Some(folder) = told.parent() {
            let _ = std::fs::create_dir_all(folder);
        }
        let _ = std::fs::write(told, serde_json::to_string(&now).unwrap_or_default());
    }
    new
}

#[cfg(test)]
mod tests {
    use super::*;

    fn price(id: &str, percent: u8) -> Price {
        Price {
            id: id.into(),
            name: id.into(),
            price: "$5.00".into(),
            discount: (percent > 0).then(|| Discount { percent, was: "$10.00".into() }),
        }
    }

    #[test]
    fn a_sale_is_told_once_and_again_only_when_deeper_or_back() {
        let folder = std::env::temp_dir().join(format!("bilby-price-watch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let told = folder.join("sales-told.json");
        let ids = |found: Vec<Price>| found.into_iter().map(|price| price.id).collect::<Vec<_>>();
        let favourites: Vec<String> = ["steam:1", "steam:2", "gog:7"].map(String::from).to_vec();
        let new = |prices: &[Price]| ids(newly_on_sale(prices, &favourites, &told));
        // On sale: told. Not on sale: never.
        assert_eq!(new(&[price("steam:1", 40), price("steam:2", 0)]), ["steam:1"]);
        // The same cut again: not told again.
        assert!(new(&[price("steam:1", 40)]).is_empty());
        // The store not answering this time is not the sale ending.
        assert!(new(&[]).is_empty());
        assert!(new(&[price("steam:1", 40)]).is_empty());
        // A smaller cut: not told; nor back up to the one told; a deeper one: told.
        assert!(new(&[price("steam:1", 25)]).is_empty());
        assert!(new(&[price("steam:1", 40)]).is_empty());
        assert_eq!(new(&[price("steam:1", 60)]), ["steam:1"]);
        // It ended, and came back: told again.
        assert!(new(&[price("steam:1", 0)]).is_empty());
        assert_eq!(new(&[price("steam:1", 30)]), ["steam:1"]);
        // No longer a favourite: forgotten.
        assert!(ids(newly_on_sale(&[], &[], &told)).is_empty());
        assert_eq!(std::fs::read_to_string(&told).unwrap(), "{}");
        // A file that is not ours: taken as nothing told.
        std::fs::write(&told, "not json").unwrap();
        assert_eq!(new(&[price("gog:7", 10)]), ["gog:7"]);
        let _ = std::fs::remove_dir_all(&folder);
    }
}
