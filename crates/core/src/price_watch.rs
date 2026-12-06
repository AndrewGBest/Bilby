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

/// The most favourites asked about at once: far more than anyone marks.
const MOST: usize = 100;

/// What a favourite costs now, by its store's word.
#[derive(Debug, Clone, PartialEq)]
pub struct Price {
    pub id: String,
    pub name: String,
    /// As the store words it: "$9.99".
    pub price: String,
    pub discount: Option<Discount>,
}

impl Price {
    /// How much is off, out of a hundred; 0 where it is not on sale.
    pub fn cut(&self) -> u8 {
        self.discount.as_ref().map_or(0, |discount| discount.percent)
    }
}

/// Of these favourites, those sold in a store that has prices (Steam and GOG): what
/// each costs now. One whose store does not answer is passed over this time.
pub fn prices(catalog: &Catalog, favourites: &[Favourite], going: &dyn Fn() -> bool) -> Vec<Price> {
    let mut found = Vec::new();
    for favourite in favourites.iter().take(MOST) {
        let Some(id) =
            AppId::parse(&favourite.id).filter(|id| matches!(id.source, SourceKind::Steam | SourceKind::Gog))
        else {
            continue;
        };
        if !going() {
            break;
        }
        let Ok(app) = catalog.source_summary(&id) else { continue };
        if let Some(price) = app.price.filter(|price| !price.trim().is_empty()) {
            found.push(Price { id: favourite.id.clone(), name: favourite.name.clone(), price, discount: app.discount });
        }
    }
    found
}

/// Which of these are on sale and not yet told of: a cut never told, or deeper than
/// the one told. `told` is a file of the store's own: what the person was told last,
/// by favourite, which this rewrites to hold the cuts there are now (a cut that
/// ended is forgotten, so that a later one is told again).
pub fn newly_on_sale(prices: &[Price], told: &Path) -> Vec<Price> {
    let before: BTreeMap<String, u8> =
        std::fs::read_to_string(told).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default();
    let now: BTreeMap<String, u8> =
        prices.iter().filter(|price| price.cut() > 0).map(|price| (price.id.clone(), price.cut())).collect();
    let new: Vec<Price> = prices
        .iter()
        .filter(|price| price.cut() > 0 && before.get(&price.id).is_none_or(|told| price.cut() > *told))
        .cloned()
        .collect();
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
        // On sale: told. Not on sale: never.
        assert_eq!(ids(newly_on_sale(&[price("steam:1", 40), price("steam:2", 0)], &told)), ["steam:1"]);
        // The same cut again: not told again.
        assert!(newly_on_sale(&[price("steam:1", 40)], &told).is_empty());
        // A smaller cut: not told; a deeper one: told.
        assert!(newly_on_sale(&[price("steam:1", 25)], &told).is_empty());
        assert_eq!(ids(newly_on_sale(&[price("steam:1", 60)], &told)), ["steam:1"]);
        // It ended, and came back: told again.
        assert!(newly_on_sale(&[price("steam:1", 0)], &told).is_empty());
        assert_eq!(ids(newly_on_sale(&[price("steam:1", 30)], &told)), ["steam:1"]);
        // A file that is not ours: taken as nothing told.
        std::fs::write(&told, "not json").unwrap();
        assert_eq!(ids(newly_on_sale(&[price("gog:7", 10)], &told)), ["gog:7"]);
        let _ = std::fs::remove_dir_all(&folder);
    }
}
